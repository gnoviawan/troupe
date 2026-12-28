//! What the engine does by itself for as long as it lives.

use std::sync::{Arc, Weak};

use tokio::sync::Notify;

use super::{watch, RoomsEngine, GROUPS_EVERY};

/// Sends the list of groups after each change, a burst of changes as one
/// delta, until the engine is gone.
pub(super) async fn keep_sending(engine: Weak<RoomsEngine>, due: Arc<Notify>) {
    loop {
        due.notified().await;
        let Some(engine) = engine.upgrade() else {
            return;
        };
        watch::send_groups(&engine.relay, &engine.crew, &engine.store);
        drop(engine);
        tokio::time::sleep(GROUPS_EVERY).await;
    }
}

/// Starts due turns until the engine is gone.
pub(super) async fn keep_starting(engine: Weak<RoomsEngine>, due: Arc<Notify>) {
    loop {
        let left_alone = match engine.upgrade() {
            Some(engine) => engine.start_due(),
            None => return,
        };
        match left_alone {
            Some(left_alone) => {
                tokio::select! {
                    () = due.notified() => {}
                    () = tokio::time::sleep(left_alone) => {}
                }
            }
            None => due.notified().await,
        }
    }
}
