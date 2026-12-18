//! Service desks: a board of type `service_desk` takes requests
//! through a portal (signed-in users only) and by e-mail. Each request is an ordinary issue of the
//! board, so agents (the board's members) work it like any other; `service_requests` remembers who
//! asked, and the reporter hears about replies and status changes by e-mail.
//!
//! Who may do what:
//! * agents: members (role `member` or more) of the board; they see and work every request;
//! * customers: anybody signed in when the portal is open to everyone, else the users given the
//!   customer role on the desk; they raise requests and see only their own.

pub mod inbound;
pub mod mailbox;

use chrono::{DateTime, Utc};
use serde_json::{json, Map, Value};
use sqlx::types::Json as SqlJson;
use uuid::Uuid;

use crate::{
    domain::rich,
    error::{ApiError, ApiResult},
    routes::{
        card_types::fields_for_card_type,
        cards::{create_card_in_list, CardOut, CreateCardBody},
    },
    security::authz::{list_access, Role, Scope},
    services::{
        events::{emit, Event},
        mailer::{self, escape_html, Outgoing},
    },
    state::AppState,
};

/// Longest summary kept; longer ones (a mail subject can be anything) are cut.
pub const MAX_SUMMARY: usize = 255;
/// Longest description or comment taken from a form or a mail.
pub const MAX_TEXT: usize = 20_000;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Desk {
    pub list_id: Uuid,
    pub workspace_id: Uuid,
    pub project_id: Uuid,
    pub name: String,
    pub portal_access: String,
    pub portal_intro: String,
    pub email_local: Option<String>,
    pub email_open: bool,
    pub sla_first_response_minutes: Option<i32>,
    pub sla_resolution_minutes: Option<i32>,
}

impl Desk {
    pub fn scope(&self) -> Scope {
        Scope {
            project_id: self.project_id,
            workspace_id: self.workspace_id,
        }
    }
}

const DESK_COLS: &str = "l.id AS list_id, l.workspace_id, w.project_id, l.name, d.portal_access, d.portal_intro, d.email_local, d.email_open, d.sla_first_response_minutes, d.sla_resolution_minutes";
const DESK_FROM: &str = "FROM service_desks d
    JOIN lists l ON l.id = d.list_id AND l.deleted_at IS NULL AND l.type = 'service_desk'
    JOIN spaces sp ON sp.id = l.space_id AND sp.deleted_at IS NULL
    JOIN workspaces w ON w.id = l.workspace_id";

/// The desk of a board. A board that is not a (live) service desk is `NotFound`.
pub async fn load_desk(s: &AppState, list_id: Uuid) -> ApiResult<Desk> {
    let sql = format!("SELECT {DESK_COLS} {DESK_FROM} WHERE d.list_id = $1");
    sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(list_id)
        .fetch_optional(&s.db)
        .await?
        .ok_or(ApiError::NotFound)
}

/// The desk whose own address has this local part.
pub async fn desk_by_local(s: &AppState, local: &str) -> ApiResult<Option<Desk>> {
    let sql = format!("SELECT {DESK_COLS} {DESK_FROM} WHERE d.email_local = $1");
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(local)
        .fetch_optional(&s.db)
        .await?)
}

/// Desks the user could open in the portal before checking agent rights: open to everyone, or
/// they hold the customer role, or they are in the desk's project (and may be an agent).
pub async fn candidate_desks(s: &AppState, user_id: Uuid) -> ApiResult<Vec<Desk>> {
    let sql = format!(
        "SELECT {DESK_COLS} {DESK_FROM}
          WHERE d.portal_access = 'everyone'
             OR EXISTS (SELECT 1 FROM service_desk_customers c WHERE c.list_id = d.list_id AND c.user_id = $1)
             OR EXISTS (SELECT 1 FROM project_members m WHERE m.project_id = w.project_id AND m.user_id = $1)
          ORDER BY l.name LIMIT 500"
    );
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(user_id)
        .fetch_all(&s.db)
        .await?)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PortalRole {
    None,
    Customer,
    Agent,
}

impl PortalRole {
    pub fn as_str(self) -> &'static str {
        match self {
            PortalRole::None => "none",
            PortalRole::Customer => "customer",
            PortalRole::Agent => "agent",
        }
    }
}

/// Is the user an agent of the desk (a member of the board, not just a viewer)?
pub async fn is_agent(s: &AppState, user_id: Uuid, list_id: Uuid) -> ApiResult<bool> {
    match list_access(&s.db, user_id, list_id, Role::Member).await {
        Ok(_) => Ok(true),
        Err(ApiError::NotFound | ApiError::Forbidden) => Ok(false),
        Err(e) => Err(e),
    }
}

pub async fn portal_role(s: &AppState, user_id: Uuid, desk: &Desk) -> ApiResult<PortalRole> {
    if is_agent(s, user_id, desk.list_id).await? {
        return Ok(PortalRole::Agent);
    }
    if desk.portal_access == "everyone" {
        return Ok(PortalRole::Customer);
    }
    let (customer,): (bool,) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM service_desk_customers WHERE list_id = $1 AND user_id = $2)",
    )
    .bind(desk.list_id)
    .bind(user_id)
    .fetch_one(&s.db)
    .await?;
    Ok(if customer {
        PortalRole::Customer
    } else {
        PortalRole::None
    })
}

/// The address customers write to and replies come back to: the desk's own address on the
/// instance domain, else its first connected mailbox.
pub async fn reply_address(s: &AppState, desk: &Desk) -> ApiResult<Option<String>> {
    if let (Some(cfg), Some(local)) = (&s.config.service_desk_mail, &desk.email_local) {
        return Ok(Some(cfg.address(local)));
    }
    let row: Option<(String,)> = sqlx::query_as(
        "SELECT address::text FROM service_desk_mailboxes WHERE list_id = $1 AND enabled ORDER BY created_at LIMIT 1",
    )
    .bind(desk.list_id)
    .fetch_optional(&s.db)
    .await?;
    Ok(row.map(|r| r.0))
}

pub struct NewRequest {
    pub summary: String,
    pub description: String,
    pub channel: &'static str,
    pub reporter_id: Option<Uuid>,
    pub reporter_email: String,
    pub reporter_name: String,
}

/// A board slug as the local part of an address (`it-support` stays, odd characters go).
pub fn local_part_of(slug: &str) -> String {
    let l: String = slug
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .take(63)
        .collect();
    let l = l.trim_start_matches(['.', '_', '-']).to_owned();
    if l.is_empty() {
        "support".to_owned()
    } else {
        l
    }
}

/// Is this a valid local part for a desk address? (the same rule as the database's)
pub fn valid_local(l: &str) -> bool {
    !l.is_empty()
        && l.len() <= 63
        && l.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && l.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'))
}

fn cut(s: &str, max: usize) -> String {
    s.trim().chars().take(max).collect()
}

/// Opens a request: an issue on the desk's board in its first status, plus who asked. The
/// reporter gets a confirmation by e-mail.
pub async fn create_request(s: &AppState, desk: &Desk, r: NewRequest) -> ApiResult<CardOut> {
    let summary = cut(&r.summary, MAX_SUMMARY);
    if summary.is_empty() {
        return Err(ApiError::BadRequest("the summary is empty".into()));
    }
    let (card_type,): (Option<Uuid>,) =
        sqlx::query_as("SELECT default_card_type_id FROM lists WHERE id = $1")
            .bind(desk.list_id)
            .fetch_one(&s.db)
            .await?;
    let card_type =
        card_type.ok_or_else(|| ApiError::BadRequest("the desk has no issue type".into()))?;
    let fields = fields_for_card_type(&s.db, desk.workspace_id, card_type).await?;
    let mut data = Map::new();
    let title = fields
        .iter()
        .find(|f| f.is_title)
        .ok_or_else(|| ApiError::BadRequest("the issue type has no summary field".into()))?;
    data.insert(title.slug.clone(), json!(summary));
    if let Some(d) = fields.iter().find(|f| f.is_description) {
        if !r.description.trim().is_empty() {
            data.insert(
                d.slug.clone(),
                rich::from_plain_text(&r.description, MAX_TEXT),
            );
        }
    }
    let card = create_card_in_list(
        s,
        desk.list_id,
        &desk.scope(),
        CreateCardBody {
            card_type_id: Some(card_type),
            data,
            stage_id: None,
            parent_id: None,
        },
        r.reporter_id,
        r.reporter_id.is_none(),
        0,
    )
    .await?;
    sqlx::query(
        "INSERT INTO service_requests (card_id, list_id, channel, reporter_id, reporter_email, reporter_name)
         VALUES ($1,$2,$3,$4,$5,$6)",
    )
    .bind(card.id)
    .bind(desk.list_id)
    .bind(r.channel)
    .bind(r.reporter_id)
    .bind(r.reporter_email.trim())
    .bind(cut(&r.reporter_name, 200))
    .execute(&s.db)
    .await?;
    let body = format!(
        "<p>We received your request and will get back to you.</p>{}",
        if r.description.trim().is_empty() {
            String::new()
        } else {
            quote_html(&cut(&r.description, 2000))
        }
    );
    tell_reporter(s, desk, &card.key, &summary, &r.reporter_email, &body).await?;
    Ok(card)
}

/// The request behind an issue, if it is one.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct RequestRow {
    pub list_id: Uuid,
    pub channel: String,
    pub reporter_id: Option<Uuid>,
    pub reporter_email: String,
    pub reporter_name: String,
    pub created_at: DateTime<Utc>,
}

pub async fn request_of(s: &AppState, card_id: Uuid) -> ApiResult<Option<RequestRow>> {
    Ok(sqlx::query_as(
        "SELECT r.list_id, r.channel, r.reporter_id, r.reporter_email::text AS reporter_email, r.reporter_name, r.created_at
           FROM service_requests r JOIN cards c ON c.id = r.card_id AND c.deleted_at IS NULL
          WHERE r.card_id = $1",
    )
    .bind(card_id)
    .fetch_optional(&s.db)
    .await?)
}

/// A comment from the customer's side (portal or mail). It is public by nature; the author is
/// kept in the content because a customer, or a sender without an account, is no project member
/// the board could name.
#[allow(clippy::too_many_arguments)]
pub async fn add_customer_comment(
    s: &AppState,
    workspace_id: Uuid,
    card_id: Uuid,
    author: Option<Uuid>,
    name: &str,
    email: &str,
    text: &str,
    via: &'static str,
) -> ApiResult<Uuid> {
    let text = cut(text, MAX_TEXT);
    if text.is_empty() {
        return Err(ApiError::BadRequest("the comment is empty".into()));
    }
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO card_activities (id, card_id, type, content, created_by) VALUES ($1,$2,'comment',$3,$4)",
    )
    .bind(id)
    .bind(card_id)
    .bind(SqlJson(json!({
        "content": rich::from_plain_text(&text, MAX_TEXT),
        "public": true,
        "via": via,
        "author": {"name": cut(name, 200), "email": email},
    })))
    .bind(author)
    .execute(&s.db)
    .await?;
    sqlx::query("UPDATE cards SET updated_at = now() WHERE id = $1")
        .bind(card_id)
        .execute(&s.db)
        .await?;
    crate::routes::activities::publish_changed(s, card_id);
    emit(
        s,
        Event::CommentCreated {
            card_id,
            workspace_id,
            activity_id: id,
            actor: author,
            mentions: vec![],
            depth: 0,
        },
    );
    Ok(id)
}

fn quote_html(text: &str) -> String {
    format!(
        "<blockquote style=\"margin:12px 0;padding:8px 12px;border-left:3px solid #ccc;color:#333;white-space:pre-wrap\">{}</blockquote>",
        escape_html(text)
    )
}

/// The portal page of a request, where the reporter can read and answer it.
pub fn portal_url(s: &AppState, key: &str) -> String {
    format!("{}/servicedesk/requests/{}", s.config.frontend_url, key)
}

/// Mails the reporter about their request. The subject carries the key in brackets, so an answer
/// by mail finds its way back to the request.
async fn tell_reporter(
    s: &AppState,
    desk: &Desk,
    key: &str,
    summary: &str,
    to: &str,
    body_html: &str,
) -> ApiResult<()> {
    if !mailer::enabled(s) || to.trim().is_empty() {
        return Ok(());
    }
    let reply_to = reply_address(s, desk).await?;
    let answer = if reply_to.is_some() {
        "Reply to this e-mail to add a comment, or open"
    } else {
        "Open"
    };
    let url = portal_url(s, key);
    let html = format!(
        "<p><strong>{desk}</strong> · {key}: {summary}</p>{body_html}<p style=\"color:#555\">{answer} <a href=\"{url}\">your request in the portal</a>.</p>",
        desk = escape_html(&desk.name),
        key = escape_html(key),
        summary = escape_html(summary),
        url = escape_html(&url),
    );
    mailer::send_mail(
        s,
        Outgoing {
            to: to.trim().to_owned(),
            subject: format!("[{key}] {summary}"),
            html,
            reply_to,
        },
    );
    Ok(())
}

async fn key_and_summary(s: &AppState, card_id: Uuid) -> Result<(String, String), sqlx::Error> {
    let row: Option<(String, Option<String>)> = sqlx::query_as(
        "SELECT w.key_prefix || '-' || c.number,
                (SELECT c.data ->> f.slug FROM fields f
                  WHERE f.workspace_id = c.workspace_id AND (f.card_type_id = c.card_type_id OR f.card_type_id IS NULL)
                    AND f.is_title AND f.deleted_at IS NULL LIMIT 1)
           FROM cards c JOIN workspaces w ON w.id = c.workspace_id WHERE c.id = $1",
    )
    .bind(card_id)
    .fetch_optional(&s.db)
    .await?;
    Ok(row
        .map(|(k, t)| (k, t.unwrap_or_default()))
        .unwrap_or_default())
}

/// Keeps the reporter informed: a public reply of an agent, and every change of status, reach
/// them by e-mail. Their own comments, and internal notes, do not.
pub async fn handle_event(s: &AppState, event: &Event) -> ApiResult<()> {
    let (card_id, actor) = match event {
        Event::StageUpdated { card_id, actor, .. } => (*card_id, *actor),
        Event::CommentCreated { card_id, actor, .. } => (*card_id, *actor),
        _ => return Ok(()),
    };
    let Some(req) = request_of(s, card_id).await? else {
        return Ok(());
    };
    if actor.is_some() && actor == req.reporter_id {
        return Ok(());
    }
    let desk = match load_desk(s, req.list_id).await {
        Ok(d) => d,
        Err(ApiError::NotFound) => return Ok(()),
        Err(e) => return Err(e),
    };
    let (key, summary) = key_and_summary(s, card_id).await?;
    let body = match event {
        Event::StageUpdated { list_id, to, .. } => {
            if *list_id != desk.list_id {
                return Ok(());
            }
            let stage: Option<(String,)> =
                sqlx::query_as("SELECT name FROM list_stages WHERE id = $1")
                    .bind(to)
                    .fetch_optional(&s.db)
                    .await?;
            let Some((stage,)) = stage else {
                return Ok(());
            };
            format!(
                "<p>The status of your request is now <strong>{}</strong>.</p>",
                escape_html(&stage)
            )
        }
        Event::CommentCreated { activity_id, .. } => {
            let row: Option<(SqlJson<Value>,)> =
                sqlx::query_as("SELECT content FROM card_activities WHERE id = $1")
                    .bind(activity_id)
                    .fetch_optional(&s.db)
                    .await?;
            let Some((SqlJson(content),)) = row else {
                return Ok(());
            };
            // Only replies meant for the customer; and never a customer's own words back to them.
            let public = content.get("public").and_then(Value::as_bool) == Some(true);
            if !public || content.get("via").is_some() {
                return Ok(());
            }
            let text = content
                .get("content")
                .map(rich::to_markdown)
                .unwrap_or_default();
            let who: Option<(String,)> = match actor {
                Some(a) => {
                    sqlx::query_as("SELECT first_name || ' ' || last_name FROM users WHERE id = $1")
                        .bind(a)
                        .fetch_optional(&s.db)
                        .await?
                }
                None => None,
            };
            format!(
                "<p>{} replied:</p>{}",
                escape_html(&who.map(|w| w.0).unwrap_or_else(|| "Support".into())),
                quote_html(&cut(&text, 5000))
            )
        }
        _ => return Ok(()),
    };
    tell_reporter(s, &desk, &key, &summary, &req.reporter_email, &body).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_are_escaped() {
        let q = quote_html("<b>x</b>");
        assert!(q.contains("&lt;b&gt;x&lt;/b&gt;"));
        assert!(!q.contains("<b>"));
    }
}
