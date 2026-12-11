//! Reading service desk mail over IMAP: the instance's catch-all mailbox (its addresses route to
//! desks by local part) and the mailboxes desks connect themselves (all of their mail goes to
//! that desk).
//!
//! Once a minute unread messages are fetched without marking them, taken in, and only then marked
//! read; `service_desk_inbound` makes taking a message in twice harmless. Several instances may
//! run the loop: a Postgres advisory lock lets one of them poll at a time.

use std::{fmt::Debug, sync::Arc, time::Duration};

use futures_util::StreamExt;
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::TcpStream,
};
use uuid::Uuid;

use super::{desk_by_local, inbound, load_desk};
use crate::{config::ImapConfig, security::ssrf, services::integrations, state::AppState};

const TICK: Duration = Duration::from_secs(60);
/// Messages taken from one mailbox per tick; the rest wait for the next one.
const MAX_PER_TICK: usize = 50;
/// Larger messages are marked read and skipped (attachments are not taken in anyway).
const MAX_MESSAGE_BYTES: usize = 10 * 1024 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// The whole visit of one mailbox.
const POLL_TIMEOUT: Duration = Duration::from_secs(120);
const LOCK_KEY: i64 = 0x7767_6b5f_7364_6d6c; // "wgk_sdml": any constant, only used for this lock

trait Io: AsyncRead + AsyncWrite + Unpin + Send + Debug {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send + Debug> Io for T {}

type Session = async_imap::Session<Box<dyn Io>>;

/// Where to log in. `allow_private` lets the host be an internal address (SSRF protection).
pub struct Conn<'a> {
    pub host: &'a str,
    pub port: u16,
    pub tls: bool,
    pub user: &'a str,
    pub pass: &'a str,
    pub folder: &'a str,
    pub allow_private: bool,
}

impl<'a> From<&'a ImapConfig> for Conn<'a> {
    fn from(c: &'a ImapConfig) -> Self {
        Conn {
            host: &c.host,
            port: c.port,
            tls: c.tls,
            user: &c.user,
            pass: &c.pass,
            folder: &c.folder,
            // The administrator of the instance set it up: an intranet mail server is fine.
            allow_private: true,
        }
    }
}

fn tls_config() -> Arc<rustls::ClientConfig> {
    let roots = rustls::RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    Arc::new(
        rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .expect("the aws-lc-rs provider supports the default TLS versions")
        .with_root_certificates(roots)
        .with_no_client_auth(),
    )
}

async fn connect(c: &Conn<'_>) -> Result<Session, String> {
    let url = url::Url::parse(&format!("imap://{}:{}", c.host, c.port))
        .map_err(|_| "invalid host".to_owned())?;
    let addr = ssrf::resolve_checked(&url, c.allow_private)
        .await
        .map_err(|e| match e {
            ssrf::WebhookError::NotPublic => {
                "the host is an internal address, which is not allowed".to_owned()
            }
            _ => "the host could not be resolved".to_owned(),
        })?;
    let tcp = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(addr))
        .await
        .map_err(|_| "the connection timed out".to_owned())?
        .map_err(|e| format!("could not connect: {e}"))?;
    let stream: Box<dyn Io> = if c.tls {
        let name = rustls::pki_types::ServerName::try_from(c.host.to_owned())
            .map_err(|_| "invalid host name".to_owned())?;
        let tls = tokio_rustls::TlsConnector::from(tls_config())
            .connect(name, tcp)
            .await
            .map_err(|e| format!("TLS failed: {e}"))?;
        Box::new(tls)
    } else {
        Box::new(tcp)
    };
    let mut client = async_imap::Client::new(stream);
    client
        .read_response()
        .await
        .map_err(|e| format!("no greeting from the server: {e}"))?
        .ok_or_else(|| "the server closed the connection".to_owned())?;
    let mut session = client
        .login(c.user, c.pass)
        .await
        .map_err(|(e, _)| format!("sign-in failed: {e}"))?;
    session
        .select(c.folder)
        .await
        .map_err(|e| format!("folder \"{}\" cannot be opened: {e}", c.folder))?;
    Ok(session)
}

/// Signs in and opens the folder, to check settings before they are saved.
pub async fn test(c: &Conn<'_>) -> Result<(), String> {
    tokio::time::timeout(POLL_TIMEOUT, async {
        let mut session = connect(c).await?;
        let _ = session.logout().await;
        Ok(())
    })
    .await
    .map_err(|_| "the server did not answer in time".to_owned())?
}

/// Fetches up to `MAX_PER_TICK` unread messages without marking them read. An empty body stands
/// for a message too large to take in.
async fn fetch_unseen(session: &mut Session) -> Result<Vec<(u32, Vec<u8>)>, String> {
    let mut uids: Vec<u32> = session
        .uid_search("UNSEEN")
        .await
        .map_err(|e| format!("search failed: {e}"))?
        .into_iter()
        .collect();
    uids.sort_unstable();
    uids.truncate(MAX_PER_TICK);
    let mut out = vec![];
    for uid in uids {
        let mut fetches = session
            .uid_fetch(uid.to_string(), "(RFC822.SIZE BODY.PEEK[])")
            .await
            .map_err(|e| format!("fetch failed: {e}"))?;
        while let Some(f) = fetches.next().await {
            let f = f.map_err(|e| format!("fetch failed: {e}"))?;
            if f.size.is_some_and(|n| n as usize > MAX_MESSAGE_BYTES) {
                out.push((uid, vec![]));
            } else if let Some(b) = f.body() {
                out.push((uid, b.to_vec()));
            }
        }
    }
    Ok(out)
}

/// Marks the messages that were taken in (or will never be) as read, and signs out.
async fn finish(mut session: Session, done: &[u32]) -> Result<(), String> {
    if !done.is_empty() {
        let set = done
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let mut stored = session
            .uid_store(set, "+FLAGS (\\Seen)")
            .await
            .map_err(|e| format!("marking read failed: {e}"))?;
        while let Some(r) = stored.next().await {
            r.map_err(|e| format!("marking read failed: {e}"))?;
        }
    }
    let _ = session.logout().await;
    Ok(())
}

pub async fn run(state: AppState) {
    tokio::time::sleep(Duration::from_secs(10)).await;
    loop {
        if let Err(e) = tick(&state).await {
            tracing::warn!(error = %e, "service desk mail tick failed");
        }
        tokio::time::sleep(TICK).await;
    }
}

/// One pass over every mailbox, by whichever instance gets the lock.
pub async fn tick(s: &AppState) -> Result<(), sqlx::Error> {
    let mut lock = s.db.acquire().await?;
    let (locked,): (bool,) = sqlx::query_as("SELECT pg_try_advisory_lock($1)")
        .bind(LOCK_KEY)
        .fetch_one(&mut *lock)
        .await?;
    if !locked {
        return Ok(());
    }
    let result = poll_all(s).await;
    sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(LOCK_KEY)
        .execute(&mut *lock)
        .await?;
    result
}

async fn poll_all(s: &AppState) -> Result<(), sqlx::Error> {
    if let Some(cfg) = s.config.service_desk_mail.clone() {
        let conn = Conn::from(&cfg.imap);
        let polled = tokio::time::timeout(POLL_TIMEOUT, async {
            let mut session = connect(&conn).await?;
            let mut done = vec![];
            for (uid, raw) in fetch_unseen(&mut session).await? {
                if raw.is_empty() || route_catch_all(s, &cfg, &raw).await {
                    done.push(uid);
                }
            }
            finish(session, &done).await
        })
        .await;
        match polled {
            Ok(Ok(())) => {}
            Ok(Err(e)) => tracing::warn!(error = %e, "service desk mailbox could not be read"),
            Err(_) => tracing::warn!("service desk mailbox: timed out"),
        }
    }
    let Some(key) = s.config.encryption_key else {
        return Ok(());
    };
    let boxes: Vec<MailboxRow> = sqlx::query_as(
        "SELECT m.id, m.list_id, m.host, m.port, m.tls, m.username, m.secret, m.folder
           FROM service_desk_mailboxes m
           JOIN lists l ON l.id = m.list_id AND l.deleted_at IS NULL AND l.type = 'service_desk'
          WHERE m.enabled ORDER BY m.last_checked_at NULLS FIRST LIMIT 200",
    )
    .fetch_all(&s.db)
    .await?;
    for m in boxes {
        let error = poll_mailbox(s, &key, &m).await.err();
        sqlx::query(
            "UPDATE service_desk_mailboxes SET last_checked_at = now(), last_error = $2 WHERE id = $1",
        )
        .bind(m.id)
        .bind(error)
        .execute(&s.db)
        .await?;
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct MailboxRow {
    id: Uuid,
    list_id: Uuid,
    host: String,
    port: i32,
    tls: bool,
    username: String,
    secret: Vec<u8>,
    folder: String,
}

pub fn decrypt_password(key: &[u8; 32], mailbox: Uuid, secret: &[u8]) -> Option<String> {
    integrations::decrypt(key, mailbox.as_bytes(), secret).and_then(|p| String::from_utf8(p).ok())
}

pub fn encrypt_password(key: &[u8; 32], mailbox: Uuid, password: &str) -> Vec<u8> {
    integrations::encrypt(key, mailbox.as_bytes(), password.as_bytes())
}

async fn poll_mailbox(s: &AppState, key: &[u8; 32], m: &MailboxRow) -> Result<(), String> {
    let pass = decrypt_password(key, m.id, &m.secret)
        .ok_or_else(|| "the stored password cannot be read; enter it again".to_owned())?;
    let desk = load_desk(s, m.list_id)
        .await
        .map_err(|e| format!("desk not found: {e}"))?;
    let conn = Conn {
        host: &m.host,
        port: u16::try_from(m.port).map_err(|_| "invalid port".to_owned())?,
        tls: m.tls,
        user: &m.username,
        pass: &pass,
        folder: &m.folder,
        allow_private: s.config.mailbox_allow_private,
    };
    tokio::time::timeout(POLL_TIMEOUT, async {
        let mut session = connect(&conn).await?;
        let mut done = vec![];
        for (uid, raw) in fetch_unseen(&mut session).await? {
            // Unreadable or too large: marked read, never tried again.
            let Some(mail) = inbound::parse(&raw) else {
                done.push(uid);
                continue;
            };
            match inbound::deliver(s, &desk, &mail).await {
                Ok(outcome) => {
                    tracing::debug!(?outcome, list = %desk.list_id, "service desk mail");
                    done.push(uid);
                }
                // Left unread, to be tried again on the next tick.
                Err(e) => {
                    tracing::warn!(error = %e, list = %desk.list_id, "service desk mail not taken in")
                }
            }
        }
        finish(session, &done).await
    })
    .await
    .map_err(|_| "the server did not answer in time".to_owned())?
}

/// A message of the catch-all mailbox goes to every desk it is addressed to.
async fn route_catch_all(
    s: &AppState,
    cfg: &crate::config::ServiceDeskMailConfig,
    raw: &[u8],
) -> bool {
    let Some(mail) = inbound::parse(raw) else {
        return true;
    };
    let mut locals: Vec<String> = mail
        .recipients
        .iter()
        .filter_map(|r| cfg.local_of(r))
        .collect();
    locals.sort();
    locals.dedup();
    let mut ok = true;
    for local in locals {
        let desk = match desk_by_local(s, &local).await {
            Ok(Some(d)) => d,
            // Not a desk: perhaps an operations integration that takes alerts by mail.
            Ok(None) => {
                if let Err(e) = crate::services::ops::alert_from_mail(s, &local, &mail).await {
                    tracing::warn!(error = %e, "alert mail not taken in");
                    ok = false;
                }
                continue;
            }
            Err(e) => {
                tracing::warn!(error = %e, "service desk lookup failed");
                ok = false;
                continue;
            }
        };
        if let Err(e) = inbound::deliver(s, &desk, &mail).await {
            tracing::warn!(error = %e, list = %desk.list_id, "service desk mail not taken in");
            ok = false;
        }
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_are_bound_to_their_mailbox() {
        let key = [7u8; 32];
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let secret = encrypt_password(&key, a, "hunter2");
        assert_eq!(
            decrypt_password(&key, a, &secret).as_deref(),
            Some("hunter2")
        );
        assert_eq!(decrypt_password(&key, b, &secret), None);
    }
}
