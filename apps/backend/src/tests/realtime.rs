//! Live updates across backend instances (Postgres LISTEN/NOTIFY).

use std::{sync::Arc, time::Duration};

use sqlx::PgPool;
use uuid::Uuid;

use crate::services::hub::{relay, Hub};

async fn next(rx: &mut tokio::sync::broadcast::Receiver<String>) -> String {
    tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .expect("delivered in time")
        .expect("open channel")
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_message_reaches_readers_on_another_instance(db: PgPool) {
    let (a, b) = (Arc::new(Hub::default()), Arc::new(Hub::default()));
    let relays = [
        tokio::spawn(relay(a.clone(), db.clone())),
        tokio::spawn(relay(b.clone(), db.clone())),
    ];
    // Give both listeners time to subscribe.
    tokio::time::sleep(Duration::from_millis(500)).await;

    let channel = Uuid::new_v4();
    let mut on_a = a.subscribe(channel);
    let mut on_b = b.subscribe(channel);
    a.publish(channel, "small".into());
    assert_eq!(next(&mut on_b).await, "small");
    assert_eq!(next(&mut on_a).await, "small", "local readers too");

    // Larger than a NOTIFY payload may be: parked in the database and fetched by the others.
    let big = "x".repeat(20_000);
    b.publish(channel, big.clone());
    assert_eq!(next(&mut on_a).await, big);
    assert_eq!(next(&mut on_b).await, big);
    // The publisher does not get its own message a second time from the relay.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(on_a.try_recv().is_err() && on_b.try_recv().is_err());
    // Let go of the listeners' connections, so the test database can be dropped right away.
    for r in relays {
        r.abort();
    }
}
