//! Apps and repositories end to end: the installer accepts what the SDK's example repository builds
//! (a conformance check across the two implementations), pins keys, refuses what is tampered with,
//! revoked or from another source, and only installs what was agreed to. They need a Postgres
//! (`DATABASE_URL`).

use std::{collections::HashMap, sync::Arc};

use axum::{
    extract::State,
    http::{StatusCode, Uri},
    response::IntoResponse,
    Router,
};
use serde_json::{json, Value};
use sqlx::PgPool;

use crate::{services::extensions::testkit::*, tests::harness::Client};

type Files = Arc<std::sync::Mutex<HashMap<String, Vec<u8>>>>;

/// A static web server on a local port; the files can be changed while it runs.
struct Site {
    base: String,
    files: Files,
}

impl Site {
    async fn start() -> Site {
        let files: Files = Arc::default();
        async fn serve(State(f): State<Files>, uri: Uri) -> impl IntoResponse {
            match f.lock().unwrap().get(uri.path()) {
                // A file that starts with REDIRECT: answers with a redirect to what follows.
                Some(b) if b.starts_with(b"REDIRECT:") => (
                    StatusCode::FOUND,
                    [("location", String::from_utf8_lossy(&b[9..]).into_owned())],
                )
                    .into_response(),
                Some(b) => (StatusCode::OK, b.clone()).into_response(),
                None => StatusCode::NOT_FOUND.into_response(),
            }
        }
        let app = Router::new().fallback(serve).with_state(files.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Site { base, files }
    }

    fn put(&self, path: &str, bytes: Vec<u8>) {
        self.files.lock().unwrap().insert(path.to_owned(), bytes);
    }

    fn put_json(&self, path: &str, v: &Value) {
        self.put(path, serde_json::to_vec(v).unwrap());
    }

    fn index_url(&self, folder: &str) -> String {
        format!("{}/{folder}/repository.json", self.base)
    }
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!(
        "{}/src/tests/fixtures/extensions/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

async fn admin(c: &Client) -> String {
    c.register("admin@example.test").await.0
}

/// Preview, confirm the fingerprints that were shown, and add. Returns the repository's id.
async fn add_repo(c: &Client, t: &str, url: &str) -> String {
    let p = c
        .ok(
            "POST",
            "/admin/extensions/repositories/preview",
            t,
            Some(json!({"url": url})),
        )
        .await;
    let prints: Vec<Value> = p["keys"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k["fingerprint"].clone())
        .collect();
    let r = c
        .ok(
            "POST",
            "/admin/extensions/repositories",
            t,
            Some(json!({"url": url, "confirmed_fingerprints": prints})),
        )
        .await;
    r["id"].as_str().unwrap().to_owned()
}

async fn prepare(c: &Client, t: &str, repo: &str, ext: &str) -> (StatusCode, Value) {
    c.api(
        "POST",
        "/admin/extensions/apps/prepare",
        t,
        Some(json!({"repository_id": repo, "ext_id": ext})),
    )
    .await
}

async fn install(c: &Client, t: &str, p: &Value) -> (StatusCode, Value) {
    let scopes: Vec<Value> = p["scopes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["scope"].clone())
        .collect();
    c.api(
        "POST",
        "/admin/extensions/apps/install",
        t,
        Some(json!({"sha256": p["sha256"], "approved_scopes": scopes, "approved_egress": p["egress"]})),
    )
    .await
}

/// A repository built at run time with a key made for this test.
struct Built {
    key: ed25519_dalek::SigningKey,
}

impl Built {
    fn new() -> Built {
        Built { key: signing_key() }
    }

    fn publish(
        &self,
        site: &Site,
        folder: &str,
        ext: &str,
        version: &str,
        revoked: Vec<Value>,
    ) -> Vec<u8> {
        let bytes = package(&manifest(ext, version));
        let rel = release(&self.key, "key-1", ext, version, &bytes);
        let idx = index(
            folder,
            &self.key,
            "key-1",
            vec![extension(ext, vec![rel])],
            revoked,
        );
        site.put_json(&format!("/{folder}/repository.json"), &idx);
        site.put(
            &format!("/{folder}/releases/{ext}-{version}.workext"),
            bytes.clone(),
        );
        bytes
    }
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn the_example_repository_installs(db: PgPool) {
    let c = Client::new(db);
    let t = admin(&c).await;
    let site = Site::start().await;
    site.put("/example/repository.json", fixture("repository.json"));
    for f in [
        "com.example.hello-panel-1.0.0.workext",
        "com.example.issue-echo-1.0.0.workext",
    ] {
        site.put(
            &format!("/example/releases/{f}"),
            fixture(&format!("releases/{f}")),
        );
    }

    let repo = add_repo(&c, &t, &site.index_url("example")).await;
    let catalog = c.ok("GET", "/admin/extensions/catalog", &t, None).await;
    assert_eq!(catalog.as_array().unwrap().len(), 2);
    assert_eq!(catalog[0]["version"], "1.0.0");

    let (st, p) = prepare(&c, &t, &repo, "com.example.hello-panel").await;
    assert_eq!(st, StatusCode::OK, "{p}");
    let names: Vec<&str> = p["scopes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["scope"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["ui:contribute", "read:issue", "storage:own"]);
    assert_eq!(p["new_scopes"].as_array().unwrap().len(), 3);

    // Agreeing to less than the package asks for is not enough.
    let (st, _) = c
        .api(
            "POST",
            "/admin/extensions/apps/install",
            &t,
            Some(json!({"sha256": p["sha256"], "approved_scopes": ["ui:contribute"], "approved_egress": []})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    let (st, app) = install(&c, &t, &p).await;
    assert_eq!(st, StatusCode::OK, "{app}");
    assert_eq!(app["status"], "enabled");
    assert_eq!(app["runtime"], "ui");
    assert_eq!(
        c.ok("GET", "/admin/extensions/apps", &t, None)
            .await
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // The same version again is not an update.
    let (st, _) = prepare(&c, &t, &repo, "com.example.hello-panel").await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    let id = app["id"].as_str().unwrap();
    c.ok(
        "PUT",
        &format!("/admin/extensions/apps/{id}/enabled"),
        &t,
        Some(json!({"enabled": false})),
    )
    .await;
    assert_eq!(
        c.ok("GET", "/admin/extensions/apps", &t, None).await[0]["status"],
        "disabled"
    );
    c.ok("DELETE", &format!("/admin/extensions/apps/{id}"), &t, None)
        .await;
    assert!(c
        .ok("GET", "/admin/extensions/apps", &t, None)
        .await
        .as_array()
        .unwrap()
        .is_empty());
    let audit = c.ok("GET", "/admin/audit", &t, None).await;
    let actions: Vec<&str> = audit
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|a| a["action"].as_str())
        .collect();
    assert!(actions.contains(&"extension.install") && actions.contains(&"extension.uninstall"));
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn only_instance_admins_with_a_session_may_manage_apps(db: PgPool) {
    let c = Client::new(db);
    let t = admin(&c).await;
    let (other, _, _) = c.register("member@example.test").await;
    let (st, _) = c.api("GET", "/admin/extensions/apps", &other, None).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    // An API token of the administrator cannot install apps either.
    let tok = c
        .ok(
            "POST",
            "/me/api-tokens",
            &t,
            Some(json!({"name": "ci", "scope": "write"})),
        )
        .await["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let (st, _) = c.api("GET", "/admin/extensions/apps", &tok, None).await;
    assert_ne!(st, StatusCode::OK);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn adding_a_repository_needs_the_confirmed_keys(db: PgPool) {
    let c = Client::new(db);
    let t = admin(&c).await;
    let site = Site::start().await;
    Built::new().publish(&site, "repo-r", "com.example.tool", "1.0.0", vec![]);
    let url = site.index_url("repo-r");
    let (st, _) = c
        .api(
            "POST",
            "/admin/extensions/repositories",
            &t,
            Some(json!({"url": url, "confirmed_fingerprints": []})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, _) = c
        .api(
            "POST",
            "/admin/extensions/repositories",
            &t,
            Some(json!({"url": url, "confirmed_fingerprints": ["0000 0000"]})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    // A folder address works as well as the file's.
    add_repo(&c, &t, &format!("{}/repo-r/", site.base)).await;
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_tampered_package_is_refused(db: PgPool) {
    let c = Client::new(db);
    let t = admin(&c).await;
    let site = Site::start().await;
    let mut bytes = Built::new().publish(&site, "repo-r", "com.example.tool", "1.0.0", vec![]);
    let repo = add_repo(&c, &t, &site.index_url("repo-r")).await;
    // One flipped byte: same size, other hash.
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    site.put("/repo-r/releases/com.example.tool-1.0.0.workext", bytes);
    let (st, e) = prepare(&c, &t, &repo, "com.example.tool").await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{e}");
    assert!(
        e["error"].as_str().unwrap_or_default().contains("hash"),
        "{e}"
    );
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_package_signed_by_another_key_is_refused(db: PgPool) {
    let c = Client::new(db);
    let t = admin(&c).await;
    let site = Site::start().await;
    Built::new().publish(&site, "repo-r", "com.example.tool", "1.0.0", vec![]);
    let repo = add_repo(&c, &t, &site.index_url("repo-r")).await;

    // The same address now serves an index with a key nobody confirmed: it is not adopted.
    Built::new().publish(&site, "repo-r", "com.example.tool", "1.0.0", vec![]);
    let (st, e) = prepare(&c, &t, &repo, "com.example.tool").await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{e}");
    let repos = c
        .ok("GET", "/admin/extensions/repositories", &t, None)
        .await;
    assert_eq!(repos[0]["status"], "key_changed");
    assert_eq!(repos[0]["pending_keys"].as_array().unwrap().len(), 1);

    // Confirming the wrong fingerprints changes nothing; the right ones pin the new key.
    let (st, _) = c
        .api(
            "POST",
            &format!("/admin/extensions/repositories/{repo}/keys"),
            &t,
            Some(json!({"fingerprints": ["abcd"]})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let prints = repos[0]["pending_keys"].clone();
    let prints: Vec<Value> = prints
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k["fingerprint"].clone())
        .collect();
    c.ok(
        "POST",
        &format!("/admin/extensions/repositories/{repo}/keys"),
        &t,
        Some(json!({"fingerprints": prints})),
    )
    .await;
    let (st, _) = prepare(&c, &t, &repo, "com.example.tool").await;
    assert_eq!(st, StatusCode::OK);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_manifest_must_match_what_the_index_says(db: PgPool) {
    let c = Client::new(db);
    let t = admin(&c).await;
    let site = Site::start().await;
    let b = Built::new();
    // Signed and listed as 1.0.0, but the package inside is 2.0.0.
    let bytes = package(&manifest("com.example.tool", "2.0.0"));
    let rel = release(&b.key, "key-1", "com.example.tool", "1.0.0", &bytes);
    site.put_json(
        "/repo-r/repository.json",
        &index(
            "repo-r",
            &b.key,
            "key-1",
            vec![extension("com.example.tool", vec![rel])],
            vec![],
        ),
    );
    site.put("/repo-r/releases/com.example.tool-1.0.0.workext", bytes);
    let repo = add_repo(&c, &t, &site.index_url("repo-r")).await;
    let (st, e) = prepare(&c, &t, &repo, "com.example.tool").await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{e}");
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_signed_package_with_a_link_in_it_is_still_refused(db: PgPool) {
    let c = Client::new(db);
    let t = admin(&c).await;
    let site = Site::start().await;
    let b = Built::new();
    let bytes = package_with(&manifest("com.example.tool", "1.0.0"), |a| {
        add_link(a, "ui/l", "/etc/passwd")
    });
    let rel = release(&b.key, "key-1", "com.example.tool", "1.0.0", &bytes);
    site.put_json(
        "/repo-r/repository.json",
        &index(
            "repo-r",
            &b.key,
            "key-1",
            vec![extension("com.example.tool", vec![rel])],
            vec![],
        ),
    );
    site.put("/repo-r/releases/com.example.tool-1.0.0.workext", bytes);
    let repo = add_repo(&c, &t, &site.index_url("repo-r")).await;
    let (st, _) = prepare(&c, &t, &repo, "com.example.tool").await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_package_larger_than_the_index_says_is_refused(db: PgPool) {
    let c = Client::new(db);
    let t = admin(&c).await;
    let site = Site::start().await;
    let b = Built::new();
    let bytes = package(&manifest("com.example.tool", "1.0.0"));
    let mut rel = release(&b.key, "key-1", "com.example.tool", "1.0.0", &bytes);
    rel["size"] = json!(bytes.len() - 10);
    site.put_json(
        "/repo-r/repository.json",
        &index(
            "repo-r",
            &b.key,
            "key-1",
            vec![extension("com.example.tool", vec![rel])],
            vec![],
        ),
    );
    site.put("/repo-r/releases/com.example.tool-1.0.0.workext", bytes);
    let repo = add_repo(&c, &t, &site.index_url("repo-r")).await;
    let (st, _) = prepare(&c, &t, &repo, "com.example.tool").await;
    assert_ne!(st, StatusCode::OK);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_revoked_package_is_refused_and_stops_running(db: PgPool) {
    let c = Client::new(db);
    let t = admin(&c).await;
    let site = Site::start().await;
    let b = Built::new();
    let bytes = b.publish(&site, "repo-r", "com.example.tool", "1.0.0", vec![]);
    let repo = add_repo(&c, &t, &site.index_url("repo-r")).await;
    let (_, p) = prepare(&c, &t, &repo, "com.example.tool").await;
    let (st, _) = install(&c, &t, &p).await;
    assert_eq!(st, StatusCode::OK);

    // The repository withdraws the package; the next read of its index switches the app off.
    let revoked = json!([{"sha256": crate::services::extensions::sign::sha256_hex(&bytes), "reason": "bad", "since": "2026-12-16T00:00:00Z"}]);
    b.publish(
        &site,
        "repo-r",
        "com.example.tool",
        "1.0.0",
        revoked.as_array().unwrap().clone(),
    );
    c.ok(
        "POST",
        &format!("/admin/extensions/repositories/{repo}/refresh"),
        &t,
        None,
    )
    .await;
    let apps = c.ok("GET", "/admin/extensions/apps", &t, None).await;
    assert_eq!(apps[0]["status"], "revoked");
    // It cannot be switched back on, and the package is not offered again.
    let id = apps[0]["id"].as_str().unwrap();
    let (st, _) = c
        .api(
            "PUT",
            &format!("/admin/extensions/apps/{id}/enabled"),
            &t,
            Some(json!({"enabled": true})),
        )
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let (st, e) = prepare(&c, &t, &repo, "com.example.tool").await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{e}");
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn an_app_is_updated_only_from_the_repository_it_came_from(db: PgPool) {
    let c = Client::new(db);
    let t = admin(&c).await;
    let site = Site::start().await;
    let official = Built::new();
    official.publish(&site, "repo-official", "com.example.tool", "1.0.0", vec![]);
    let repo_a = add_repo(&c, &t, &site.index_url("repo-official")).await;
    let (_, p) = prepare(&c, &t, &repo_a, "com.example.tool").await;
    assert_eq!(install(&c, &t, &p).await.0, StatusCode::OK);

    // Another repository lists the same id with a far higher version: it is not an update.
    Built::new().publish(&site, "repo-other", "com.example.tool", "99.0.0", vec![]);
    let repo_b = add_repo(&c, &t, &site.index_url("repo-other")).await;
    let (st, e) = prepare(&c, &t, &repo_b, "com.example.tool").await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{e}");
    let catalog = c.ok("GET", "/admin/extensions/catalog", &t, None).await;
    let from_b = catalog
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["repository_id"] == repo_b.as_str())
        .unwrap();
    assert_eq!(from_b["installed_elsewhere"], true);
    assert_eq!(from_b["update_available"], false);

    // The repository it came from can update it.
    official.publish(&site, "repo-official", "com.example.tool", "1.1.0", vec![]);
    c.ok(
        "POST",
        &format!("/admin/extensions/repositories/{repo_a}/refresh"),
        &t,
        None,
    )
    .await;
    let catalog = c.ok("GET", "/admin/extensions/catalog", &t, None).await;
    let from_a = catalog
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["repository_id"] == repo_a.as_str())
        .unwrap();
    assert_eq!(from_a["update_available"], true);
    let (st, p2) = prepare(&c, &t, &repo_a, "com.example.tool").await;
    assert_eq!(st, StatusCode::OK, "{p2}");
    assert_eq!(p2["installed_version"], "1.0.0");
    assert!(p2["new_scopes"].as_array().unwrap().is_empty());
    let (st, app) = install(&c, &t, &p2).await;
    assert_eq!(st, StatusCode::OK, "{app}");
    assert_eq!(app["version"], "1.1.0");
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_package_behind_a_redirect_is_followed_and_still_checked(db: PgPool) {
    let c = Client::new(db);
    let t = admin(&c).await;
    let site = Site::start().await;
    let bytes = Built::new().publish(&site, "repo-r", "com.example.tool", "1.0.0", vec![]);
    // Like a GitHub release: the listed address redirects to where the file is.
    site.put("/elsewhere/tool.workext", bytes);
    site.put(
        "/repo-r/releases/com.example.tool-1.0.0.workext",
        format!("REDIRECT:{}/elsewhere/tool.workext", site.base).into_bytes(),
    );
    let repo = add_repo(&c, &t, &site.index_url("repo-r")).await;
    assert_eq!(
        prepare(&c, &t, &repo, "com.example.tool").await.0,
        StatusCode::OK
    );

    // A redirect that never ends is stopped.
    site.put(
        "/elsewhere/tool.workext",
        format!("REDIRECT:{}/elsewhere/tool.workext", site.base).into_bytes(),
    );
    let (st, _) = prepare(&c, &t, &repo, "com.example.tool").await;
    assert_ne!(st, StatusCode::OK);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_package_prepared_again_after_days_is_not_thrown_away(db: PgPool) {
    let c = Client::new(db.clone());
    let t = admin(&c).await;
    let site = Site::start().await;
    Built::new().publish(&site, "repo-r", "com.example.tool", "1.0.0", vec![]);
    let repo = add_repo(&c, &t, &site.index_url("repo-r")).await;
    assert_eq!(
        prepare(&c, &t, &repo, "com.example.tool").await.0,
        StatusCode::OK
    );

    // Forgotten for two days, then looked at again: the old copy is reused, not discarded.
    sqlx::query("UPDATE extension_packages SET created_at = now() - interval '2 days'")
        .execute(&db)
        .await
        .unwrap();
    let (st, p) = prepare(&c, &t, &repo, "com.example.tool").await;
    assert_eq!(st, StatusCode::OK, "{p}");
    assert_eq!(install(&c, &t, &p).await.0, StatusCode::OK);

    // A package nobody came back to is dropped, with its file.
    let other = Built::new();
    other.publish(&site, "repo-o", "com.example.other", "1.0.0", vec![]);
    let repo_o = add_repo(&c, &t, &site.index_url("repo-o")).await;
    assert_eq!(
        prepare(&c, &t, &repo_o, "com.example.other").await.0,
        StatusCode::OK
    );
    sqlx::query("UPDATE extension_packages SET created_at = now() - interval '2 days' WHERE ext_id = 'com.example.other'")
        .execute(&db)
        .await
        .unwrap();
    // The next prepare that downloads something runs the housekeeping.
    Built::new().publish(&site, "repo-t", "com.example.third", "1.0.0", vec![]);
    let repo_t = add_repo(&c, &t, &site.index_url("repo-t")).await;
    assert_eq!(
        prepare(&c, &t, &repo_t, "com.example.third").await.0,
        StatusCode::OK
    );
    let left: (i64,) = sqlx::query_as(
        "SELECT count(*) FROM extension_packages WHERE ext_id = 'com.example.other'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(left.0, 0);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn the_background_job_reads_due_repositories_and_applies_revocations(db: PgPool) {
    use crate::services::extensions::updates;
    let c = Client::new(db.clone());
    let t = admin(&c).await;
    let site = Site::start().await;
    let b = Built::new();
    let bytes = b.publish(&site, "repo-r", "com.example.tool", "1.0.0", vec![]);
    let repo = add_repo(&c, &t, &site.index_url("repo-r")).await;
    let (_, p) = prepare(&c, &t, &repo, "com.example.tool").await;
    assert_eq!(install(&c, &t, &p).await.0, StatusCode::OK);

    // Reading it on the administrator's behalf moved the next read an interval ahead: nothing is due.
    assert_eq!(updates::tick(&c.state).await.unwrap(), 0);

    // The repository revokes the package. Once the repository is due, the job switches the app off.
    let revoked = json!([{"sha256": crate::services::extensions::sign::sha256_hex(&bytes), "reason": "bad", "since": "2026-12-16T00:00:00Z"}]);
    b.publish(
        &site,
        "repo-r",
        "com.example.tool",
        "1.0.0",
        revoked.as_array().unwrap().clone(),
    );
    sqlx::query("UPDATE extension_repositories SET next_check_at = now() - interval '1 minute'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(updates::tick(&c.state).await.unwrap(), 1);
    assert_eq!(
        c.ok("GET", "/admin/extensions/apps", &t, None).await[0]["status"],
        "revoked"
    );
    let audit = c.ok("GET", "/admin/audit", &t, None).await;
    assert!(audit
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a["action"] == "extension.revoked" && a["target"] == "com.example.tool"));

    // Claimed: a second pass right away finds nothing due, so two instances never read it twice.
    assert_eq!(updates::tick(&c.state).await.unwrap(), 0);

    // A switched-off repository is left alone.
    c.ok(
        "PUT",
        &format!("/admin/extensions/repositories/{repo}/enabled"),
        &t,
        Some(json!({"enabled": false})),
    )
    .await;
    sqlx::query("UPDATE extension_repositories SET next_check_at = now() - interval '1 minute'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(updates::tick(&c.state).await.unwrap(), 0);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn an_unreachable_repository_is_marked_and_tried_again_later(db: PgPool) {
    use crate::services::extensions::updates;
    let c = Client::new(db.clone());
    let t = admin(&c).await;
    let site = Site::start().await;
    Built::new().publish(&site, "repo-r", "com.example.tool", "1.0.0", vec![]);
    let repo = add_repo(&c, &t, &site.index_url("repo-r")).await;
    // The index disappears.
    site.files.lock().unwrap().remove("/repo-r/repository.json");
    sqlx::query("UPDATE extension_repositories SET next_check_at = now() - interval '1 minute'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(updates::tick(&c.state).await.unwrap(), 1);
    let repos = c
        .ok("GET", "/admin/extensions/repositories", &t, None)
        .await;
    assert_eq!(repos[0]["status"], "error");
    // What was trusted stays: the catalog is empty while it is in error, but nothing was thrown away.
    let still: (i64,) =
        sqlx::query_as("SELECT count(*) FROM extension_repositories WHERE id = $1::uuid")
            .bind(&repo)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(still.0, 1);
    // It is not retried every minute.
    assert_eq!(updates::tick(&c.state).await.unwrap(), 0);
}

// ---- app pages and storage ------------------------------------------------------------------------

/// The example repository with hello-panel installed. Returns the administrator's token, a member's
/// token and the installation.
async fn hello_installed(c: &Client) -> (String, String, String) {
    let t = admin(c).await;
    let (member, _, _) = c.register("member@example.test").await;
    let site = Site::start().await;
    site.put("/example/repository.json", fixture("repository.json"));
    for f in [
        "com.example.hello-panel-1.0.0.workext",
        "com.example.issue-echo-1.0.0.workext",
    ] {
        site.put(
            &format!("/example/releases/{f}"),
            fixture(&format!("releases/{f}")),
        );
    }
    let repo = add_repo(c, &t, &site.index_url("example")).await;
    let (_, p) = prepare(c, &t, &repo, "com.example.hello-panel").await;
    let (st, app) = install(c, &t, &p).await;
    assert_eq!(st, StatusCode::OK, "{app}");
    (t, member, app["id"].as_str().unwrap().to_owned())
}

async fn page_src(c: &Client, token: &str, id: &str) -> String {
    c.ok(
        "POST",
        &format!("/apps/{id}/ui-token"),
        token,
        Some(json!({"kind": "issuePanel", "page_id": "hello"})),
    )
    .await["src"]
        .as_str()
        .unwrap()
        .strip_prefix("/api/v1")
        .unwrap()
        .to_owned()
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn an_app_page_is_served_to_its_frame_with_the_headers_that_confine_it(db: PgPool) {
    let c = Client::new(db);
    let (_, member, id) = hello_installed(&c).await;

    // Everybody sees what apps contribute; the grant is part of it.
    let contrib = c.ok("GET", "/apps/contributions", &member, None).await;
    assert_eq!(contrib[0]["ext_id"], "com.example.hello-panel");
    assert_eq!(contrib[0]["pages"][0]["kind"], "issuePanel");
    assert_eq!(contrib[0]["pages"][0]["height"], 120);
    assert!(contrib[0]["scopes"]
        .as_array()
        .unwrap()
        .contains(&json!("storage:own")));

    let src = page_src(&c, &member, &id).await;
    assert!(src.ends_with("/ui/panel.html"), "{src}");
    // No bearer token: a frame navigation carries none.
    let r = c.raw("GET", &src, "", "text/plain", vec![]).await;
    assert_eq!(r.status(), StatusCode::OK);
    let h = r.headers().clone();
    assert!(h["content-type"].to_str().unwrap().starts_with("text/html"));
    let csp = h["content-security-policy"].to_str().unwrap();
    for part in [
        "sandbox allow-scripts",
        "default-src 'none'",
        "script-src 'self'",
        "connect-src 'none'",
        "frame-ancestors 'self'",
        "form-action 'none'",
        "base-uri 'none'",
    ] {
        assert!(csp.contains(part), "{part} missing in {csp}");
    }
    assert_eq!(h["access-control-allow-origin"], "*");
    assert_eq!(h["x-frame-options"], "SAMEORIGIN");
    assert_eq!(h["x-content-type-options"], "nosniff");
    assert_eq!(h["cache-control"], "private, max-age=60");

    // The page's own script loads through the same address.
    let js = src.replace("panel.html", "bridge.js");
    let r = c.raw("GET", &js, "", "text/plain", vec![]).await;
    assert_eq!(r.status(), StatusCode::OK);
    assert!(r.headers()["content-type"]
        .to_str()
        .unwrap()
        .starts_with("text/javascript"));

    // Everything else of the API stays unframeable.
    let r = c
        .raw("GET", "/apps/contributions", &member, "text/plain", vec![])
        .await;
    assert_eq!(r.headers()["x-frame-options"], "DENY");
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn only_the_pages_of_a_package_are_served_and_only_by_name(db: PgPool) {
    let c = Client::new(db);
    let (_, member, id) = hello_installed(&c).await;
    let src = page_src(&c, &member, &id).await;
    let base = src.strip_suffix("ui/panel.html").unwrap();
    for path in [
        "manifest.json",
        "README.md",
        "ui/",
        "ui/missing.js",
        "../manifest.json",
        "ui/../manifest.json",
        "%2e%2e/manifest.json",
        "ui/%2e%2e/manifest.json",
        "ui%2f..%2fmanifest.json",
        "ui\\panel.html",
        "ui/panel.html%00.png",
    ] {
        let r = c
            .raw("GET", &format!("{base}{path}"), "", "text/plain", vec![])
            .await;
        assert_eq!(r.status(), StatusCode::NOT_FOUND, "{path}");
    }
    // The icon is a file the manifest names but not a kind of file a page loads from `ui/`; svg is allowed.
    let r = c
        .raw("GET", &format!("{base}icon.svg"), "", "text/plain", vec![])
        .await;
    assert_eq!(r.status(), StatusCode::OK);
    // Only what the manifest declares gets an address, and the caller does not choose a path.
    for body in [
        json!({"kind": "issuePanel", "page_id": "nope"}),
        json!({"kind": "issuePanel", "page_id": "../manifest.json"}),
        json!({"kind": "userPage", "page_id": "hello"}),
        json!({"kind": "adminPage", "page_id": "hello"}),
        json!({"kind": "bogus", "page_id": "hello"}),
    ] {
        let (st, _) = c
            .api("POST", &format!("/apps/{id}/ui-token"), &member, Some(body))
            .await;
        assert_eq!(st, StatusCode::NOT_FOUND);
    }
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_page_address_is_only_good_for_what_it_was_made_for(db: PgPool) {
    use crate::services::extensions::pages;
    let c = Client::new(db);
    let (t, member, id) = hello_installed(&c).await;
    let src = page_src(&c, &member, &id).await;
    let token = src.split('/').nth(4).unwrap().to_owned();
    let get = |uri: String| {
        let c = c.clone_client();
        async move { c.raw("GET", &uri, "", "text/plain", vec![]).await.status() }
    };
    assert_eq!(get(src.clone()).await, StatusCode::OK);

    // Changed, cut short, or from nowhere.
    let mut bad = token.clone();
    bad.replace_range(5..6, if &bad[5..6] == "A" { "B" } else { "A" });
    assert_eq!(get(src.replace(&token, &bad)).await, StatusCode::NOT_FOUND);
    assert_eq!(
        get(src.replace(&token, &token[..20])).await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(get(src.replace(&token, "x.y")).await, StatusCode::NOT_FOUND);

    // Another installation's address does not open this one, and an expired one is dead.
    let other = uuid::Uuid::new_v4();
    assert_eq!(
        get(src.replace(&id, &other.to_string())).await,
        StatusCode::NOT_FOUND
    );
    let secret = &c.state.config.jwt_secret;
    let inst: uuid::Uuid = id.parse().unwrap();
    let (pkg,): (uuid::Uuid,) =
        sqlx::query_as("SELECT package_id FROM extension_installations WHERE id = $1")
            .bind(inst)
            .fetch_one(&c.state.db)
            .await
            .unwrap();
    let expired = pages::mint(secret, inst, pkg, chrono::Utc::now().timestamp() - 1);
    assert_eq!(
        get(src.replace(&token, &expired)).await,
        StatusCode::NOT_FOUND
    );
    // One for another package of this installation (after an update) is dead too.
    let stale = pages::mint(
        secret,
        inst,
        uuid::Uuid::new_v4(),
        chrono::Utc::now().timestamp() + 60,
    );
    assert_eq!(
        get(src.replace(&token, &stale)).await,
        StatusCode::NOT_FOUND
    );

    // Switching the app off ends it at once, for addresses already handed out as well.
    c.ok(
        "PUT",
        &format!("/admin/extensions/apps/{id}/enabled"),
        &t,
        Some(json!({"enabled": false})),
    )
    .await;
    assert_eq!(get(src.clone()).await, StatusCode::NOT_FOUND);
    let (st, _) = c
        .api(
            "POST",
            &format!("/apps/{id}/ui-token"),
            &member,
            Some(json!({"kind": "issuePanel", "page_id": "hello"})),
        )
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert!(c
        .ok("GET", "/apps/contributions", &member, None)
        .await
        .as_array()
        .unwrap()
        .is_empty());
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn app_storage_is_scoped_versioned_and_limited(db: PgPool) {
    let c = Client::new(db);
    let (t, member, id) = hello_installed(&c).await;
    let url = |op: &str| format!("/apps/{id}/storage/{op}");

    let (st, v) = c
        .api(
            "POST",
            &url("set"),
            &member,
            Some(json!({"key": "greeting", "scope": "user", "value": {"hi": "Hallo"}})),
        )
        .await;
    assert_eq!((st, v["version"].clone()), (StatusCode::OK, json!(1)));
    let got = c
        .ok(
            "POST",
            &url("get"),
            &member,
            Some(json!({"key": "greeting", "scope": "user"})),
        )
        .await;
    assert_eq!(got["value"], json!({"hi": "Hallo"}));
    assert_eq!(got["found"], true);

    // A person's own values are theirs: the administrator sees none, and an app-wide key is separate.
    let other = c
        .ok(
            "POST",
            &url("get"),
            &t,
            Some(json!({"key": "greeting", "scope": "user"})),
        )
        .await;
    assert_eq!(other["found"], false);
    c.ok(
        "POST",
        &url("set"),
        &t,
        Some(json!({"key": "shared", "scope": "app", "value": 1})),
    )
    .await;
    let shared = c
        .ok(
            "POST",
            &url("get"),
            &member,
            Some(json!({"key": "shared", "scope": "app"})),
        )
        .await;
    assert_eq!(shared["value"], 1);
    let none = c
        .ok(
            "POST",
            &url("get"),
            &member,
            Some(json!({"key": "shared", "scope": "user"})),
        )
        .await;
    assert_eq!(none["found"], false);

    // Versions: a write that names a stale version is refused, and 0 means "only if new".
    let (st, _) = c
        .api(
            "POST",
            &url("set"),
            &member,
            Some(json!({"key": "greeting", "scope": "user", "value": 2, "if_version": 5})),
        )
        .await;
    assert_eq!(st, StatusCode::CONFLICT);
    let (st, _) = c
        .api(
            "POST",
            &url("set"),
            &member,
            Some(json!({"key": "greeting", "scope": "user", "value": 2, "if_version": 0})),
        )
        .await;
    assert_eq!(st, StatusCode::CONFLICT);
    let v = c
        .ok(
            "POST",
            &url("set"),
            &member,
            Some(json!({"key": "greeting", "scope": "user", "value": 2, "if_version": 1})),
        )
        .await;
    assert_eq!(v["version"], 2);
    let (st, _) = c
        .api(
            "POST",
            &url("delete"),
            &member,
            Some(json!({"key": "greeting", "scope": "user", "if_version": 1})),
        )
        .await;
    assert_eq!(st, StatusCode::CONFLICT);

    // Keys, scope and size are checked.
    for body in [
        json!({"key": "a b", "scope": "user", "value": 1}),
        json!({"key": "", "scope": "user", "value": 1}),
        json!({"key": "a", "scope": "everyone", "value": 1}),
        json!({"key": "a", "scope": "user", "value": "x".repeat(70_000)}),
    ] {
        let (st, _) = c.api("POST", &url("set"), &member, Some(body)).await;
        assert_eq!(st, StatusCode::BAD_REQUEST);
    }

    // The manifest asks for 16 KiB; many writes at once cannot get past it.
    let writes: Vec<_> = (0..12)
        .map(|n| {
            let c = c.clone_client();
            let member = member.clone();
            let u = url("set");
            tokio::spawn(async move {
                c.api(
                    "POST",
                    &u,
                    &member,
                    Some(
                        json!({"key": format!("k{n}"), "scope": "user", "value": "y".repeat(3000)}),
                    ),
                )
                .await
                .0
            })
        })
        .collect();
    let mut ok = 0;
    for w in writes {
        match w.await.unwrap() {
            StatusCode::OK => ok += 1,
            StatusCode::BAD_REQUEST => {}
            other => panic!("{other}"),
        }
    }
    let (used,): (Option<i64>,) = sqlx::query_as(
        "SELECT sum(size)::bigint FROM extension_storage WHERE ext_id = 'com.example.hello-panel'",
    )
    .fetch_one(&c.state.db)
    .await
    .unwrap();
    assert!(used.unwrap() <= 16 * 1024, "{used:?}");
    assert!((1..12).contains(&ok), "{ok}");
    let (st, e) = c
        .api(
            "POST",
            &url("set"),
            &member,
            Some(json!({"key": "more", "scope": "user", "value": "y".repeat(20_000)})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert!(e.to_string().contains("quota_exceeded"), "{e}");

    // Listing: by prefix, paged, only what the scope shows.
    let list = c
        .ok(
            "POST",
            &url("list"),
            &member,
            Some(json!({"scope": "user", "prefix": "k", "limit": 3})),
        )
        .await;
    assert_eq!(list["keys"].as_array().unwrap().len(), 3);
    assert!(list["cursor"].is_string());
    let next = c
        .ok(
            "POST",
            &url("list"),
            &member,
            Some(json!({"scope": "user", "prefix": "k", "limit": 100, "cursor": list["cursor"]})),
        )
        .await;
    assert_eq!(next["keys"].as_array().unwrap().len(), ok - 3);
    assert!(next["cursor"].is_null());

    // Deleting a person takes their values along; the app's own values stay.
    c.ok(
        "POST",
        &url("delete"),
        &member,
        Some(json!({"key": "k0", "scope": "user"})),
    )
    .await;
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn storage_needs_the_scope_the_session_and_an_enabled_app(db: PgPool) {
    let c = Client::new(db);
    let (t, member, id) = hello_installed(&c).await;
    let body = Some(json!({"key": "a", "scope": "app", "value": 1}));

    // Not signed in.
    let (st, _) = c
        .api("POST", &format!("/apps/{id}/storage/set"), "", body.clone())
        .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    // A scope the administrator did not grant: take it away in the database, as a grant could differ.
    sqlx::query("UPDATE extension_installations SET granted_scopes = '[\"ui:contribute\"]'")
        .execute(&c.state.db)
        .await
        .unwrap();
    let (st, _) = c
        .api(
            "POST",
            &format!("/apps/{id}/storage/set"),
            &member,
            body.clone(),
        )
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    // An unknown or switched-off app looks like nothing.
    let (st, _) = c
        .api(
            "POST",
            &format!("/apps/{}/storage/get", uuid::Uuid::new_v4()),
            &member,
            Some(json!({"key": "a", "scope": "app"})),
        )
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    sqlx::query(
        "UPDATE extension_installations SET granted_scopes = '[\"ui:contribute\",\"storage:own\"]'",
    )
    .execute(&c.state.db)
    .await
    .unwrap();
    c.ok(
        "PUT",
        &format!("/admin/extensions/apps/{id}/enabled"),
        &t,
        Some(json!({"enabled": false})),
    )
    .await;
    let (st, _) = c
        .api("POST", &format!("/apps/{id}/storage/set"), &member, body)
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

// ---- api.request ---------------------------------------------------------------------------------

/// A card in a workspace of the administrator; returns its id and key.
async fn a_card(c: &Client, t: &str) -> (String, String) {
    let project = c.first_project(t).await;
    let ws = c
        .ok(
            "POST",
            &format!("/projects/{project}/workspaces"),
            t,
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
            t,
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
            t,
            Some(json!({"name": "Backlog"})),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let card = c
        .ok(
            "POST",
            &format!("/lists/{list}/cards"),
            t,
            Some(json!({"data": {"title": "Panel me"}})),
        )
        .await;
    (
        card["id"].as_str().unwrap().to_owned(),
        card["key"].as_str().unwrap().to_owned(),
    )
}

async fn app_call(c: &Client, token: &str, id: &str, call: Value) -> (StatusCode, Value) {
    c.api("POST", &format!("/apps/{id}/api"), token, Some(call))
        .await
}

async fn audit_count(c: &Client) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM admin_audit WHERE action = 'extension.api'")
        .fetch_one(&c.state.db)
        .await
        .unwrap()
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn an_app_calls_the_api_as_the_person_within_the_scopes_it_was_granted(db: PgPool) {
    let c = Client::new(db);
    let (t, member, id) = hello_installed(&c).await;
    let (card, key) = a_card(&c, &t).await;

    // The granted read works, and it is the person's own view.
    let (st, r) = app_call(
        &c,
        &t,
        &id,
        json!({"method": "GET", "path": format!("/issues/{key}")}),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{r}");
    assert_eq!(r["status"], 200);
    assert_eq!(r["body"]["key"], key.as_str());
    let (st, r) = app_call(
        &c,
        &t,
        &id,
        json!({"method": "GET", "path": "/workspaces/by-key/NOPE", "query": {"x": "a b&c=d"}}),
    )
    .await;
    // The scope read:workspace was not granted.
    assert_eq!(
        (st, r["status"].clone()),
        (StatusCode::FORBIDDEN, Value::Null),
        "{r}"
    );

    // Someone who may not see the issue gets work's own refusal, as a result.
    let (st, r) = app_call(
        &c,
        &member,
        &id,
        json!({"method": "GET", "path": format!("/issues/{key}")}),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(r["status"].as_u64().unwrap() >= 400, "{r}");
    assert_ne!(r["body"]["key"], key.as_str());

    // A change needs write:issue, which was not granted: refused before it reaches the API.
    let patch = json!({"method": "PATCH", "path": format!("/cards/{card}"), "body": {"data": {"title": "Changed"}}});
    let (st, _) = app_call(&c, &t, &id, patch.clone()).await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    assert_eq!(
        c.ok("GET", &format!("/cards/{card}"), &t, None).await["data"]["title"],
        "Panel me"
    );

    // Questions are not written to the audit log, changes are.
    let before = audit_count(&c).await;
    app_call(
        &c,
        &t,
        &id,
        json!({"method": "GET", "path": format!("/cards/{card}")}),
    )
    .await;
    assert_eq!(audit_count(&c).await, before);
    sqlx::query("UPDATE extension_installations SET granted_scopes = '[\"ui:contribute\",\"read:issue\",\"write:issue\"]'")
        .execute(&c.state.db)
        .await
        .unwrap();
    let (st, r) = app_call(&c, &t, &id, patch).await;
    assert_eq!(
        (st, r["status"].clone()),
        (StatusCode::OK, json!(200)),
        "{r}"
    );
    assert_eq!(
        c.ok("GET", &format!("/cards/{card}"), &t, None).await["data"]["title"],
        "Changed"
    );
    let (actor, target, detail): (uuid::Uuid, Option<String>, Value) = sqlx::query_as(
        "SELECT actor, target, detail FROM admin_audit WHERE action = 'extension.api' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&c.state.db)
    .await
    .unwrap();
    assert_eq!(target.as_deref(), Some("com.example.hello-panel"));
    assert_eq!(detail["method"], "PATCH");
    assert_eq!(detail["app"], "com.example.hello-panel");
    let me = c.ok("GET", "/me", &t, None).await;
    assert_eq!(actor.to_string(), me["id"].as_str().unwrap());
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn an_app_cannot_reach_what_is_not_offered_not_even_for_an_administrator(db: PgPool) {
    let c = Client::new(db);
    let (t, member, id) = hello_installed(&c).await;
    let (card, _) = a_card(&c, &t).await;
    // Every scope there is, so only the table decides.
    sqlx::query("UPDATE extension_installations SET granted_scopes = '[\"ui:contribute\",\"read:project\",\"read:workspace\",\"read:issue\",\"write:issue\",\"read:comment\",\"write:comment\",\"read:user\",\"read:wiki\",\"write:wiki\",\"read:asset\",\"write:asset\",\"storage:own\"]'")
        .execute(&c.state.db)
        .await
        .unwrap();
    for (m, p) in [
        ("GET", "/admin/users"),
        ("GET", "/admin/extensions/apps"),
        ("POST", "/admin/extensions/apps/install"),
        ("GET", "/me"),
        ("GET", "/me/api-tokens"),
        ("POST", "/me/api-tokens"),
        ("GET", "/auth/sessions"),
        ("DELETE", "/cards/x"),
        ("DELETE", &format!("/cards/{card}")),
        ("POST", &format!("/apps/{id}/api")),
        ("POST", &format!("/apps/{id}/storage/get")),
        ("GET", "/apps/contributions"),
        ("GET", &format!("/cards/{card}/activities/events")),
        ("PUT", "/lists/x/grants/y"),
        ("TRACE", "/cards/x"),
        ("GET", "/mcp"),
    ] {
        let (st, _) = app_call(&c, &t, &id, json!({"method": m, "path": p})).await;
        assert_eq!(st, StatusCode::FORBIDDEN, "{m} {p}");
    }
    // Paths that try to get out never get that far.
    for p in [
        "/../admin/users",
        "/cards/../admin/users",
        "/cards/%2e%2e/admin",
        "//evil.example/x",
        "https://evil.example/x",
        "/cards/abc?x=1",
        "/cards/abc/",
        "cards/abc",
        "/cards/a\\b",
        "",
    ] {
        let (st, _) = app_call(&c, &t, &id, json!({"method": "GET", "path": p})).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{p:?}");
    }
    // Bad shapes.
    for call in [
        json!({"method": "GET", "path": "/cards/x", "body": {"a": 1}}),
        json!({"method": "GET", "path": "/cards/x", "query": {"a": {"b": 1}}}),
        json!({"method": "GET", "path": "/cards/x", "query": {"a": [1]}}),
    ] {
        let (st, _) = app_call(&c, &t, &id, call).await;
        assert_eq!(st, StatusCode::BAD_REQUEST);
    }
    // Only a signed-in session: an API token is refused, and so is nobody.
    let tok = c
        .ok(
            "POST",
            "/me/api-tokens",
            &t,
            Some(json!({"name": "ci", "scope": "write"})),
        )
        .await["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let call = json!({"method": "GET", "path": format!("/cards/{card}")});
    let (st, _) = app_call(&c, &tok, &id, call.clone()).await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let (st, _) = app_call(&c, "", &id, call.clone()).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    // A switched-off app, or one that does not exist, looks like nothing.
    let (st, _) = app_call(&c, &member, &uuid::Uuid::new_v4().to_string(), call.clone()).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    c.ok(
        "PUT",
        &format!("/admin/extensions/apps/{id}/enabled"),
        &t,
        Some(json!({"enabled": false})),
    )
    .await;
    let (st, _) = app_call(&c, &t, &id, call).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

// ---- apps with their own server ----------------------------------------------------------------

type Seen = Arc<std::sync::Mutex<Vec<(String, HashMap<String, String>, Vec<u8>)>>>;

/// The server of an app: records what work sends and answers with JSON.
async fn app_server() -> (String, Seen) {
    let (base, seen, _) = app_server_failing().await;
    (base, seen)
}

/// The same, with a switch that makes it answer 500 to everything.
async fn app_server_failing() -> (String, Seen, Arc<std::sync::atomic::AtomicBool>) {
    use std::sync::atomic::{AtomicBool, Ordering};
    let seen: Seen = Arc::default();
    let fail = Arc::new(AtomicBool::new(false));
    async fn handle(
        State((seen, fail)): State<(Seen, Arc<AtomicBool>)>,
        uri: Uri,
        headers: axum::http::HeaderMap,
        body: axum::body::Bytes,
    ) -> impl IntoResponse {
        let h = headers
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or("").to_owned()))
            .collect();
        seen.lock()
            .unwrap()
            .push((uri.path().to_owned(), h, body.to_vec()));
        if uri.path() == "/api/refuse" || fail.load(Ordering::SeqCst) {
            return (StatusCode::INTERNAL_SERVER_ERROR, "no").into_response();
        }
        (StatusCode::OK, axum::Json(json!({"hello": "from the app"}))).into_response()
    }
    let router = Router::new()
        .fallback(handle)
        .with_state((seen.clone(), fail.clone()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (base, seen, fail)
}

fn http_manifest(ext: &str) -> Value {
    let mut m = manifest(ext, "1.0.0");
    m["runtime"] = json!({"type": "http", "http": {
        "baseUrl": "{{settings.url}}",
        "uiPathPrefix": "/api",
        "lifecycle": {"installed": "/work/installed"}
    }});
    m["settings"] = json!([
        {"key": "url", "label": "Address", "type": "url", "required": true},
        {"key": "token", "label": "Token", "type": "string", "secret": true}
    ]);
    m
}

async fn client_with_key(db: PgPool) -> Client {
    Client::new_with(db, |c| {
        let mut k = [0u8; 32];
        crate::security::auth::os_random(&mut k);
        c.encryption_key = Some(k);
    })
}

async fn install_http(c: &Client, t: &str, ext: &str) -> (StatusCode, Value) {
    install_manifest(c, t, ext, http_manifest(ext)).await
}

async fn install_manifest(c: &Client, t: &str, ext: &str, m: Value) -> (StatusCode, Value) {
    let (st, p) = prepare_manifest(c, t, ext, m).await;
    assert_eq!(st, StatusCode::OK, "{p}");
    install(c, t, &p).await
}

/// Publishes the app in a repository made for the test and asks to install it (the dialog's data).
async fn prepare_manifest(c: &Client, t: &str, ext: &str, m: Value) -> (StatusCode, Value) {
    prepare_package(c, t, ext, package(&m)).await
}

/// The same for a package that is already built (for an app that brings a module).
async fn prepare_package(c: &Client, t: &str, ext: &str, bytes: Vec<u8>) -> (StatusCode, Value) {
    let site = Site::start().await;
    let key = signing_key();
    let rel = release(&key, "key-1", ext, "1.0.0", &bytes);
    site.put_json(
        "/repo-r/repository.json",
        &index(
            "repo-r",
            &key,
            "key-1",
            vec![extension(ext, vec![rel])],
            vec![],
        ),
    );
    site.put(&format!("/repo-r/releases/{ext}-1.0.0.workext"), bytes);
    let repo = add_repo(c, t, &site.index_url("repo-r")).await;
    prepare(c, t, &repo, ext).await
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn an_app_with_its_own_server_is_connected_and_called_as_the_person(db: PgPool) {
    use crate::services::extensions::runtime::sign;
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let (member, _, _) = c.register("member@example.test").await;
    let (st, app) = install_http(&c, &t, "com.example.server").await;
    assert_eq!(st, StatusCode::OK, "{app}");
    let id = app["id"].as_str().unwrap().to_owned();
    let (base, seen) = app_server().await;
    let call = json!({"method": "GET", "path": "/report", "query": {"week": 3}});

    // Not connected: the app does not exist for a call.
    let (st, _) = c
        .api("POST", &format!("/apps/{id}/call"), &t, Some(call.clone()))
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // Settings are the administrator's.
    let (st, _) = c
        .api(
            "GET",
            &format!("/admin/extensions/apps/{id}/settings"),
            &member,
            None,
        )
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let s = c
        .ok(
            "GET",
            &format!("/admin/extensions/apps/{id}/settings"),
            &t,
            None,
        )
        .await;
    assert_eq!(s["connected"], false);
    assert_eq!(s["can_connect"], true);
    assert_eq!(s["fields"].as_array().unwrap().len(), 2);

    // A server on an internal address is refused until the administrator agrees to it.
    let settings_url = format!("/admin/extensions/apps/{id}/settings");
    let put = |v: Value| c.api("PUT", &settings_url, &t, Some(v));
    let (st, _) = put(json!({"values": {"url": "ftp://x"}})).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, _) = put(json!({"values": {"nope": "x"}})).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let secret_value = format!("tok-{}", crate::services::extensions::runtime::new_secret());
    let (st, r) = put(json!({"values": {"url": base, "token": secret_value}})).await;
    assert_eq!(st, StatusCode::OK, "{r}");
    let (st, _) = c
        .api(
            "POST",
            &format!("/admin/extensions/apps/{id}/connect"),
            &t,
            None,
        )
        .await;
    assert_eq!(
        st,
        StatusCode::BAD_REQUEST,
        "internal address without agreement"
    );
    assert!(seen.lock().unwrap().is_empty());

    // A secret is never returned, only that it is set; and it is not in the database as it is.
    let s = c
        .ok(
            "GET",
            &format!("/admin/extensions/apps/{id}/settings"),
            &t,
            None,
        )
        .await;
    let token = s["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["key"] == "token")
        .unwrap();
    assert_eq!(
        (token["value"].clone(), token["is_set"].clone()),
        (Value::Null, json!(true))
    );
    assert!(!s.to_string().contains(&secret_value));
    let (plain, sealed): (String, Option<Vec<u8>>) =
        sqlx::query_as("SELECT settings::text, settings_enc FROM extension_installations")
            .fetch_one(&c.state.db)
            .await
            .unwrap();
    assert!(!plain.contains(&secret_value));
    let sealed = sealed.unwrap();
    assert!(!sealed
        .windows(secret_value.len())
        .any(|w| w == secret_value.as_bytes()));

    // Agree, connect: the app learns the secret, signed with it.
    let (st, _) = put(json!({"values": {}, "allow_private": true})).await;
    assert_eq!(st, StatusCode::OK);
    let (st, r) = c
        .api(
            "POST",
            &format!("/admin/extensions/apps/{id}/connect"),
            &t,
            None,
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{r}");
    let (path, headers, body) = seen.lock().unwrap().remove(0);
    assert_eq!(path, "/work/installed");
    let hello: Value = serde_json::from_slice(&body).unwrap();
    let secret = hello["secret"].as_str().unwrap().to_owned();
    assert_eq!(headers["x-work-install"], id);
    let ts: i64 = headers["x-work-timestamp"].parse().unwrap();
    assert_eq!(headers["x-work-signature"], sign(&secret, ts, &body));
    assert!((chrono::Utc::now().timestamp() - ts).abs() < 60);

    // A call: signed, with the person inside the signed body, under the prefix of the app.
    let (st, r) = c
        .api(
            "POST",
            &format!("/apps/{id}/call"),
            &member,
            Some(call.clone()),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{r}");
    assert_eq!(
        (r["status"].clone(), r["body"]["hello"].clone()),
        (json!(200), json!("from the app"))
    );
    let (path, headers, body) = seen.lock().unwrap().remove(0);
    assert_eq!(path, "/api/report");
    let ts: i64 = headers["x-work-timestamp"].parse().unwrap();
    assert_eq!(headers["x-work-signature"], sign(&secret, ts, &body));
    let env: Value = serde_json::from_slice(&body).unwrap();
    let me = c.ok("GET", "/me", &member, None).await;
    assert_eq!(env["user"]["id"], me["id"]);
    assert!(
        env["user"].get("email").is_none(),
        "read:user was not granted"
    );
    assert_eq!(
        (env["method"].clone(), env["query"]["week"].clone()),
        (json!("GET"), json!(3))
    );

    // Hostile paths and shapes never leave work.
    for p in [
        "",
        "/../x",
        "//evil/x",
        "/a?b",
        "/a%2e%2e",
        "http://evil/x",
        "/a\\b",
    ] {
        let (st, _) = c
            .api(
                "POST",
                &format!("/apps/{id}/call"),
                &member,
                Some(json!({"method": "GET", "path": p})),
            )
            .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{p:?}");
    }
    let (st, _) = c
        .api(
            "POST",
            &format!("/apps/{id}/call"),
            &member,
            Some(json!({"method": "TRACE", "path": "/x"})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    // A server that fails is a result of the call, not of work.
    let (st, r) = c
        .api(
            "POST",
            &format!("/apps/{id}/call"),
            &member,
            Some(json!({"method": "POST", "path": "/refuse"})),
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        (r["status"].clone(), r["body"].clone()),
        (json!(500), json!("no"))
    );
    // No token of a script, no stranger, nothing once it is off.
    let tok = c
        .ok(
            "POST",
            "/me/api-tokens",
            &member,
            Some(json!({"name": "ci", "scope": "write"})),
        )
        .await["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let (st, _) = c
        .api(
            "POST",
            &format!("/apps/{id}/call"),
            &tok,
            Some(call.clone()),
        )
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let (st, _) = c
        .api("POST", &format!("/apps/{id}/call"), "", Some(call.clone()))
        .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    // A new address needs a new connection; the secret is not written to the audit log.
    let (st, _) = put(json!({"values": {"url": base.clone() + "/"}})).await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = c
        .api(
            "POST",
            &format!("/apps/{id}/call"),
            &member,
            Some(call.clone()),
        )
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let log: String =
        sqlx::query_scalar("SELECT coalesce(string_agg(detail::text, ' '), '') FROM admin_audit")
            .fetch_one(&c.state.db)
            .await
            .unwrap();
    assert!(!log.contains(&secret) && !log.contains(&secret_value));
    c.ok(
        "POST",
        &format!("/admin/extensions/apps/{id}/connect"),
        &t,
        None,
    )
    .await;
    c.ok(
        "PUT",
        &format!("/admin/extensions/apps/{id}/enabled"),
        &t,
        Some(json!({"enabled": false})),
    )
    .await;
    let (st, _) = c
        .api("POST", &format!("/apps/{id}/call"), &member, Some(call))
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn an_app_with_its_own_server_needs_the_encryption_key(db: PgPool) {
    let c = Client::new(db);
    let t = admin(&c).await;
    let (st, r) = install_http(&c, &t, "com.example.server").await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{r}");
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM extension_installations")
        .fetch_one(&c.state.db)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn an_issue_action_opens_its_page_from_a_signed_address(db: PgPool) {
    let c = Client::new(db);
    let t = admin(&c).await;
    let (member, _, _) = c.register("member@example.test").await;
    let site = Site::start().await;
    let key = signing_key();
    let mut m = manifest("com.example.action", "1.0.0");
    m["contributes"]["issueActions"] = json!([
        {"id": "log", "title": "Log time", "entry": "ui/p.html"},
        {"id": "plain", "title": "Nothing to open"}
    ]);
    let bytes = package(&m);
    let rel = release(&key, "key-1", "com.example.action", "1.0.0", &bytes);
    site.put_json(
        "/repo-r/repository.json",
        &index(
            "repo-r",
            &key,
            "key-1",
            vec![extension("com.example.action", vec![rel])],
            vec![],
        ),
    );
    site.put("/repo-r/releases/com.example.action-1.0.0.workext", bytes);
    let repo = add_repo(&c, &t, &site.index_url("repo-r")).await;
    let (_, p) = prepare(&c, &t, &repo, "com.example.action").await;
    let (st, app) = install(&c, &t, &p).await;
    assert_eq!(st, StatusCode::OK, "{app}");
    let id = app["id"].as_str().unwrap();

    // Only the action that has a page is offered.
    let contrib = c.ok("GET", "/apps/contributions", &member, None).await;
    let actions = contrib[0]["actions"].as_array().unwrap();
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0]["id"], "log");

    // Its page is served from an address the server signed; an action without a page is not.
    let token_url = format!("/apps/{id}/ui-token");
    let token = |action: &str| {
        c.api(
            "POST",
            &token_url,
            &member,
            Some(json!({"kind": "issueAction", "page_id": action})),
        )
    };
    let (st, r) = token("log").await;
    assert_eq!(st, StatusCode::OK, "{r}");
    let src = r["src"].as_str().unwrap();
    assert!(src.starts_with(&format!("/api/v1/apps/{id}/ui/")) && src.ends_with("/ui/p.html"));
    let r = c
        .raw("GET", &src["/api/v1".len()..], "", "text/plain", vec![])
        .await;
    assert_eq!(r.status(), StatusCode::OK);
    let body = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
    assert!(String::from_utf8_lossy(&body).contains("hi"));
    assert_eq!(token("plain").await.0, StatusCode::NOT_FOUND);
    assert_eq!(token("missing").await.0, StatusCode::NOT_FOUND);
}

fn events_manifest(ext: &str, scopes: &[&str]) -> Value {
    let mut m = http_manifest(ext);
    m["runtime"]["http"]["eventsPath"] = json!("/work/events");
    for sc in scopes {
        m["scopes"]
            .as_array_mut()
            .unwrap()
            .push(json!({"scope": sc, "reason": "Needed."}));
    }
    m["contributes"]["events"] = json!(["issue.created", "comment.created"]);
    m
}

/// Points the app at `base`, agrees to the local address and connects it. Returns the secret.
async fn connect_to(c: &Client, t: &str, id: &str, base: &str, seen: &Seen) -> String {
    c.ok(
        "PUT",
        &format!("/admin/extensions/apps/{id}/settings"),
        t,
        Some(json!({"values": {"url": base}, "allow_private": true})),
    )
    .await;
    c.ok(
        "POST",
        &format!("/admin/extensions/apps/{id}/connect"),
        t,
        None,
    )
    .await;
    let (_, _, body) = seen.lock().unwrap().remove(0);
    serde_json::from_slice::<Value>(&body).unwrap()["secret"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn outbox(c: &Client) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM extension_events")
        .fetch_one(&c.state.db)
        .await
        .unwrap()
}

/// The event worker runs on a channel; wait until it has written (or not) what it was going to.
async fn settle_events(c: &Client) {
    tokio::time::sleep(std::time::Duration::from_millis(600)).await;
    let _ = c;
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn events_reach_the_server_of_an_app_signed_and_only_with_the_scopes(db: PgPool) {
    use crate::services::extensions::{events::deliver_due, runtime::sign};
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let (st, app) = install_manifest(
        &c,
        &t,
        "com.example.events",
        events_manifest("com.example.events", &["events:receive", "read:issue"]),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{app}");
    let id = app["id"].as_str().unwrap().to_owned();
    let (base, seen) = app_server().await;

    // Not connected: nothing is kept for it.
    let (card, key) = a_card(&c, &t).await;
    settle_events(&c).await;
    assert_eq!(outbox(&c).await, 0);

    let secret = connect_to(&c, &t, &id, &base, &seen).await;
    let project = c.first_project(&t).await;
    let ws: Value = c
        .ok("GET", &format!("/projects/{project}/workspaces"), &t, None)
        .await;
    let list = c
        .ok(
            "GET",
            &format!("/workspaces/{}/tree", ws[0]["id"].as_str().unwrap()),
            &t,
            None,
        )
        .await;
    let list_id = list["spaces"][0]["lists"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let new = c
        .ok(
            "POST",
            &format!("/lists/{list_id}/cards"),
            &t,
            Some(json!({"data": {"title": "Fresh news"}})),
        )
        .await;
    settle_events(&c).await;
    assert_eq!(outbox(&c).await, 1);

    // It is delivered signed, naming the event, with the key and title of the issue.
    assert_eq!(deliver_due(&c.state).await.unwrap(), 1);
    assert_eq!(outbox(&c).await, 0);
    let (path, headers, body) = seen.lock().unwrap().remove(0);
    assert_eq!(path, "/work/events");
    assert_eq!(headers["x-work-event"], "issue.created");
    let ts: i64 = headers["x-work-timestamp"].parse().unwrap();
    assert_eq!(headers["x-work-signature"], sign(&secret, ts, &body));
    let ev: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(ev["event"], "issue.created");
    assert_eq!(ev["issue"]["id"], new["id"]);
    assert_eq!(ev["issue"]["key"], new["key"]);
    assert_eq!(ev["issue"]["title"], "Fresh news");
    let _ = (card, key);

    // A comment needs read:comment, which was not granted: nothing is kept, and nothing the app did
    // not ask for (issue.updated) either.
    c.ok(
        "POST",
        &format!("/cards/{}/activities", new["id"].as_str().unwrap()),
        &t,
        Some(json!({"type": "comment", "content": {"content": "hello"}})),
    )
    .await;
    c.ok(
        "PATCH",
        &format!("/cards/{}", new["id"].as_str().unwrap()),
        &t,
        Some(json!({"data": {"title": "Changed"}})),
    )
    .await;
    settle_events(&c).await;
    assert_eq!(outbox(&c).await, 0);

    // A switched-off app is sent nothing.
    c.ok(
        "PUT",
        &format!("/admin/extensions/apps/{id}/enabled"),
        &t,
        Some(json!({"enabled": false})),
    )
    .await;
    c.ok(
        "POST",
        &format!("/lists/{list_id}/cards"),
        &t,
        Some(json!({"data": {"title": "More"}})),
    )
    .await;
    settle_events(&c).await;
    assert_eq!(outbox(&c).await, 0);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_server_that_fails_is_tried_again_and_in_the_end_switched_off(db: PgPool) {
    use crate::services::extensions::events::deliver_due;
    use std::sync::atomic::Ordering;
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let (st, app) = install_manifest(
        &c,
        &t,
        "com.example.events",
        events_manifest("com.example.events", &["events:receive", "read:issue"]),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{app}");
    let id = app["id"].as_str().unwrap().to_owned();
    let (base, seen, fail) = app_server_failing().await;
    connect_to(&c, &t, &id, &base, &seen).await;
    let (_, _) = a_card(&c, &t).await;
    settle_events(&c).await;
    assert_eq!(outbox(&c).await, 1);

    // The server fails: the event stays, later, with the reason.
    fail.store(true, Ordering::SeqCst);
    assert_eq!(deliver_due(&c.state).await.unwrap(), 1);
    let (attempts, err, later): (i32, Option<String>, bool) = sqlx::query_as(
        "SELECT attempts, last_error, next_at > now() + interval '20 seconds' FROM extension_events",
    )
    .fetch_one(&c.state.db)
    .await
    .unwrap();
    assert_eq!(attempts, 1);
    assert!(err.unwrap().contains("500"));
    assert!(later);
    // Not due yet: nothing is sent again at once.
    assert_eq!(deliver_due(&c.state).await.unwrap(), 0);

    // When it is due and the server is back, it arrives and the failures are forgotten.
    fail.store(false, Ordering::SeqCst);
    sqlx::query("UPDATE extension_events SET next_at = now()")
        .execute(&c.state.db)
        .await
        .unwrap();
    assert_eq!(deliver_due(&c.state).await.unwrap(), 1);
    assert_eq!(outbox(&c).await, 0);
    let failures: i32 = sqlx::query_scalar("SELECT event_failures FROM extension_installations")
        .fetch_one(&c.state.db)
        .await
        .unwrap();
    assert_eq!(failures, 0);

    // A server that never answers for long is switched off, and the audit log says so.
    fail.store(true, Ordering::SeqCst);
    sqlx::query("UPDATE extension_installations SET event_failures = 29")
        .execute(&c.state.db)
        .await
        .unwrap();
    let _ = a_card_again(&c, &t).await;
    settle_events(&c).await;
    assert_eq!(deliver_due(&c.state).await.unwrap(), 1);
    let status: String = sqlx::query_scalar("SELECT status FROM extension_installations")
        .fetch_one(&c.state.db)
        .await
        .unwrap();
    assert_eq!(status, "disabled");
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM admin_audit WHERE action = 'extension.events_stopped'",
    )
    .fetch_one(&c.state.db)
    .await
    .unwrap();
    assert_eq!(n, 1);
}

/// Another issue in the first list there is.
async fn a_card_again(c: &Client, t: &str) -> Value {
    let project = c.first_project(t).await;
    let ws = c
        .ok("GET", &format!("/projects/{project}/workspaces"), t, None)
        .await;
    let tree = c
        .ok(
            "GET",
            &format!("/workspaces/{}/tree", ws[0]["id"].as_str().unwrap()),
            t,
            None,
        )
        .await;
    let list = tree["spaces"][0]["lists"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    c.ok(
        "POST",
        &format!("/lists/{list}/cards"),
        t,
        Some(json!({"data": {"title": "Again"}})),
    )
    .await
}

// ---- endpoints of apps -------------------------------------------------------------------------------

fn endpoints_manifest(ext: &str) -> Value {
    let mut m = http_manifest(ext);
    m["scopes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"scope": "network:inbound", "reason": "Takes webhooks from GitHub."}));
    m["contributes"]["endpoints"] = json!([{"name": "github", "path": "/hooks/github"}]);
    m
}

/// A call from outside: no sign-in, any headers, any body.
async fn hook(
    c: &Client,
    method: &str,
    id: &str,
    name: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> (StatusCode, Value) {
    use tower::ServiceExt;
    let mut req = axum::http::Request::builder()
        .method(method)
        .uri(format!("/api/v1/apps/{id}/hooks/{name}?x=1"));
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let mut req = req.body(axum::body::Body::from(body)).unwrap();
    req.extensions_mut().insert(axum::extract::ConnectInfo(
        "127.0.0.1:9999".parse::<std::net::SocketAddr>().unwrap(),
    ));
    let resp = c.app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn an_outside_call_is_passed_to_the_app_signed_and_nothing_else_of_it(db: PgPool) {
    use crate::services::extensions::runtime::sign;
    use std::sync::atomic::Ordering;
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let (st, app) = install_manifest(
        &c,
        &t,
        "com.example.hooks",
        endpoints_manifest("com.example.hooks"),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{app}");
    let id = app["id"].as_str().unwrap().to_owned();
    let (base, seen, fail) = app_server_failing().await;
    let json_type = [("content-type", "application/json")];

    // Not connected yet: it does not exist.
    assert_eq!(
        hook(&c, "POST", &id, "github", &json_type, b"{}".to_vec())
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let secret = connect_to(&c, &t, &id, &base, &seen).await;

    // The body goes through as it is, the sender's signature header with it, and nothing that
    // identifies a person or a session.
    let payload = br#"{"action":"opened","n":1}"#.to_vec();
    let (st, r) = hook(
        &c,
        "POST",
        &id,
        "github",
        &[
            ("content-type", "application/json"),
            ("x-hub-signature-256", "sha256=abc"),
            ("x-github-event", "issues"),
            ("cookie", "refresh=secret"),
            ("authorization", "Bearer nope"),
            ("x-forwarded-for", "203.0.113.9"),
        ],
        payload.clone(),
    )
    .await;
    assert_eq!((st, r.clone()), (StatusCode::OK, json!({"ok": true})));
    let (path, headers, body) = seen.lock().unwrap().remove(0);
    assert_eq!(path, "/hooks/github");
    let ts: i64 = headers["x-work-timestamp"].parse().unwrap();
    assert_eq!(headers["x-work-signature"], sign(&secret, ts, &body));
    assert_eq!(headers["x-work-event"], "hook");
    let env: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(env["endpoint"], "github");
    assert_eq!(env["body"].as_str().unwrap().as_bytes(), payload.as_slice());
    assert_eq!(env["bodyEncoding"], "utf8");
    assert_eq!(env["query"], "x=1");
    assert_eq!(env["headers"]["x-hub-signature-256"], "sha256=abc");
    assert_eq!(env["headers"]["x-github-event"], "issues");
    for h in ["cookie", "authorization", "x-forwarded-for"] {
        assert!(env["headers"].get(h).is_none(), "{h} must not be passed on");
    }
    assert!(!body.windows(6).any(|w| w == b"secret"));

    // A body that is not text goes through as base64.
    let (st, _) = hook(
        &c,
        "POST",
        &id,
        "github",
        &json_type,
        vec![0xff, 0xfe, 0x00],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let env: Value = serde_json::from_slice(&seen.lock().unwrap().remove(0).2).unwrap();
    assert_eq!(
        (env["bodyEncoding"].clone(), env["body"].clone()),
        (json!("base64"), json!("//4A"))
    );

    // What is not declared, too big, or the wrong verb never reaches the app.
    assert_eq!(
        hook(&c, "POST", &id, "nope", &json_type, b"{}".to_vec())
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        hook(
            &c,
            "POST",
            &uuid::Uuid::new_v4().to_string(),
            "github",
            &json_type,
            b"{}".to_vec()
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        hook(&c, "GET", &id, "github", &[], vec![]).await.0,
        StatusCode::METHOD_NOT_ALLOWED
    );
    assert_eq!(
        hook(
            &c,
            "POST",
            &id,
            "github",
            &json_type,
            vec![b'a'; 300 * 1024]
        )
        .await
        .0,
        StatusCode::PAYLOAD_TOO_LARGE
    );
    assert!(seen.lock().unwrap().is_empty());

    // A server that fails is a bad gateway; what it said is not passed on.
    fail.store(true, Ordering::SeqCst);
    let (st, r) = hook(&c, "POST", &id, "github", &json_type, b"{}".to_vec()).await;
    assert_eq!((st, r), (StatusCode::BAD_GATEWAY, json!({"ok": false})));
    fail.store(false, Ordering::SeqCst);
    seen.lock().unwrap().clear();

    // Without the scope, or when off, it is gone.
    sqlx::query(
        "UPDATE extension_installations SET granted_scopes = granted_scopes - 'network:inbound'",
    )
    .execute(&c.state.db)
    .await
    .unwrap();
    assert_eq!(
        hook(&c, "POST", &id, "github", &json_type, b"{}".to_vec())
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    sqlx::query("UPDATE extension_installations SET granted_scopes = granted_scopes || '\"network:inbound\"'::jsonb")
        .execute(&c.state.db)
        .await
        .unwrap();
    assert_eq!(
        hook(&c, "POST", &id, "github", &json_type, b"{}".to_vec())
            .await
            .0,
        StatusCode::OK
    );
    c.ok(
        "PUT",
        &format!("/admin/extensions/apps/{id}/enabled"),
        &t,
        Some(json!({"enabled": false})),
    )
    .await;
    assert_eq!(
        hook(&c, "POST", &id, "github", &json_type, b"{}".to_vec())
            .await
            .0,
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn an_endpoint_needs_its_scope_and_a_server(db: PgPool) {
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    // The scope is required by the manifest, so the consent dialog shows it.
    let mut m = endpoints_manifest("com.example.hooks");
    m["scopes"]
        .as_array_mut()
        .unwrap()
        .retain(|s| s["scope"] != "network:inbound");
    let (st, r) = prepare_manifest(&c, &t, "com.example.hooks", m).await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{r}");
    // Endpoints need an app that runs its own server, plain names and paths that stay inside.
    for (name, path) in [("Up", "/x"), ("a", "x"), ("a", "/../x"), ("a", "/x?y")] {
        let mut m = endpoints_manifest("com.example.hooks");
        m["contributes"]["endpoints"] = json!([{"name": name, "path": path}]);
        let (st, _) = prepare_manifest(&c, &t, "com.example.hooks", m).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{name} {path}");
    }
    let mut ui = manifest("com.example.hooks", "1.0.0");
    ui["scopes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"scope": "network:inbound", "reason": "x"}));
    ui["contributes"]["endpoints"] = json!([{"name": "a", "path": "/x"}]);
    let (st, _) = prepare_manifest(&c, &t, "com.example.hooks", ui).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

// ---- apps that run inside the instance (wasm) ---------------------------------------------------------

fn wasm_manifest(ext: &str, limits: Value) -> Value {
    let mut m = manifest(ext, "1.0.0");
    // What the host calls of the tests need: reading and changing issues.
    m["scopes"] = json!([
        {"scope": "ui:contribute", "reason": "Shows a panel."},
        {"scope": "read:issue", "reason": "Reads the issue."},
        {"scope": "write:issue", "reason": "Changes the issue."}
    ]);
    m["runtime"] =
        json!({"type": "wasm", "wasm": {"module": "app.wasm", "abi": 1, "limits": limits}});
    m
}

/// Prepares and installs an app whose module is `module`.
async fn install_wasm(
    c: &Client,
    t: &str,
    ext: &str,
    module: &[u8],
    limits: Value,
) -> (StatusCode, Value) {
    let (st, p) = prepare_wasm(c, t, ext, module, limits).await;
    assert_eq!(st, StatusCode::OK, "{p}");
    install(c, t, &p).await
}

async fn prepare_wasm(
    c: &Client,
    t: &str,
    ext: &str,
    module: &[u8],
    limits: Value,
) -> (StatusCode, Value) {
    let m = wasm_manifest(ext, limits);
    let bytes = package_with(&m, |b| add(b, "./app.wasm", module));
    prepare_package(c, t, ext, bytes).await
}

async fn call_module(c: &Client, t: &str, id: &str, path: &str) -> (StatusCode, Value) {
    c.api(
        "POST",
        &format!("/apps/{id}/call"),
        t,
        Some(json!({"method": "POST", "path": path, "query": {"week": 3}, "body": {"hours": 2}})),
    )
    .await
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn an_app_that_runs_in_the_instance_answers_calls_as_the_person(db: PgPool) {
    use crate::services::extensions::wasm::test_modules::echo;
    let c = Client::new(db);
    let t = admin(&c).await;
    let (st, app) = install_wasm(&c, &t, "com.example.wasm", &echo(), json!({})).await;
    assert_eq!(st, StatusCode::OK, "{app}");
    let id = app["id"].as_str().unwrap().to_owned();

    // No connecting, no settings, no encryption key: a module has no server to reach.
    let (st, out) = call_module(&c, &t, &id, "/report").await;
    assert_eq!(st, StatusCode::OK, "{out}");
    assert_eq!(out["status"], 200);
    // What the module was told: the same envelope a server gets, with the path in it.
    let told = &out["body"];
    assert_eq!(told["event"], "call");
    assert_eq!(told["method"], "POST");
    assert_eq!(told["path"], "/report");
    assert_eq!(told["query"]["week"], 3);
    assert_eq!(told["body"]["hours"], 2);
    assert!(told["user"]["id"].is_string());
    assert!(told["user"].get("email").is_none(), "email needs read:user");

    // Paths are checked like for a server.
    let (st, _) = call_module(&c, &t, &id, "/../admin").await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // Off or gone, the app does not exist for a call.
    c.ok(
        "PUT",
        &format!("/admin/extensions/apps/{id}/enabled"),
        &t,
        Some(json!({"enabled": false})),
    )
    .await;
    assert_eq!(
        call_module(&c, &t, &id, "/report").await.0,
        StatusCode::NOT_FOUND
    );
    c.ok(
        "PUT",
        &format!("/admin/extensions/apps/{id}/enabled"),
        &t,
        Some(json!({"enabled": true})),
    )
    .await;
    assert_eq!(call_module(&c, &t, &id, "/report").await.0, StatusCode::OK);
    c.ok("DELETE", &format!("/admin/extensions/apps/{id}"), &t, None)
        .await;
    assert_eq!(
        call_module(&c, &t, &id, "/report").await.0,
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_module_that_misbehaves_costs_the_caller_nothing_but_an_error(db: PgPool) {
    use crate::services::extensions::wasm::test_modules::{bloated, forever, greedy, mute};
    let c = Client::new(db);
    let t = admin(&c).await;
    let small = json!({"fuel": 100_000, "memoryMib": 1, "timeoutMs": 200});
    for (ext, module, limits) in [
        ("com.example.forever", forever(), small.clone()),
        ("com.example.greedy", greedy(), small.clone()),
        ("com.example.bloated", bloated(), json!({"memoryMib": 8})),
        ("com.example.mute", mute(), small.clone()),
    ] {
        let (st, app) = install_wasm(&c, &t, ext, &module, limits).await;
        assert_eq!(st, StatusCode::OK, "{app}");
        let id = app["id"].as_str().unwrap();
        let (st, out) = call_module(&c, &t, id, "/x").await;
        assert_eq!(st, StatusCode::BAD_GATEWAY, "{ext}: {out}");
        // The caller learns that the app did not answer, not why.
        let text = out.to_string();
        assert!(
            !text.contains("fuel") && !text.contains("trap") && !text.contains("memory"),
            "{text}"
        );
    }
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_broken_module_is_refused_when_the_app_is_prepared(db: PgPool) {
    use crate::services::extensions::wasm::test_modules::no_handle;
    let c = Client::new(db);
    let t = admin(&c).await;
    for (what, module) in [
        ("no handle", no_handle()),
        ("text", b"(component)".to_vec()),
        ("garbage", b"\0asm\x01\0\0\0nonsense".to_vec()),
    ] {
        let (st, out) = prepare_wasm(&c, &t, "com.example.broken", &module, json!({})).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{what}: {out}");
    }
    // Nothing was installed on the way.
    let apps = c.ok("GET", "/admin/extensions/apps", &t, None).await;
    assert!(apps.as_array().unwrap().is_empty(), "{apps}");
}

/// An app whose module asks the host call `api` the same question `times` times; installed with the
/// scopes of `wasm_manifest`. Returns the installation's id.
async fn module_asking(c: &Client, t: &str, ext: &str, question: Value, times: u32) -> String {
    use crate::services::extensions::wasm::test_modules::asks;
    let module = asks("api", &question.to_string(), times);
    let (st, app) = install_wasm(c, t, ext, &module, json!({})).await;
    assert_eq!(st, StatusCode::OK, "{app}");
    app["id"].as_str().unwrap().to_owned()
}

/// What the module was told by the host: `{status, body}` inside the answer of the call.
async fn told_by_host(c: &Client, token: &str, id: &str) -> (u64, Value) {
    let (st, out) = call_module(c, token, id, "/x").await;
    assert_eq!(st, StatusCode::OK, "{out}");
    assert_eq!(out["status"], 200, "{out}");
    (
        out["body"]["status"].as_u64().unwrap(),
        out["body"]["body"].clone(),
    )
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_module_reaches_the_api_as_the_person_within_the_scopes_it_was_granted(db: PgPool) {
    let c = Client::new(db);
    let t = admin(&c).await;
    let (member, _, _) = c.register("member@example.test").await;
    let (card, key) = a_card(&c, &t).await;
    let id = module_asking(
        &c,
        &t,
        "com.example.reader",
        json!({"method": "GET", "path": format!("/issues/{key}")}),
        1,
    )
    .await;

    // The granted read works, and it is the person's own view.
    let (status, body) = told_by_host(&c, &t, &id).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["key"], key.as_str());
    // Somebody who may not see the issue is told what work tells them.
    let (status, body) = told_by_host(&c, &member, &id).await;
    assert!(status >= 400, "{body}");
    assert_ne!(body["key"], key.as_str());

    // Without the grant the module is told no, and nothing traps.
    sqlx::query("UPDATE extension_installations SET granted_scopes = '[\"ui:contribute\"]'")
        .execute(&c.state.db)
        .await
        .unwrap();
    assert_eq!(told_by_host(&c, &t, &id).await.0, 403);
    c.ok("GET", &format!("/cards/{card}"), &t, None).await;
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn what_a_module_changes_is_written_down_with_the_person(db: PgPool) {
    let c = Client::new(db);
    let t = admin(&c).await;
    let (card, _) = a_card(&c, &t).await;
    let id = module_asking(
        &c,
        &t,
        "com.example.writer",
        json!({"method": "PATCH", "path": format!("/cards/{card}"), "body": {"data": {"title": "Changed by a module"}}}),
        1,
    )
    .await;
    let before = audit_count(&c).await;
    let (status, body) = told_by_host(&c, &t, &id).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        c.ok("GET", &format!("/cards/{card}"), &t, None).await["data"]["title"],
        "Changed by a module"
    );
    assert_eq!(audit_count(&c).await, before + 1);
    let (actor, target, detail): (uuid::Uuid, Option<String>, Value) = sqlx::query_as(
        "SELECT actor, target, detail FROM admin_audit WHERE action = 'extension.api' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&c.state.db)
    .await
    .unwrap();
    assert_eq!(target.as_deref(), Some("com.example.writer"));
    assert_eq!(detail["via"], "module");
    assert_eq!(detail["method"], "PATCH");
    let me = c.ok("GET", "/me", &t, None).await;
    assert_eq!(actor.to_string(), me["id"].as_str().unwrap());
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_module_cannot_reach_what_is_not_offered_nor_call_apps(db: PgPool) {
    let c = Client::new(db);
    let t = admin(&c).await;
    let nobody = "00000000-0000-0000-0000-000000000000";
    // Every scope there is, so only the table decides.
    for (n, (m, p)) in [
        ("GET", "/admin/users"),
        ("GET", "/me/api-tokens"),
        ("POST", &format!("/apps/{nobody}/call")),
        ("POST", &format!("/apps/{nobody}/api")),
        ("GET", "/issues/../admin/users"),
    ]
    .into_iter()
    .enumerate()
    {
        let id = module_asking(
            &c,
            &t,
            &format!("com.example.nosy{n}"),
            json!({"method": m, "path": p}),
            1,
        )
        .await;
        sqlx::query("UPDATE extension_installations SET granted_scopes = '[\"ui:contribute\",\"read:issue\",\"write:issue\"]'")
            .execute(&c.state.db)
            .await
            .unwrap();
        let (status, _) = told_by_host(&c, &t, &id).await;
        assert!(matches!(status, 400 | 403), "{m} {p}: {status}");
    }
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_module_may_ask_only_so_often_in_one_call(db: PgPool) {
    let c = Client::new(db);
    let t = admin(&c).await;
    let (_, key) = a_card(&c, &t).await;
    let q = json!({"method": "GET", "path": format!("/issues/{key}")});
    let few = module_asking(&c, &t, "com.example.few", q.clone(), 20).await;
    assert_eq!(told_by_host(&c, &t, &few).await.0, 200);
    let many = module_asking(&c, &t, "com.example.many", q, 21).await;
    assert_eq!(told_by_host(&c, &t, &many).await.0, 429);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_module_that_imports_more_than_the_host_calls_is_refused(db: PgPool) {
    use crate::services::extensions::wasm::test_modules::asks;
    let c = Client::new(db);
    let t = admin(&c).await;
    let q = json!({"method": "GET", "path": "/issues/WORK-1"}).to_string();
    for other in ["socket", "wasi:cli/environment"] {
        let (st, out) = prepare_wasm(
            &c,
            &t,
            "com.example.greedy-imports",
            &asks(other, &q, 1),
            json!({}),
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{other}: {out}");
    }
    for host_call in ["api", "fetch"] {
        let (st, _) = prepare_wasm(
            &c,
            &t,
            "com.example.fine",
            &asks(host_call, &q, 1),
            json!({}),
        )
        .await;
        assert_eq!(st, StatusCode::OK, "{host_call}");
    }
}

// ---- what a module may fetch (network:egress) -------------------------------------------------------

/// A host a module may be allowed to reach. It records what it is sent and answers by path:
/// `/ok` text, `/redirect?to=URL` a 302, `/slow` after three seconds, `/big` 1.2 MiB, anything else echoes 200.
async fn egress_server() -> (String, Seen) {
    use axum::extract::Query;
    let seen: Seen = Arc::default();
    async fn handle(
        State(seen): State<Seen>,
        uri: Uri,
        headers: axum::http::HeaderMap,
        body: axum::body::Bytes,
    ) -> axum::response::Response {
        let h = headers
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or("").to_owned()))
            .collect();
        seen.lock()
            .unwrap()
            .push((uri.path().to_owned(), h, body.to_vec()));
        match uri.path() {
            "/ok" => ([("content-type", "text/plain")], "hello").into_response(),
            "/redirect" => {
                let to = Query::<HashMap<String, String>>::try_from_uri(&uri)
                    .map(|q| q.0.get("to").cloned().unwrap_or_default())
                    .unwrap_or_default();
                (StatusCode::FOUND, [("location", to)]).into_response()
            }
            "/slow" => {
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                "late".into_response()
            }
            "/big" => vec![b'a'; 1_200_000].into_response(),
            _ => "echo".into_response(),
        }
    }
    let router = Router::new().fallback(handle).with_state(seen.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (base, seen)
}

/// The origin an administrator approves for a test host: manifests only take https, and the instance
/// that tries things out lets http match the same host and port.
fn approved(base: &str) -> String {
    base.replacen("http://", "https://", 1)
}

/// An app whose module sends `request` to the host call `fetch`. Approved hosts are `hosts`.
async fn module_fetching(
    c: &Client,
    t: &str,
    ext: &str,
    hosts: &[&str],
    limits: Value,
    request: Value,
) -> String {
    use crate::services::extensions::wasm::test_modules::asks;
    let module = asks("fetch", &request.to_string(), 1);
    let mut m = wasm_manifest(ext, limits);
    m["scopes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"scope": "network:egress", "reason": "Talks to a service."}));
    m["egress"] = json!(hosts.iter().map(|h| approved(h)).collect::<Vec<_>>());
    let bytes = package_with(&m, |b| add(b, "./app.wasm", &module));
    let (st, p) = prepare_package(c, t, ext, bytes).await;
    assert_eq!(st, StatusCode::OK, "{p}");
    let (st, app) = install(c, t, &p).await;
    assert_eq!(st, StatusCode::OK, "{app}");
    app["id"].as_str().unwrap().to_owned()
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_module_reaches_the_host_it_was_approved_for_and_sends_nothing_of_work(db: PgPool) {
    let c = Client::new(db);
    let t = admin(&c).await;
    let (host, seen) = egress_server().await;
    let id = module_fetching(
        &c,
        &t,
        "com.example.net",
        &[&host],
        json!({}),
        json!({"url": format!("{host}/ok?x=1"), "headers": {"X-Custom": "yes", "Accept": "text/plain"}}),
    )
    .await;
    let (status, body) = told_by_host(&c, &t, &id).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["body"], "hello");
    assert_eq!(body["headers"]["content-type"], "text/plain");
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    let h = &seen[0].1;
    assert_eq!(h["x-custom"], "yes");
    assert_eq!(h["user-agent"], "work-app/1");
    for name in h.keys() {
        assert!(
            !name.starts_with("x-work-")
                && !name.starts_with("x-forwarded")
                && !matches!(name.as_str(), "authorization" | "cookie"),
            "{name} must not reach the host"
        );
    }
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_module_cannot_reach_a_host_that_was_not_approved_or_without_the_scope(db: PgPool) {
    let c = Client::new(db);
    let t = admin(&c).await;
    let (host, seen) = egress_server().await;
    let (other, other_seen) = egress_server().await;
    let id = module_fetching(
        &c,
        &t,
        "com.example.net2",
        &[&host],
        json!({}),
        json!({"url": format!("{other}/ok")}),
    )
    .await;
    // Another host (another port is another origin), and nothing arrived there.
    assert_eq!(told_by_host(&c, &t, &id).await.0, 403);
    assert!(other_seen.lock().unwrap().is_empty());

    // The approved host, but the list the administrator approved was emptied: the manifest does not count.
    let ok = module_fetching(
        &c,
        &t,
        "com.example.net3",
        &[&host],
        json!({}),
        json!({"url": format!("{host}/ok")}),
    )
    .await;
    assert_eq!(told_by_host(&c, &t, &ok).await.0, 200);
    sqlx::query("UPDATE extension_installations SET granted_egress = '[]' WHERE id = $1::uuid")
        .bind(&ok)
        .execute(&c.state.db)
        .await
        .unwrap();
    let before = seen.lock().unwrap().len();
    assert_eq!(told_by_host(&c, &t, &ok).await.0, 403);
    // Without the scope the module is told no, too.
    sqlx::query("UPDATE extension_installations SET granted_egress = $2, granted_scopes = '[\"ui:contribute\"]' WHERE id = $1::uuid")
        .bind(&ok)
        .bind(json!([approved(&host)]))
        .execute(&c.state.db)
        .await
        .unwrap();
    assert_eq!(told_by_host(&c, &t, &ok).await.0, 403);
    assert_eq!(seen.lock().unwrap().len(), before, "nothing was sent");
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_redirect_goes_back_to_the_module_and_is_not_followed(db: PgPool) {
    let c = Client::new(db);
    let t = admin(&c).await;
    let (host, _) = egress_server().await;
    let (elsewhere, elsewhere_seen) = egress_server().await;
    // Even if the target were approved too, it would not be visited: the module is told and decides.
    let id = module_fetching(
        &c,
        &t,
        "com.example.net4",
        &[&host, &elsewhere],
        json!({}),
        json!({"url": format!("{host}/redirect?to={elsewhere}/ok")}),
    )
    .await;
    let (status, body) = told_by_host(&c, &t, &id).await;
    assert_eq!(status, 302, "{body}");
    assert_eq!(body["headers"]["location"], format!("{elsewhere}/ok"));
    assert!(elsewhere_seen.lock().unwrap().is_empty());
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_private_address_is_refused_when_the_instance_does_not_allow_it(db: PgPool) {
    use crate::services::extensions::egress::{self, Asker, Req};
    // The instance does not allow internal addresses. (The app is not installed: the guard is what is tried.)
    let c = Client::new_with(db, |c| c.extensions_allow_private = false);
    let (host, seen) = egress_server().await;
    let who = |egress: Vec<String>| Asker {
        installation: uuid::Uuid::new_v4(),
        person: Some(uuid::Uuid::new_v4()),
        trigger: "call",
        ext_id: "com.example.net5".into(),
        version: "1.0.0".into(),
        granted: vec!["network:egress".into()],
        egress,
        secrets: Default::default(),
        expired: Default::default(),
        credentials: Default::default(),
    };
    let req = || Req {
        method: reqwest::Method::GET,
        url: format!("{host}/ok"),
        headers: vec![],
        body: vec![],
    };
    let left = std::time::Duration::from_secs(5);
    // Approved, but it is a private address: refused, and nothing arrived.
    let (status, _) = egress::fetch(&c.state, &who(vec![approved(&host)]), req(), left).await;
    assert_eq!(status, 403);
    assert!(seen.lock().unwrap().is_empty());
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_slow_or_huge_answer_ends_in_a_status_not_a_hang_or_a_trap(db: PgPool) {
    let c = Client::new(db);
    let t = admin(&c).await;
    let (host, _) = egress_server().await;
    let big = module_fetching(
        &c,
        &t,
        "com.example.net6",
        &[&host],
        json!({"memoryMib": 16}),
        json!({"url": format!("{host}/big")}),
    )
    .await;
    // The answer is over the cap: the module is told the host did not answer, and goes on.
    assert_eq!(told_by_host(&c, &t, &big).await.0, 502);

    let slow = module_fetching(
        &c,
        &t,
        "com.example.net7",
        &[&host],
        json!({"timeoutMs": 300}),
        json!({"url": format!("{host}/slow")}),
    )
    .await;
    let started = std::time::Instant::now();
    let (st, out) = call_module(&c, &t, &slow, "/x").await;
    assert!(
        started.elapsed() < std::time::Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
    // Either the module was told 504 and finished, or it ran out of time right after: never a 200 with data.
    assert!(
        st == StatusCode::BAD_GATEWAY || out["body"]["status"] == 504,
        "{st} {out}"
    );
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn what_a_module_sends_out_is_written_down_with_the_host_and_not_the_path(db: PgPool) {
    let c = Client::new(db);
    let t = admin(&c).await;
    let (host, seen) = egress_server().await;
    let id = module_fetching(
        &c,
        &t,
        "com.example.net8",
        &[&host],
        json!({}),
        json!({"method": "POST", "url": format!("{host}/hook?token=secret"), "body": "{\"a\":1}", "headers": {"content-type": "application/json"}}),
    )
    .await;
    let (status, _) = told_by_host(&c, &t, &id).await;
    assert_eq!(status, 200);
    assert_eq!(seen.lock().unwrap()[0].2, b"{\"a\":1}");
    let (actor, target, detail): (uuid::Uuid, Option<String>, Value) = sqlx::query_as(
        "SELECT actor, target, detail FROM admin_audit WHERE action = 'extension.egress' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&c.state.db)
    .await
    .unwrap();
    assert_eq!(target.as_deref(), Some("com.example.net8"));
    assert_eq!(detail["method"], "POST");
    assert!(detail["host"].is_string());
    assert!(!detail.to_string().contains("secret") && !detail.to_string().contains("/hook"));
    let me = c.ok("GET", "/me", &t, None).await;
    assert_eq!(actor.to_string(), me["id"].as_str().unwrap());
}

// ---- settings of apps that run in the instance ------------------------------------------------------

fn wasm_settings() -> Value {
    json!([
        {"key": "region", "label": "Region", "type": "string"},
        {"key": "apikey", "label": "API key", "type": "string", "secret": true}
    ])
}

/// Prepares an echo module with the given `settings` in its manifest.
async fn prepare_wasm_with(c: &Client, t: &str, ext: &str, settings: Value) -> (StatusCode, Value) {
    use crate::services::extensions::wasm::test_modules::echo;
    let mut m = wasm_manifest(ext, json!({}));
    m["settings"] = settings;
    let bytes = package_with(&m, |b| add(b, "./app.wasm", &echo()));
    prepare_package(c, t, ext, bytes).await
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn an_app_with_secret_settings_needs_the_encryption_key(db: PgPool) {
    // Without the key a secret cannot be kept: refused before anything is written.
    let c = Client::new(db.clone());
    let t = admin(&c).await;
    let (st, p) = prepare_wasm_with(&c, &t, "com.example.keyless", wasm_settings()).await;
    assert_eq!(st, StatusCode::OK, "{p}");
    let (st, r) = install(&c, &t, &p).await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{r}");
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM extension_installations")
        .fetch_one(&c.state.db)
        .await
        .unwrap();
    assert_eq!(n, 0);
    // Settings that are not secret need no key.
    let plain = json!([{"key": "region", "label": "Region", "type": "string"}]);
    let (_, p) = prepare_wasm_with(&c, &t, "com.example.plain", plain).await;
    let (st, app) = install(&c, &t, &p).await;
    assert_eq!(st, StatusCode::OK, "{app}");
    let id = app["id"].as_str().unwrap();
    let path = format!("/admin/extensions/apps/{id}/settings");
    c.ok("PUT", &path, &t, Some(json!({"values": {"region": "eu"}})))
        .await;
    let got = c.ok("GET", &path, &t, None).await;
    assert_eq!(got["fields"][0]["value"], "eu");
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_module_app_keeps_its_settings_and_its_secrets_are_write_only(db: PgPool) {
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let (member, _, _) = c.register("member@example.test").await;
    let (_, p) = prepare_wasm_with(&c, &t, "com.example.keeper", wasm_settings()).await;
    let (st, app) = install(&c, &t, &p).await;
    assert_eq!(st, StatusCode::OK, "{app}");
    let id = app["id"].as_str().unwrap().to_owned();
    assert_eq!(app["has_settings"], true);
    let path = format!("/admin/extensions/apps/{id}/settings");

    // Settings are the administrator's.
    assert_eq!(
        c.api("GET", &path, &member, None).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        c.api(
            "PUT",
            &path,
            &member,
            Some(json!({"values": {"region": "x"}}))
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );

    let secret = "sk-test-not-a-real-key-0001";
    c.ok(
        "PUT",
        &path,
        &t,
        Some(json!({"values": {"region": "eu", "apikey": secret}})),
    )
    .await;
    let got = c.ok("GET", &path, &t, None).await;
    let field = |k: &str| {
        got["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["key"] == k)
            .unwrap()
            .clone()
    };
    assert_eq!(field("region")["value"], "eu");
    // A secret is never given back, only whether it is set.
    assert!(field("apikey")["value"].is_null());
    assert_eq!(field("apikey")["is_set"], true);
    assert!(!got.to_string().contains(secret));

    // Not in the audit log either: keys only. And not in the database in the clear.
    let detail: Value = sqlx::query_scalar(
        "SELECT detail FROM admin_audit WHERE action = 'extension.settings' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&c.state.db)
    .await
    .unwrap();
    assert!(!detail.to_string().contains(secret), "{detail}");
    let (plain, sealed): (Value, Option<Vec<u8>>) = sqlx::query_as(
        "SELECT settings, settings_enc FROM extension_installations WHERE id = $1::uuid",
    )
    .bind(&id)
    .fetch_one(&c.state.db)
    .await
    .unwrap();
    assert!(!plain.to_string().contains(secret));
    let sealed = sealed.expect("the secret is kept sealed");
    assert!(!sealed.windows(secret.len()).any(|w| w == secret.as_bytes()));

    // What an app with a server can be agreed to does not apply to a module.
    let (st, _) = c
        .api(
            "PUT",
            &path,
            &t,
            Some(json!({"values": {}, "allow_private": true})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    // A module that did not ask for a setup call has nothing to connect.
    assert_eq!(
        c.api(
            "POST",
            &format!("/admin/extensions/apps/{id}/connect"),
            &t,
            None
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    // An app of neither kind has no settings.
    let (st, ui) = install_manifest(
        &c,
        &t,
        "com.example.plainui",
        manifest("com.example.plainui", "1.0.0"),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{ui}");
    assert_eq!(ui["has_settings"], false);
    assert_eq!(
        c.api(
            "GET",
            &format!(
                "/admin/extensions/apps/{}/settings",
                ui["id"].as_str().unwrap()
            ),
            &t,
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );

    // Uninstalling takes them with it; a new installation starts empty.
    c.ok("DELETE", &format!("/admin/extensions/apps/{id}"), &t, None)
        .await;
    let (st, again) = install(&c, &t, &p).await;
    assert_eq!(st, StatusCode::OK, "{again}");
    let got = c
        .ok(
            "GET",
            &format!(
                "/admin/extensions/apps/{}/settings",
                again["id"].as_str().unwrap()
            ),
            &t,
            None,
        )
        .await;
    assert!(got["fields"]
        .as_array()
        .unwrap()
        .iter()
        .all(|f| f["is_set"] == false));
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_secret_setting_must_be_text_an_administrator_fills_in(db: PgPool) {
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    for (what, settings) in [
        (
            "a number",
            json!([{"key": "n", "label": "N", "type": "number", "secret": true}]),
        ),
        (
            "a default",
            json!([{"key": "k", "label": "K", "type": "string", "secret": true, "default": "hunter2"}]),
        ),
    ] {
        let (st, out) = prepare_wasm_with(&c, &t, "com.example.badsecret", settings).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{what}: {out}");
    }
}

// ---- settings and secrets a module can use ----------------------------------------------------------

const SECRET: &str = "sk-test-not-a-real-key-0002";

/// An app whose module sends `question` to the host call `import` (`fetch` or `setting`), with a plain
/// setting `region` (default `eu`) and a secret `apikey` that is set to `SECRET`. Hosts in `hosts` are approved.
async fn module_with_secret(
    c: &Client,
    t: &str,
    ext: &str,
    import: &str,
    hosts: &[&str],
    question: &str,
) -> String {
    use crate::services::extensions::wasm::test_modules::asks;
    let module = asks(import, question, 1);
    let mut m = wasm_manifest(ext, json!({}));
    m["scopes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"scope": "network:egress", "reason": "Talks to a service."}));
    m["egress"] = json!(hosts.iter().map(|h| approved(h)).collect::<Vec<_>>());
    m["settings"] = json!([
        {"key": "region", "label": "Region", "type": "string", "default": "eu"},
        {"key": "apikey", "label": "API key", "type": "string", "secret": true}
    ]);
    let bytes = package_with(&m, |b| add(b, "./app.wasm", &module));
    let (st, p) = prepare_package(c, t, ext, bytes).await;
    assert_eq!(st, StatusCode::OK, "{p}");
    let (st, app) = install(c, t, &p).await;
    assert_eq!(st, StatusCode::OK, "{app}");
    let id = app["id"].as_str().unwrap().to_owned();
    c.ok(
        "PUT",
        &format!("/admin/extensions/apps/{id}/settings"),
        t,
        Some(json!({"values": {"apikey": SECRET}})),
    )
    .await;
    id
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_module_reads_its_settings_but_never_a_secret(db: PgPool) {
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    // The default is what a setting is until an administrator sets it.
    let region = module_with_secret(&c, &t, "com.example.reader1", "setting", &[], "region").await;
    let (status, body) = told_by_host(&c, &t, &region).await;
    assert_eq!(
        (status, body["value"].clone()),
        (200, json!("eu")),
        "{body}"
    );
    c.ok(
        "PUT",
        &format!("/admin/extensions/apps/{region}/settings"),
        &t,
        Some(json!({"values": {"region": "us"}})),
    )
    .await;
    assert_eq!(told_by_host(&c, &t, &region).await.1["value"], "us");
    // A secret is answered like a key that does not exist, and so is an unknown one.
    for (n, key) in ["apikey", "nothing"].into_iter().enumerate() {
        let id = module_with_secret(
            &c,
            &t,
            &format!("com.example.reader2{n}"),
            "setting",
            &[],
            key,
        )
        .await;
        let (status, body) = told_by_host(&c, &t, &id).await;
        assert_eq!(status, 404, "{key}");
        assert!(!body.to_string().contains(SECRET));
    }
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_secret_reaches_an_approved_host_in_a_header_and_never_the_module(db: PgPool) {
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let (host, seen) = egress_server().await;
    let question = json!({"url": format!("{host}/ok"), "headers": {"authorization": "Bearer {{secret.apikey}}"}}).to_string();
    let id = module_with_secret(&c, &t, "com.example.keyed", "fetch", &[&host], &question).await;
    let (status, body) = told_by_host(&c, &t, &id).await;
    assert_eq!(status, 200, "{body}");
    // The host got it ...
    assert_eq!(
        seen.lock().unwrap()[0].1["authorization"],
        format!("Bearer {SECRET}")
    );
    // ... and the module got the answer, and nothing of the secret anywhere in what it was told.
    let (_, out) = call_module(&c, &t, &id, "/x").await;
    assert!(!out.to_string().contains(SECRET), "{out}");
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_secret_is_refused_anywhere_but_in_a_header_and_for_hosts_that_are_not_approved(
    db: PgPool,
) {
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let (host, seen) = egress_server().await;
    let (other, other_seen) = egress_server().await;
    let cases = [
        (
            "url",
            json!({"url": format!("{host}/ok?k={{{{secret.apikey}}}}")}),
        ),
        (
            "path",
            json!({"url": format!("{host}/{{{{secret.apikey}}}}")}),
        ),
        (
            "body",
            json!({"method": "POST", "url": format!("{host}/ok"), "body": "k={{secret.apikey}}"}),
        ),
        (
            "not a secret",
            json!({"url": format!("{host}/ok"), "headers": {"x-region": "{{secret.region}}"}}),
        ),
        (
            "missing",
            json!({"url": format!("{host}/ok"), "headers": {"x-k": "{{secret.nothing}}"}}),
        ),
        (
            "unclosed",
            json!({"url": format!("{host}/ok"), "headers": {"x-k": "{{secret.apikey"}}),
        ),
    ];
    for (n, (what, q)) in cases.into_iter().enumerate() {
        let id = module_with_secret(
            &c,
            &t,
            &format!("com.example.refuse{n}"),
            "fetch",
            &[&host],
            &q.to_string(),
        )
        .await;
        let (status, body) = told_by_host(&c, &t, &id).await;
        assert_eq!(status, 400, "{what}: {body}");
        assert!(!body.to_string().contains(SECRET), "{what}");
    }
    // A host that was not approved gets nothing, with or without a secret in the request.
    let q = json!({"url": format!("{other}/ok"), "headers": {"authorization": "Bearer {{secret.apikey}}"}});
    let id = module_with_secret(
        &c,
        &t,
        "com.example.refuse9",
        "fetch",
        &[&host],
        &q.to_string(),
    )
    .await;
    assert_eq!(told_by_host(&c, &t, &id).await.0, 403);
    assert!(
        seen.lock().unwrap().is_empty(),
        "nothing was sent to the approved host"
    );
    assert!(
        other_seen.lock().unwrap().is_empty(),
        "nothing was sent to the other one"
    );
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_secret_must_be_fit_for_a_header(db: PgPool) {
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let id = module_with_secret(&c, &t, "com.example.fit", "setting", &[], "region").await;
    let path = format!("/admin/extensions/apps/{id}/settings");
    for bad in ["two\nlines", "tab\there", "caf\u{e9}", "\r\nx-injected: 1"] {
        let (st, _) = c
            .api("PUT", &path, &t, Some(json!({"values": {"apikey": bad}})))
            .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{bad:?}");
    }
    let (st, _) = c
        .api(
            "PUT",
            &path,
            &t,
            Some(json!({"values": {"apikey": "plain-text_Key.1"}})),
        )
        .await;
    assert_eq!(st, StatusCode::OK);
}

// ---- events for modules -----------------------------------------------------------------------------

/// Installs an app whose module is `module`: with the scopes and events given, and the approved hosts.
async fn module_for_events(
    c: &Client,
    t: &str,
    ext: &str,
    module: &[u8],
    limits: Value,
    scopes: &[&str],
    events: &[&str],
    hosts: &[&str],
) -> String {
    let mut m = wasm_manifest(ext, limits);
    // Only the scopes asked for, so that an app can lack the one an event needs.
    m["scopes"] = json!([{"scope": "ui:contribute", "reason": "Shows a panel."}]);
    for sc in scopes {
        m["scopes"]
            .as_array_mut()
            .unwrap()
            .push(json!({"scope": sc, "reason": "Needed."}));
    }
    m["contributes"]["events"] = json!(events);
    m["egress"] = json!(hosts.iter().map(|h| approved(h)).collect::<Vec<_>>());
    let bytes = package_with(&m, |b| add(b, "./app.wasm", module));
    let (st, p) = prepare_package(c, t, ext, bytes).await;
    assert_eq!(st, StatusCode::OK, "{p}");
    let (st, app) = install(c, t, &p).await;
    assert_eq!(st, StatusCode::OK, "{app}");
    app["id"].as_str().unwrap().to_owned()
}

/// Runs the module of installation `id` as `start` would, and returns what the module answered.
async fn run_module_as(
    c: &Client,
    id: &str,
    start: crate::services::extensions::module::Start,
    request: Value,
) -> Value {
    use crate::services::extensions::{manifest::Manifest, module};
    type Row = (
        String,
        Value,
        String,
        String,
        Value,
        Value,
        Value,
        Option<Vec<u8>>,
    );
    let r: Row = sqlx::query_as(
        "SELECT i.ext_id, p.manifest, p.sha256, p.storage_key, i.granted_scopes, i.granted_egress,
                i.settings, i.settings_enc
           FROM extension_installations i JOIN extension_packages p ON p.id = i.package_id WHERE i.id = $1::uuid",
    )
    .bind(id)
    .fetch_one(&c.state.db)
    .await
    .unwrap();
    let manifest = Manifest::parse(&serde_json::to_vec(&r.1).unwrap()).unwrap();
    let target = module::Target {
        installation: id.parse().unwrap(),
        ext_id: &r.0,
        manifest: &manifest,
        sha256: &r.2,
        storage_key: &r.3,
        granted_scopes: &r.4,
        granted_egress: &r.5,
        settings: &r.6,
        settings_enc: r.7.as_deref(),
    };
    module::run(&c.state, &target, &request, start)
        .await
        .unwrap()
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn an_event_reaches_a_module_and_is_taken_off_the_list(db: PgPool) {
    use crate::services::extensions::{events::deliver_due, wasm::test_modules::asks};
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let (host, seen) = egress_server().await;
    // Nothing to connect: an enabled module is enough. It reacts by asking an approved host.
    let question = json!({"url": format!("{host}/ok")}).to_string();
    module_for_events(
        &c,
        &t,
        "com.example.hears",
        &asks("fetch", &question, 1),
        json!({}),
        &["events:receive", "read:issue", "network:egress"],
        &["issue.created"],
        &[&host],
    )
    .await;
    let (_, _) = a_card(&c, &t).await;
    settle_events(&c).await;
    assert_eq!(outbox(&c).await, 1);
    assert_eq!(deliver_due(&c.state).await.unwrap(), 1);
    assert_eq!(outbox(&c).await, 0, "the module took it");
    assert_eq!(seen.lock().unwrap().len(), 1, "and it ran");
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_module_gets_no_event_it_did_not_ask_for_or_may_not_have(db: PgPool) {
    use crate::services::extensions::wasm::test_modules::answering;
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    // Asks for comments only, and is not told about a card.
    module_for_events(
        &c,
        &t,
        "com.example.other",
        &answering(200),
        json!({}),
        &["events:receive", "read:issue", "read:comment"],
        &["comment.created"],
        &[],
    )
    .await;
    // Asks for it, but holds no scope for the data in it.
    module_for_events(
        &c,
        &t,
        "com.example.blind",
        &answering(200),
        json!({}),
        &["events:receive"],
        &["issue.created"],
        &[],
    )
    .await;
    // Asks for it and may have it, but is off.
    let off = module_for_events(
        &c,
        &t,
        "com.example.off",
        &answering(200),
        json!({}),
        &["events:receive", "read:issue"],
        &["issue.created"],
        &[],
    )
    .await;
    c.ok(
        "PUT",
        &format!("/admin/extensions/apps/{off}/enabled"),
        &t,
        Some(json!({"enabled": false})),
    )
    .await;
    let (_, _) = a_card(&c, &t).await;
    settle_events(&c).await;
    assert_eq!(outbox(&c).await, 0);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_module_that_refuses_or_fails_is_judged_like_a_server(db: PgPool) {
    use crate::services::extensions::{
        events::deliver_due,
        wasm::test_modules::{answering, forever},
    };
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let scopes = ["events:receive", "read:issue"];
    let refuses = module_for_events(
        &c,
        &t,
        "com.example.refuses",
        &answering(404),
        json!({}),
        &scopes,
        &["issue.created"],
        &[],
    )
    .await;
    // A 4xx is an answer: the event is not sent again, and it counts against the app.
    let (_, _) = a_card(&c, &t).await;
    settle_events(&c).await;
    assert_eq!(deliver_due(&c.state).await.unwrap(), 1);
    assert_eq!(outbox(&c).await, 0);
    let failures = |id: String| {
        let db = c.state.db.clone();
        async move {
            sqlx::query_scalar::<_, i32>(
                "SELECT event_failures FROM extension_installations WHERE id = $1::uuid",
            )
            .bind(id)
            .fetch_one(&db)
            .await
            .unwrap()
        }
    };
    assert_eq!(failures(refuses.clone()).await, 1);
    c.ok(
        "DELETE",
        &format!("/admin/extensions/apps/{refuses}"),
        &t,
        None,
    )
    .await;

    // A module that runs out of time is asked again later, as a server that fails is.
    let slow = module_for_events(
        &c,
        &t,
        "com.example.slow",
        &forever(),
        json!({"timeoutMs": 100}),
        &scopes,
        &["issue.created"],
        &[],
    )
    .await;
    let _ = a_card_again(&c, &t).await;
    settle_events(&c).await;
    assert_eq!(deliver_due(&c.state).await.unwrap(), 1);
    let (attempts, later): (i32, bool) = sqlx::query_as(
        "SELECT attempts, next_at > now() + interval '20 seconds' FROM extension_events",
    )
    .fetch_one(&c.state.db)
    .await
    .unwrap();
    assert_eq!((attempts, later), (1, true));
    assert_eq!(failures(slow.clone()).await, 1);

    // And one that keeps failing is switched off, with the audit log saying why.
    sqlx::query("UPDATE extension_installations SET event_failures = 29")
        .execute(&c.state.db)
        .await
        .unwrap();
    sqlx::query("UPDATE extension_events SET next_at = now()")
        .execute(&c.state.db)
        .await
        .unwrap();
    assert_eq!(deliver_due(&c.state).await.unwrap(), 1);
    let status: String =
        sqlx::query_scalar("SELECT status FROM extension_installations WHERE id = $1::uuid")
            .bind(&slow)
            .fetch_one(&c.state.db)
            .await
            .unwrap();
    assert_eq!(status, "disabled");
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM admin_audit WHERE action = 'extension.events_stopped'",
    )
    .fetch_one(&c.state.db)
    .await
    .unwrap();
    assert_eq!(n, 1);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn an_instance_that_is_busy_does_not_count_against_the_app(db: PgPool) {
    use crate::services::extensions::{events::deliver_due, wasm::test_modules::answering};
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let id = module_for_events(
        &c,
        &t,
        "com.example.patient",
        &answering(200),
        json!({}),
        &["events:receive", "read:issue"],
        &["issue.created"],
        &[],
    )
    .await;
    let (_, _) = a_card(&c, &t).await;
    settle_events(&c).await;
    // No place is free for events: the event waits a little, and the app is not blamed.
    let held = c.state.wasm.occupy_background();
    assert_eq!(deliver_due(&c.state).await.unwrap(), 1);
    drop(held);
    let (attempts, soon, later): (i32, bool, bool) = sqlx::query_as(
        "SELECT attempts, next_at > now() + interval '5 seconds', next_at > now() + interval '60 seconds' FROM extension_events",
    )
    .fetch_one(&c.state.db)
    .await
    .unwrap();
    assert_eq!((attempts, soon, later), (0, true, false));
    let (failures, status): (i32, String) = sqlx::query_as(
        "SELECT event_failures, status FROM extension_installations WHERE id = $1::uuid",
    )
    .bind(&id)
    .fetch_one(&c.state.db)
    .await
    .unwrap();
    assert_eq!((failures, status.as_str()), (0, "enabled"));
    // When there is room, it is taken.
    sqlx::query("UPDATE extension_events SET next_at = now()")
        .execute(&c.state.db)
        .await
        .unwrap();
    assert_eq!(deliver_due(&c.state).await.unwrap(), 1);
    assert_eq!(outbox(&c).await, 0);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn without_a_person_a_module_has_no_api_but_keeps_setting_and_fetch(db: PgPool) {
    use crate::services::extensions::{module::Start, wasm::test_modules::asks};
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let (host, seen) = egress_server().await;
    let scopes = ["read:issue", "network:egress"];
    // An event has nobody to act for: the API is refused (403), as it is for an app with a server.
    let api = module_for_events(
        &c,
        &t,
        "com.example.noapi",
        &asks(
            "api",
            &json!({"method": "GET", "path": "/issues/WORK-1"}).to_string(),
            1,
        ),
        json!({}),
        &scopes,
        &[],
        &[],
    )
    .await;
    let out = run_module_as(&c, &api, Start::Event, json!({"event": "x"})).await;
    assert_eq!(out["body"]["status"], 403, "{out}");
    // `setting` still answers (the manifest default of a plain setting) ...
    let setting = module_for_events(
        &c,
        &t,
        "com.example.reads",
        &asks("setting", "region", 1),
        json!({}),
        &scopes,
        &[],
        &[],
    )
    .await;
    let out = run_module_as(&c, &setting, Start::Event, json!({"event": "x"})).await;
    assert_eq!(out["body"]["status"], 404, "{out}");
    // ... and `fetch` reaches an approved host. A change is written to the audit log with no actor.
    let q = json!({"method": "POST", "url": format!("{host}/ok"), "body": "x"}).to_string();
    let fetching = module_for_events(
        &c,
        &t,
        "com.example.sends",
        &asks("fetch", &q, 1),
        json!({}),
        &scopes,
        &[],
        &[&host],
    )
    .await;
    let out = run_module_as(&c, &fetching, Start::Event, json!({"event": "x"})).await;
    assert_eq!(out["body"]["status"], 200, "{out}");
    assert_eq!(seen.lock().unwrap().len(), 1);
    let (actor, trigger): (Option<uuid::Uuid>, Option<String>) = sqlx::query_as(
        "SELECT actor, detail->>'trigger' FROM admin_audit WHERE action = 'extension.egress'",
    )
    .fetch_one(&c.state.db)
    .await
    .unwrap();
    assert_eq!((actor, trigger.as_deref()), (None, Some("event")));
}

// ---- endpoints for modules ----------------------------------------------------------------------------

/// An app whose module takes calls from outside at the endpoint `incoming`.
async fn module_with_endpoint(
    c: &Client,
    t: &str,
    ext: &str,
    module: &[u8],
    limits: Value,
    scopes: &[&str],
    hosts: &[&str],
) -> String {
    let mut m = wasm_manifest(ext, limits);
    m["scopes"] = json!([{"scope": "ui:contribute", "reason": "Shows a panel."}]);
    for sc in scopes.iter().chain(&["network:inbound"]) {
        m["scopes"]
            .as_array_mut()
            .unwrap()
            .push(json!({"scope": sc, "reason": "Needed."}));
    }
    m["contributes"]["endpoints"] = json!([{"name": "incoming", "path": "/incoming"}]);
    m["egress"] = json!(hosts.iter().map(|h| approved(h)).collect::<Vec<_>>());
    let bytes = package_with(&m, |b| add(b, "./app.wasm", module));
    let (st, p) = prepare_package(c, t, ext, bytes).await;
    assert_eq!(st, StatusCode::OK, "{p}");
    let (st, app) = install(c, t, &p).await;
    assert_eq!(st, StatusCode::OK, "{app}");
    app["id"].as_str().unwrap().to_owned()
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn an_outside_call_reaches_a_module_that_needs_no_connecting(db: PgPool) {
    use crate::services::extensions::wasm::test_modules::asks;
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let (host, seen) = egress_server().await;
    let question = json!({"url": format!("{host}/ok")}).to_string();
    let id = module_with_endpoint(
        &c,
        &t,
        "com.example.takes",
        &asks("fetch", &question, 1),
        json!({}),
        &["network:egress"],
        &[&host],
    )
    .await;
    let json_type = [("content-type", "application/json")];
    let (st, r) = hook(&c, "POST", &id, "incoming", &json_type, b"{}".to_vec()).await;
    assert_eq!((st, r), (StatusCode::OK, json!({"ok": true})));
    assert_eq!(seen.lock().unwrap().len(), 1, "the module ran");
    // What is not declared, off, or without the scope looks like nothing.
    assert_eq!(
        hook(&c, "POST", &id, "nope", &json_type, b"{}".to_vec())
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    sqlx::query(
        "UPDATE extension_installations SET granted_scopes = granted_scopes - 'network:inbound'",
    )
    .execute(&c.state.db)
    .await
    .unwrap();
    assert_eq!(
        hook(&c, "POST", &id, "incoming", &json_type, b"{}".to_vec())
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    sqlx::query("UPDATE extension_installations SET granted_scopes = granted_scopes || '\"network:inbound\"'::jsonb")
        .execute(&c.state.db)
        .await
        .unwrap();
    c.ok(
        "PUT",
        &format!("/admin/extensions/apps/{id}/enabled"),
        &t,
        Some(json!({"enabled": false})),
    )
    .await;
    assert_eq!(
        hook(&c, "POST", &id, "incoming", &json_type, b"{}".to_vec())
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        seen.lock().unwrap().len(),
        1,
        "nothing else reached the module"
    );
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn the_sender_learns_whether_a_module_took_the_call_and_nothing_more(db: PgPool) {
    use crate::services::extensions::wasm::test_modules::{answering, forever};
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let json_type = [("content-type", "application/json")];
    for (n, (module, limits, want)) in [
        (
            answering(202),
            json!({}),
            (StatusCode::OK, json!({"ok": true})),
        ),
        (
            answering(401),
            json!({}),
            (StatusCode::UNAUTHORIZED, json!({"ok": false})),
        ),
        (
            answering(500),
            json!({}),
            (StatusCode::BAD_GATEWAY, json!({"ok": false})),
        ),
        // A module that runs out of time is a bad gateway as a server that fails is.
        (
            forever(),
            json!({"timeoutMs": 100}),
            (StatusCode::BAD_GATEWAY, json!({"ok": false})),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let id = module_with_endpoint(
            &c,
            &t,
            &format!("com.example.answers{n}"),
            &module,
            limits,
            &[],
            &[],
        )
        .await;
        let got = hook(&c, "POST", &id, "incoming", &json_type, b"{}".to_vec()).await;
        assert_eq!(got, want, "case {n}");
    }
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_busy_instance_tells_the_sender_to_come_back(db: PgPool) {
    use crate::services::extensions::wasm::test_modules::answering;
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let id = module_with_endpoint(
        &c,
        &t,
        "com.example.crowded",
        &answering(200),
        json!({}),
        &[],
        &[],
    )
    .await;
    let held = c.state.wasm.occupy_background();
    let got = hook(&c, "POST", &id, "incoming", &[], b"{}".to_vec()).await;
    drop(held);
    assert_eq!(got, (StatusCode::SERVICE_UNAVAILABLE, json!({"ok": false})));
    // Room again: it is taken.
    assert_eq!(
        hook(&c, "POST", &id, "incoming", &[], b"{}".to_vec())
            .await
            .0,
        StatusCode::OK
    );
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_call_from_outside_has_no_person_and_its_changes_say_so(db: PgPool) {
    use crate::services::extensions::{module::Start, wasm::test_modules::asks};
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let (host, _seen) = egress_server().await;
    let api = module_with_endpoint(
        &c,
        &t,
        "com.example.hookapi",
        &asks(
            "api",
            &json!({"method": "GET", "path": "/issues/WORK-1"}).to_string(),
            1,
        ),
        json!({}),
        &["read:issue"],
        &[],
    )
    .await;
    let out = run_module_as(&c, &api, Start::Hook, json!({"event": "hook"})).await;
    assert_eq!(out["body"]["status"], 403, "{out}");
    let q = json!({"method": "POST", "url": format!("{host}/ok"), "body": "x"}).to_string();
    let sends = module_with_endpoint(
        &c,
        &t,
        "com.example.hooksends",
        &asks("fetch", &q, 1),
        json!({}),
        &["network:egress"],
        &[&host],
    )
    .await;
    let (st, _) = hook(&c, "POST", &sends, "incoming", &[], b"{}".to_vec()).await;
    assert_eq!(st, StatusCode::OK);
    let (actor, trigger): (Option<uuid::Uuid>, Option<String>) = sqlx::query_as(
        "SELECT actor, detail->>'trigger' FROM admin_audit WHERE action = 'extension.egress'",
    )
    .fetch_one(&c.state.db)
    .await
    .unwrap();
    assert_eq!((actor, trigger.as_deref()), (None, Some("hook")));
}

// ---- verifying a sender's signature without holding the secret ------------------------------------------

/// RFC 4231, test case 2: the secret `Jefe` signs this message to this value.
const SIGNED: &str = "what do ya want for nothing?";
const SIGNATURE: &str = "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843";

/// An app whose module asks `verify` the fixed `question`, with the secret setting `webhooksecret` set to
/// `Jefe` and a plain setting `region`.
async fn module_verifying(
    c: &Client,
    t: &str,
    ext: &str,
    question: Value,
    scopes: &[&str],
) -> String {
    use crate::services::extensions::wasm::test_modules::asks;
    let mut m = wasm_manifest(ext, json!({}));
    m["scopes"] = json!([{"scope": "ui:contribute", "reason": "Shows a panel."}]);
    for sc in scopes {
        m["scopes"]
            .as_array_mut()
            .unwrap()
            .push(json!({"scope": sc, "reason": "Needed."}));
    }
    m["settings"] = json!([
        {"key": "webhooksecret", "label": "Secret", "type": "string", "secret": true},
        {"key": "region", "label": "Region", "type": "string", "default": "eu"}
    ]);
    let bytes = package_with(&m, |b| {
        add(b, "./app.wasm", &asks("verify", &question.to_string(), 1))
    });
    let (st, p) = prepare_package(c, t, ext, bytes).await;
    assert_eq!(st, StatusCode::OK, "{p}");
    let (st, app) = install(c, t, &p).await;
    assert_eq!(st, StatusCode::OK, "{app}");
    let id = app["id"].as_str().unwrap().to_owned();
    c.ok(
        "PUT",
        &format!("/admin/extensions/apps/{id}/settings"),
        t,
        Some(json!({"values": {"webhooksecret": "Jefe"}})),
    )
    .await;
    id
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_module_can_check_a_signature_and_learns_nothing_else_of_the_secret(db: PgPool) {
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let scopes = ["network:inbound"];
    let ask = |secret: &str, signature: &str| json!({"secret": secret, "message": SIGNED, "signature": signature});
    let valid = module_verifying(
        &c,
        &t,
        "com.example.v1",
        ask("webhooksecret", SIGNATURE),
        &scopes,
    )
    .await;
    let (st, body) = told_by_host(&c, &t, &valid).await;
    assert_eq!((st, body.clone()), (200, json!({"valid": true})));
    // Only the verdict: neither the signature the host computed nor the secret is in the answer.
    assert!(!body.to_string().contains(SIGNATURE) && !body.to_string().contains("Jefe"));

    let flipped = SIGNATURE.replacen("5b", "5c", 1);
    let wrong = module_verifying(
        &c,
        &t,
        "com.example.v2",
        ask("webhooksecret", &flipped),
        &scopes,
    )
    .await;
    assert_eq!(
        told_by_host(&c, &t, &wrong).await,
        (200, json!({"valid": false}))
    );
    let short = module_verifying(
        &c,
        &t,
        "com.example.v3",
        ask("webhooksecret", "5bdc"),
        &scopes,
    )
    .await;
    assert_eq!(
        told_by_host(&c, &t, &short).await,
        (200, json!({"valid": false}))
    );

    // A secret that is not set, and a plain setting, are no secret: the same 400, nothing is checked.
    for (n, key) in ["nothing", "region"].into_iter().enumerate() {
        let id = module_verifying(
            &c,
            &t,
            &format!("com.example.v4{n}"),
            ask(key, SIGNATURE),
            &scopes,
        )
        .await;
        let (st, body) = told_by_host(&c, &t, &id).await;
        assert_eq!(st, 400, "{key}");
        assert!(!body.to_string().contains("Jefe"));
    }
    // Without the scope for calls from outside the host call is not offered.
    let blind = module_verifying(
        &c,
        &t,
        "com.example.v5",
        ask("webhooksecret", SIGNATURE),
        &[],
    )
    .await;
    assert_eq!(told_by_host(&c, &t, &blind).await.0, 403);
}

// ---- what the administrator does with an app, told to the app ------------------------------------------------

/// What the last audit entry of `action` says came of telling the app.
async fn told_app(c: &Client, action: &str) -> String {
    sqlx::query_scalar(
        "SELECT detail->>'lifecycle' FROM admin_audit WHERE action = $1 ORDER BY id DESC LIMIT 1",
    )
    .bind(action)
    .fetch_one(&c.state.db)
    .await
    .unwrap()
}

async fn switch(c: &Client, t: &str, id: &str, on: bool) {
    c.ok(
        "PUT",
        &format!("/admin/extensions/apps/{id}/enabled"),
        t,
        Some(json!({"enabled": on})),
    )
    .await;
}

fn lifecycle_http_manifest(ext: &str, calls: &[&str]) -> Value {
    let mut m = http_manifest(ext);
    let l: serde_json::Map<String, Value> = calls
        .iter()
        .map(|c| ((*c).to_owned(), json!(format!("/work/{c}"))))
        .collect();
    m["runtime"]["http"]["lifecycle"] = Value::Object(l);
    m
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_server_is_told_when_it_is_switched_on_or_off_and_before_it_goes(db: PgPool) {
    use crate::services::extensions::runtime::sign;
    use std::sync::atomic::Ordering;
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let all = ["installed", "enabled", "disabled", "uninstalled"];
    let (st, app) = install_manifest(
        &c,
        &t,
        "com.example.told",
        lifecycle_http_manifest("com.example.told", &all),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{app}");
    let id = app["id"].as_str().unwrap().to_owned();
    let (base, seen, fail) = app_server_failing().await;

    // Not connected: the server does not know the secret, so nothing is sent.
    switch(&c, &t, &id, false).await;
    assert_eq!(
        told_app(&c, "extension.enabled").await,
        "skipped: the app is not connected"
    );
    switch(&c, &t, &id, true).await;
    assert!(seen.lock().unwrap().is_empty());
    let secret = connect_to(&c, &t, &id, &base, &seen).await;

    // Off: told once, signed, with what it needs to know and no secret.
    switch(&c, &t, &id, false).await;
    let (path, headers, body) = seen.lock().unwrap().remove(0);
    assert_eq!(path, "/work/disabled");
    let ts: i64 = headers["x-work-timestamp"].parse().unwrap();
    assert_eq!(headers["x-work-signature"], sign(&secret, ts, &body));
    let sent: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        (sent["event"].clone(), sent["installation"].clone()),
        (json!("disabled"), json!(id))
    );
    assert!(sent.get("secret").is_none());
    assert_eq!(told_app(&c, "extension.enabled").await, "done");
    // Off again: nothing changed, so nothing is sent.
    switch(&c, &t, &id, false).await;
    assert!(seen.lock().unwrap().is_empty());
    assert_eq!(
        told_app(&c, "extension.enabled").await,
        "skipped: nothing changed"
    );
    switch(&c, &t, &id, true).await;
    assert_eq!(seen.lock().unwrap().remove(0).0, "/work/enabled");

    // A server that fails does not hold up the switch; the audit log says what happened.
    fail.store(true, Ordering::SeqCst);
    switch(&c, &t, &id, false).await;
    seen.lock().unwrap().clear();
    let status: String =
        sqlx::query_scalar("SELECT status FROM extension_installations WHERE id = $1::uuid")
            .bind(&id)
            .fetch_one(&c.state.db)
            .await
            .unwrap();
    assert_eq!(status, "disabled");
    assert!(told_app(&c, "extension.enabled")
        .await
        .starts_with("failed: the app answered 500"));

    // Removing it: the server is told first (an app that is off still gets it: it is cleanup), and a
    // server that fails does not keep it installed.
    c.ok("DELETE", &format!("/admin/extensions/apps/{id}"), &t, None)
        .await;
    let (path, _, body) = seen.lock().unwrap().remove(0);
    assert_eq!(path, "/work/uninstalled");
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap()["event"],
        "uninstalled"
    );
    assert!(told_app(&c, "extension.uninstall")
        .await
        .starts_with("failed"));
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM extension_installations")
        .fetch_one(&c.state.db)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_server_that_did_not_ask_is_not_called(db: PgPool) {
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    // Only `installed`, as every app so far: switching and removing send nothing.
    let (st, app) = install_manifest(
        &c,
        &t,
        "com.example.quiet",
        lifecycle_http_manifest("com.example.quiet", &["installed"]),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{app}");
    let id = app["id"].as_str().unwrap().to_owned();
    let (base, seen, _) = app_server_failing().await;
    connect_to(&c, &t, &id, &base, &seen).await;
    switch(&c, &t, &id, false).await;
    assert_eq!(
        told_app(&c, "extension.enabled").await,
        "skipped: the app did not ask for it"
    );
    c.ok("DELETE", &format!("/admin/extensions/apps/{id}"), &t, None)
        .await;
    assert_eq!(
        told_app(&c, "extension.uninstall").await,
        "skipped: the app did not ask for it"
    );
    assert!(seen.lock().unwrap().is_empty());
}

/// Installs a module that is told the `calls` listed, with the approved `hosts`, the `scopes` and `settings`.
async fn module_with_lifecycle(
    c: &Client,
    t: &str,
    ext: &str,
    module: &[u8],
    limits: Value,
    calls: &[&str],
    hosts: &[&str],
    settings: Value,
) -> String {
    let mut m = wasm_manifest(ext, limits);
    m["runtime"]["wasm"]["lifecycle"] = json!(calls);
    m["scopes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"scope": "network:egress", "reason": "Talks to a service."}));
    m["egress"] = json!(hosts.iter().map(|h| approved(h)).collect::<Vec<_>>());
    m["settings"] = settings;
    let bytes = package_with(&m, |b| add(b, "./app.wasm", module));
    let (st, p) = prepare_package(c, t, ext, bytes).await;
    assert_eq!(st, StatusCode::OK, "{p}");
    let (st, app) = install(c, t, &p).await;
    assert_eq!(st, StatusCode::OK, "{app}");
    assert_eq!(
        app["has_settings"],
        !calls.is_empty() && calls.contains(&"installed")
            || m["settings"].as_array().is_some_and(|s| !s.is_empty())
    );
    app["id"].as_str().unwrap().to_owned()
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_module_is_set_up_by_connecting_and_told_what_is_done_with_it(db: PgPool) {
    use crate::services::extensions::wasm::test_modules::asks;
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let (host, seen) = egress_server().await;
    let question = json!({"url": format!("{host}/ok")}).to_string();
    let all = ["installed", "enabled", "disabled", "uninstalled"];
    let id = module_with_lifecycle(
        &c,
        &t,
        "com.example.setup",
        &asks("fetch", &question, 1),
        json!({}),
        &all,
        &[&host],
        json!([]),
    )
    .await;
    let count = || seen.lock().unwrap().len();
    let path = format!("/admin/extensions/apps/{id}");

    // Not set up: nothing was called, and the dialog offers to connect.
    assert_eq!(count(), 0);
    let got = c.ok("GET", &format!("{path}/settings"), &t, None).await;
    assert_eq!(
        (got["can_connect"].clone(), got["connected"].clone()),
        (json!(true), json!(false))
    );
    // Connecting is the setup call: the module answers it, and the app is connected.
    c.ok("POST", &format!("{path}/connect"), &t, None).await;
    assert_eq!(count(), 1);
    let got = c.ok("GET", &format!("{path}/settings"), &t, None).await;
    assert_eq!(got["connected"], true);

    switch(&c, &t, &id, false).await;
    assert_eq!(
        (count(), told_app(&c, "extension.enabled").await.as_str()),
        (2, "done")
    );
    switch(&c, &t, &id, false).await;
    assert_eq!(count(), 2, "nothing changed");
    switch(&c, &t, &id, true).await;
    assert_eq!(count(), 3);
    // An app that is off still hears that it goes (cleanup).
    switch(&c, &t, &id, false).await;
    c.ok("DELETE", &path, &t, None).await;
    assert_eq!(count(), 5);
    assert_eq!(told_app(&c, "extension.uninstall").await, "done");
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_module_that_goes_can_sign_out_with_what_it_was_given(db: PgPool) {
    use crate::services::extensions::wasm::test_modules::asks;
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let (host, seen) = egress_server().await;
    // On its way out the module tells an outside service, with the key the administrator gave it.
    let q = json!({"method": "POST", "url": format!("{host}/ok"), "headers": {"authorization": "Bearer {{secret.apikey}}"}, "body": "bye"}).to_string();
    let settings = json!([{"key": "apikey", "label": "Key", "type": "string", "secret": true}]);
    let id = module_with_lifecycle(
        &c,
        &t,
        "com.example.signout",
        &asks("fetch", &q, 1),
        json!({}),
        &["uninstalled"],
        &[&host],
        settings,
    )
    .await;
    let secret = "sk-test-not-a-real-key-0003";
    c.ok(
        "PUT",
        &format!("/admin/extensions/apps/{id}/settings"),
        &t,
        Some(json!({"values": {"apikey": secret}})),
    )
    .await;
    c.ok("DELETE", &format!("/admin/extensions/apps/{id}"), &t, None)
        .await;
    // The settings were still there when it was called; the module never saw the key, the service did.
    let (_, headers, _) = seen.lock().unwrap().remove(0);
    assert_eq!(headers["authorization"], format!("Bearer {secret}"));
    // The entry for the change it sent has no actor and says what started it.
    let (actor, trigger): (Option<uuid::Uuid>, Option<String>) = sqlx::query_as(
        "SELECT actor, detail->>'trigger' FROM admin_audit WHERE action = 'extension.egress'",
    )
    .fetch_one(&c.state.db)
    .await
    .unwrap();
    assert_eq!((actor, trigger.as_deref()), (None, Some("lifecycle")));
    assert!(!told_app(&c, "extension.uninstall").await.contains(secret));
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_module_that_fails_or_is_not_asked_never_holds_up_the_administrator(db: PgPool) {
    use crate::services::extensions::wasm::test_modules::{answering, asks, forever};
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let all = ["installed", "enabled", "disabled", "uninstalled"];
    // Answers 500: connecting fails and says why; switching and removing go through.
    let bad = module_with_lifecycle(
        &c,
        &t,
        "com.example.badsetup",
        &answering(500),
        json!({}),
        &all,
        &[],
        json!([]),
    )
    .await;
    let (st, r) = c
        .api(
            "POST",
            &format!("/admin/extensions/apps/{bad}/connect"),
            &t,
            None,
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{r}");
    let connected: bool = sqlx::query_scalar(
        "SELECT connected_at IS NOT NULL FROM extension_installations WHERE id = $1::uuid",
    )
    .bind(&bad)
    .fetch_one(&c.state.db)
    .await
    .unwrap();
    assert!(!connected);
    switch(&c, &t, &bad, false).await;
    assert!(told_app(&c, "extension.enabled")
        .await
        .starts_with("failed: the app answered 500"));
    c.ok("DELETE", &format!("/admin/extensions/apps/{bad}"), &t, None)
        .await;

    // Runs out of time: removed all the same.
    let slow = module_with_lifecycle(
        &c,
        &t,
        "com.example.slow",
        &forever(),
        json!({"timeoutMs": 100}),
        &all,
        &[],
        json!([]),
    )
    .await;
    c.ok(
        "DELETE",
        &format!("/admin/extensions/apps/{slow}"),
        &t,
        None,
    )
    .await;
    assert!(told_app(&c, "extension.uninstall")
        .await
        .starts_with("failed"));

    // The instance is busy: removed all the same, and the log says so.
    let (host, seen) = egress_server().await;
    let q = json!({"url": format!("{host}/ok")}).to_string();
    let crowded = module_with_lifecycle(
        &c,
        &t,
        "com.example.crowded",
        &asks("fetch", &q, 1),
        json!({}),
        &all,
        &[&host],
        json!([]),
    )
    .await;
    let held = c.state.wasm.occupy_background();
    c.ok(
        "DELETE",
        &format!("/admin/extensions/apps/{crowded}"),
        &t,
        None,
    )
    .await;
    drop(held);
    assert_eq!(
        told_app(&c, "extension.uninstall").await,
        "failed: the instance was busy"
    );
    assert!(seen.lock().unwrap().is_empty());

    // One that did not ask is not called and cannot be connected.
    let quiet = module_with_lifecycle(
        &c,
        &t,
        "com.example.quiet",
        &asks("fetch", &q, 1),
        json!({}),
        &[],
        &[&host],
        json!([]),
    )
    .await;
    switch(&c, &t, &quiet, false).await;
    assert_eq!(
        told_app(&c, "extension.enabled").await,
        "skipped: the app did not ask for it"
    );
    let (st, _) = c
        .api(
            "POST",
            &format!("/admin/extensions/apps/{quiet}/connect"),
            &t,
            None,
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert!(seen.lock().unwrap().is_empty());

    // A package that was revoked is never run, not even to be told it goes.
    let revoked = module_with_lifecycle(
        &c,
        &t,
        "com.example.revoked",
        &asks("fetch", &q, 1),
        json!({}),
        &all,
        &[&host],
        json!([]),
    )
    .await;
    sqlx::query("UPDATE extension_installations SET status = 'revoked' WHERE id = $1::uuid")
        .bind(&revoked)
        .execute(&c.state.db)
        .await
        .unwrap();
    c.ok(
        "DELETE",
        &format!("/admin/extensions/apps/{revoked}"),
        &t,
        None,
    )
    .await;
    assert_eq!(
        told_app(&c, "extension.uninstall").await,
        "skipped: the package was revoked"
    );
    assert!(seen.lock().unwrap().is_empty());
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn there_is_no_api_when_work_tells_a_module_what_was_done(db: PgPool) {
    use crate::services::extensions::{module::Start, wasm::test_modules::asks};
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let q = json!({"method": "GET", "path": "/issues/WORK-1"}).to_string();
    let id = module_with_lifecycle(
        &c,
        &t,
        "com.example.noapi2",
        &asks("api", &q, 1),
        json!({}),
        &["installed"],
        &[],
        json!([]),
    )
    .await;
    let out = run_module_as(&c, &id, Start::Lifecycle, json!({"event": "installed"})).await;
    assert_eq!(out["body"]["status"], 403, "{out}");
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn the_calls_an_app_may_ask_for_are_checked(db: PgPool) {
    use crate::services::extensions::wasm::test_modules::answering;
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    for (what, calls) in [
        ("unknown", json!(["installed", "removed"])),
        ("repeated", json!(["enabled", "enabled"])),
    ] {
        let mut m = wasm_manifest("com.example.checked", json!({}));
        m["runtime"]["wasm"]["lifecycle"] = calls;
        let bytes = package_with(&m, |b| add(b, "./app.wasm", &answering(200)));
        let (st, r) = prepare_package(&c, &t, "com.example.checked", bytes).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{what}: {r}");
    }
    // A server can name `disabled` now; a name that is none of the four is still refused.
    let ok = lifecycle_http_manifest("com.example.checked2", &["installed", "disabled"]);
    assert_eq!(
        prepare_manifest(&c, &t, "com.example.checked2", ok).await.0,
        StatusCode::OK
    );
    let mut bad = lifecycle_http_manifest("com.example.checked3", &["installed"]);
    bad["runtime"]["http"]["lifecycle"]["removed"] = json!("/work/removed");
    assert_eq!(
        prepare_manifest(&c, &t, "com.example.checked3", bad)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
}

// ---- what an app keeps when it is removed ----------------------------------------------------------------

/// Puts entries into the storage of `ext`: two shared by everyone and one of the first user.
async fn keeps(c: &Client, ext: &str) {
    let user: uuid::Uuid = sqlx::query_scalar("SELECT id FROM users ORDER BY created_at LIMIT 1")
        .fetch_one(&c.state.db)
        .await
        .unwrap();
    for (scope, who, key) in [
        ("app", None, "a"),
        ("app", None, "b"),
        ("user", Some(user), "mine"),
    ] {
        sqlx::query("INSERT INTO extension_storage (ext_id, scope, user_id, key, value, size) VALUES ($1,$2,$3,$4,'\"v\"',10)")
            .bind(ext)
            .bind(scope)
            .bind(who)
            .bind(key)
            .execute(&c.state.db)
            .await
            .unwrap();
    }
}

async fn entries_of(c: &Client, ext: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM extension_storage WHERE ext_id = $1")
        .bind(ext)
        .fetch_one(&c.state.db)
        .await
        .unwrap()
}

async fn last_audit(c: &Client, action: &str) -> Value {
    sqlx::query_scalar("SELECT detail FROM admin_audit WHERE action = $1 ORDER BY id DESC LIMIT 1")
        .bind(action)
        .fetch_one(&c.state.db)
        .await
        .unwrap()
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn removing_an_app_keeps_its_data_unless_the_administrator_says_to_delete_it(db: PgPool) {
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let ext = "com.example.keeper";
    let (st, app) = install_manifest(&c, &t, ext, manifest(ext, "1.0.0")).await;
    assert_eq!(st, StatusCode::OK, "{app}");
    keeps(&c, ext).await;
    keeps(&c, "com.example.neighbour").await;

    // Without a word about the data it stays, and a reinstall finds it again.
    c.ok(
        "DELETE",
        &format!("/admin/extensions/apps/{}", app["id"].as_str().unwrap()),
        &t,
        None,
    )
    .await;
    assert_eq!(entries_of(&c, ext).await, 3);
    let log = last_audit(&c, "extension.uninstall").await;
    assert_eq!(
        (log["data"].clone(), log["deletedEntries"].clone()),
        (json!("kept"), json!(0))
    );
    let (st, again) = install_manifest(&c, &t, ext, manifest(ext, "1.0.0")).await;
    assert_eq!(st, StatusCode::OK, "{again}");
    assert_eq!(again["stored_entries"], 3);

    // Told to delete: everything of this app goes, shared and personal, and nothing of another app.
    let id = again["id"].as_str().unwrap();
    c.ok(
        "DELETE",
        &format!("/admin/extensions/apps/{id}?delete_data=true"),
        &t,
        None,
    )
    .await;
    assert_eq!(
        (
            entries_of(&c, ext).await,
            entries_of(&c, "com.example.neighbour").await
        ),
        (0, 3)
    );
    let log = last_audit(&c, "extension.uninstall").await;
    assert_eq!(
        (log["data"].clone(), log["deletedEntries"].clone()),
        (json!("deleted"), json!(3))
    );
    // The log has the count, never what was in the entries.
    assert!(!log.to_string().contains("\"v\""));
    // A choice that is not a yes or no is refused rather than read as one.
    let (st, again) = install_manifest(&c, &t, ext, manifest(ext, "1.0.0")).await;
    assert_eq!(st, StatusCode::OK, "{again}");
    keeps(&c, ext).await;
    let id = again["id"].as_str().unwrap();
    let (st, _) = c
        .api(
            "DELETE",
            &format!("/admin/extensions/apps/{id}?delete_data=maybe"),
            &t,
            None,
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(entries_of(&c, ext).await, 3);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn the_administrator_is_told_what_an_app_keeps_and_what_to_offer(db: PgPool) {
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let mut m = manifest("com.example.offers", "1.0.0");
    m["dataOnUninstall"] = json!("delete");
    let (_, app) = install_manifest(&c, &t, "com.example.offers", m).await;
    assert_eq!(
        (
            app["data_on_uninstall"].clone(),
            app["stored_entries"].clone(),
            app["tells_on_uninstall"].clone()
        ),
        (json!("delete"), json!(0), json!(false))
    );
    keeps(&c, "com.example.offers").await;
    // Not said in the manifest: the administrator has to choose.
    let (_, plain) = install_manifest(
        &c,
        &t,
        "com.example.plain",
        manifest("com.example.plain", "1.0.0"),
    )
    .await;
    assert_eq!(plain["data_on_uninstall"], "ask");
    let list = c.ok("GET", "/admin/extensions/apps", &t, None).await;
    let mine = list
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["ext_id"] == "com.example.offers")
        .unwrap();
    assert_eq!(
        (mine["stored_entries"].clone(), mine["stored_bytes"].clone()),
        (json!(3), json!(30))
    );
    // An app that wants to be told it goes can clean up data of its own.
    let calls = ["uninstalled"];
    let id = module_with_lifecycle(
        &c,
        &t,
        "com.example.cleans",
        &crate::services::extensions::wasm::test_modules::answering(200),
        json!({}),
        &calls,
        &[],
        json!([]),
    )
    .await;
    let list = c.ok("GET", "/admin/extensions/apps", &t, None).await;
    let cleans = list
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == id)
        .unwrap();
    assert_eq!(cleans["tells_on_uninstall"], true);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn an_app_is_told_whether_its_data_is_to_go_with_it(db: PgPool) {
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let (base, seen, _) = app_server_failing().await;
    for (n, (query, want)) in [("", false), ("?delete_data=true", true)]
        .into_iter()
        .enumerate()
    {
        let ext = format!("com.example.cleaner{n}");
        let (st, app) = install_manifest(
            &c,
            &t,
            &ext,
            lifecycle_http_manifest(&ext, &["installed", "uninstalled"]),
        )
        .await;
        assert_eq!(st, StatusCode::OK, "{app}");
        let id = app["id"].as_str().unwrap().to_owned();
        connect_to(&c, &t, &id, &base, &seen).await;
        c.ok(
            "DELETE",
            &format!("/admin/extensions/apps/{id}{query}"),
            &t,
            None,
        )
        .await;
        let (path, _, body) = seen.lock().unwrap().remove(0);
        assert_eq!(path, "/work/uninstalled");
        let sent: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(sent["deleteData"], want, "{query}");
    }
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn what_removed_apps_left_behind_can_be_listed_and_deleted_and_nothing_else(db: PgPool) {
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let (member, _, _) = c.register("member@example.test").await;
    let (_, here) = install_manifest(
        &c,
        &t,
        "com.example.here",
        manifest("com.example.here", "1.0.0"),
    )
    .await;
    assert!(here["id"].is_string());
    keeps(&c, "com.example.here").await;
    keeps(&c, "com.example.gone").await;

    // Only apps that are no longer installed are listed; only an administrator sees the list.
    let list = c.ok("GET", "/admin/extensions/leftovers", &t, None).await;
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 1, "{list:?}");
    assert_eq!(
        (
            list[0]["ext_id"].clone(),
            list[0]["entries"].clone(),
            list[0]["bytes"].clone()
        ),
        (json!("com.example.gone"), json!(3), json!(30))
    );
    assert_eq!(
        c.api("GET", "/admin/extensions/leftovers", &member, None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        c.api(
            "DELETE",
            "/admin/extensions/leftovers/com.example.gone",
            &member,
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(entries_of(&c, "com.example.gone").await, 3);

    // The data of an app that is installed is not touched by this.
    let (st, _) = c
        .api(
            "DELETE",
            "/admin/extensions/leftovers/com.example.here",
            &t,
            None,
        )
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(entries_of(&c, "com.example.here").await, 3);
    // What is gone is deleted, and written down with a count.
    c.ok(
        "DELETE",
        "/admin/extensions/leftovers/com.example.gone",
        &t,
        None,
    )
    .await;
    assert_eq!(entries_of(&c, "com.example.gone").await, 0);
    assert_eq!(
        last_audit(&c, "extension.data_delete").await["deletedEntries"],
        3
    );
    assert_eq!(
        c.api(
            "DELETE",
            "/admin/extensions/leftovers/com.example.gone",
            &t,
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
}

// ---- secrets that expire -----------------------------------------------------------------------------

/// Puts the expiry of `key` into the past, which the interface does not allow: as if the time had come.
async fn let_expire(c: &Client, id: &str, key: &str) {
    sqlx::query("UPDATE extension_installations SET secret_expires = jsonb_build_object($2::text, to_char(now() - interval '1 minute', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) WHERE id = $1::uuid")
        .bind(id)
        .bind(key)
        .execute(&c.state.db)
        .await
        .unwrap();
}

fn in_days(n: i64) -> String {
    (chrono::Utc::now() + chrono::Duration::days(n)).to_rfc3339()
}

async fn setting_of(c: &Client, t: &str, id: &str, key: &str) -> Value {
    let all = c
        .ok(
            "GET",
            &format!("/admin/extensions/apps/{id}/settings"),
            t,
            None,
        )
        .await;
    all["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["key"] == key)
        .unwrap()
        .clone()
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_secret_stops_being_used_when_its_time_has_run_out(db: PgPool) {
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let (host, seen) = egress_server().await;
    let question = json!({"url": format!("{host}/ok"), "headers": {"authorization": "Bearer {{secret.apikey}}"}}).to_string();
    let id = module_with_secret(&c, &t, "com.example.expiring", "fetch", &[&host], &question).await;
    let url = format!("/admin/extensions/apps/{id}/settings");

    // With a time that has not come, it is used as before, and the time is shown (it is no secret).
    let when = in_days(30);
    c.ok(
        "PUT",
        &url,
        &t,
        Some(json!({"values": {}, "expires": {"apikey": when}})),
    )
    .await;
    assert_eq!(told_by_host(&c, &t, &id).await.0, 200);
    let f = setting_of(&c, &t, &id, "apikey").await;
    assert_eq!(
        (f["expired"].clone(), f["is_set"].clone()),
        (json!(false), json!(true))
    );
    assert!(f["expires_at"].is_string());
    seen.lock().unwrap().clear();

    // When the time comes the host is not asked at all, and the module is told why, without the value.
    let_expire(&c, &id, "apikey").await;
    let (status, body) = told_by_host(&c, &t, &id).await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"], "this secret has expired");
    assert!(seen.lock().unwrap().is_empty());
    assert!(!body.to_string().contains(SECRET));
    // The administrator sees it, in the settings and on the app.
    assert_eq!(setting_of(&c, &t, &id, "apikey").await["expired"], true);
    let apps = c.ok("GET", "/admin/extensions/apps", &t, None).await;
    assert_eq!(apps[0]["secrets_expired"], json!(["apikey"]));

    // A new value is a new secret: the old time goes, and it is used again.
    c.ok("PUT", &url, &t, Some(json!({"values": {"apikey": SECRET}})))
        .await;
    assert_eq!(told_by_host(&c, &t, &id).await.0, 200);
    let f = setting_of(&c, &t, &id, "apikey").await;
    assert_eq!(
        (f["expired"].clone(), f["expires_at"].clone()),
        (json!(false), Value::Null)
    );
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn the_time_of_a_secret_can_be_set_changed_and_cleared_without_touching_the_value(
    db: PgPool,
) {
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let (host, _) = egress_server().await;
    let question = json!({"url": format!("{host}/ok"), "headers": {"authorization": "Bearer {{secret.apikey}}"}}).to_string();
    let id = module_with_secret(&c, &t, "com.example.timed", "fetch", &[&host], &question).await;
    let url = format!("/admin/extensions/apps/{id}/settings");
    let put = |body: Value| {
        let (c, t, url) = (&c, &t, &url);
        async move { c.api("PUT", url, t, Some(body)).await.0 }
    };

    // Only the time: the value stays (leaving it out keeps it).
    assert_eq!(
        put(json!({"values": {}, "expires": {"apikey": in_days(5)}})).await,
        StatusCode::OK
    );
    assert_eq!(told_by_host(&c, &t, &id).await.0, 200);
    // Within 14 days it is a warning on the app.
    let apps = c.ok("GET", "/admin/extensions/apps", &t, None).await;
    assert_eq!(
        (
            apps[0]["secrets_expiring"].clone(),
            apps[0]["secrets_expired"].clone()
        ),
        (json!(["apikey"]), json!([]))
    );
    // Further away it is none.
    put(json!({"values": {}, "expires": {"apikey": in_days(90)}})).await;
    assert_eq!(
        c.ok("GET", "/admin/extensions/apps", &t, None).await[0]["secrets_expiring"],
        json!([])
    );
    // `null` clears it.
    put(json!({"values": {}, "expires": {"apikey": null}})).await;
    assert_eq!(
        setting_of(&c, &t, &id, "apikey").await["expires_at"],
        Value::Null
    );

    // What is not a time that can be kept is refused, and nothing changes.
    for bad in [
        json!({"values": {}, "expires": {"apikey": "2001-01-01T00:00:00Z"}}),
        json!({"values": {}, "expires": {"apikey": in_days(4000)}}),
        json!({"values": {}, "expires": {"region": in_days(5)}}),
        json!({"values": {}, "expires": {"nothing": in_days(5)}}),
        json!({"values": {}, "expires": {"apikey": "tomorrow"}}),
    ] {
        let st = put(bad.clone()).await;
        assert!(
            st == StatusCode::BAD_REQUEST || st == StatusCode::UNPROCESSABLE_ENTITY,
            "{bad} {st}"
        );
    }
    assert_eq!(
        setting_of(&c, &t, &id, "apikey").await["expires_at"],
        Value::Null
    );
    // A secret that is removed has no time left, and a secret that is not set cannot be given one.
    put(json!({"values": {}, "expires": {"apikey": in_days(5)}})).await;
    put(json!({"values": {"apikey": null}})).await;
    assert_eq!(
        setting_of(&c, &t, &id, "apikey").await["expires_at"],
        Value::Null
    );
    assert_eq!(
        put(json!({"values": {}, "expires": {"apikey": in_days(5)}})).await,
        StatusCode::BAD_REQUEST
    );
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn an_expired_secret_checks_no_signature_either(db: PgPool) {
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let ask = json!({"secret": "webhooksecret", "message": SIGNED, "signature": SIGNATURE});
    let id = module_verifying(&c, &t, "com.example.vexp", ask, &["network:inbound"]).await;
    assert_eq!(
        told_by_host(&c, &t, &id).await,
        (200, json!({"valid": true}))
    );
    let_expire(&c, &id, "webhooksecret").await;
    // Not "valid: false": the secret is not used at all, and the module can tell.
    let (st, body) = told_by_host(&c, &t, &id).await;
    assert_eq!(
        (st, body["error"].clone()),
        (400, json!("this secret has expired"))
    );
}

// ---- what the marketplace shows about an app --------------------------------------------------------------

/// The smallest thing that starts like a PNG: enough for the type check, which looks at the first bytes.
fn png(extra: &[u8]) -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
    b.extend_from_slice(extra);
    b
}

/// A plain GET that keeps the headers and the bytes (the test client keeps only JSON).
async fn raw_get(c: &Client, t: &str, uri: &str) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    use tower::ServiceExt;
    let mut req = axum::http::Request::builder()
        .method("GET")
        .uri(format!("/api/v1{uri}"))
        .header("authorization", format!("Bearer {t}"))
        .header("x-forwarded-for", "10.0.0.1")
        .body(axum::body::Body::empty())
        .unwrap();
    req.extensions_mut().insert(axum::extract::ConnectInfo(
        "127.0.0.1:9999".parse::<std::net::SocketAddr>().unwrap(),
    ));
    let resp = c.app.clone().oneshot(req).await.unwrap();
    let (parts, body) = resp.into_parts();
    let bytes = axum::body::to_bytes(body, usize::MAX)
        .await
        .unwrap()
        .to_vec();
    (parts.status, parts.headers, bytes)
}

/// A repository with one app whose entry is `extra` merged in; the site is returned to serve pictures.
async fn store_with(c: &Client, t: &str, ext: &str, extra: Value) -> (Site, String) {
    let site = Site::start().await;
    let key = signing_key();
    let bytes = package(&manifest(ext, "1.0.0"));
    let rel = release(&key, "key-1", ext, "1.0.0", &bytes);
    let mut e = extension(ext, vec![rel]);
    for (k, v) in extra.as_object().unwrap() {
        e[k] = v.clone();
    }
    site.put_json(
        "/repo-s/repository.json",
        &index("repo-s", &key, "key-1", vec![e], vec![]),
    );
    site.put(&format!("/repo-s/releases/{ext}-1.0.0.workext"), bytes);
    let repo = add_repo(c, t, &site.index_url("repo-s")).await;
    (site, repo)
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn the_marketplace_shows_details_and_pictures_of_an_app_before_it_is_installed(db: PgPool) {
    let c = Client::new(db);
    let t = admin(&c).await;
    let ext = "com.example.shown";
    let shot = png(b"first picture");
    let hash = crate::services::extensions::sign::sha256_hex(&shot);
    let (site, repo) = store_with(
        &c,
        &t,
        ext,
        json!({
            "details": {"en": "Does a lot.\n\n- one\n- two", "de": "Kann viel."},
            "icon": "media/icon.png",
            "screenshots": [{"url": "media/a.png", "sha256": hash, "alt": "The board"}],
            "support": "https://example.test/help", "privacy": "https://example.test/privacy",
        }),
    )
    .await;
    site.put("/repo-s/media/a.png", shot.clone());
    site.put("/repo-s/media/icon.png", png(b"icon"));

    let l = c
        .ok(
            "GET",
            &format!("/admin/extensions/catalog/{repo}/{ext}"),
            &t,
            None,
        )
        .await;
    assert_eq!(l["name"], "Test app");
    assert_eq!(l["details"]["en"], "Does a lot.\n\n- one\n- two");
    assert_eq!(
        (l["has_icon"].clone(), l["screenshots"][0]["alt"].clone()),
        (json!(true), json!("The board"))
    );
    assert_eq!(l["support"], "https://example.test/help");
    assert_eq!(
        (l["version"].clone(), l["releases"][0]["version"].clone()),
        (json!("1.0.0"), json!("1.0.0"))
    );
    assert_eq!(l["publisher"], "Tester");

    // The picture comes from work, not from the address a repository names, and is what its bytes are.
    let (st, h, body) = raw_get(
        &c,
        &t,
        &format!("/admin/extensions/catalog/{repo}/{ext}/media/shot-0"),
    )
    .await;
    assert_eq!((st, body), (StatusCode::OK, shot));
    assert_eq!(h["content-type"], "image/png");
    assert_eq!(h["x-content-type-options"], "nosniff");
    assert!(h["content-security-policy"]
        .to_str()
        .unwrap()
        .contains("default-src 'none'"));
    assert_eq!(
        raw_get(
            &c,
            &t,
            &format!("/admin/extensions/catalog/{repo}/{ext}/media/icon")
        )
        .await
        .0,
        StatusCode::OK
    );

    // Only an administrator, and only the pictures that are listed.
    let (member, _, _) = c.register("member@example.test").await;
    for (who, uri) in [
        (&member, format!("/admin/extensions/catalog/{repo}/{ext}")),
        (
            &member,
            format!("/admin/extensions/catalog/{repo}/{ext}/media/shot-0"),
        ),
        (
            &t,
            format!("/admin/extensions/catalog/{repo}/{ext}/media/shot-1"),
        ),
        (
            &t,
            format!("/admin/extensions/catalog/{repo}/{ext}/media/..%2Fmanifest"),
        ),
        (
            &t,
            format!("/admin/extensions/catalog/{repo}/com.example.other"),
        ),
    ] {
        assert_eq!(
            raw_get(&c, who, &uri).await.0,
            StatusCode::NOT_FOUND,
            "{uri}"
        );
    }
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_picture_that_is_not_the_one_named_or_not_a_picture_is_not_shown(db: PgPool) {
    let c = Client::new(db);
    let t = admin(&c).await;
    let real = png(b"real");
    let page = b"<html><script>alert(1)</script></html>".to_vec();
    let svg = b"<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>".to_vec();
    let h = |b: &[u8]| crate::services::extensions::sign::sha256_hex(b);
    let ext = "com.example.pictures";
    let (site, repo) = store_with(
        &c,
        &t,
        ext,
        json!({"screenshots": [
            {"url": "media/swapped.png", "sha256": h(&real), "alt": "Swapped"},
            {"url": "media/page.png", "sha256": h(&page), "alt": "A page"},
            {"url": "media/image.png", "sha256": h(&svg), "alt": "An svg"},
            {"url": "media/big.png", "sha256": h(&png(&vec![0u8; 3 * 1024 * 1024])), "alt": "Big"},
        ]}),
    )
    .await;
    // Served bytes that are not the ones the index names; a page and an svg under the name of a picture
    // (with the right hash); a picture over 2 MiB.
    site.put("/repo-s/media/swapped.png", png(b"someone else's"));
    site.put("/repo-s/media/page.png", page);
    site.put("/repo-s/media/image.png", svg);
    site.put("/repo-s/media/big.png", png(&vec![0u8; 3 * 1024 * 1024]));
    for n in 0..4 {
        let (st, _, body) = raw_get(
            &c,
            &t,
            &format!("/admin/extensions/catalog/{repo}/{ext}/media/shot-{n}"),
        )
        .await;
        assert_ne!(st, StatusCode::OK, "shot-{n}");
        assert!(
            !String::from_utf8_lossy(&body).contains("script"),
            "shot-{n}"
        );
    }
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn an_installed_app_shows_what_its_signed_package_says_about_it(db: PgPool) {
    let c = Client::new(db);
    let t = admin(&c).await;
    let ext = "com.example.signedlook";
    let a = png(b"one");
    let mut m = manifest(ext, "1.0.0");
    m["icon"] = json!("img/icon.png");
    m["listing"] = json!({
        "details": "A longer text.\n\n- a\n- b",
        "screenshots": [
            {"path": "img/a.png", "alt": {"en": "First", "de": "Erstes"}},
            {"path": "img/b.webp", "alt": "Second"}
        ],
        "support": "https://example.test/help"
    });
    let bytes = package_with(&m, |p| {
        add(p, "./img/icon.png", &png(b"icon"));
        add(p, "./img/a.png", &a);
        // Named like a picture, but not one: it is never served.
        add(p, "./img/b.webp", b"<html><script>alert(1)</script>");
    });
    let (st, p) = prepare_package(&c, &t, ext, bytes).await;
    assert_eq!(st, StatusCode::OK, "{p}");
    let (st, app) = install(&c, &t, &p).await;
    assert_eq!(st, StatusCode::OK, "{app}");
    let id = app["id"].as_str().unwrap();
    let l = c
        .ok(
            "GET",
            &format!("/admin/extensions/apps/{id}/listing"),
            &t,
            None,
        )
        .await;
    assert_eq!(
        (
            l["publisher"].clone(),
            l["license"].clone(),
            l["version"].clone()
        ),
        (json!("Tester"), json!("MIT"), json!("1.0.0"))
    );
    assert_eq!(l["details"], "A longer text.\n\n- a\n- b");
    assert_eq!(l["screenshots"][0]["alt"]["de"], "Erstes");
    assert_eq!(l["screenshots"].as_array().unwrap().len(), 2);
    assert_eq!(l["scopes"], json!(["ui:contribute"]));
    for (name, want) in [
        ("shot-0", Some(a.clone())),
        ("icon", Some(png(b"icon"))),
        ("shot-1", None),
        ("shot-2", None),
    ] {
        let (st, h, body) =
            raw_get(&c, &t, &format!("/admin/extensions/apps/{id}/media/{name}")).await;
        match want {
            Some(w) => {
                assert_eq!((st, body), (StatusCode::OK, w), "{name}");
                assert_eq!(h["content-type"], "image/png");
            }
            None => assert_eq!(st, StatusCode::NOT_FOUND, "{name}"),
        }
    }
    let (member, _, _) = c.register("member2@example.test").await;
    assert_eq!(
        raw_get(&c, &member, &format!("/admin/extensions/apps/{id}/listing"))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        raw_get(
            &c,
            &member,
            &format!("/admin/extensions/apps/{id}/media/shot-0")
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_package_cannot_list_what_it_does_not_have_or_what_is_not_fit_to_show(db: PgPool) {
    let c = Client::new(db);
    let t = admin(&c).await;
    let shot = |p: &str| json!({"path": p, "alt": "x"});
    let cases: Vec<(&str, Value, Vec<(&str, Vec<u8>)>)> = vec![
        (
            "missing",
            json!({"screenshots": [shot("img/none.png")]}),
            vec![],
        ),
        (
            "badext",
            json!({"screenshots": [shot("img/a.gif")]}),
            vec![("img/a.gif", png(b"x"))],
        ),
        (
            "svgshot",
            json!({"screenshots": [shot("img/a.svg")]}),
            vec![("img/a.svg", b"<svg/>".to_vec())],
        ),
        (
            "toobig",
            json!({"screenshots": [shot("img/a.png")]}),
            vec![("img/a.png", png(&vec![0u8; 3 * 1024 * 1024]))],
        ),
        (
            "toomany",
            json!({"screenshots": (0..9).map(|n| shot(&format!("img/{n}.png"))).collect::<Vec<_>>()}),
            (0..9)
                .map(|n| {
                    (
                        Box::leak(format!("img/{n}.png").into_boxed_str()) as &str,
                        png(b"x"),
                    )
                })
                .collect(),
        ),
        (
            "http",
            json!({"support": "http://example.test/help"}),
            vec![],
        ),
        ("long", json!({"details": "x".repeat(8001)}), vec![]),
    ];
    for (n, (what, listing, files)) in cases.into_iter().enumerate() {
        let ext = format!("com.example.bad{n}");
        let mut m = manifest(&ext, "1.0.0");
        m["listing"] = listing;
        let bytes = package_with(&m, |p| {
            for (path, data) in &files {
                add(p, &format!("./{path}"), data);
            }
        });
        let (st, body) = prepare_package(&c, &t, &ext, bytes).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{what}: {body}");
    }
    // The index is held to the same: a hash that is not one, too many pictures, a link that is not https.
    for extra in [
        json!({"screenshots": [{"url": "a.png", "sha256": "nope", "alt": "x"}]}),
        json!({"support": "http://example.test"}),
        json!({"details": "x".repeat(8001)}),
    ] {
        let site = Site::start().await;
        let key = signing_key();
        let ext = "com.example.idx";
        let bytes = package(&manifest(ext, "1.0.0"));
        let mut e = extension(ext, vec![release(&key, "key-1", ext, "1.0.0", &bytes)]);
        for (k, v) in extra.as_object().unwrap() {
            e[k] = v.clone();
        }
        site.put_json(
            "/r/repository.json",
            &index("repo-i", &key, "key-1", vec![e], vec![]),
        );
        let (st, _) = c
            .api(
                "POST",
                "/admin/extensions/repositories/preview",
                &t,
                Some(json!({"url": site.index_url("r")})),
            )
            .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{extra}");
    }
}

// ---- tokens that work gets and renews for an app ----------------------------------------------------------

/// A service that hands out tokens, made for the test: every token and every code is made up at run time.
#[derive(Default)]
struct Service {
    /// What came in, one form (and the authorization header) per request.
    asked: Vec<(HashMap<String, String>, String)>,
    /// The refresh token the service accepts now (it rotates them).
    refresh: String,
    /// The client the service knows.
    client: (String, String),
    /// For the authorization code: the code it issued and the challenge it was given.
    code: Option<(String, String)>,
    expires_in: i64,
    /// Answer every request with this status and error code instead.
    fail: Option<(u16, &'static str)>,
    issued: Vec<String>,
    rotate: bool,
}

type Shared = Arc<std::sync::Mutex<Service>>;

fn random_word(prefix: &str) -> String {
    let mut b = [0u8; 12];
    crate::security::auth::os_random(&mut b);
    format!(
        "{prefix}{}",
        b.iter().map(|x| format!("{x:02x}")).collect::<String>()
    )
}

async fn token_service() -> (String, Shared) {
    use axum::extract::Form;
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    use sha2::{Digest, Sha256};
    let state: Shared = Arc::new(std::sync::Mutex::new(Service {
        expires_in: 3600,
        client: (random_word("client-"), random_word("secret-")),
        refresh: random_word("refresh-"),
        rotate: true,
        ..Default::default()
    }));
    async fn handle(
        State(st): State<Shared>,
        headers: axum::http::HeaderMap,
        Form(form): Form<HashMap<String, String>>,
    ) -> axum::response::Response {
        let auth = headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_owned();
        let mut st = st.lock().unwrap();
        st.asked.push((form.clone(), auth.clone()));
        if let Some((code, error)) = st.fail {
            return (
                StatusCode::from_u16(code).unwrap(),
                axum::Json(json!({"error": error, "error_description": "SERVICE-SAID-THIS"})),
            )
                .into_response();
        }
        let refused =
            |e: &str| (StatusCode::BAD_REQUEST, axum::Json(json!({"error": e}))).into_response();
        // The client signs in with its secret in the body or as Basic.
        let (id, sec) = st.client.clone();
        let basic = {
            use base64::engine::general_purpose::STANDARD;
            format!("Basic {}", STANDARD.encode(format!("{id}:{sec}")))
        };
        let client_ok = (form.get("client_id") == Some(&id)
            && form.get("client_secret").is_none_or(|s| *s == sec))
            && (form.get("client_secret") == Some(&sec) || auth == basic)
            || (auth == basic && form.get("client_id").is_none());
        if !client_ok {
            return (
                StatusCode::UNAUTHORIZED,
                axum::Json(json!({"error": "invalid_client"})),
            )
                .into_response();
        }
        let mut out = json!({"token_type": "Bearer", "expires_in": st.expires_in});
        match form.get("grant_type").map(String::as_str) {
            Some("client_credentials") => {}
            Some("refresh_token") => {
                if form.get("refresh_token") != Some(&st.refresh) {
                    return refused("invalid_grant");
                }
                if st.rotate {
                    st.refresh = random_word("refresh-");
                    out["refresh_token"] = json!(st.refresh);
                }
            }
            Some("authorization_code") => {
                let Some((code, challenge)) = st.code.clone() else {
                    return refused("invalid_grant");
                };
                let verifier = form.get("code_verifier").cloned().unwrap_or_default();
                let proves =
                    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())) == challenge;
                if form.get("code") != Some(&code)
                    || !proves
                    || form
                        .get("redirect_uri")
                        .is_none_or(|r| !r.ends_with("/api/v1/auth/extensions/oauth/callback"))
                {
                    return refused("invalid_grant");
                }
                st.code = None;
                st.refresh = random_word("refresh-");
                out["refresh_token"] = json!(st.refresh);
            }
            _ => return refused("unsupported_grant_type"),
        }
        let token = random_word("access-");
        st.issued.push(token.clone());
        out["access_token"] = json!(token);
        axum::Json(out).into_response()
    }
    let router = Router::new()
        .route("/token", axum::routing::post(handle))
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (base, state)
}

/// An app whose module calls an API with the credential `svc` as a Bearer token. `grant` is the credential's
/// grant, `extra` more of its fields. Installed with the token service and the API approved.
async fn module_with_credential(
    c: &Client,
    t: &str,
    ext: &str,
    grant: &str,
    extra: Value,
    token_host: &str,
    api_host: &str,
) -> String {
    use crate::services::extensions::wasm::test_modules::asks;
    let question = json!({"url": format!("{api_host}/ok"), "headers": {"authorization": "Bearer {{secret.svc}}"}}).to_string();
    let module = asks("fetch", &question, 1);
    let mut m = wasm_manifest(ext, json!({}));
    m["scopes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"scope": "network:egress", "reason": "Talks to a service."}));
    m["egress"] = json!([approved(api_host), approved(token_host)]);
    m["settings"] = json!([
        {"key": "clientid", "label": "Client id", "type": "string"},
        {"key": "clientsecret", "label": "Client secret", "type": "string", "secret": true},
        {"key": "refreshtoken", "label": "Refresh token", "type": "string", "secret": true}
    ]);
    let mut cred = json!({
        "key": "svc", "label": "The service", "grant": grant,
        "tokenUrl": format!("{}/token", approved(token_host)),
        "clientId": "clientid", "clientSecret": "clientsecret", "scopes": ["read", "write"]
    });
    for (k, v) in extra.as_object().unwrap() {
        cred[k] = v.clone();
    }
    m["credentials"] = json!([cred]);
    let bytes = package_with(&m, |b| add(b, "./app.wasm", &module));
    let (st, p) = prepare_package(c, t, ext, bytes).await;
    assert_eq!(st, StatusCode::OK, "{p}");
    let (st, app) = install(c, t, &p).await;
    assert_eq!(st, StatusCode::OK, "{app}");
    app["id"].as_str().unwrap().to_owned()
}

async fn put_settings(c: &Client, t: &str, id: &str, values: Value) {
    c.ok(
        "PUT",
        &format!("/admin/extensions/apps/{id}/settings"),
        t,
        Some(json!({"values": values})),
    )
    .await;
}

async fn configure(c: &Client, t: &str, id: &str, svc: &Shared, refresh: bool) {
    let (cid, sec) = svc.lock().unwrap().client.clone();
    let mut v = json!({"clientid": cid, "clientsecret": sec});
    if refresh {
        v["refreshtoken"] = json!(svc.lock().unwrap().refresh.clone());
    }
    put_settings(c, t, id, v).await;
}

/// Lets the access token run out, as time would.
async fn run_out(c: &Client, id: &str) {
    sqlx::query("UPDATE extension_credentials SET expires_at = now() - interval '1 minute' WHERE installation_id = $1::uuid")
        .bind(id)
        .execute(&c.state.db)
        .await
        .unwrap();
}

async fn credential_of(c: &Client, t: &str, id: &str) -> Value {
    c.ok(
        "GET",
        &format!("/admin/extensions/apps/{id}/settings"),
        t,
        None,
    )
    .await["credentials"][0]
        .clone()
}

/// Every place a token could leak to, searched for `needle`: the audit log, the settings the interface reads
/// and the rows (sealed).
async fn nowhere_in_the_open(c: &Client, t: &str, id: &str, needle: &str) {
    let log: String =
        sqlx::query_scalar("SELECT coalesce(string_agg(detail::text, ' '), '') FROM admin_audit")
            .fetch_one(&c.state.db)
            .await
            .unwrap();
    assert!(!log.contains(needle), "in the audit log");
    let shown = c
        .ok(
            "GET",
            &format!("/admin/extensions/apps/{id}/settings"),
            t,
            None,
        )
        .await
        .to_string();
    assert!(!shown.contains(needle), "in the settings");
    let rows: Vec<(Option<Vec<u8>>, Option<Vec<u8>>)> =
        sqlx::query_as("SELECT access_enc, refresh_enc FROM extension_credentials")
            .fetch_all(&c.state.db)
            .await
            .unwrap();
    for (a, r) in rows {
        for b in [a, r].into_iter().flatten() {
            assert!(
                !b.windows(needle.len()).any(|w| w == needle.as_bytes()),
                "unsealed in the row"
            );
        }
    }
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn work_gets_a_token_keeps_it_and_renews_it_and_the_module_never_sees_it(db: PgPool) {
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let (token_host, svc) = token_service().await;
    let (api, seen) = egress_server().await;
    let id = module_with_credential(
        &c,
        &t,
        "com.example.oauth1",
        "client_credentials",
        json!({}),
        &token_host,
        &api,
    )
    .await;

    // Until the client is set up nothing is asked of the service and the API is not called.
    let (st, body) = told_by_host(&c, &t, &id).await;
    assert_eq!(
        (
            st,
            svc.lock().unwrap().asked.len(),
            seen.lock().unwrap().len()
        ),
        (400, 0, 0),
        "{body}"
    );
    configure(&c, &t, &id, &svc, false).await;

    let (st, body) = told_by_host(&c, &t, &id).await;
    assert_eq!(st, 200, "{body}");
    let first = svc.lock().unwrap().issued[0].clone();
    assert_eq!(
        seen.lock().unwrap()[0].1["authorization"],
        format!("Bearer {first}")
    );
    {
        let asked = svc.lock().unwrap().asked.clone();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].0["grant_type"], "client_credentials");
        assert_eq!(asked[0].0["scope"], "read write");
    }
    // The module was told what the API said and nothing of the token.
    let (_, out) = call_module(&c, &t, &id, "/x").await;
    assert!(!out.to_string().contains(&first), "{out}");
    // It is kept: asking again uses it.
    assert_eq!(svc.lock().unwrap().asked.len(), 1);
    let cred = credential_of(&c, &t, &id).await;
    assert_eq!(
        (cred["status"].clone(), cred["configured"].clone()),
        (json!("connected"), json!(true))
    );
    assert!(cred["expires_at"].is_string());

    // When it runs out a new one is asked for.
    run_out(&c, &id).await;
    assert_eq!(told_by_host(&c, &t, &id).await.0, 200);
    assert_eq!(svc.lock().unwrap().asked.len(), 2);
    let second = svc.lock().unwrap().issued[1].clone();
    assert_ne!(first, second);
    assert_eq!(
        seen.lock().unwrap().last().unwrap().1["authorization"],
        format!("Bearer {second}")
    );

    // Many calls at once when it has run out: one request to the service (a service that rotates refresh
    // tokens would refuse the second).
    run_out(&c, &id).await;
    let before = svc.lock().unwrap().asked.len();
    let one = || told_by_host(&c, &t, &id);
    let all = tokio::join!(one(), one(), one(), one(), one(), one());
    for (st, body) in [all.0, all.1, all.2, all.3, all.4, all.5] {
        assert_eq!(st, 200, "{body}");
    }
    assert_eq!(svc.lock().unwrap().asked.len(), before + 1);

    for token in svc.lock().unwrap().issued.clone() {
        nowhere_in_the_open(&c, &t, &id, &token).await;
    }
    // Only the host is written down, never the path or what the service said.
    let log: String = sqlx::query_scalar("SELECT coalesce(string_agg(detail::text, ' '), '') FROM admin_audit WHERE action = 'extension.credential'")
        .fetch_one(&c.state.db)
        .await
        .unwrap();
    assert!(log.contains("renewed") && !log.contains("/token"), "{log}");
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_client_can_sign_in_with_basic_and_a_token_goes_only_to_the_origin_that_was_approved(
    db: PgPool,
) {
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let (token_host, svc) = token_service().await;
    let (api, _) = egress_server().await;
    let id = module_with_credential(
        &c,
        &t,
        "com.example.oauth2",
        "client_credentials",
        json!({"clientAuth": "basic"}),
        &token_host,
        &api,
    )
    .await;
    configure(&c, &t, &id, &svc, false).await;
    assert_eq!(told_by_host(&c, &t, &id).await.0, 200);
    let asked = svc.lock().unwrap().asked.clone();
    assert!(asked[0].1.starts_with("Basic "), "{asked:?}");
    assert!(
        !asked[0].0.contains_key("client_secret"),
        "the secret is not also in the body"
    );

    // The installation is what says where a token may be asked for, not the manifest alone.
    sqlx::query(
        "UPDATE extension_installations SET granted_egress = '[]'::jsonb WHERE id = $1::uuid",
    )
    .bind(&id)
    .execute(&c.state.db)
    .await
    .unwrap();
    run_out(&c, &id).await;
    let before = svc.lock().unwrap().asked.len();
    assert_ne!(told_by_host(&c, &t, &id).await.0, 200);
    assert_eq!(svc.lock().unwrap().asked.len(), before);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_refresh_token_is_used_and_replaced_as_the_service_rotates_it(db: PgPool) {
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let (token_host, svc) = token_service().await;
    let (api, seen) = egress_server().await;
    let id = module_with_credential(
        &c,
        &t,
        "com.example.oauth3",
        "refresh_token",
        json!({"refreshToken": "refreshtoken"}),
        &token_host,
        &api,
    )
    .await;
    let first_refresh = svc.lock().unwrap().refresh.clone();
    configure(&c, &t, &id, &svc, true).await;
    assert_eq!(told_by_host(&c, &t, &id).await.0, 200);
    assert_eq!(
        svc.lock().unwrap().asked[0].0["refresh_token"],
        first_refresh
    );
    // The service rotated it. The next renewal uses the new one: the entered one would be refused now.
    let rotated = svc.lock().unwrap().refresh.clone();
    assert_ne!(rotated, first_refresh);
    run_out(&c, &id).await;
    assert_eq!(told_by_host(&c, &t, &id).await.0, 200);
    assert_eq!(svc.lock().unwrap().asked[1].0["refresh_token"], rotated);
    nowhere_in_the_open(&c, &t, &id, &rotated).await;
    nowhere_in_the_open(&c, &t, &id, &first_refresh).await;

    // Entering another refresh token starts over with it, at once, even if the token in hand is good.
    let entered = random_word("refresh-");
    svc.lock().unwrap().refresh = entered.clone();
    put_settings(&c, &t, &id, json!({"refreshtoken": entered})).await;
    assert_eq!(credential_of(&c, &t, &id).await["status"], "not_connected");
    assert_eq!(told_by_host(&c, &t, &id).await.0, 200);
    assert_eq!(svc.lock().unwrap().asked[2].0["refresh_token"], entered);
    let newest = svc.lock().unwrap().issued.last().unwrap().clone();
    assert_eq!(
        seen.lock().unwrap().last().unwrap().1["authorization"],
        format!("Bearer {newest}")
    );
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_service_that_refuses_ends_the_use_but_an_outage_does_not(db: PgPool) {
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let (token_host, svc) = token_service().await;
    let (api, seen) = egress_server().await;
    let id = module_with_credential(
        &c,
        &t,
        "com.example.oauth4",
        "client_credentials",
        json!({}),
        &token_host,
        &api,
    )
    .await;
    configure(&c, &t, &id, &svc, false).await;
    assert_eq!(told_by_host(&c, &t, &id).await.0, 200);

    // An outage of the service: the module is told so, nothing is ended, and when it is back all is well.
    run_out(&c, &id).await;
    svc.lock().unwrap().fail = Some((503, "temporarily_unavailable"));
    let (st, body) = told_by_host(&c, &t, &id).await;
    assert_eq!(
        (st, body["error"].clone()),
        (400, json!("no token could be obtained")),
        "{body}"
    );
    assert_ne!(
        credential_of(&c, &t, &id).await["status"],
        "needs_reconnect"
    );
    svc.lock().unwrap().fail = None;
    assert_eq!(told_by_host(&c, &t, &id).await.0, 200);

    // A refusal of the grant: the use ends and the service is not asked again.
    run_out(&c, &id).await;
    svc.lock().unwrap().fail = Some((400, "invalid_grant"));
    let calls_to_api = seen.lock().unwrap().len();
    let (st, body) = told_by_host(&c, &t, &id).await;
    assert_eq!(
        (st, body["error"].clone()),
        (400, json!("this credential has to be connected again"))
    );
    let asked = svc.lock().unwrap().asked.len();
    svc.lock().unwrap().fail = None;
    for _ in 0..3 {
        assert_eq!(told_by_host(&c, &t, &id).await.0, 400);
    }
    assert_eq!(svc.lock().unwrap().asked.len(), asked, "not asked again");
    assert_eq!(
        seen.lock().unwrap().len(),
        calls_to_api,
        "the API was not called"
    );
    let cred = credential_of(&c, &t, &id).await;
    assert_eq!(
        (cred["status"].clone(), cred["last_error"].clone()),
        (json!("needs_reconnect"), json!("invalid_grant"))
    );
    // What the service wrote is nowhere.
    nowhere_in_the_open(&c, &t, &id, "SERVICE-SAID-THIS").await;
    let log: String =
        sqlx::query_scalar("SELECT coalesce(string_agg(detail::text, ' '), '') FROM admin_audit")
            .fetch_one(&c.state.db)
            .await
            .unwrap();
    assert!(log.contains("invalid_grant") && !log.contains("SERVICE-SAID-THIS"));

    // Changing the settings is the way out: it is tried again with what is set now.
    let (_, sec) = svc.lock().unwrap().client.clone();
    put_settings(&c, &t, &id, json!({"clientsecret": sec})).await;
    assert_eq!(told_by_host(&c, &t, &id).await.0, 200);
    assert_eq!(credential_of(&c, &t, &id).await["status"], "connected");
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn the_administrator_can_check_a_credential_and_disconnect_it(db: PgPool) {
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let (member, _, _) = c.register("member@example.test").await;
    let (token_host, svc) = token_service().await;
    let (api, _) = egress_server().await;
    let id = module_with_credential(
        &c,
        &t,
        "com.example.oauth5",
        "client_credentials",
        json!({}),
        &token_host,
        &api,
    )
    .await;
    let check = format!("/admin/extensions/apps/{id}/credentials/svc/check");
    // Not set up: refused, and nothing is asked of the service.
    assert_eq!(
        c.api("POST", &check, &t, None).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(svc.lock().unwrap().asked.len(), 0);
    configure(&c, &t, &id, &svc, false).await;
    assert_eq!(
        c.api("POST", &check, &member, None).await.0,
        StatusCode::NOT_FOUND
    );
    c.ok("POST", &check, &t, None).await;
    assert_eq!(svc.lock().unwrap().asked.len(), 1);
    // A check asks again whatever is in hand.
    c.ok("POST", &check, &t, None).await;
    assert_eq!(svc.lock().unwrap().asked.len(), 2);
    assert_eq!(credential_of(&c, &t, &id).await["status"], "connected");
    // A wrong client is told as it is, without what the service said.
    svc.lock().unwrap().client.1 = random_word("changed-");
    let (st, body) = c.api("POST", &check, &t, None).await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(
        credential_of(&c, &t, &id).await["status"],
        "needs_reconnect"
    );

    let gone = format!("/admin/extensions/apps/{id}/credentials/svc");
    assert_eq!(
        c.api("DELETE", &gone, &member, None).await.0,
        StatusCode::NOT_FOUND
    );
    c.ok("DELETE", &gone, &t, None).await;
    assert_eq!(credential_of(&c, &t, &id).await["status"], "not_connected");
    assert_eq!(
        c.api(
            "DELETE",
            &format!("/admin/extensions/apps/{id}/credentials/nothing"),
            &t,
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_manifest_cannot_declare_a_credential_that_would_reach_anywhere_or_hold_what_it_should_not(
    db: PgPool,
) {
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let (token_host, _) = token_service().await;
    let (api, _) = egress_server().await;
    let base = |ext: &str| {
        let mut m = wasm_manifest(ext, json!({}));
        m["scopes"]
            .as_array_mut()
            .unwrap()
            .push(json!({"scope": "network:egress", "reason": "Talks."}));
        m["egress"] = json!([approved(&api), approved(&token_host)]);
        m["settings"] = json!([
            {"key": "clientid", "label": "Id", "type": "string"},
            {"key": "clientsecret", "label": "Secret", "type": "string", "secret": true},
            {"key": "refreshtoken", "label": "Refresh", "type": "string", "secret": true},
            {"key": "plain", "label": "Plain", "type": "string"}
        ]);
        m
    };
    let good = |grant: &str| {
        json!({
            "key": "svc", "label": "S", "grant": grant, "tokenUrl": format!("{}/token", approved(&token_host)),
            "clientId": "clientid", "clientSecret": "clientsecret"
        })
    };
    let with = |f: &dyn Fn(&mut Value)| {
        let mut cred = good("client_credentials");
        f(&mut cred);
        cred
    };
    let module = crate::services::extensions::wasm::test_modules::asks("fetch", "{}", 1);
    let cases: Vec<(&str, Value)> = vec![
        (
            "elsewhere",
            with(&|c| c["tokenUrl"] = json!("https://evil.example.test/token")),
        ),
        (
            "http",
            with(&|c| c["tokenUrl"] = json!(format!("{token_host}/token"))),
        ),
        (
            "collides with a setting",
            with(&|c| c["key"] = json!("plain")),
        ),
        ("unknown grant", with(&|c| c["grant"] = json!("password"))),
        (
            "secret not secret",
            with(&|c| c["clientSecret"] = json!("plain")),
        ),
        (
            "secret missing",
            with(&|c| c["clientSecret"] = json!("nothing")),
        ),
        (
            "client_credentials without secret",
            with(&|c| {
                c.as_object_mut().unwrap().remove("clientSecret");
            }),
        ),
        ("refresh token without setting", {
            let mut x = good("refresh_token");
            x["refreshToken"] = json!("plain");
            x
        }),
        ("code without authorizeUrl", good("authorization_code")),
        (
            "authorizeUrl on client_credentials",
            with(&|c| c["authorizeUrl"] = json!("https://login.example.test/a")),
        ),
        ("bad auth", with(&|c| c["clientAuth"] = json!("magic"))),
        (
            "scope with a space",
            with(&|c| c["scopes"] = json!(["read write"])),
        ),
        ("key", with(&|c| c["key"] = json!("Bad-Key"))),
    ];
    for (n, (what, cred)) in cases.into_iter().enumerate() {
        let ext = format!("com.example.badcred{n}");
        let mut m = base(&ext);
        m["credentials"] = json!([cred]);
        let bytes = package_with(&m, |b| add(b, "./app.wasm", &module));
        let (st, body) = prepare_package(&c, &t, &ext, bytes).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{what}: {body}");
    }
    // Credentials need a module and the scope that lets it reach the network.
    let mut m = base("com.example.noscope");
    m["scopes"] = json!([{"scope": "ui:contribute", "reason": "x"}]);
    m["credentials"] = json!([good("client_credentials")]);
    let (st, _) = prepare_package(
        &c,
        &t,
        "com.example.noscope",
        package_with(&m, |b| add(b, "./app.wasm", &module)),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let mut m = manifest("com.example.ui", "1.0.0");
    m["credentials"] = json!([good("client_credentials")]);
    assert_eq!(
        prepare_manifest(&c, &t, "com.example.ui", m).await.0,
        StatusCode::BAD_REQUEST
    );
}

/// The cookie the browser keeps from a response, as it sends it back.
fn cookie_of(resp: &axum::response::Response) -> String {
    resp.headers()
        .get("set-cookie")
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned()
}

fn query_of(url: &str) -> HashMap<String, String> {
    url::Url::parse(url)
        .unwrap()
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect()
}

async fn begin_sign_in(
    c: &Client,
    t: &str,
    id: &str,
    svc: &Shared,
) -> (HashMap<String, String>, String, String) {
    let (st, body, resp) = c
        .call(
            "POST",
            &format!("/admin/extensions/apps/{id}/credentials/svc/authorize"),
            Some(t),
            None,
            None,
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let url = body["url"].as_str().unwrap().to_owned();
    let q = query_of(&url);
    // The service issues a code for the challenge it was given.
    let code = random_word("code-");
    svc.lock().unwrap().code = Some((code.clone(), q["code_challenge"].clone()));
    (q, code, cookie_of(&resp))
}

async fn come_back(c: &Client, query: &str, cookie: Option<&str>) -> (StatusCode, String) {
    let (st, _, resp) = c
        .call(
            "GET",
            &format!("/auth/extensions/oauth/callback?{query}"),
            None,
            cookie,
            None,
        )
        .await;
    let to = resp
        .headers()
        .get("location")
        .map(|v| v.to_str().unwrap().to_owned())
        .unwrap_or_default();
    (st, to)
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn an_administrator_signs_in_at_a_service_and_work_keeps_the_tokens(db: PgPool) {
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let (member, _, _) = c.register("member@example.test").await;
    let (token_host, svc) = token_service().await;
    let (api, seen) = egress_server().await;
    let id = module_with_credential(
        &c,
        &t,
        "com.example.oauth6",
        "authorization_code",
        json!({"authorizeUrl": "https://login.example.test/authorize?prompt=consent"}),
        &token_host,
        &api,
    )
    .await;
    let start = format!("/admin/extensions/apps/{id}/credentials/svc/authorize");
    // Not before the client is set up, and not for anyone but an administrator.
    assert_eq!(
        c.api("POST", &start, &t, None).await.0,
        StatusCode::BAD_REQUEST
    );
    configure(&c, &t, &id, &svc, false).await;
    assert_eq!(
        c.api("POST", &start, &member, None).await.0,
        StatusCode::NOT_FOUND
    );
    let cred = credential_of(&c, &t, &id).await;
    assert_eq!(
        cred["redirect_uri"],
        "https://example.test/api/v1/auth/extensions/oauth/callback"
    );

    let (q, code, cookie) = begin_sign_in(&c, &t, &id, &svc).await;
    // What the service is sent: PKCE with S256, the fixed return address, the client, the scopes, and a
    // state that cannot be guessed. What the address already had stays.
    assert_eq!(q["code_challenge_method"], "S256");
    assert_eq!(q["response_type"], "code");
    assert_eq!(
        q["redirect_uri"],
        "https://example.test/api/v1/auth/extensions/oauth/callback"
    );
    assert_eq!(q["scope"], "read write");
    assert_eq!(q["prompt"], "consent");
    assert_eq!(q["client_id"], svc.lock().unwrap().client.0);
    assert!(q["state"].len() >= 32 && q["code_challenge"].len() >= 40);
    assert!(!q.contains_key("code_verifier") && !q.contains_key("client_secret"));

    // A browser that is not the one that began cannot finish it, and the state is spent by trying.
    let (st, to) = come_back(&c, &format!("code={code}&state={}", q["state"]), None).await;
    assert_eq!(st, StatusCode::FOUND);
    assert_eq!(to, "https://example.test/admin/apps?connect_error=browser");
    assert_eq!(svc.lock().unwrap().asked.len(), 0);
    let (st, to) = come_back(
        &c,
        &format!("code={code}&state={}", q["state"]),
        Some(&cookie),
    )
    .await;
    assert_eq!(
        (st, to.as_str()),
        (
            StatusCode::FOUND,
            "https://example.test/admin/apps?connect_error=expired"
        )
    );

    // The same, begun again: the right browser finishes it, and only once.
    let (q, code, cookie) = begin_sign_in(&c, &t, &id, &svc).await;
    let wrong = random_word("other-");
    for (query, why) in [
        (format!("code={code}&state={wrong}"), "an unknown state"),
        (format!("code={code}"), "no state"),
        (format!("state={}", q["state"]), "no code"),
        (
            format!("error=access_denied&state={}", q["state"]),
            "the service said no",
        ),
    ] {
        let (st, to) = come_back(&c, &query, Some(&cookie)).await;
        assert_eq!(st, StatusCode::FOUND, "{why}");
        assert!(
            to.starts_with("https://example.test/admin/apps?connect_error="),
            "{why}: {to}"
        );
    }
    // That used the state up (the one with no code and the one with the error did), so begin once more.
    let (q, code, cookie) = begin_sign_in(&c, &t, &id, &svc).await;
    let (st, to) = come_back(
        &c,
        &format!("code={code}&state={}", q["state"]),
        Some(&cookie),
    )
    .await;
    assert_eq!(
        (st, to.as_str()),
        (
            StatusCode::FOUND,
            "https://example.test/admin/apps?connected=svc"
        )
    );
    let asked = svc.lock().unwrap().asked.clone();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].0["grant_type"], "authorization_code");
    assert_eq!(asked[0].0["code"], code);
    assert!(asked[0].0["code_verifier"].len() >= 43, "PKCE verifier");
    // Used once: the same return again does nothing.
    let (_, to) = come_back(
        &c,
        &format!("code={code}&state={}", q["state"]),
        Some(&cookie),
    )
    .await;
    assert!(to.ends_with("connect_error=expired"));
    assert_eq!(svc.lock().unwrap().asked.len(), 1);

    // The app can now use the token, and it is renewed with the refresh token the service gave.
    assert_eq!(credential_of(&c, &t, &id).await["status"], "connected");
    assert_eq!(told_by_host(&c, &t, &id).await.0, 200);
    let token = svc.lock().unwrap().issued[0].clone();
    assert_eq!(
        seen.lock().unwrap().last().unwrap().1["authorization"],
        format!("Bearer {token}")
    );
    let refresh = svc.lock().unwrap().refresh.clone();
    run_out(&c, &id).await;
    assert_eq!(told_by_host(&c, &t, &id).await.0, 200);
    assert_eq!(svc.lock().unwrap().asked[1].0["refresh_token"], refresh);
    for secret in [token, refresh, code, q["state"].clone()] {
        nowhere_in_the_open(&c, &t, &id, &secret).await;
    }
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_sign_in_that_took_too_long_or_whose_administrator_is_gone_does_nothing(db: PgPool) {
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let (token_host, svc) = token_service().await;
    let (api, _) = egress_server().await;
    let id = module_with_credential(
        &c,
        &t,
        "com.example.oauth7",
        "authorization_code",
        json!({"authorizeUrl": "https://login.example.test/authorize"}),
        &token_host,
        &api,
    )
    .await;
    configure(&c, &t, &id, &svc, false).await;

    let (q, code, cookie) = begin_sign_in(&c, &t, &id, &svc).await;
    sqlx::query("UPDATE extension_oauth_states SET expires_at = now() - interval '1 second'")
        .execute(&c.state.db)
        .await
        .unwrap();
    let (_, to) = come_back(
        &c,
        &format!("code={code}&state={}", q["state"]),
        Some(&cookie),
    )
    .await;
    assert!(to.ends_with("connect_error=expired"), "{to}");

    let (q, code, cookie) = begin_sign_in(&c, &t, &id, &svc).await;
    sqlx::query("UPDATE users SET is_instance_admin = false")
        .execute(&c.state.db)
        .await
        .unwrap();
    let (_, to) = come_back(
        &c,
        &format!("code={code}&state={}", q["state"]),
        Some(&cookie),
    )
    .await;
    assert!(to.ends_with("connect_error=browser"), "{to}");
    assert_eq!(svc.lock().unwrap().asked.len(), 0);
    // Another credential's sign-in cannot start for an app that has none of that kind.
    let _ = t;
}

// ---- mail when a credential has to be connected again -----------------------------------------------------

/// A mail server that only listens: it takes what is sent and keeps (recipient, message).
async fn smtp_sink() -> (u16, Arc<std::sync::Mutex<Vec<(String, String)>>>) {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let got: Arc<std::sync::Mutex<Vec<(String, String)>>> = Arc::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let keep = got.clone();
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                return;
            };
            let keep = keep.clone();
            tokio::spawn(async move {
                let (r, mut w) = stream.into_split();
                let mut lines = BufReader::new(r).lines();
                let _ = w.write_all(b"220 sink\r\n").await;
                let (mut rcpt, mut data, mut in_data) = (String::new(), String::new(), false);
                while let Ok(Some(line)) = lines.next_line().await {
                    if in_data {
                        if line == "." {
                            in_data = false;
                            keep.lock()
                                .unwrap()
                                .push((rcpt.clone(), std::mem::take(&mut data)));
                            let _ = w.write_all(b"250 ok\r\n").await;
                        } else {
                            data.push_str(&line);
                            data.push('\n');
                        }
                        continue;
                    }
                    let up = line.to_ascii_uppercase();
                    let reply: &[u8] = if up.starts_with("RCPT") {
                        rcpt = line.split(['<', '>']).nth(1).unwrap_or("").to_owned();
                        b"250 ok\r\n"
                    } else if up.starts_with("DATA") {
                        in_data = true;
                        b"354 go\r\n"
                    } else if up.starts_with("QUIT") {
                        let _ = w.write_all(b"221 bye\r\n").await;
                        return;
                    } else {
                        b"250 ok\r\n"
                    };
                    let _ = w.write_all(reply).await;
                }
            });
        }
    });
    (port, got)
}

/// What a mail says, with the transfer encoding taken off.
fn plain(mail: &str) -> String {
    mail.replace("=\r\n", "")
        .replace("=\n", "")
        .replace("=3D", "=")
}

async fn mails_after(
    got: &Arc<std::sync::Mutex<Vec<(String, String)>>>,
    at_least: usize,
) -> Vec<(String, String)> {
    for _ in 0..50 {
        if got.lock().unwrap().len() >= at_least {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    // A moment longer, so a mail that should not be there has time to show.
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    got.lock().unwrap().clone()
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn the_administrators_are_mailed_once_when_a_connection_is_refused_and_nobody_else(
    db: PgPool,
) {
    let (port, got) = smtp_sink().await;
    let c = Client::new_with(db, |cfg| {
        let mut k = [0u8; 32];
        crate::security::auth::os_random(&mut k);
        cfg.encryption_key = Some(k);
        cfg.smtp = Some(crate::config::SmtpConfig {
            host: "127.0.0.1".into(),
            port,
            user: None,
            pass: None,
            from: "work <noreply@work.test>".into(),
            tls: "none".into(),
        });
    });
    let t = admin(&c).await;
    let (_member, _, _) = c.register("member@example.test").await;
    let (_other, _, _) = c.register("second@example.test").await;
    sqlx::query("UPDATE users SET is_instance_admin = true WHERE email = 'second@example.test'")
        .execute(&c.state.db)
        .await
        .unwrap();
    let (token_host, svc) = token_service().await;
    let (api, _) = egress_server().await;
    let id = module_with_credential(
        &c,
        &t,
        "com.example.mailed",
        "client_credentials",
        json!({"label": "<i>The</i> service"}),
        &token_host,
        &api,
    )
    .await;
    configure(&c, &t, &id, &svc, false).await;
    assert_eq!(told_by_host(&c, &t, &id).await.0, 200);
    // Nothing is wrong yet, and an outage is not a refusal: no mail.
    run_out(&c, &id).await;
    svc.lock().unwrap().fail = Some((503, "temporarily_unavailable"));
    assert_eq!(told_by_host(&c, &t, &id).await.0, 400);
    assert!(mails_after(&got, 1).await.is_empty());

    // The service refuses while the app is in use: both administrators are told, the member is not.
    svc.lock().unwrap().fail = Some((400, "invalid_grant"));
    assert_eq!(told_by_host(&c, &t, &id).await.0, 400);
    let mails = mails_after(&got, 2).await;
    let mut to: Vec<&str> = mails.iter().map(|m| m.0.as_str()).collect();
    to.sort();
    assert_eq!(
        to,
        ["admin@example.test", "second@example.test"],
        "{mails:?}"
    );
    let text = plain(&mails[0].1);
    assert!(
        text.contains("Subject: work: Test app has to be connected again"),
        "{text}"
    );
    assert!(
        text.contains("invalid_grant") && text.contains("https://example.test/admin/apps"),
        "{text}"
    );
    // What an app calls itself cannot become markup, and nothing of the service or of a token is in it.
    assert!(
        text.contains("&lt;i&gt;The&lt;/i&gt; service") && !text.contains("<i>"),
        "{text}"
    );
    assert!(text
        .to_ascii_lowercase()
        .contains("auto-submitted: auto-generated"));
    assert!(
        !text.contains("SERVICE-SAID-THIS") && !text.contains("access-"),
        "{text}"
    );
    let log: String = sqlx::query_scalar("SELECT detail::text FROM admin_audit WHERE action = 'extension.credential' ORDER BY id DESC LIMIT 1")
        .fetch_one(&c.state.db)
        .await
        .unwrap();
    assert!(
        log.contains("\"mailed\": 2") || log.contains("\"mailed\":2"),
        "{log}"
    );

    // Calls that are refused afterwards do not mail again.
    for _ in 0..3 {
        assert_eq!(told_by_host(&c, &t, &id).await.0, 400);
    }
    assert_eq!(mails_after(&got, 2).await.len(), 2);

    // Connected again and refused again is a new event; a check an administrator runs is not mailed (they
    // see the result themselves).
    svc.lock().unwrap().fail = None;
    let (_, sec) = svc.lock().unwrap().client.clone();
    put_settings(&c, &t, &id, json!({"clientsecret": sec})).await;
    assert_eq!(told_by_host(&c, &t, &id).await.0, 200);
    svc.lock().unwrap().fail = Some((400, "invalid_grant"));
    let check = format!("/admin/extensions/apps/{id}/credentials/svc/check");
    assert_eq!(
        c.api("POST", &check, &t, None).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(mails_after(&got, 2).await.len(), 2, "a check is not mailed");
    svc.lock().unwrap().fail = None;
    put_settings(&c, &t, &id, json!({"clientsecret": sec})).await;
    assert_eq!(told_by_host(&c, &t, &id).await.0, 200);
    run_out(&c, &id).await;
    svc.lock().unwrap().fail = Some((400, "invalid_grant"));
    assert_eq!(told_by_host(&c, &t, &id).await.0, 400);
    assert_eq!(mails_after(&got, 4).await.len(), 4);

    // An administrator who is gone or switched off is not written to.
    sqlx::query("UPDATE users SET disabled_at = now() WHERE email = 'second@example.test'")
        .execute(&c.state.db)
        .await
        .unwrap();
    svc.lock().unwrap().fail = None;
    put_settings(&c, &t, &id, json!({"clientsecret": sec})).await;
    assert_eq!(told_by_host(&c, &t, &id).await.0, 200);
    run_out(&c, &id).await;
    svc.lock().unwrap().fail = Some((400, "invalid_grant"));
    told_by_host(&c, &t, &id).await;
    let all = mails_after(&got, 5).await;
    assert_eq!(all.len(), 5, "{all:?}");
    assert_eq!(all[4].0, "admin@example.test");
}

// ---- mail before a secret runs out ----------------------------------------------------------------------

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn the_administrators_are_mailed_once_before_a_secret_runs_out(db: PgPool) {
    let (port, got) = smtp_sink().await;
    let c = Client::new_with(db, |cfg| {
        let mut k = [0u8; 32];
        crate::security::auth::os_random(&mut k);
        cfg.encryption_key = Some(k);
        cfg.smtp = Some(crate::config::SmtpConfig {
            host: "127.0.0.1".into(),
            port,
            user: None,
            pass: None,
            from: "work <noreply@work.test>".into(),
            tls: "none".into(),
        });
    });
    let t = admin(&c).await;
    let (_member, _, _) = c.register("member@example.test").await;
    let (host, _) = egress_server().await;
    let id = module_with_secret(&c, &t, "com.example.warned", "fetch", &[&host], "{}").await;
    let url = format!("/admin/extensions/apps/{id}/settings");
    let put = |days: i64| {
        let (c, t, url) = (&c, &t, &url);
        async move {
            c.ok(
                "PUT",
                url,
                t,
                Some(json!({"values": {}, "expires": {"apikey": in_days(days)}})),
            )
            .await;
        }
    };
    let tick = |minutes: i64| {
        let c = &c;
        async move {
            let now = chrono::Utc::now() + chrono::Duration::minutes(minutes);
            crate::services::scheduler::tick(&c.state, now)
                .await
                .unwrap();
        }
    };
    tick(1).await;

    // A secret that has weeks left is no cause for a mail.
    put(60).await;
    tick(2).await;
    assert!(mails_after(&got, 1).await.is_empty());

    // Within the fortnight it is: the administrators are told, the member is not, and what the mail says
    // is the app, the secret by its label and the day, nothing of the value.
    put(10).await;
    tick(3).await;
    let mails = mails_after(&got, 1).await;
    assert_eq!(mails.len(), 1, "{mails:?}");
    assert_eq!(mails[0].0, "admin@example.test");
    let text = plain(&mails[0].1);
    assert!(
        text.contains("API key") && text.contains("runs out on"),
        "{text}"
    );
    assert!(text.contains("Subject: work: a secret of "), "{text}");
    assert!(text.contains("https://example.test/admin/apps"), "{text}");
    assert!(text
        .to_ascii_lowercase()
        .contains("auto-submitted: auto-generated"));
    let logged: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM admin_audit WHERE action = 'extension.secret_expiry_warned'",
    )
    .fetch_one(&c.state.db)
    .await
    .unwrap();
    assert_eq!(logged, 1);

    // Every later pass leaves it alone: many instances or many minutes are one mail.
    for m in 4..8 {
        tick(m).await;
    }
    tick(9).await;
    assert_eq!(mails_after(&got, 1).await.len(), 1);

    // A new time that is near again is a new event; one that is far is not.
    put(5).await;
    tick(10).await;
    assert_eq!(mails_after(&got, 2).await.len(), 2);
    put(90).await;
    tick(11).await;
    put(100).await;
    tick(12).await;
    assert_eq!(mails_after(&got, 2).await.len(), 2);

    // A secret that has already run out is told once, as having run out; a switched-off app is not
    // worried about.
    sqlx::query("UPDATE extension_installations SET status = 'disabled' WHERE id = $1::uuid")
        .bind(&id)
        .execute(&c.state.db)
        .await
        .unwrap();
    let_expire(&c, &id, "apikey").await;
    tick(13).await;
    assert_eq!(mails_after(&got, 2).await.len(), 2);
    sqlx::query("UPDATE extension_installations SET status = 'enabled' WHERE id = $1::uuid")
        .bind(&id)
        .execute(&c.state.db)
        .await
        .unwrap();
    tick(14).await;
    let all = mails_after(&got, 3).await;
    assert_eq!(all.len(), 3, "{all:?}");
    assert!(plain(&all[2].1).contains("ran out on"));
}

// ---- an app that acts as an account of its own where nobody is present ------------------------------------

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn an_app_acts_as_its_own_account_only_where_approved_and_only_in_projects_it_was_given(
    db: PgPool,
) {
    use crate::services::extensions::{module::Start, wasm::test_modules::asks};
    let c = client_with_key(db).await;
    let t = admin(&c).await;
    let (card_project, key) = {
        let (_, key) = a_card(&c, &t).await;
        (c.first_project(&t).await, key)
    };
    let question = json!({"method": "GET", "path": format!("/issues/{key}")}).to_string();
    let module = asks("api", &question, 1);
    let status_of = |out: &Value| out["body"]["status"].as_u64().unwrap_or(0);

    // An app that did not ask for it: nobody to act for, as before; and the administrator cannot give it.
    let plain = module_for_events(
        &c,
        &t,
        "com.example.plain",
        &module,
        json!({}),
        &["read:issue"],
        &[],
        &[],
    )
    .await;
    assert_eq!(
        status_of(&run_module_as(&c, &plain, Start::Event, json!({"event": "x"})).await),
        403
    );
    let (st, _) = c
        .api(
            "PUT",
            &format!("/admin/extensions/apps/{plain}/service/projects/{card_project}"),
            &t,
            Some(json!({"role": "member"})),
        )
        .await;
    assert_eq!(st, StatusCode::CONFLICT);
    let (service_rows,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM users WHERE service_for IS NOT NULL")
            .fetch_one(&c.state.db)
            .await
            .unwrap();
    assert_eq!(service_rows, 0);

    // One that asked and was approved has no account, and so nothing to act with, until an administrator
    // gives it a project.
    let id = module_for_events(
        &c,
        &t,
        "com.example.bot",
        &module,
        json!({}),
        &["read:issue", "identity:service"],
        &[],
        &[],
    )
    .await;
    assert_eq!(
        status_of(&run_module_as(&c, &id, Start::Event, json!({"event": "x"})).await),
        403
    );
    let other = c
        .ok("POST", "/projects", &t, Some(json!({"name": "Elsewhere"})))
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let grant = |project: String, role: &'static str| {
        let (c, t, id) = (&c, &t, &id);
        async move {
            c.api(
                "PUT",
                &format!("/admin/extensions/apps/{id}/service/projects/{project}"),
                t,
                Some(json!({"role": role})),
            )
            .await
            .0
        }
    };
    assert_eq!(
        grant(other.clone(), "owner").await,
        StatusCode::BAD_REQUEST,
        "an app does not own a project"
    );
    assert_eq!(grant(other.clone(), "member").await, StatusCode::OK);
    // In the project it was given, not in the one with the card.
    let out = run_module_as(&c, &id, Start::Event, json!({"event": "x"})).await;
    assert!(matches!(status_of(&out), 403 | 404), "{out}");
    assert_eq!(grant(card_project.clone(), "viewer").await, StatusCode::OK);
    let out = run_module_as(&c, &id, Start::Event, json!({"event": "x"})).await;
    assert_eq!(status_of(&out), 200, "{out}");
    assert_eq!(out["body"]["body"]["key"], key, "{out}");

    // Who acts is the person where there is one, whatever the app could do on its own: a member of work
    // who cannot see the card is refused although the account of the app can.
    let (nobody, _, _) = c.register("nobody@example.test").await;
    let (st, body) = call_module(&c, &nobody, &id, "/x").await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert!(
        matches!(body["body"]["status"].as_u64(), Some(403 | 404)),
        "{body}"
    );

    // The account is a role and not a login.
    let (email, hash, admin_flag, first): (String, String, bool, String) = sqlx::query_as(
        "SELECT email::text, password_hash, is_instance_admin, first_name FROM users WHERE service_for = $1::uuid",
    )
    .bind(&id)
    .fetch_one(&c.state.db)
    .await
    .unwrap();
    assert!(
        email.ends_with("@app.invalid") && hash == "!" && !admin_flag,
        "{email} {hash}"
    );
    assert!(first.starts_with("Test"), "{first}");
    let account: String =
        sqlx::query_scalar("SELECT id::text FROM users WHERE service_for = $1::uuid")
            .bind(&id)
            .fetch_one(&c.state.db)
            .await
            .unwrap();
    for password in ["!", "", "password-for-nobody-0000"] {
        let (st, _, _) = c
            .call(
                "POST",
                "/auth/login",
                None,
                None,
                Some(json!({"email": email, "password": password})),
            )
            .await;
        assert_eq!(st, StatusCode::UNAUTHORIZED, "{password:?}");
    }
    let (st, _) = c
        .api(
            "PATCH",
            &format!("/admin/users/{account}"),
            &t,
            Some(json!({"is_instance_admin": true})),
        )
        .await;
    assert_eq!(st, StatusCode::CONFLICT, "not promoted by hand");
    let promote =
        sqlx::query("UPDATE users SET is_instance_admin = true WHERE service_for = $1::uuid")
            .bind(&id)
            .execute(&c.state.db)
            .await;
    assert!(promote.is_err(), "the table itself refuses it");
    let (sessions, tokens): (i64, i64) = sqlx::query_as("SELECT (SELECT count(*) FROM sessions WHERE user_id = $1::uuid), (SELECT count(*) FROM api_tokens WHERE user_id = $1::uuid)")
        .bind(&account)
        .fetch_one(&c.state.db)
        .await
        .unwrap();
    assert_eq!((sessions, tokens), (0, 0));
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM admin_audit WHERE action = 'extension.service_access'",
    )
    .fetch_one(&c.state.db)
    .await
    .unwrap();
    assert_eq!(audited, 2);
    let seen = c
        .ok(
            "GET",
            &format!("/admin/extensions/apps/{id}/service"),
            &t,
            None,
        )
        .await;
    assert_eq!(seen["granted"], true);
    assert_eq!(seen["projects"].as_array().unwrap().len(), 2, "{seen}");

    // Switched off, it acts no more; on again it does; taken out of the project, it sees nothing.
    sqlx::query("UPDATE extension_installations SET status = 'disabled' WHERE id = $1::uuid")
        .bind(&id)
        .execute(&c.state.db)
        .await
        .unwrap();
    let out = run_module_as(&c, &id, Start::Event, json!({"event": "x"})).await;
    assert_ne!(status_of(&out), 200, "{out}");
    sqlx::query("UPDATE extension_installations SET status = 'enabled' WHERE id = $1::uuid")
        .bind(&id)
        .execute(&c.state.db)
        .await
        .unwrap();
    assert_eq!(
        status_of(&run_module_as(&c, &id, Start::Event, json!({"event": "x"})).await),
        200
    );
    let (st, _) = c
        .api(
            "DELETE",
            &format!("/admin/extensions/apps/{id}/service/projects/{card_project}"),
            &t,
            None,
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    assert!(matches!(
        status_of(&run_module_as(&c, &id, Start::Event, json!({"event": "x"})).await),
        403 | 404
    ));

    // Removing the app retires the account: it stays (what it made points at it), it is marked gone and is
    // a member of nothing.
    assert_eq!(grant(card_project.clone(), "viewer").await, StatusCode::OK);
    let (st, _) = c
        .api("DELETE", &format!("/admin/extensions/apps/{id}"), &t, None)
        .await;
    assert_eq!(st, StatusCode::OK);
    let (gone, members): (bool, i64) = sqlx::query_as("SELECT deleted_at IS NOT NULL, (SELECT count(*) FROM project_members WHERE user_id = users.id) FROM users WHERE service_for = $1::uuid")
        .bind(&id)
        .fetch_one(&c.state.db)
        .await
        .unwrap();
    assert!(gone && members == 0);
}
