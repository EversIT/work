//! The account an app acts with where no person is present.
//!
//! An app that was granted the scope `identity:service` has, once an administrator uses it, a user row of its
//! own. It is **a role, not a login**:
//! - its address is under `.invalid` (reserved, it can receive nothing) and its password hash is not a hash, so
//!   no password, reset, sign-up, SSO or mail address leads to it;
//! - it never gets a session or an API token; work vouches for it in process (`ServicePrincipal`) and checks on
//!   every call that the installation is on and the row is not switched off;
//! - it is never an instance administrator (a constraint of the table);
//! - it sees nothing until an administrator adds it to a project, and then only with the role it was given
//!   (never owner), within the scopes the app was granted.
//!
//! A person who is present always wins: the app then acts as that person, whatever the module asks for.

use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::error::ApiResult;

/// The first name of the account is the app's name, cut to what a name may be.
fn first_name(app: &str) -> String {
    let n: String = app.chars().filter(|c| !c.is_control()).take(90).collect();
    let n = n.trim();
    if n.is_empty() {
        "App".into()
    } else {
        n.to_owned()
    }
}

/// The account of an installation, if an administrator has made one. A module never makes it: an app that
/// nobody has given access to has none and so has nothing to act with.
pub async fn find(db: &PgPool, installation: Uuid) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar("SELECT id FROM users WHERE service_for = $1 AND deleted_at IS NULL AND disabled_at IS NULL")
        .bind(installation)
        .fetch_optional(db)
        .await
}

/// The account of an installation; made when an administrator first gives it access.
pub async fn ensure(db: &PgPool, installation: Uuid, app_name: &str) -> Result<Uuid, sqlx::Error> {
    if let Some(id) = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM users WHERE service_for = $1 AND deleted_at IS NULL",
    )
    .bind(installation)
    .fetch_optional(db)
    .await?
    {
        return Ok(id);
    }
    let id = Uuid::new_v4();
    // `!` can never be the output of the password hash, so no password verifies against it.
    sqlx::query_scalar(
        "INSERT INTO users (id, email, password_hash, first_name, last_name, service_for)
         VALUES ($1, $2, '!', $3, '(app)', $4)
         ON CONFLICT (service_for) DO UPDATE SET deleted_at = NULL, disabled_at = NULL
         RETURNING id",
    )
    .bind(id)
    .bind(format!("app-{}@app.invalid", id.simple()))
    .bind(first_name(app_name))
    .bind(installation)
    .fetch_one(db)
    .await
}

/// An installation is removed: its account is retired in the same transaction. The row stays, because what it
/// created points at it; with `deleted_at` set nobody finds it and it does not count as a member of anything.
pub async fn retire(tx: &mut PgConnection, installation: Uuid) -> ApiResult<()> {
    sqlx::query(
        "UPDATE users SET deleted_at = now(), disabled_at = COALESCE(disabled_at, now())
          WHERE service_for = $1 AND deleted_at IS NULL",
    )
    .bind(installation)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM project_members WHERE user_id IN (SELECT id FROM users WHERE service_for = $1)")
        .bind(installation)
        .execute(&mut *tx)
        .await?;
    Ok(())
}
