//! In-process domain events. Handlers emit events after a successful write; a background worker
//! turns them into notifications and automation runs. Events carry a `depth` so that
//! automation-caused changes cannot trigger automations forever.

use serde_json::Value;
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::state::AppState;

pub const MAX_DEPTH: u8 = 3;

#[derive(Debug, Clone)]
pub enum Event {
    CardCreated {
        card_id: Uuid,
        workspace_id: Uuid,
        list_id: Uuid,
        depth: u8,
    },
    FieldUpdated {
        card_id: Uuid,
        workspace_id: Uuid,
        slug: String,
        old: Value,
        new: Value,
        actor: Option<Uuid>,
        depth: u8,
    },
    StageUpdated {
        card_id: Uuid,
        workspace_id: Uuid,
        list_id: Uuid,
        from: Option<Uuid>,
        to: Uuid,
        actor: Option<Uuid>,
        depth: u8,
    },
    CommentCreated {
        card_id: Uuid,
        workspace_id: Uuid,
        activity_id: Uuid,
        actor: Option<Uuid>,
        mentions: Vec<Uuid>,
        depth: u8,
    },
    /// A smaller change automations react to: a comment edited or deleted, the issue deleted, a
    /// file attached or taken off. `kind` is the trigger's name; `detail` adds to its payload
    /// (`activityId`, the deleted comment's `content`, the `file`). `depth` is 0 for a person, more
    /// when a rule did it.
    CardChanged {
        card_id: Uuid,
        workspace_id: Uuid,
        kind: &'static str,
        detail: Value,
        actor: Option<Uuid>,
        depth: u8,
    },
}

pub type EventSender = mpsc::UnboundedSender<Event>;
pub type EventReceiver = mpsc::UnboundedReceiver<Event>;

pub fn channel() -> (EventSender, EventReceiver) {
    mpsc::unbounded_channel()
}

pub fn emit(state: &AppState, event: Event) {
    // The receiver only disappears on shutdown; losing an event then is fine.
    let _ = state.events.send(event);
}

/// How many events are handled at the same time. Handling can wait on the network (Slack, mail,
/// webhook steps of up to 10 s each), so one slow event must not hold up all the others.
const WORKERS: usize = 8;

pub async fn run_worker(state: AppState, mut rx: EventReceiver) {
    let slots = std::sync::Arc::new(tokio::sync::Semaphore::new(WORKERS));
    while let Some(event) = rx.recv().await {
        // The semaphore is fair, so events still start in the order they were emitted.
        let Ok(slot) = slots.clone().acquire_owned().await else {
            return;
        };
        let state = state.clone();
        tokio::spawn(async move {
            handle(&state, &event).await;
            drop(slot);
        });
    }
}

async fn handle(state: &AppState, event: &Event) {
    if let Err(e) = crate::services::notify::handle_event(state, event).await {
        tracing::warn!(error = %e, "notification handler failed");
    }
    if let Err(e) = crate::domain::automations::handle_event(state, event).await {
        tracing::warn!(error = %e, "automation handler failed");
    }
    if let Err(e) = crate::services::extensions::events::handle_event(state, event).await {
        tracing::warn!(error = %e, "app event handler failed");
    }
    if let Err(e) = crate::services::service_desk::handle_event(state, event).await {
        tracing::warn!(error = %e, "service desk handler failed");
    }
}
