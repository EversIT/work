//! Imports from Jira and Confluence: the admin flow, the credentials, the worker and the report,
//! against a stand-in Jira Data Center served on this machine.

use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{services::import, tests::harness::Client};

/// A made-up token for the stand-in server, new for every run.
fn token() -> String {
    let mut b = [0u8; 16];
    crate::security::auth::os_random(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn random_key() -> [u8; 32] {
    let mut k = [0u8; 32];
    crate::security::auth::os_random(&mut k);
    k
}

#[derive(Clone)]
struct Fake {
    token: String,
    searches: Arc<AtomicUsize>,
}

fn authorised(f: &Fake, h: &HeaderMap) -> bool {
    h.get("authorization").and_then(|v| v.to_str().ok()) == Some(&format!("Bearer {}", f.token))
}

/// Jira Data Center as far as the import's first phase needs it. The first search answers 429.
async fn fake_jira(f: Fake) -> String {
    async fn myself(State(f): State<Fake>, h: HeaderMap) -> Response {
        if !authorised(&f, &h) {
            return StatusCode::UNAUTHORIZED.into_response();
        }
        Json(json!({"displayName": "Import Bot", "emailAddress": "bot@example.test"}))
            .into_response()
    }
    async fn projects(State(f): State<Fake>, h: HeaderMap) -> Response {
        if !authorised(&f, &h) {
            return StatusCode::UNAUTHORIZED.into_response();
        }
        Json(json!([
            {"id": "10000", "key": "ENG", "name": "Engineering"},
            {"id": "10001", "key": "OPS", "name": "Operations"}
        ]))
        .into_response()
    }
    async fn search(
        State(f): State<Fake>,
        h: HeaderMap,
        Query(q): Query<std::collections::HashMap<String, String>>,
    ) -> Response {
        if !authorised(&f, &h) {
            return StatusCode::UNAUTHORIZED.into_response();
        }
        if f.searches.fetch_add(1, Ordering::SeqCst) == 0 {
            return (StatusCode::TOO_MANY_REQUESTS, [("retry-after", "0")]).into_response();
        }
        let jql = q.get("jql").cloned().unwrap_or_default();
        let total = if jql.contains("\"ENG\"") {
            42
        } else if jql.contains("\"OPS\"") {
            7
        } else {
            return StatusCode::NOT_FOUND.into_response();
        };
        Json(json!({"total": total, "issues": []})).into_response()
    }
    let app = Router::new()
        .route("/rest/api/2/myself", get(myself))
        .route("/rest/api/2/project", get(projects))
        .route("/rest/api/2/search", get(search))
        .with_state(f);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn an_import_is_set_up_tested_chosen_dry_run_and_run_by_an_admin(db: PgPool) {
    let key = random_key();
    let c = Client::new_with(db, move |cfg| cfg.encryption_key = Some(key));
    let (admin, _, _) = c.register("admin@example.test").await;
    let (member, _, _) = c.register("member@example.test").await;
    let project = c.first_project(&admin).await;
    let secret = token();
    let fake = Fake {
        token: secret.clone(),
        searches: Arc::new(AtomicUsize::new(0)),
    };
    let site = fake_jira(fake).await;

    // Only instance administrators see the import area.
    assert_eq!(
        c.api("GET", "/admin/imports", &member, None).await.0,
        StatusCode::NOT_FOUND
    );

    let created = c
        .ok(
            "POST",
            "/admin/imports",
            &admin,
            Some(json!({"source": "jira", "site": format!("{site}/"), "token": secret, "target_project_id": project})),
        )
        .await;
    let id = created["id"].as_str().unwrap().to_owned();
    assert_eq!(created["flavor"], "datacenter");
    assert_eq!(created["site"], site);
    assert_eq!(created["auth_kind"], "bearer");
    assert_eq!(created["status"], "draft");
    assert_eq!(
        created["credential_hint"],
        format!("…{}", &secret[secret.len() - 4..])
    );
    // The token is stored encrypted, never in the clear, and never sent back.
    let stored: Vec<u8> = sqlx::query_scalar("SELECT secret FROM import_jobs WHERE id = $1")
        .bind(Uuid::parse_str(&id).unwrap())
        .fetch_one(&c.state.db)
        .await
        .unwrap();
    assert!(!stored.windows(secret.len()).any(|w| w == secret.as_bytes()));
    assert!(!created.to_string().contains(&secret));

    // The sign-in works and the projects can be chosen from, with counts (after one 429).
    let me = c
        .ok("POST", &format!("/admin/imports/{id}/test"), &admin, None)
        .await;
    assert_eq!(me["name"], "Import Bot");
    let sources = c
        .ok(
            "GET",
            &format!("/admin/imports/{id}/sources?counts=true"),
            &admin,
            None,
        )
        .await;
    let counts: Vec<(String, Value)> = sources
        .as_array()
        .unwrap()
        .iter()
        .map(|s| (s["key"].as_str().unwrap().to_owned(), s["count"].clone()))
        .collect();
    assert_eq!(
        counts,
        [("ENG".into(), json!(42)), ("OPS".into(), json!(7))]
    );

    // Nothing chosen yet: it cannot start. Then ENG and a project that is gone.
    let (st, _) = c
        .api(
            "POST",
            &format!("/admin/imports/{id}/start"),
            &admin,
            Some(json!({})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    c.ok(
        "PATCH",
        &format!("/admin/imports/{id}"),
        &admin,
        Some(json!({"options": {"selection": ["ENG", "GONE"], "requests_per_second": 50}})),
    )
    .await;

    // A dry run counts and reports, and keeps the credentials for the real run.
    let started = c
        .ok(
            "POST",
            &format!("/admin/imports/{id}/start"),
            &admin,
            Some(json!({"dry_run": true})),
        )
        .await;
    assert_eq!(
        (started["status"].clone(), started["dry_run"].clone()),
        (json!("running"), json!(true))
    );
    let job = Uuid::parse_str(&id).unwrap();
    assert_eq!(import::claim(&c.state).await.unwrap(), Some(job));
    assert_eq!(
        import::claim(&c.state).await.unwrap(),
        None,
        "a job runs on one worker only"
    );
    import::process(&c.state, job).await.unwrap();
    let done = c
        .ok("GET", &format!("/admin/imports/{id}"), &admin, None)
        .await;
    assert_eq!(done["status"], "completed");
    assert_eq!(done["counts"]["source_items"], 42);
    assert_eq!(done["counts"]["problems"], 1);
    assert_eq!(done["has_credentials"], true);
    let problems = c
        .ok(
            "GET",
            &format!("/admin/imports/{id}/problems"),
            &admin,
            None,
        )
        .await;
    assert_eq!(problems[0]["source_id"], "GONE");
    assert_eq!(problems[0]["severity"], "error");

    // The real run starts over (with a fresh report) and drops the credentials when it ends.
    c.ok(
        "POST",
        &format!("/admin/imports/{id}/start"),
        &admin,
        Some(json!({"dry_run": false})),
    )
    .await;
    import::process(&c.state, job).await.unwrap();
    let done = c
        .ok("GET", &format!("/admin/imports/{id}"), &admin, None)
        .await;
    assert_eq!(
        (done["status"].clone(), done["has_credentials"].clone()),
        (json!("completed"), json!(false))
    );
    assert_eq!(
        done["counts"]["problems"], 1,
        "the report of the earlier run is replaced"
    );
    let (st, out) = c
        .api(
            "POST",
            &format!("/admin/imports/{id}/start"),
            &admin,
            Some(json!({})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{out}");

    // Every step is in the audit log, without the token.
    let audit = c.ok("GET", "/admin/audit", &admin, None).await.to_string();
    for action in ["import.create", "import.start"] {
        assert!(audit.contains(action), "{action}");
    }
    assert!(!audit.contains(&secret));
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn imports_can_be_paused_resumed_and_cancelled_and_refuse_bad_input(db: PgPool) {
    let key = random_key();
    let c = Client::new_with(db, move |cfg| cfg.encryption_key = Some(key));
    let (admin, _, _) = c.register("admin@example.test").await;
    let project = c.first_project(&admin).await;
    let secret = token();
    let site = fake_jira(Fake {
        token: secret.clone(),
        searches: Arc::new(AtomicUsize::new(1)),
    })
    .await;
    let body = |extra: Value| {
        let mut b =
            json!({"source": "jira", "site": site, "token": secret, "target_project_id": project});
        b.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        b
    };

    // Bad input is refused before anything is stored.
    for (extra, why) in [
        (json!({"source": "github"}), "source"),
        (json!({"site": "ftp://x.example"}), "scheme"),
        (
            json!({"site": "https://acme.atlassian.net"}),
            "cloud needs an e-mail address",
        ),
        (json!({"token": ""}), "token"),
        (json!({"options": {"concurrency": 99}}), "options"),
        (json!({"target_project_id": Uuid::new_v4()}), "project"),
    ] {
        let (st, out) = c
            .api("POST", "/admin/imports", &admin, Some(body(extra)))
            .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{why}: {out}");
    }

    let id = c
        .ok("POST", "/admin/imports", &admin, Some(body(json!({}))))
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    c.ok(
        "PATCH",
        &format!("/admin/imports/{id}"),
        &admin,
        Some(json!({"options": {"selection": ["ENG", "OPS"]}})),
    )
    .await;
    c.ok(
        "POST",
        &format!("/admin/imports/{id}/start"),
        &admin,
        Some(json!({})),
    )
    .await;
    // Paused before the worker got to it: it does nothing until resumed, then finishes.
    c.ok("POST", &format!("/admin/imports/{id}/pause"), &admin, None)
        .await;
    let job = Uuid::parse_str(&id).unwrap();
    assert_eq!(import::claim(&c.state).await.unwrap(), None);
    assert_eq!(
        c.api(
            "PATCH",
            &format!("/admin/imports/{id}"),
            &admin,
            Some(json!({"options": {"selection": ["ENG"]}}))
        )
        .await
        .0,
        StatusCode::OK,
        "a paused import can be changed"
    );
    c.ok("POST", &format!("/admin/imports/{id}/resume"), &admin, None)
        .await;
    assert_eq!(
        c.api("DELETE", &format!("/admin/imports/{id}"), &admin, None)
            .await
            .0,
        StatusCode::CONFLICT,
        "a running import is not deleted"
    );
    import::process(&c.state, job).await.unwrap();
    assert_eq!(
        c.ok("GET", &format!("/admin/imports/{id}"), &admin, None)
            .await["status"],
        "completed"
    );

    // Wrong credentials: the test says so in plain words; a new token fixes it.
    let other = c
        .ok(
            "POST",
            "/admin/imports",
            &admin,
            Some(body(json!({"token": "wrong"}))),
        )
        .await;
    let other_id = other["id"].as_str().unwrap();
    let (st, out) = c
        .api(
            "POST",
            &format!("/admin/imports/{other_id}/test"),
            &admin,
            None,
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert!(out.to_string().contains("sign-in failed"), "{out}");
    c.ok(
        "PATCH",
        &format!("/admin/imports/{other_id}"),
        &admin,
        Some(json!({"token": secret})),
    )
    .await;
    c.ok(
        "POST",
        &format!("/admin/imports/{other_id}/test"),
        &admin,
        None,
    )
    .await;

    // Cancelling drops the credentials for good.
    let cancelled = c
        .ok(
            "POST",
            &format!("/admin/imports/{other_id}/cancel"),
            &admin,
            None,
        )
        .await;
    assert_eq!(
        (
            cancelled["status"].clone(),
            cancelled["has_credentials"].clone()
        ),
        (json!("cancelled"), json!(false))
    );
    c.ok(
        "DELETE",
        &format!("/admin/imports/{other_id}"),
        &admin,
        None,
    )
    .await;
    assert_eq!(
        c.api("GET", &format!("/admin/imports/{other_id}"), &admin, None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn internal_addresses_need_the_instance_to_allow_them(db: PgPool) {
    let key = random_key();
    let c = Client::new_with(db, move |cfg| {
        cfg.encryption_key = Some(key);
        cfg.import_allow_private = false;
    });
    let (admin, _, _) = c.register("admin@example.test").await;
    let project = c.first_project(&admin).await;
    let secret = token();
    let site = fake_jira(Fake {
        token: secret.clone(),
        searches: Arc::new(AtomicUsize::new(1)),
    })
    .await;
    let id = c
        .ok(
            "POST",
            "/admin/imports",
            &admin,
            Some(json!({"source": "jira", "site": site, "token": secret, "target_project_id": project})),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (st, out) = c
        .api("POST", &format!("/admin/imports/{id}/test"), &admin, None)
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert!(out.to_string().contains("not allowed"), "{out}");
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn without_an_encryption_key_imports_are_unavailable(db: PgPool) {
    let c = Client::new(db); // no WORK_ENCRYPTION_KEY
    let (admin, _, _) = c.register("admin@example.test").await;
    let project = c.first_project(&admin).await;
    let (st, _) = c
        .api(
            "POST",
            "/admin/imports",
            &admin,
            Some(json!({"source": "jira", "site": "https://jira.example.test", "token": token(), "target_project_id": project})),
        )
        .await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE);
}
