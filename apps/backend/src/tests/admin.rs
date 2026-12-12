//! The admin panel's API: who may use it, branding, user management and the audit log.

use axum::http::StatusCode;
use serde_json::{json, Value};
use sqlx::PgPool;

use crate::tests::harness::Client;

const PNG: [u8; 12] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3, 4];

async fn put_raw(c: &Client, token: &str, uri: &str, body: Vec<u8>) -> StatusCode {
    c.raw("PUT", uri, token, "application/octet-stream", body)
        .await
        .status()
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn only_admins_get_in_and_everything_they_change_is_logged(db: PgPool) {
    let c = Client::new(db.clone());
    // The first account of an instance is its administrator; later ones are not.
    let (admin, _, admin_id) = c.register("admin@example.test").await;
    let (user, _, user_id) = c.register("user@example.test").await;
    assert_eq!(
        c.ok("GET", "/me", &admin, None).await["is_instance_admin"],
        true
    );
    assert_eq!(
        c.ok("GET", "/me", &user, None).await["is_instance_admin"],
        false
    );

    // The admin area does not exist for everybody else: 404, not 403.
    for (method, uri) in [
        ("GET", "/admin/overview"),
        ("GET", "/admin/users"),
        ("GET", "/admin/projects"),
        ("GET", "/admin/audit"),
    ] {
        assert_eq!(
            c.api(method, uri, &user, None).await.0,
            StatusCode::NOT_FOUND,
            "{uri}"
        );
        assert_eq!(
            c.call(method, uri, None, None, None).await.0,
            StatusCode::UNAUTHORIZED,
            "{uri}"
        );
    }
    assert_eq!(
        c.api(
            "PATCH",
            "/admin/branding",
            &user,
            Some(json!({"title": "Mine"}))
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        put_raw(&c, &user, "/admin/branding/favicon", PNG.to_vec()).await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        c.api(
            "PATCH",
            &format!("/admin/users/{admin_id}"),
            &user,
            Some(json!({"disabled": true}))
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    // An API token of an admin is not a session either.
    let created = c
        .ok(
            "POST",
            "/me/api-tokens",
            &admin,
            Some(json!({"name": "ci", "scope": "write"})),
        )
        .await;
    let api_token = created["token"].as_str().unwrap();
    assert_eq!(
        c.api("GET", "/admin/overview", api_token, None).await.0,
        StatusCode::FORBIDDEN
    );

    // Overview: counts and the (secret-free) configuration.
    let o = c.ok("GET", "/admin/overview", &admin, None).await;
    assert_eq!(
        (
            o["counts"]["users"].as_i64(),
            o["counts"]["admins"].as_i64(),
            o["counts"]["projects"].as_i64()
        ),
        (Some(2), Some(1), Some(2))
    );
    assert_eq!(o["config"]["storage"], "local");
    let text = o.to_string();
    for secret in ["secret", "password", "jwt", "token"] {
        assert!(
            !text.to_lowercase().contains(&format!("\"{secret}")),
            "{text}"
        );
    }

    // Branding: public to read, admin-only to change, validated.
    let b = c.call("GET", "/branding", None, None, None).await.1;
    assert_eq!(
        (b["title"].as_str(), b["has_favicon"].as_bool()),
        (Some("work"), Some(false))
    );
    assert_eq!(
        c.call("GET", "/branding/favicon", None, None, None).await.0,
        StatusCode::NOT_FOUND
    );
    for bad in [
        json!({"title": ""}),
        json!({"title": "x".repeat(61)}),
        json!({"accent": "red"}),
        json!({"accent": "#12345"}),
        json!({"description": "x".repeat(301)}),
    ] {
        assert_eq!(
            c.api("PATCH", "/admin/branding", &admin, Some(bad.clone()))
                .await
                .0,
            StatusCode::BAD_REQUEST,
            "{bad}"
        );
    }
    let b = c
        .ok(
            "PATCH",
            "/admin/branding",
            &admin,
            Some(
                json!({"title": "  Acme Work ", "description": "Our tracker", "accent": "#1f845a"}),
            ),
        )
        .await;
    assert_eq!(
        (b["title"].as_str(), b["accent"].as_str()),
        (Some("Acme Work"), Some("#1F845A"))
    );
    assert_eq!(
        c.call("GET", "/branding", None, None, None).await.1["title"],
        "Acme Work"
    );

    // Favicon: only real, passive images; served with a locked-down policy; removable.
    assert_eq!(
        put_raw(
            &c,
            &admin,
            "/admin/branding/favicon",
            b"<html></html>".to_vec()
        )
        .await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        put_raw(
            &c,
            &admin,
            "/admin/branding/favicon",
            b"<svg><script>alert(1)</script></svg>".to_vec()
        )
        .await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        put_raw(&c, &admin, "/admin/branding/favicon", vec![0x89; 300_000]).await,
        StatusCode::PAYLOAD_TOO_LARGE
    );
    assert_eq!(
        put_raw(&c, &admin, "/admin/branding/favicon", PNG.to_vec()).await,
        StatusCode::OK
    );
    let (st, _, resp) = c.call("GET", "/branding/favicon", None, None, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(resp.headers()["content-type"], "image/png");
    assert!(resp.headers()["content-security-policy"]
        .to_str()
        .unwrap()
        .contains("sandbox"));
    assert_eq!(resp.headers()["x-content-type-options"], "nosniff");
    assert_eq!(
        c.call("GET", "/branding", None, None, None).await.1["has_favicon"],
        true
    );
    c.ok("DELETE", "/admin/branding/favicon", &admin, None)
        .await;
    assert_eq!(
        c.call("GET", "/branding/favicon", None, None, None).await.0,
        StatusCode::NOT_FOUND
    );

    // Users: search, and the guard rails of changing them.
    let page = c
        .ok("GET", "/admin/users?query=USER%40", &admin, None)
        .await;
    assert_eq!(page["total"], 1);
    assert_eq!(page["users"][0]["email"], "user@example.test");
    assert_eq!(
        c.ok("GET", "/admin/users?query=%25", &admin, None).await["total"],
        0,
        "wildcards are text, not patterns"
    );
    assert_eq!(
        c.api(
            "PATCH",
            &format!("/admin/users/{admin_id}"),
            &admin,
            Some(json!({"disabled": true}))
        )
        .await
        .0,
        StatusCode::CONFLICT,
        "not yourself"
    );
    assert_eq!(
        c.api(
            "PATCH",
            &format!("/admin/users/{admin_id}"),
            &admin,
            Some(json!({"is_instance_admin": false}))
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        c.api(
            "PATCH",
            &format!("/admin/users/{}", uuid::Uuid::new_v4()),
            &admin,
            Some(json!({"disabled": true}))
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    c.ok(
        "PATCH",
        &format!("/admin/users/{user_id}"),
        &admin,
        Some(json!({"is_instance_admin": true})),
    )
    .await;
    assert_eq!(
        c.api("GET", "/admin/overview", &user, None).await.0,
        StatusCode::OK,
        "a new admin has access at once"
    );
    // With two admins, one may step down; the last one never.
    c.ok(
        "PATCH",
        &format!("/admin/users/{admin_id}"),
        &user,
        Some(json!({"is_instance_admin": false})),
    )
    .await;
    assert_eq!(
        c.api("GET", "/admin/overview", &admin, None).await.0,
        StatusCode::NOT_FOUND
    );
    c.ok(
        "PATCH",
        &format!("/admin/users/{admin_id}"),
        &user,
        Some(json!({"is_instance_admin": true})),
    )
    .await;

    // Disabling ends sessions and blocks every way back in; enabling restores it.
    let (victim, victim_cookie, victim_id) = c.register("victim@example.test").await;
    c.ok(
        "PATCH",
        &format!("/admin/users/{victim_id}"),
        &admin,
        Some(json!({"disabled": true})),
    )
    .await;
    assert_eq!(
        c.api("GET", "/me", &victim, None).await.0,
        StatusCode::UNAUTHORIZED,
        "the session ended"
    );
    assert_eq!(
        c.call("POST", "/auth/refresh", None, Some(&victim_cookie), None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    let login = |pw: &str| {
        let body = json!({"email": "victim@example.test", "password": pw});
        let c = &c;
        async move {
            c.call("POST", "/auth/login", None, None, Some(body))
                .await
                .0
        }
    };
    assert_eq!(
        login("correct-horse-battery").await,
        StatusCode::UNAUTHORIZED
    );
    c.ok(
        "PATCH",
        &format!("/admin/users/{victim_id}"),
        &admin,
        Some(json!({"disabled": false})),
    )
    .await;
    assert_eq!(login("correct-horse-battery").await, StatusCode::OK);

    // Unlocking clears a lock-out.
    for _ in 0..5 {
        login("wrong-password-here").await;
    }
    assert_eq!(
        login("correct-horse-battery").await,
        StatusCode::UNAUTHORIZED,
        "locked"
    );
    assert_eq!(
        c.ok("GET", "/admin/users?query=victim", &admin, None).await["users"][0]["locked"],
        true
    );
    c.ok(
        "PATCH",
        &format!("/admin/users/{victim_id}"),
        &admin,
        Some(json!({"unlock": true})),
    )
    .await;
    assert_eq!(login("correct-horse-battery").await, StatusCode::OK);

    // Projects overview.
    let projects = c.ok("GET", "/admin/projects", &admin, None).await;
    assert_eq!(projects.as_array().unwrap().len(), 3);
    assert!(projects[0]["owner_email"].is_string());

    // The audit log names who did what, newest first.
    let log = c.ok("GET", "/admin/audit", &admin, None).await;
    let actions: Vec<&str> = log
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["action"].as_str().unwrap())
        .collect();
    assert!(
        actions.contains(&"branding.update")
            && actions.contains(&"branding.favicon")
            && actions.contains(&"user.update"),
        "{actions:?}"
    );
    assert_eq!(log[0]["actor_email"], "admin@example.test");
    let _: Value = log;
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn the_last_administrator_cannot_delete_their_account(db: PgPool) {
    let c = Client::new(db);
    let (admin, _, _) = c.register("first@example.test").await;
    let (_, _, second) = c.register("second@example.test").await;
    let leave = json!({"password": "correct-horse-battery"});
    let (st, _) = c.api("DELETE", "/me", &admin, Some(leave.clone())).await;
    assert_eq!(
        st,
        StatusCode::CONFLICT,
        "the instance would have no administrator"
    );
    c.ok(
        "PATCH",
        &format!("/admin/users/{second}"),
        &admin,
        Some(json!({"is_instance_admin": true})),
    )
    .await;
    c.ok("DELETE", "/me", &admin, Some(leave)).await;
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn workspaces_are_made_by_admins(db: PgPool) {
    // The default of a real instance: only its administrators start organisations and workspaces.
    let c = Client::new_with(db, |cfg| cfg.workspace_creation = "admins".into());
    let (admin, _, _) = c.register("admin@example.test").await;
    let (user, _, _) = c.register("user@example.test").await;
    assert_eq!(
        c.ok("GET", "/me", &admin, None).await["can_create_workspaces"],
        true
    );
    assert_eq!(
        c.ok("GET", "/me", &user, None).await["can_create_workspaces"],
        false
    );

    let mine = c.first_project(&user).await;
    let (status, _) = c
        .api(
            "POST",
            &format!("/projects/{mine}/workspaces"),
            &user,
            Some(json!({"name": "Side"})),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = c
        .api("POST", "/projects", &user, Some(json!({"name": "Mine"})))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let theirs = c.first_project(&admin).await;
    c.ok(
        "POST",
        &format!("/projects/{theirs}/workspaces"),
        &admin,
        Some(json!({"name": "Main"})),
    )
    .await;
    c.ok(
        "POST",
        "/projects",
        &admin,
        Some(json!({"name": "Partner"})),
    )
    .await;

    // The admin panel can hand the right to certain people ...
    let user_id = c.ok("GET", "/me", &user, None).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let p = c
        .ok(
            "PUT",
            "/admin/policy",
            &admin,
            Some(json!({"workspace_creation": "granted"})),
        )
        .await;
    assert_eq!(p["workspace_creation"], "granted");
    assert_eq!(
        c.ok("GET", "/me", &user, None).await["can_create_workspaces"],
        false
    );
    c.ok(
        "PATCH",
        &format!("/admin/users/{user_id}"),
        &admin,
        Some(json!({"can_create_workspaces": true})),
    )
    .await;
    c.ok(
        "POST",
        &format!("/projects/{mine}/workspaces"),
        &user,
        Some(json!({"name": "Side"})),
    )
    .await;
    // ... or open it to everybody, and back to the configured default.
    c.ok(
        "PATCH",
        &format!("/admin/users/{user_id}"),
        &admin,
        Some(json!({"can_create_workspaces": false})),
    )
    .await;
    c.ok(
        "PUT",
        "/admin/policy",
        &admin,
        Some(json!({"workspace_creation": "everyone"})),
    )
    .await;
    assert_eq!(
        c.ok("GET", "/me", &user, None).await["can_create_workspaces"],
        true
    );
    let p = c
        .ok(
            "PUT",
            "/admin/policy",
            &admin,
            Some(json!({"workspace_creation": null})),
        )
        .await;
    assert_eq!(p["workspace_creation"], "admins");
    assert_eq!(p["workspace_creation_set"], false);
    assert_eq!(
        c.ok("GET", "/me", &user, None).await["can_create_workspaces"],
        false
    );
    // Only admins see or change it.
    let (status, _) = c.api("GET", "/admin/policy", &user, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn sign_ups_are_opened_and_closed_in_the_panel(db: PgPool) {
    let c = Client::new(db);
    let (admin, _, _) = c.register("admin@example.test").await;
    let sign_up = |email: &str| json!({"email": email, "password": "correct-horse-battery", "first_name": "N", "last_name": "P"});
    let p = c
        .ok(
            "PUT",
            "/admin/policy",
            &admin,
            Some(json!({"registration_enabled": false})),
        )
        .await;
    assert_eq!(p["registration_enabled"], false);
    assert_eq!(p["registration_enabled_set"], true);
    // Sending one setting leaves the other alone.
    assert_eq!(p["workspace_creation_set"], false);
    let (status, info, _) = c.call("GET", "/system/info", None, None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(info["registration_enabled"], false);
    let (status, _, _) = c
        .call(
            "POST",
            "/auth/register",
            None,
            None,
            Some(sign_up("new@example.test")),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Back to the configured default, which lets people in.
    let p = c
        .ok(
            "PUT",
            "/admin/policy",
            &admin,
            Some(json!({"registration_enabled": null})),
        )
        .await;
    assert_eq!(p["registration_enabled_set"], false);
    let (status, _, _) = c
        .call(
            "POST",
            "/auth/register",
            None,
            None,
            Some(sign_up("new@example.test")),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn insights_system_and_one_persons_details(db: PgPool) {
    let c = Client::new(db);
    let (admin, _, _) = c.register("admin@example.test").await;
    let (user, _, user_id) = c.register("user@example.test").await;

    let i = c.ok("GET", "/admin/insights", &admin, None).await;
    assert_eq!(i["days"].as_array().unwrap().len(), 30);
    assert_eq!(i["days"][29]["signups"], 2);
    assert!(i["active_7d"].as_i64().unwrap() >= 2);

    let sys = c.ok("GET", "/admin/system", &admin, None).await;
    assert_eq!(
        sys["migrations_total"].as_i64().unwrap() as usize,
        std::fs::read_dir("migrations").unwrap().count()
    );
    assert!(sys["database_bytes"].as_i64().unwrap() > 0);
    assert_eq!(sys["migrations"][0]["success"], true);

    let d = c
        .ok("GET", &format!("/admin/users/{user_id}"), &admin, None)
        .await;
    assert_eq!(d["memberships"].as_array().unwrap().len(), 1);
    assert_eq!(d["memberships"][0]["role"], "owner");
    assert!(!d["sessions"].as_array().unwrap().is_empty());

    // Signing someone out everywhere ends their sessions at once.
    c.ok(
        "DELETE",
        &format!("/admin/users/{user_id}/sessions"),
        &admin,
        None,
    )
    .await;
    let (st, _) = c.api("GET", "/me", &user, None).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    for uri in ["/admin/insights", "/admin/system"] {
        let (st, _) = c.api("GET", uri, &admin.replace('a', "b"), None).await;
        assert_ne!(st, StatusCode::OK);
    }
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn people_get_their_data_and_accounts_are_erased(db: PgPool) {
    // GDPR: a person downloads everything stored about them; an administrator erases an account
    // (sign-ins, sessions with their IP addresses, private data), its authorship stays anonymous.
    let c = Client::new(db);
    let (admin, _, admin_id) = c.register("admin@example.test").await;
    let project = c.first_project(&admin).await;
    let (member, member_id) = c
        .join(&admin, &project, "member@example.test", "member")
        .await;

    let data = c.ok("GET", "/me/export", &member, None).await;
    assert_eq!(data["account"]["email"], "member@example.test");
    assert!(data["account"].get("password_hash").is_none());
    assert!(data["account"].get("mfa_secret").is_none());
    let sessions = data["sessions"].as_array().unwrap();
    assert!(!sessions.is_empty());
    assert!(sessions.iter().all(|s| s.get("token_hash").is_none()));
    assert!(data["projects"].as_array().unwrap().len() >= 2, "{data}");
    for section in [
        "comments",
        "files",
        "notifications",
        "issues_created",
        "admin_actions",
    ] {
        assert!(data[section].is_array(), "{section}");
    }

    // Not oneself, and not somebody who is not there.
    let (st, _) = c
        .api("DELETE", &format!("/admin/users/{admin_id}"), &admin, None)
        .await;
    assert_eq!(st, StatusCode::CONFLICT);
    let (st, _) = c
        .api(
            "DELETE",
            &format!("/admin/users/{member_id}"),
            &member,
            None,
        )
        .await;
    assert_eq!(
        st,
        StatusCode::NOT_FOUND,
        "the admin area does not announce itself"
    );

    c.ok("DELETE", &format!("/admin/users/{member_id}"), &admin, None)
        .await;
    let (st, _) = c.api("GET", "/me", &member, None).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    let left: (i64, i64, String) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM sessions WHERE user_id = $1),
                (SELECT count(*) FROM project_members WHERE user_id = $1),
                (SELECT email FROM users WHERE id = $1)",
    )
    .bind(uuid::Uuid::parse_str(&member_id).unwrap())
    .fetch_one(&c.state.db)
    .await
    .unwrap();
    assert_eq!((left.0, left.1), (0, 0));
    assert!(left.2.ends_with("@invalid"));
    let (st, _) = c
        .api("DELETE", &format!("/admin/users/{member_id}"), &admin, None)
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND, "erased already");
    let log = c.ok("GET", "/admin/audit", &admin, None).await;
    assert_eq!(log[0]["action"], "user.erase");
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn records_about_people_are_removed_after_their_retention_period(db: PgPool) {
    // GDPR storage limitation: the daily clean-up drops what is older than its period
    // (defaults: log 365 days, notifications 90, ended sessions 30) and keeps the rest.
    let c = Client::new(db);
    let (token, _, uid) = c.register("person@example.test").await;
    let uid = uuid::Uuid::parse_str(&uid).unwrap();
    let db = &c.state.db;
    for days in [400, 10] {
        sqlx::query("INSERT INTO admin_audit (at, actor, action) VALUES (now() - make_interval(days => $1), $2, 'test.old')")
            .bind(days).bind(uid).execute(db).await.unwrap();
        sqlx::query(
            "INSERT INTO notifications (id, recipient_id, type, message, created_at)
                     VALUES ($1, $2, 'mention', 'hi', now() - make_interval(days => $3))",
        )
        .bind(uuid::Uuid::new_v4())
        .bind(uid)
        .bind(days / 4 * 3)
        .execute(db)
        .await
        .unwrap();
        sqlx::query("INSERT INTO sessions (id, family_id, user_id, token_hash, expires_at, revoked_at, family_started_at)
                     VALUES ($1, $1, $2, $3, now() + interval '1 day', now() - make_interval(days => $4), now())")
            .bind(uuid::Uuid::new_v4()).bind(uid).bind(uuid::Uuid::new_v4().as_bytes().to_vec())
            .bind(days / 4).execute(db).await.unwrap();
    }
    let counts = || async {
        sqlx::query_as::<_, (i64, i64, i64)>(
            "SELECT (SELECT count(*) FROM admin_audit WHERE action = 'test.old'),
                    (SELECT count(*) FROM notifications),
                    (SELECT count(*) FROM sessions WHERE revoked_at IS NOT NULL)",
        )
        .fetch_one(db)
        .await
        .unwrap()
    };
    assert_eq!(counts().await, (2, 2, 2));
    let now = chrono::Utc::now();
    crate::services::scheduler::tick(&c.state, now)
        .await
        .unwrap();
    // 400 days of log, 300 days of notification and 100 days of ended session went.
    assert_eq!(counts().await, (1, 1, 1));
    // The person's own session lives on.
    c.ok("GET", "/me", &token, None).await;
}
