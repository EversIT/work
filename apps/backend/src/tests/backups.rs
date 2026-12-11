//! Backups end to end: an archive restores exactly what was there, files included; encryption and
//! a wrong key; the version guard; and the administration's API with a target in the backup
//! directory. They need a Postgres (`DATABASE_URL`).

use axum::http::StatusCode;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{services::backup, tests::harness::Client};

fn png() -> Vec<u8> {
    vec![
        0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3, 4, 5, 6,
    ]
}

async fn upload(c: &Client, token: &str, project: &str) -> Value {
    let b = "----work-test-boundary";
    let mut body = format!("--{b}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.png\"\r\nContent-Type: image/png\r\n\r\n").into_bytes();
    body.extend_from_slice(&png());
    body.extend_from_slice(format!("\r\n--{b}--\r\n").as_bytes());
    let resp = c
        .raw(
            "POST",
            &format!("/projects/{project}/files"),
            token,
            &format!("multipart/form-data; boundary={b}"),
            body,
        )
        .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

struct World {
    admin: String,
    project: String,
    list: String,
}

async fn world(c: &Client) -> World {
    // The first account of an instance administers it.
    let (admin, _, _) = c.register("admin@example.test").await;
    let project = c.first_project(&admin).await;
    let ws = c
        .ok(
            "POST",
            &format!("/projects/{project}/workspaces"),
            &admin,
            Some(json!({"name": "Main"})),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let space = c
        .ok(
            "POST",
            &format!("/workspaces/{ws}/spaces"),
            &admin,
            Some(json!({"name": "Team"})),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let list = c
        .ok(
            "POST",
            &format!("/spaces/{space}/lists"),
            &admin,
            Some(json!({"name": "Board"})),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    World {
        admin,
        project,
        list,
    }
}

async fn card(c: &Client, token: &str, list: &str, title: &str) -> String {
    c.ok(
        "POST",
        &format!("/lists/{list}/cards"),
        token,
        Some(json!({"data": {"title": title}})),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn titles(db: &PgPool) -> Vec<String> {
    sqlx::query_as::<_, (String,)>(
        "SELECT data->>'title' FROM cards WHERE deleted_at IS NULL ORDER BY number",
    )
    .fetch_all(db)
    .await
    .unwrap()
    .into_iter()
    .map(|r| r.0)
    .collect()
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_restore_brings_back_exactly_what_was_backed_up(db: PgPool) {
    let key = [5u8; 32];
    let c = Client::new_with(db.clone(), |cfg| cfg.backup_key = Some(key));
    let w = world(&c).await;
    let first = card(&c, &w.admin, &w.list, "Kept").await;
    let file = upload(&c, &w.admin, &w.project).await;
    let file_id = file["id"].as_str().unwrap().to_owned();
    // Assets live in their own database schema; they are part of the backup too.
    let schema = c
        .ok(
            "POST",
            &format!("/projects/{}/assets/schemas", w.project),
            &w.admin,
            Some(json!({"key": "IT", "name": "IT"})),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let types = c
        .ok(
            "POST",
            &format!("/assets/schemas/{schema}/types"),
            &w.admin,
            Some(json!({"name": "Server"})),
        )
        .await;
    let server = types[0]["id"].as_str().unwrap().to_owned();
    let asset = c
        .ok(
            "POST",
            &format!("/assets/types/{server}/objects"),
            &w.admin,
            Some(json!({"name": "web-01"})),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let dir = std::path::PathBuf::from(&c.state.config.backup_dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("test.workbackup");
    let summary = backup::create_archive(&c.state, &path).await.unwrap();
    assert!(summary.tables > 50, "{summary:?}");
    assert_eq!(summary.files, 1);
    // Encrypted: the table data is not readable in the file.
    let raw = std::fs::read(&path).unwrap();
    assert_eq!(&raw[..9], b"WORKBAK1\x01");

    // Things change after the backup...
    c.ok("DELETE", &format!("/cards/{first}"), &w.admin, None)
        .await;
    c.ok(
        "DELETE",
        &format!("/assets/objects/{asset}"),
        &w.admin,
        None,
    )
    .await;
    card(&c, &w.admin, &w.list, "Added later").await;
    sqlx::query("UPDATE users SET first_name = 'Changed'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(titles(&db).await, ["Added later"]);
    // ... and a stored file is lost.
    let key_of: (String,) = sqlx::query_as("SELECT storage_key FROM files WHERE id = $1")
        .bind(Uuid::parse_str(&file_id).unwrap())
        .fetch_one(&db)
        .await
        .unwrap();
    c.state
        .storage
        .delete(Uuid::parse_str(&key_of.0).unwrap())
        .await;
    // The backup's own history is not touched by a restore.
    sqlx::query("INSERT INTO backup_runs (id, kind, status) VALUES ($1, 'manual', 'completed')")
        .bind(Uuid::new_v4())
        .execute(&db)
        .await
        .unwrap();

    let restored = backup::restore_archive(&c.state, &path).await.unwrap();
    assert_eq!(restored.tables, summary.tables);
    assert_eq!(titles(&db).await, ["Kept"]);
    let back = c
        .ok("GET", &format!("/assets/objects/{asset}"), &w.admin, None)
        .await;
    assert_eq!(back["object"]["key"], "IT-1");
    let (asset_fks,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM pg_constraint WHERE contype = 'f' AND connamespace = 'assets'::regnamespace",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(asset_fks >= 10, "{asset_fks}");
    let (name,): (String,) = sqlx::query_as("SELECT first_name FROM users LIMIT 1")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(name, "T");
    // The file is back, and the restored data is consistent (the keys were checked on the way in).
    let bytes = c
        .state
        .storage
        .get(Uuid::parse_str(&key_of.0).unwrap())
        .await
        .unwrap();
    assert_eq!(bytes.as_ref(), png().as_slice());
    let (fks,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM pg_constraint WHERE contype = 'f' AND connamespace = 'public'::regnamespace",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(fks > 50);
    let (runs,): (i64,) = sqlx::query_as("SELECT count(*) FROM backup_runs")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(runs, 1);
    // The app works on the restored data: the session from before still signs in.
    c.ok("GET", &format!("/cards/{first}"), &w.admin, None)
        .await;

    // A different key, no key, or another database version: refused, and nothing changes.
    let other = Client::new_with(db.clone(), |cfg| {
        cfg.backup_key = Some([6u8; 32]);
        cfg.backup_dir = c.state.config.backup_dir.clone();
    });
    let e = backup::restore_archive(&other.state, &path)
        .await
        .unwrap_err();
    assert!(e.contains("another WORK_BACKUP_KEY"), "{e}");
    let none = Client::new_with(db.clone(), |cfg| cfg.backup_key = None);
    assert!(backup::restore_archive(&none.state, &path).await.is_err());
    sqlx::query("INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) VALUES (99999, 'future', true, '\\x00', 0)")
        .execute(&db)
        .await
        .unwrap();
    let e = backup::restore_archive(&c.state, &path).await.unwrap_err();
    assert!(e.contains("database version"), "{e}");
    sqlx::query("DELETE FROM _sqlx_migrations WHERE version = 99999")
        .execute(&db)
        .await
        .unwrap();
    // A cut-off file is refused before anything happens.
    let cut = dir.join("cut.workbackup");
    std::fs::write(&cut, &raw[..raw.len() / 2]).unwrap();
    card(&c, &w.admin, &w.list, "Survives a failed restore").await;
    assert!(backup::restore_archive(&c.state, &cut).await.is_err());
    assert_eq!(titles(&db).await, ["Kept", "Survives a failed restore"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn admins_back_up_to_targets_and_restore_from_them(db: PgPool) {
    let c = Client::new(db.clone());
    let w = world(&c).await;
    card(&c, &w.admin, &w.list, "Before").await;
    let (other, _, _) = c.register("someone@example.test").await;
    let (st, _) = c.api("GET", "/admin/backups", &other, None).await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    let b = c.ok("GET", "/admin/backups", &w.admin, None).await;
    assert_eq!(b["targets"][0]["name"], "Server");
    assert_eq!(b["encrypted"], false);
    let server = b["targets"][0]["id"].as_str().unwrap().to_owned();

    // A target outside the backup directory is not possible.
    let (st, _) = c
        .api(
            "POST",
            "/admin/backups/targets",
            &w.admin,
            Some(json!({"name": "Escape", "kind": "local", "config": {"folder": "../../etc"}})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let b = c
        .ok(
            "POST",
            "/admin/backups/targets",
            &w.admin,
            Some(json!({"name": "Second copy", "kind": "local", "config": {"folder": "copy"}, "keep": 1})),
        )
        .await;
    assert_eq!(b["targets"].as_array().unwrap().len(), 2);

    // Nightly at 02:00 UTC.
    let b = c
        .ok(
            "PUT",
            "/admin/backups/schedule",
            &w.admin,
            Some(json!({"enabled": true, "at_minute": 120})),
        )
        .await;
    assert!(b["next_run_at"].as_str().unwrap().contains("T02:00:00"));

    c.ok("POST", "/admin/backups/run", &w.admin, Some(json!({})))
        .await;
    let mut done = false;
    for _ in 0..100 {
        let (running,): (i64,) =
            sqlx::query_as("SELECT count(*) FROM backup_runs WHERE status = 'running'")
                .fetch_one(&db)
                .await
                .unwrap();
        if running == 0 {
            done = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(done);
    let b = c.ok("GET", "/admin/backups", &w.admin, None).await;
    for r in b["runs"].as_array().unwrap() {
        assert_eq!(r["status"], "completed", "{r}");
    }
    let stored = c
        .ok(
            "GET",
            &format!("/admin/backups/targets/{server}/stored"),
            &w.admin,
            None,
        )
        .await;
    let name = stored[0]["name"].as_str().unwrap().to_owned();
    assert!(name.starts_with("work-backup-"));
    let resp = c
        .raw(
            "GET",
            &format!("/admin/backups/targets/{server}/stored/{name}"),
            &w.admin,
            "application/json",
            vec![],
        )
        .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(&bytes[..8], b"WORKBAK1");

    // Restoring needs the typed confirmation.
    card(&c, &w.admin, &w.list, "After").await;
    let (st, _) = c
        .api(
            "POST",
            "/admin/backups/restore",
            &w.admin,
            Some(json!({"target_id": server, "name": name, "confirm": "yes"})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    c.ok(
        "POST",
        "/admin/backups/restore",
        &w.admin,
        Some(json!({"target_id": server, "name": name, "confirm": "RESTORE"})),
    )
    .await;
    let mut restored = false;
    for _ in 0..100 {
        let row: Option<(String,)> = sqlx::query_as(
            "SELECT status FROM backup_runs WHERE kind = 'restore' AND status <> 'running'",
        )
        .fetch_optional(&db)
        .await
        .unwrap();
        if let Some((status,)) = row {
            assert_eq!(status, "completed");
            restored = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(restored);
    assert_eq!(titles(&db).await, ["Before"]);
    let _ = std::fs::remove_dir_all(&c.state.config.backup_dir);
}
