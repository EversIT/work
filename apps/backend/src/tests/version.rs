//! The version endpoint: everyone learns the version, only administrators the update state.

use axum::http::StatusCode;
use serde_json::json;
use sqlx::PgPool;

use crate::tests::harness::Client;

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn the_version_is_public_to_members_and_updates_only_to_admins(db: PgPool) {
    let c = Client::new_with(db, |cfg| cfg.version = "0.2.0".into());
    let (admin, _, _) = c.register("admin@example.test").await; // the first account
    let (member, _, _) = c.register("member@example.test").await;

    let a = c.ok("GET", "/version", &admin, None).await;
    assert_eq!(a["version"], "0.2.0");
    assert_eq!(a["update_check"], false, "the tests never ask GitHub");
    assert_eq!(a["update"], json!(null));

    let m = c.ok("GET", "/version", &member, None).await;
    assert_eq!(m["version"], "0.2.0");
    assert_eq!(
        (m["update"].clone(), m["update_check"].clone()),
        (json!(null), json!(null))
    );

    let (st, _) = c.get_text("/version").await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    // The admin overview reports the same version (not the crate's).
    let o = c.ok("GET", "/admin/overview", &admin, None).await;
    assert_eq!(o["config"]["version"], "0.2.0");
}
