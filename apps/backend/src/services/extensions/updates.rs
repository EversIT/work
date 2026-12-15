//! Reading the indices of the repositories again, in the background. This is how a revocation
//! reaches an instance without anybody opening the administration: what a repository withdrew and
//! what is installed from it is switched off at the next read.
//!
//! Several instances may run it. A due repository is claimed by moving its `next_check_at` forward
//! in one statement (`SKIP LOCKED`), so each repository is read by one instance at a time and an
//! instance that dies after claiming costs one interval, not a stuck repository.

use std::time::Duration;

use serde_json::json;
use uuid::Uuid;

use super::repo;
use crate::state::AppState;

const TICK: Duration = Duration::from_secs(60);
/// At most this many repositories are read per tick, so a long list cannot hold the loop for long.
const PER_TICK: i64 = 10;

pub async fn run(s: AppState) {
    if s.config.extensions_refresh_minutes == 0 {
        return;
    }
    // Let the server finish starting.
    tokio::time::sleep(Duration::from_secs(20)).await;
    loop {
        if let Err(e) = tick(&s).await {
            tracing::warn!(error = %e, "reading app repositories failed");
        }
        tokio::time::sleep(TICK).await;
    }
}

/// One pass: reads the repositories that are due. Returns how many it read.
pub async fn tick(s: &AppState) -> Result<usize, sqlx::Error> {
    let due: Vec<(Uuid,)> = sqlx::query_as(
        "UPDATE extension_repositories SET next_check_at = now() + make_interval(mins => $2)
          WHERE id IN (SELECT id FROM extension_repositories
                        WHERE enabled AND next_check_at <= now()
                        ORDER BY next_check_at LIMIT $1 FOR UPDATE SKIP LOCKED)
        RETURNING id",
    )
    .bind(PER_TICK)
    .bind(s.config.extensions_refresh_minutes.max(5) as i32)
    .fetch_all(&s.db)
    .await?;
    for (id,) in &due {
        match repo::refresh_reporting(s, *id).await {
            Ok((row, switched_off)) => {
                if row.status != "ok" {
                    tracing::info!(repository = %row.url, status = %row.status, "app repository needs attention");
                }
                for ext in switched_off {
                    tracing::warn!(app = %ext, repository = %row.url, "app switched off: its repository revoked the package");
                    // No actor: nobody did this, the repository did.
                    sqlx::query("INSERT INTO admin_audit (actor, action, target, detail) VALUES (NULL, 'extension.revoked', $1, $2)")
                        .bind(&ext)
                        .bind(json!({"repository": row.url}))
                        .execute(&s.db)
                        .await?;
                }
            }
            Err(e) => {
                tracing::warn!(repository = %id, error = %e, "reading an app repository failed")
            }
        }
    }
    Ok(due.len())
}
