//! Turns a received mail into a request, or into a comment on one. Parsing is separate from the
//! database work so the rules (what is an automatic mail, which key a reply names, where the
//! quoted part starts) can be tested on their own.

use mail_parser::MessageParser;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::{add_customer_comment, create_request, is_agent, portal_role, Desk, NewRequest};
use crate::{error::ApiResult, state::AppState};

/// Requests one sender may open on one desk per hour; more is a loop or a flood.
const MAX_PER_SENDER_HOUR: i64 = 20;

#[derive(Debug, Clone, PartialEq)]
pub struct Mail {
    pub message_id: String,
    pub from_email: String,
    pub from_name: String,
    pub subject: String,
    /// The new text, without the quoted message it answers.
    pub body: String,
    /// Every address the mail was sent to (To, Cc and the delivery headers of the mail server).
    pub recipients: Vec<String>,
    /// Sent by a machine: an auto-reply, a bounce, a mailing list.
    pub automatic: bool,
}

fn header_text(msg: &mail_parser::Message<'_>, name: &str) -> Option<String> {
    msg.headers()
        .get(name)
        .map(|h| String::from_utf8_lossy(h.raw_value()).trim().to_owned())
}

/// `Name <a@b>` or `<a@b>` or `a@b` -> `a@b`.
fn bare_address(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let inner = match (raw.rfind('<'), raw.rfind('>')) {
        (Some(a), Some(b)) if a < b => &raw[a + 1..b],
        _ => raw,
    };
    let inner = inner.trim();
    (inner.contains('@') && !inner.contains(char::is_whitespace))
        .then(|| inner.to_ascii_lowercase())
}

pub fn parse(raw: &[u8]) -> Option<Mail> {
    let msg = MessageParser::default().parse(raw)?;
    let from = msg.from().and_then(|f| f.first())?;
    let from_email = from.address()?.trim().to_ascii_lowercase();
    let from_name = from.name().unwrap_or_default().trim().to_owned();
    let subject = msg.subject().unwrap_or_default().trim().to_owned();
    let body = msg
        .body_text(0)
        .map(|b| b.into_owned())
        .or_else(|| msg.body_html(0).map(|h| mail_parser::html_to_text(&h)))
        .unwrap_or_default();
    let mut recipients: Vec<String> = vec![];
    for list in [msg.to(), msg.cc()].into_iter().flatten() {
        recipients.extend(
            list.mailboxes()
                .filter_map(|m| m.address().map(str::to_ascii_lowercase)),
        );
    }
    for name in [
        "Delivered-To",
        "X-Original-To",
        "Envelope-To",
        "X-Envelope-To",
    ] {
        for h in msg.headers().all(name) {
            if let Some(a) = bare_address(&String::from_utf8_lossy(h.raw_value())) {
                recipients.push(a);
            }
        }
    }
    recipients.sort();
    recipients.dedup();
    let auto_submitted = header_text(&msg, "Auto-Submitted")
        .is_some_and(|v| !v.to_ascii_lowercase().starts_with("no"));
    let precedence = header_text(&msg, "Precedence").is_some_and(|v| {
        matches!(
            v.to_ascii_lowercase().as_str(),
            "bulk" | "junk" | "list" | "auto_reply"
        )
    });
    let auto_headers = ["X-Autoreply", "X-Autorespond", "X-Auto-Response-Suppress"]
        .iter()
        .any(|h| header_text(&msg, h).is_some_and(|v| !v.is_empty()))
        || header_text(&msg, "List-Id").is_some();
    // A bounce has an empty return path; mailer daemons write from these addresses.
    let local = from_email.split('@').next().unwrap_or_default();
    let daemon = matches!(
        local,
        "mailer-daemon" | "postmaster" | "noreply" | "no-reply" | "do-not-reply" | "donotreply"
    );
    let empty_return = header_text(&msg, "Return-Path").is_some_and(|v| v == "<>");
    let message_id = msg
        .message_id()
        .map(|m| m.trim().to_owned())
        .filter(|m| !m.is_empty() && m.len() <= 900)
        .unwrap_or_else(|| format!("sha256:{}", hex::encode(Sha256::digest(raw))));
    Some(Mail {
        message_id,
        from_email,
        from_name,
        subject,
        body: strip_quoted(&body),
        recipients,
        automatic: auto_submitted || precedence || auto_headers || daemon || empty_return,
    })
}

/// The answer without the message it quotes: everything from a quote header (`On … wrote:`,
/// `Am … schrieb …:`, Outlook's `-----Original Message-----` / `From:` block) or the first run of
/// `>` lines on is dropped. When that would leave nothing, the whole text is kept.
pub fn strip_quoted(body: &str) -> String {
    let lines: Vec<&str> = body.lines().collect();
    let mut end = lines.len();
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim();
        let lower = t.to_lowercase();
        let header = (lower.starts_with("on ") && lower.ends_with("wrote:"))
            || (lower.starts_with("am ")
                && (lower.ends_with("schrieb:") || lower.contains(" schrieb "))
                && lower.ends_with(':'))
            || lower.starts_with("-----original message-----")
            || lower.starts_with("-----ursprüngliche nachricht-----")
            || (lower.starts_with("from:") && i + 1 < lines.len() && {
                let next = lines[i + 1].trim().to_lowercase();
                next.starts_with("sent:")
                    || next.starts_with("gesendet:")
                    || next.starts_with("date:")
                    || next.starts_with("to:")
            })
            || (lower.starts_with("von:") && i + 1 < lines.len() && {
                let next = lines[i + 1].trim().to_lowercase();
                next.starts_with("gesendet:")
                    || next.starts_with("an:")
                    || next.starts_with("datum:")
            })
            || t.starts_with('>');
        if header {
            end = i;
            break;
        }
    }
    let kept = lines[..end].join("\n").trim().to_owned();
    if kept.is_empty() {
        body.trim().to_owned()
    } else {
        kept
    }
}

/// The issue key a reply names in its subject: `Re: [ACME-12] Printer` -> `ACME-12`.
pub fn key_in_subject(subject: &str) -> Option<String> {
    let mut rest = subject;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        let Some(close) = after.find(']') else { break };
        let inner = after[..close].trim();
        if crate::util::is_issue_key(inner) {
            return Some(inner.to_ascii_uppercase());
        }
        rest = &after[close + 1..];
    }
    None
}

/// What became of a mail, for the log and the tests.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Created(Uuid),
    Commented(Uuid),
    /// Read before (the same Message-ID on the same desk).
    Duplicate,
    /// An automatic mail, one of our own, or one the desk does not accept.
    Ignored(&'static str),
}

/// Takes one mail into a desk.
pub async fn deliver(s: &AppState, desk: &Desk, mail: &Mail) -> ApiResult<Outcome> {
    if mail.automatic {
        return Ok(Outcome::Ignored("automatic mail"));
    }
    if is_own_address(s, &mail.from_email).await? {
        return Ok(Outcome::Ignored("sent by the instance itself"));
    }
    let fresh = sqlx::query(
        "INSERT INTO service_desk_inbound (message_id, list_id, sender) VALUES ($1,$2,$3) ON CONFLICT DO NOTHING",
    )
    .bind(&mail.message_id)
    .bind(desk.list_id)
    .bind(&mail.from_email)
    .execute(&s.db)
    .await?
    .rows_affected();
    if fresh == 0 {
        return Ok(Outcome::Duplicate);
    }
    let outcome = take_in(s, desk, mail).await?;
    if let Outcome::Created(card) | Outcome::Commented(card) = outcome {
        sqlx::query(
            "UPDATE service_desk_inbound SET card_id = $3 WHERE list_id = $1 AND message_id = $2",
        )
        .bind(desk.list_id)
        .bind(&mail.message_id)
        .bind(card)
        .execute(&s.db)
        .await?;
    }
    Ok(outcome)
}

async fn take_in(s: &AppState, desk: &Desk, mail: &Mail) -> ApiResult<Outcome> {
    let user: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id, first_name || ' ' || last_name FROM users WHERE email = $1 AND deleted_at IS NULL AND service_for IS NULL",
    )
    .bind(&mail.from_email)
    .fetch_optional(&s.db)
    .await?;
    let name = if mail.from_name.is_empty() {
        user.as_ref()
            .map(|u| u.1.clone())
            .unwrap_or_else(|| mail.from_email.clone())
    } else {
        mail.from_name.clone()
    };

    // A reply to a request of this desk, by its reporter or one of the agents, is a comment.
    if let Some(key) = key_in_subject(&mail.subject) {
        let found: Option<(Uuid, String, Option<Uuid>)> = sqlx::query_as(
            "SELECT c.id, r.reporter_email::text, r.reporter_id
               FROM service_requests r
               JOIN cards c ON c.id = r.card_id AND c.deleted_at IS NULL
               JOIN workspaces w ON w.id = c.workspace_id
              WHERE r.list_id = $1 AND w.key_prefix || '-' || c.number = $2",
        )
        .bind(desk.list_id)
        .bind(&key)
        .fetch_optional(&s.db)
        .await?;
        if let Some((card_id, reporter_email, reporter_id)) = found {
            let user_id = user.as_ref().map(|u| u.0);
            let is_reporter = reporter_email.eq_ignore_ascii_case(&mail.from_email)
                || (reporter_id.is_some() && reporter_id == user_id);
            let agent = match user_id {
                Some(u) => is_agent(s, u, desk.list_id).await?,
                None => false,
            };
            if is_reporter && !agent {
                add_customer_comment(
                    s,
                    desk.workspace_id,
                    card_id,
                    user_id,
                    &name,
                    &mail.from_email,
                    &mail.body,
                    "email",
                )
                .await?;
                return Ok(Outcome::Commented(card_id));
            }
            if let (true, Some(agent_id)) = (agent, user_id) {
                agent_reply(s, desk, card_id, agent_id, &mail.body).await?;
                return Ok(Outcome::Commented(card_id));
            }
            // Somebody else answering: not theirs to comment on; it becomes a request of its own.
        }
    }

    if !desk.email_open {
        let allowed = match &user {
            Some((id, _)) => portal_role(s, *id, desk).await? != super::PortalRole::None,
            None => false,
        };
        if !allowed {
            return Ok(Outcome::Ignored(
                "the desk only takes mail from its customers",
            ));
        }
    }
    let (recent,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM service_desk_inbound
          WHERE list_id = $1 AND sender = $2 AND received_at > now() - interval '1 hour'",
    )
    .bind(desk.list_id)
    .bind(&mail.from_email)
    .fetch_one(&s.db)
    .await?;
    if recent > MAX_PER_SENDER_HOUR {
        return Ok(Outcome::Ignored("too many mails from this sender"));
    }
    let summary = if mail.subject.is_empty() {
        "(no subject)".to_owned()
    } else {
        mail.subject.clone()
    };
    let card = create_request(
        s,
        desk,
        NewRequest {
            summary,
            description: mail.body.clone(),
            channel: "email",
            reporter_id: user.as_ref().map(|u| u.0),
            reporter_email: mail.from_email.clone(),
            reporter_name: name,
        },
    )
    .await?;
    Ok(Outcome::Created(card.id))
}

/// An agent answering the customer, by mail or in the portal: a public reply, which goes on to
/// the reporter.
pub async fn agent_reply(
    s: &AppState,
    desk: &Desk,
    card_id: Uuid,
    agent: Uuid,
    text: &str,
) -> ApiResult<()> {
    use crate::services::events::{emit, Event};
    let text: String = text.trim().chars().take(super::MAX_TEXT).collect();
    if text.is_empty() {
        return Err(crate::error::ApiError::BadRequest(
            "the comment is empty".into(),
        ));
    }
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO card_activities (id, card_id, type, content, created_by) VALUES ($1,$2,'comment',$3,$4)",
    )
    .bind(id)
    .bind(card_id)
    .bind(sqlx::types::Json(serde_json::json!({
        "content": crate::domain::rich::from_plain_text(&text, super::MAX_TEXT),
        "public": true,
    })))
    .bind(agent)
    .execute(&s.db)
    .await?;
    crate::routes::activities::publish_changed(s, card_id);
    emit(
        s,
        Event::CommentCreated {
            card_id,
            workspace_id: desk.workspace_id,
            activity_id: id,
            actor: Some(agent),
            mentions: vec![],
            depth: 0,
        },
    );
    Ok(())
}

/// Mail from the instance's own sender address or from any desk address: a loop in the making.
async fn is_own_address(s: &AppState, from: &str) -> ApiResult<bool> {
    if let Some(smtp) = &s.config.smtp {
        if bare_address(&smtp.from).is_some_and(|a| a.eq_ignore_ascii_case(from)) {
            return Ok(true);
        }
    }
    if let Some(cfg) = &s.config.service_desk_mail {
        if cfg.local_of(from).is_some() {
            return Ok(true);
        }
    }
    let (mailbox,): (bool,) =
        sqlx::query_as("SELECT EXISTS (SELECT 1 FROM service_desk_mailboxes WHERE address = $1)")
            .bind(from)
            .fetch_one(&s.db)
            .await?;
    Ok(mailbox)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIL: &str = "From: Ada Lovelace <Ada@Example.com>\r\n\
To: IT Support <it@help.example.com>\r\n\
Delivered-To: catchall@help.example.com\r\n\
Subject: Re: [ACME-12] Printer is broken\r\n\
Message-ID: <abc@example.com>\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
It still does not print.\r\n\
\r\n\
On Mon, 1 Dec 2026, IT Support wrote:\r\n\
> We restarted it.\r\n";

    #[test]
    fn parses_a_reply() {
        let m = parse(MAIL.as_bytes()).expect("a mail");
        assert_eq!(m.from_email, "ada@example.com");
        assert_eq!(m.from_name, "Ada Lovelace");
        assert_eq!(m.subject, "Re: [ACME-12] Printer is broken");
        assert_eq!(m.body, "It still does not print.");
        assert_eq!(m.message_id, "abc@example.com");
        assert!(m.recipients.contains(&"it@help.example.com".to_owned()));
        assert!(m
            .recipients
            .contains(&"catchall@help.example.com".to_owned()));
        assert!(!m.automatic);
        assert_eq!(key_in_subject(&m.subject).as_deref(), Some("ACME-12"));
    }

    #[test]
    fn spots_automatic_mail() {
        for extra in [
            "Auto-Submitted: auto-replied\r\n",
            "Precedence: bulk\r\n",
            "X-Autoreply: yes\r\n",
            "List-Id: <news.example.com>\r\n",
            "Return-Path: <>\r\n",
        ] {
            let raw = format!("{extra}{MAIL}");
            assert!(parse(raw.as_bytes()).unwrap().automatic, "{extra}");
        }
        let raw = format!("Auto-Submitted: no\r\n{MAIL}");
        assert!(!parse(raw.as_bytes()).unwrap().automatic);
        let raw = MAIL.replace("Ada@Example.com", "MAILER-DAEMON@example.com");
        assert!(parse(raw.as_bytes()).unwrap().automatic);
    }

    #[test]
    fn a_mail_without_message_id_gets_a_stable_one() {
        let raw = MAIL.replace("Message-ID: <abc@example.com>\r\n", "");
        let a = parse(raw.as_bytes()).unwrap().message_id;
        let b = parse(raw.as_bytes()).unwrap().message_id;
        assert!(a.starts_with("sha256:"));
        assert_eq!(a, b);
    }

    #[test]
    fn quoted_text_is_dropped() {
        assert_eq!(
            strip_quoted("Danke!\n\nAm 1.12.2026 um 10:00 schrieb IT Support <it@x.de>:\n> alt"),
            "Danke!"
        );
        assert_eq!(
            strip_quoted("Thanks\r\n-----Original Message-----\r\nFrom: x"),
            "Thanks"
        );
        assert_eq!(strip_quoted("Hi\nFrom: IT <it@x>\nSent: Monday\nold"), "Hi");
        assert_eq!(strip_quoted("Line 1\nLine 2"), "Line 1\nLine 2");
        // Only a quote: keep it rather than lose the mail.
        assert_eq!(strip_quoted("> only quoted"), "> only quoted");
    }

    #[test]
    fn keys_in_subjects() {
        assert_eq!(key_in_subject("[ACME-1] x").as_deref(), Some("ACME-1"));
        assert_eq!(
            key_in_subject("AW: [extern] [IT-42] Drucker").as_deref(),
            Some("IT-42")
        );
        assert_eq!(key_in_subject("ACME-1 without brackets"), None);
        assert_eq!(key_in_subject("[not a key]"), None);
    }

    #[test]
    fn bare_addresses() {
        assert_eq!(
            bare_address("Ada <ADA@x.com>").as_deref(),
            Some("ada@x.com")
        );
        assert_eq!(bare_address("ada@x.com").as_deref(), Some("ada@x.com"));
        assert_eq!(bare_address("nobody"), None);
    }
}
