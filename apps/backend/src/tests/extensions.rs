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
