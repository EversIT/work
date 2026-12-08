//! Per-user realtime fan-out for server-sent events. A user only ever receives messages
//! addressed to their own user id (or to a room derived on the server, see `collab::room`);
//! there is no client-chosen room name.

use std::{
    collections::HashMap,
    convert::Infallible,
    future::Future,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::response::sse::Event as SseEvent;
use futures_util::{Stream, StreamExt};
use tokio::sync::broadcast;
use tokio_stream::wrappers::{errors::BroadcastStreamRecvError, BroadcastStream};
use uuid::Uuid;

/// Live streams one user may hold at the same time (tabs, editors). Each holds a connection and
/// a task, so without a cap one account could tie up the server.
pub const MAX_STREAMS_PER_USER: usize = 16;

/// How often an open stream checks that its reader may still read it (session not revoked,
/// still a member). Removing somebody ends their streams within this time.
pub const RECHECK: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct Hub {
    channels: Mutex<HashMap<Uuid, broadcast::Sender<String>>>,
    open: Arc<Mutex<HashMap<Uuid, usize>>>,
    /// Set once the relay to the other instances runs (see `relay`); without it, messages stay
    /// in this process (tests, one-off commands).
    relay: std::sync::OnceLock<tokio::sync::mpsc::UnboundedSender<(Uuid, String)>>,
}

/// One open stream of a user; dropping it frees the slot.
pub struct StreamPermit {
    user: Uuid,
    open: Arc<Mutex<HashMap<Uuid, usize>>>,
}

impl Drop for StreamPermit {
    fn drop(&mut self) {
        let mut open = self.open.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(n) = open.get_mut(&self.user) {
            *n -= 1;
            if *n == 0 {
                open.remove(&self.user);
            }
        }
    }
}

impl Hub {
    pub fn subscribe(&self, channel: Uuid) -> broadcast::Receiver<String> {
        let mut map = self.channels.lock().unwrap_or_else(|p| p.into_inner());
        map.entry(channel)
            .or_insert_with(|| broadcast::channel(64).0)
            .subscribe()
    }

    /// Sends to the readers of `channel` on this instance and, through the relay, on all others.
    pub fn publish(&self, channel: Uuid, message: String) {
        if let Some(relay) = self.relay.get() {
            let _ = relay.send((channel, message.clone()));
        }
        self.deliver(channel, message);
    }

    /// Sends to the readers of `channel` on this instance only.
    fn deliver(&self, channel: Uuid, message: String) {
        let mut map = self.channels.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(tx) = map.get(&channel) {
            if tx.send(message).is_err() {
                map.remove(&channel); // nobody is listening any more
            }
        }
    }

    /// A slot for one more live stream of `user`, or `None` when they hold the maximum.
    pub fn open_stream(&self, user: Uuid) -> Option<StreamPermit> {
        let mut open = self.open.lock().unwrap_or_else(|p| p.into_inner());
        let n = open.entry(user).or_default();
        if *n >= MAX_STREAMS_PER_USER {
            return None;
        }
        *n += 1;
        Some(StreamPermit {
            user,
            open: self.open.clone(),
        })
    }

    /// Drops the channel once its last reader has gone, so channels nobody publishes to do not
    /// pile up.
    fn forget_if_unused(&self, channel: Uuid) {
        let mut map = self.channels.lock().unwrap_or_else(|p| p.into_inner());
        if map.get(&channel).is_some_and(|tx| tx.receiver_count() == 0) {
            map.remove(&channel);
        }
    }
}

/// Postgres channel the instances exchange live messages on.
const NOTIFY_CHANNEL: &str = "work_hub";
/// Room for the JSON envelope below a NOTIFY payload's 8000-byte limit.
const MAX_INLINE: usize = 7500;

#[derive(serde::Serialize, serde::Deserialize)]
struct Envelope {
    /// The sending instance, which delivered the message itself already.
    i: Uuid,
    /// The hub channel.
    c: Uuid,
    /// The message, or `None` when it is parked in `hub_messages` under `r`.
    m: Option<String>,
    r: Option<Uuid>,
}

/// Connects this instance's hub with every other instance on the same database, so a reader
/// gets a message wherever it was published: Postgres `LISTEN/NOTIFY` on `work_hub`. Runs until
/// the process ends; a lost connection is re-established by the listener (messages sent in the
/// gap are lost, as they would be for a reader that reconnects).
pub async fn relay(hub: Arc<Hub>, db: sqlx::PgPool) {
    let me = Uuid::new_v4();
    let (tx, mut outbox) = tokio::sync::mpsc::unbounded_channel::<(Uuid, String)>();
    if hub.relay.set(tx).is_err() {
        return; // already running
    }
    let mut listener = loop {
        match sqlx::postgres::PgListener::connect_with(&db).await {
            Ok(mut l) => match l.listen(NOTIFY_CHANNEL).await {
                Ok(()) => break l,
                Err(e) => tracing::warn!(error = %e, "live relay: cannot listen"),
            },
            Err(e) => tracing::warn!(error = %e, "live relay: cannot connect"),
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    };

    let sender_db = db.clone();
    tokio::spawn(async move {
        let mut sent = 0u32;
        while let Some((channel, message)) = outbox.recv().await {
            if let Err(e) = send(&sender_db, me, channel, message).await {
                tracing::warn!(error = %e, "live relay: a message did not reach the other instances");
            }
            sent = sent.wrapping_add(1);
            if sent.is_multiple_of(500) {
                let _ = sqlx::query(
                    "DELETE FROM hub_messages WHERE created_at < now() - interval '1 minute'",
                )
                .execute(&sender_db)
                .await;
            }
        }
    });

    loop {
        let note = match listener.recv().await {
            Ok(n) => n,
            Err(e) => {
                tracing::warn!(error = %e, "live relay: listener interrupted");
                tokio::time::sleep(Duration::from_secs(1)).await;
                continue;
            }
        };
        let Ok(env) = serde_json::from_str::<Envelope>(note.payload()) else {
            continue;
        };
        if env.i == me {
            continue;
        }
        let message = match (env.m, env.r) {
            (Some(m), _) => m,
            (None, Some(r)) => {
                let row: Result<Option<(String,)>, _> =
                    sqlx::query_as("SELECT payload FROM hub_messages WHERE id = $1")
                        .bind(r)
                        .fetch_optional(&db)
                        .await;
                match row {
                    Ok(Some((m,))) => m,
                    _ => continue,
                }
            }
            (None, None) => continue,
        };
        hub.deliver(env.c, message);
    }
}

async fn send(
    db: &sqlx::PgPool,
    me: Uuid,
    channel: Uuid,
    message: String,
) -> Result<(), sqlx::Error> {
    let mut env = Envelope {
        i: me,
        c: channel,
        m: Some(message),
        r: None,
    };
    let mut payload = serde_json::to_string(&env).unwrap_or_default();
    if payload.len() > MAX_INLINE {
        let id = Uuid::new_v4();
        sqlx::query("INSERT INTO hub_messages (id, payload) VALUES ($1, $2)")
            .bind(id)
            .bind(env.m.take())
            .execute(db)
            .await?;
        env.r = Some(id);
        payload = serde_json::to_string(&env).unwrap_or_default();
    }
    sqlx::query("SELECT pg_notify($1, $2)")
        .bind(NOTIFY_CHANNEL)
        .bind(payload)
        .execute(db)
        .await?;
    Ok(())
}

/// The server-sent events of one channel for one reader.
///
/// - `lagged` is sent instead of the messages a slow reader missed, so the client can reload
///   what it shows (a dropped CRDT update would otherwise leave an editor out of step for good).
/// - The stream ends after `lifetime` (the client reconnects, which checks access again), or as
///   soon as `allowed` answers false; it is asked every `RECHECK`.
pub fn live_stream<F, Fut>(
    hub: Arc<Hub>,
    channel: Uuid,
    permit: StreamPermit,
    lagged: &'static str,
    lifetime: Duration,
    allowed: F,
) -> impl Stream<Item = Result<SseEvent, Infallible>>
where
    F: Fn() -> Fut + Send + 'static,
    Fut: Future<Output = bool> + Send,
{
    let rx = hub.subscribe(channel);
    let revoked = async move {
        loop {
            tokio::time::sleep(RECHECK).await;
            if !allowed().await {
                return;
            }
        }
    };
    let end = async move {
        tokio::select! {
            _ = tokio::time::sleep(lifetime) => {},
            _ = revoked => {},
        }
    };
    let cleanup = Cleanup {
        hub,
        channel,
        _permit: permit,
    };
    BroadcastStream::new(rx)
        .map(move |m| match m {
            Ok(m) => m,
            Err(BroadcastStreamRecvError::Lagged(_)) => lagged.to_owned(),
        })
        .map(move |m| {
            let _keep = &cleanup; // lives as long as the stream
            Ok::<_, Infallible>(SseEvent::default().data(m))
        })
        .take_until(end)
}

/// Frees the stream's slot and its channel when the stream is dropped.
struct Cleanup {
    hub: Arc<Hub>,
    channel: Uuid,
    _permit: StreamPermit,
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        // The receiver is dropped together with the stream, after this; check on the next turn.
        let (hub, channel) = (self.hub.clone(), self.channel);
        if let Ok(rt) = tokio::runtime::Handle::try_current() {
            rt.spawn(async move { hub.forget_if_unused(channel) });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn delivers_only_to_the_addressed_user() {
        let hub = Hub::default();
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let mut ra = hub.subscribe(a);
        let mut rb = hub.subscribe(b);
        hub.publish(a, "for a".into());
        assert_eq!(ra.recv().await.unwrap(), "for a");
        assert!(rb.try_recv().is_err());
    }

    #[test]
    fn caps_the_streams_of_one_user() {
        let hub = Hub::default();
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let permits: Vec<_> = (0..MAX_STREAMS_PER_USER)
            .map(|_| hub.open_stream(a).unwrap())
            .collect();
        assert!(hub.open_stream(a).is_none(), "at the cap");
        assert!(hub.open_stream(b).is_some(), "others are not affected");
        drop(permits);
        assert!(hub.open_stream(a).is_some(), "slots come back");
    }

    #[tokio::test]
    async fn a_slow_reader_is_told_instead_of_silently_missing_messages() {
        let hub = Arc::new(Hub::default());
        let ch = Uuid::new_v4();
        let permit = hub.open_stream(Uuid::new_v4()).unwrap();
        let stream = live_stream(
            hub.clone(),
            ch,
            permit,
            r#"{"t":"reset"}"#,
            Duration::from_secs(60),
            || async { true },
        );
        tokio::pin!(stream);
        for i in 0..100 {
            hub.publish(ch, format!("m{i}"));
        }
        // The first item is the notice that 36 messages were lost, then the newest 64 follow.
        let first = stream.next().await.unwrap().unwrap();
        assert!(format!("{first:?}").contains("reset"), "{first:?}");
    }
}
