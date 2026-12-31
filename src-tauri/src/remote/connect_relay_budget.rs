//! Byte-budgeted queues between the relay socket and its channel tasks.
//!
//! Every queued frame carries a semaphore permit sized to its bytes, so the
//! bytes retained behind a stalled relay socket or a slow local socket are
//! bounded no matter how long a write waits.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{mpsc, OwnedSemaphorePermit, Semaphore};

/// Bytes queued towards the relay socket across all channels of a session.
pub(super) const RELAY_OUT_BUDGET_BYTES: usize = 8 * 1024 * 1024;
/// Bytes queued from the relay towards one local channel. The largest request
/// (`HTTP_INVOKE_MAX_REQUEST_BYTES`) takes 16/9 of its size after two base64 steps, and has to
/// fit beside what waits: a frame that doesn't closes the channel.
pub(super) const CHANNEL_IN_BUDGET_BYTES: usize = 4 * 1024 * 1024;
/// How long a producer waits for outbound budget before giving up its frame.
pub(super) const OUT_ENQUEUE_TIMEOUT: Duration = Duration::from_secs(10);

pub(super) struct Budgeted<T> {
    pub item: T,
    _permit: OwnedSemaphorePermit,
}

pub(super) type BudgetedRx = mpsc::UnboundedReceiver<Budgeted<String>>;

fn permits_for(len: usize, capacity: usize) -> u32 {
    u32::try_from(len.clamp(1, capacity)).unwrap_or(u32::MAX)
}

/// Producer side of the session-wide queue towards the relay socket. The
/// semaphore is FIFO, so one busy channel cannot starve the others.
#[derive(Clone)]
pub(super) struct RelayOutbox {
    tx: mpsc::UnboundedSender<Budgeted<String>>,
    budget: Arc<Semaphore>,
    capacity: usize,
    enqueue_timeout: Duration,
}

impl RelayOutbox {
    pub(super) fn new(capacity: usize, enqueue_timeout: Duration) -> (Self, BudgetedRx) {
        let (tx, rx) = mpsc::unbounded_channel();
        let outbox = Self {
            tx,
            budget: Arc::new(Semaphore::new(capacity)),
            capacity,
            enqueue_timeout,
        };
        (outbox, rx)
    }

    /// Waits for budget, then queues `json`. `false` means the session is gone
    /// or the budget stayed exhausted past the enqueue timeout; the caller
    /// closes its channel.
    pub(super) async fn send(&self, json: String) -> bool {
        let wanted = permits_for(json.len(), self.capacity);
        let acquire = Arc::clone(&self.budget).acquire_many_owned(wanted);
        let Ok(Ok(permit)) = tokio::time::timeout(self.enqueue_timeout, acquire).await else {
            return false;
        };
        self.tx
            .send(Budgeted {
                item: json,
                _permit: permit,
            })
            .is_ok()
    }
}

/// Queue from the relay towards one local channel task.
pub(super) struct ChannelInbox {
    tx: mpsc::UnboundedSender<Budgeted<String>>,
    budget: Arc<Semaphore>,
    capacity: usize,
}

impl ChannelInbox {
    pub(super) fn new(capacity: usize) -> (Self, BudgetedRx) {
        let (tx, rx) = mpsc::unbounded_channel();
        let inbox = Self {
            tx,
            budget: Arc::new(Semaphore::new(capacity)),
            capacity,
        };
        (inbox, rx)
    }

    /// Never waits, so one slow local socket cannot stall the relay reader.
    /// `false` means the channel ended or overran its budget; the caller drops
    /// the inbox, which closes that channel only.
    pub(super) fn try_push(&self, data: String) -> bool {
        let wanted = permits_for(data.len(), self.capacity);
        let Ok(permit) = Arc::clone(&self.budget).try_acquire_many_owned(wanted) else {
            return false;
        };
        self.tx
            .send(Budgeted {
                item: data,
                _permit: permit,
            })
            .is_ok()
    }
}

impl ChannelInbox {
    /// The channel task has ended and dropped its receiver.
    pub(super) fn is_closed(&self) -> bool {
        self.tx.is_closed()
    }
}

/// Drops inboxes whose channel task has ended. When the host closes a channel
/// itself (auth deadline, decrypt failure, local socket gone), the edge drops
/// it and no `ws_close` comes back, so without this the map would grow until
/// the relay session reconnects (#2844 review). Returns how many were dropped.
pub(super) fn prune_ended_channels(channels: &mut HashMap<String, ChannelInbox>) -> usize {
    let before = channels.len();
    channels.retain(|_, inbox| !inbox.is_closed());
    before - channels.len()
}
