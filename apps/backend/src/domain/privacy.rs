//! A person's data under the GDPR: everything stored about them, as one export (Art. 15 and 20),
//! and erasing their account (Art. 17).
//!
//! Erasing keeps the account's row so that what the person wrote in shared projects still has an
//! author ("Deleted user"), the way Jira and Confluence do it. Everything that is about the person
//! rather than about the shared work goes: sign-in methods, sessions with their IP addresses,
//! tokens, notifications, private lists and filters, memberships, and projects only they were in.

use serde_json::{json, Map, Value};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::{
    error::{ApiError, ApiResult},
    state::AppState,
};

/// One part of the export: its name and the query that reads it as JSON rows (`$1` is the person).
/// Hashes, keys and secrets are left out: they are of no use to the person and must not leak.
const SECTIONS: &[(&str, &str)] = &[
    ("sessions", "SELECT to_jsonb(x) - 'token_hash' FROM sessions x WHERE x.user_id = $1 ORDER BY x.created_at"),
    ("passkeys", "SELECT to_jsonb(x) - 'credential_id' - 'public_key' FROM passkeys x WHERE x.user_id = $1"),
    ("single_sign_on", "SELECT to_jsonb(x) FROM sso_identities x WHERE x.user_id = $1"),
    ("api_tokens", "SELECT to_jsonb(x) - 'token_hash' FROM api_tokens x WHERE x.user_id = $1"),
    ("integrations", "SELECT to_jsonb(x) - 'secret' FROM user_integrations x WHERE x.user_id = $1"),
    ("projects", "SELECT to_jsonb(m) || jsonb_build_object('project', p.name)
                    FROM project_members m JOIN projects p ON p.id = m.project_id WHERE m.user_id = $1"),
    ("notification_preferences", "SELECT to_jsonb(x) FROM notification_preferences x WHERE x.user_id = $1"),
    ("notifications", "SELECT to_jsonb(x) FROM notifications x WHERE x.recipient_id = $1 ORDER BY x.created_at"),
    ("watching", "SELECT to_jsonb(x) FROM watchers x WHERE x.user_id = $1"),
    ("issues_created", "SELECT jsonb_build_object('key', w.key_prefix || '-' || c.number, 'created_at', c.created_at,
                               'deleted_at', c.deleted_at, 'data', c.data)
                          FROM cards c JOIN workspaces w ON w.id = c.workspace_id WHERE c.created_by = $1
                         ORDER BY c.created_at"),
    ("issues_assigned", "SELECT jsonb_build_object('key', w.key_prefix || '-' || c.number, 'field', f.slug)
                           FROM cards c JOIN workspaces w ON w.id = c.workspace_id
                           JOIN fields f ON f.workspace_id = c.workspace_id AND f.is_assignee AND f.deleted_at IS NULL
                          WHERE c.deleted_at IS NULL AND c.data -> f.slug @> to_jsonb($1::text)"),
    ("comments", "SELECT jsonb_build_object('issue', w.key_prefix || '-' || c.number, 'type', a.type,
                         'content', a.content, 'created_at', a.created_at)
                    FROM card_activities a JOIN cards c ON c.id = a.card_id JOIN workspaces w ON w.id = c.workspace_id
                   WHERE a.created_by = $1 AND a.type <> 'update' ORDER BY a.created_at"),
    ("issue_changes", "SELECT jsonb_build_object('issue', w.key_prefix || '-' || c.number, 'field', h.field,
                              'from', h.from_value, 'to', h.to_value, 'at', h.changed_at)
                         FROM card_history h JOIN cards c ON c.id = h.card_id JOIN workspaces w ON w.id = c.workspace_id
                        WHERE h.changed_by = $1 ORDER BY h.changed_at"),
    ("checklists", "SELECT to_jsonb(l) || jsonb_build_object('items',
                           (SELECT coalesce(jsonb_agg(to_jsonb(i) ORDER BY i.sort_order), '[]') FROM checklist_items i WHERE i.checklist_id = l.id))
                      FROM checklists l WHERE l.owner_id = $1"),
    ("checklist_items", "SELECT to_jsonb(i) FROM checklist_items i
                          WHERE i.assignee_id = $1 OR i.created_by = $1 OR i.done_by = $1"),
    ("files", "SELECT to_jsonb(x) - 'storage_key' FROM files x WHERE x.created_by = $1 ORDER BY x.created_at"),
    ("wiki_pages", "SELECT jsonb_build_object('id', p.id, 'title', p.title, 'created_at', p.created_at,
                           'deleted_at', p.deleted_at)
                      FROM pages p WHERE p.created_by = $1"),
    ("wiki_comments", "SELECT to_jsonb(x) FROM page_comments x WHERE x.author_id = $1"),
    ("saved_filters", "SELECT to_jsonb(x) FROM saved_filters x WHERE x.owner_id = $1"),
    ("service_requests", "SELECT to_jsonb(x) FROM service_requests x WHERE x.reporter_id = $1"),
    ("service_desk_customer", "SELECT to_jsonb(x) FROM service_desk_customers x WHERE x.user_id = $1"),
    ("on_call_teams", "SELECT to_jsonb(x) FROM ops_team_members x WHERE x.user_id = $1"),
    ("on_call_overrides", "SELECT to_jsonb(x) FROM ops_overrides x WHERE x.user_id = $1"),
    ("incident_updates", "SELECT to_jsonb(x) FROM ops_incident_updates x WHERE x.author_id = $1"),
    ("alert_actions", "SELECT to_jsonb(x) FROM ops_alert_log x WHERE x.actor_id = $1"),
    ("access_grants", "SELECT to_jsonb(x) FROM resource_grants x WHERE x.user_id = $1"),
    ("page_restrictions", "SELECT to_jsonb(x) FROM page_restrictions x WHERE x.user_id = $1"),
    ("invites_sent", "SELECT to_jsonb(x) - 'token_hash' FROM invites x WHERE x.created_by = $1"),
    ("sign_in_locks", "SELECT to_jsonb(x) FROM login_locks x WHERE x.user_id = $1"),
    ("admin_actions", "SELECT to_jsonb(x) FROM admin_audit x WHERE x.actor = $1 ORDER BY x.at"),
];

/// Everything stored about a person, as one JSON document.
pub async fn export(s: &AppState, user: Uuid) -> ApiResult<Value> {
    let account: Option<(Value,)> = sqlx::query_as(
        "SELECT to_jsonb(u) - 'password_hash' - 'mfa_secret' - 'mfa_last_step' FROM users u WHERE u.id = $1",
    )
    .bind(user)
    .fetch_optional(&s.db)
    .await?;
    let (account,) = account.ok_or(ApiError::NotFound)?;
    let mut out = Map::new();
    out.insert("exported_at".into(), json!(chrono::Utc::now()));
    out.insert("account".into(), account);
    for (name, sql) in SECTIONS {
        let rows: Vec<(Value,)> = sqlx::query_as(sqlx::AssertSqlSafe(*sql))
            .bind(user)
            .fetch_all(&s.db)
            .await?;
        out.insert(
            (*name).into(),
            Value::Array(rows.into_iter().map(|r| r.0).collect()),
        );
    }
    Ok(Value::Object(out))
}

/// Why an account cannot be erased (yet).
pub enum Blocked {
    /// The only owner of a project others still work in: hand it over first.
    SoleOwner,
    /// The last instance administrator.
    LastAdmin,
}

/// Erases an account (see the module docs). Its stored files are removed after the commit.
pub async fn erase(s: &AppState, user: Uuid) -> ApiResult<Result<(), Blocked>> {
    let blocking: (i64,) = sqlx::query_as(
        "SELECT count(*) FROM project_members m WHERE m.user_id = $1 AND m.role = 'owner'
           AND NOT EXISTS (SELECT 1 FROM project_members o WHERE o.project_id = m.project_id AND o.role = 'owner' AND o.user_id <> $1)
           AND EXISTS (SELECT 1 FROM project_members x WHERE x.project_id = m.project_id AND x.user_id <> $1)")
        .bind(user).fetch_one(&s.db).await?;
    if blocking.0 > 0 {
        return Ok(Err(Blocked::SoleOwner));
    }
    let mut tx = s.db.begin().await?;
    // The last administrator cannot go: the instance would have nobody to run it.
    crate::security::authz::lock_instance_admins(&mut tx).await?;
    let (last_admin,): (bool,) = sqlx::query_as(
        "SELECT u.is_instance_admin AND NOT EXISTS (
                  SELECT 1 FROM users o WHERE o.is_instance_admin AND o.id <> u.id
                     AND o.disabled_at IS NULL AND o.deleted_at IS NULL)
           FROM users u WHERE u.id = $1",
    )
    .bind(user)
    .fetch_one(&mut *tx)
    .await?;
    if last_admin {
        return Ok(Err(Blocked::LastAdmin));
    }
    let keys = erase_rows(&mut tx, user).await?;
    tx.commit().await?;
    s.storage.delete_later(keys);
    Ok(Ok(()))
}

/// What goes with the person (one table each), after the projects only they were in.
const ERASE: &[&str] = &[
    "DELETE FROM project_members WHERE user_id = $1",
    "DELETE FROM passkeys WHERE user_id = $1",
    "DELETE FROM sso_identities WHERE user_id = $1",
    "DELETE FROM user_integrations WHERE user_id = $1",
    // With them their IP addresses and browsers.
    "DELETE FROM sessions WHERE user_id = $1",
    "DELETE FROM api_tokens WHERE user_id = $1",
    "DELETE FROM mfa_recovery_codes WHERE user_id = $1",
    "DELETE FROM mfa_challenges WHERE user_id = $1",
    "DELETE FROM password_resets WHERE user_id = $1",
    "DELETE FROM login_locks WHERE user_id = $1",
    "DELETE FROM oauth_states WHERE user_id = $1",
    "DELETE FROM sso_states WHERE user_id = $1",
    "DELETE FROM webauthn_challenges WHERE user_id = $1",
    "DELETE FROM notifications WHERE recipient_id = $1",
    "DELETE FROM notification_preferences WHERE user_id = $1",
    "DELETE FROM watchers WHERE user_id = $1",
    "DELETE FROM saved_filter_favourites WHERE user_id = $1",
    // Their own filters; shared ones stay for the others, under the deleted account.
    "DELETE FROM saved_filters WHERE owner_id = $1 AND NOT shared",
    // Their own to-do lists (not those on issues).
    "DELETE FROM checklists WHERE owner_id = $1 AND card_id IS NULL",
    "UPDATE checklist_items SET assignee_id = NULL WHERE assignee_id = $1",
    "DELETE FROM resource_grants WHERE user_id = $1",
    "DELETE FROM page_restrictions WHERE user_id = $1",
    "DELETE FROM ops_team_members WHERE user_id = $1",
    "DELETE FROM ops_overrides WHERE user_id = $1",
    "DELETE FROM ops_incident_stakeholders WHERE user_id = $1",
];

/// The erasing itself, in the caller's transaction. Returns the storage keys of removed files.
async fn erase_rows(tx: &mut Transaction<'_, Postgres>, user: Uuid) -> ApiResult<Vec<String>> {
    // Projects only this person belongs to disappear with them, files included.
    let keys: Vec<(String,)> = sqlx::query_as(
        "WITH gone AS (
           DELETE FROM projects p WHERE EXISTS (SELECT 1 FROM project_members m WHERE m.project_id = p.id AND m.user_id = $1)
              AND NOT EXISTS (SELECT 1 FROM project_members o WHERE o.project_id = p.id AND o.user_id <> $1)
           RETURNING p.id)
         SELECT f.storage_key FROM files f JOIN gone ON gone.id = f.project_id",
    )
    .bind(user)
    .fetch_all(&mut **tx)
    .await?;
    for sql in ERASE {
        sqlx::query(sqlx::AssertSqlSafe(*sql))
            .bind(user)
            .execute(&mut **tx)
            .await?;
    }
    // The row stays for authorship, unusable and anonymous.
    sqlx::query(
        "UPDATE users SET deleted_at = now(), disabled_at = coalesce(disabled_at, now()),
                email = 'deleted-' || id::text || '@invalid', first_name = 'Deleted', last_name = 'user',
                password_hash = '', mfa_secret = NULL, mfa_enabled_at = NULL, mfa_last_step = NULL,
                is_instance_admin = false
          WHERE id = $1",
    )
    .bind(user)
    .execute(&mut **tx)
    .await?;
    Ok(keys.into_iter().map(|k| k.0).collect())
}
