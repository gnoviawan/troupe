//! Keeps a standalone server's Troupe Connect address up. Connect lists
//! `https://<managed hostname>` as a route of every linked host it provisioned,
//! so the address must serve whenever the server runs: from boot, after
//! cloudflared exits, and once the host is linked. Without this the tunnel
//! started only when an operator turned it on, and a restart left the listed
//! address answering 530.

use std::sync::{Arc, Weak};
use std::time::Duration;

use tracing::{info, warn};

use super::Listeners;

/// How often the keeper checks the address while it is up or not wanted.
pub(crate) const CHECK_EVERY: Duration = Duration::from_secs(15);

/// Spacing between failed starts, so a host with no network or no cloudflared
/// logs a few lines an hour instead of one every check.
const RETRY_SECS: &[u64] = &[15, 30, 60, 120, 300];

/// What one keeper pass did with the Troupe Connect address.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Pass {
    /// Not the configured tunnel (unlinked, not provisioned, End-to-end
    /// encrypted only, another address chosen), refused by administrator
    /// policy, or turned off by the operator this run.
    Idle,
    /// A live tunnel already serves the address.
    Live,
    /// cloudflared started and registered the address.
    Started(String),
    Failed(String),
}

pub(crate) fn retry_delay(failures: u32) -> Duration {
    let idx = (failures.max(1) as usize - 1).min(RETRY_SECS.len() - 1);
    Duration::from_secs(RETRY_SECS[idx])
}

/// Run the keeper until the listeners are dropped or the task is aborted.
pub(crate) fn spawn(listeners: &Arc<Listeners>, every: Duration) -> tokio::task::JoinHandle<()> {
    let listeners = Arc::downgrade(listeners);
    tokio::spawn(keep(listeners, every))
}

async fn keep(listeners: Weak<Listeners>, every: Duration) {
    let mut failures: u32 = 0;
    let mut was_live = false;
    loop {
        let Some(strong) = listeners.upgrade() else {
            return;
        };
        let pass = strong.keep_connect_tunnel().await;
        drop(strong);
        let wait = match pass {
            Pass::Idle => {
                was_live = false;
                failures = 0;
                every
            }
            Pass::Live => {
                was_live = true;
                failures = 0;
                every
            }
            Pass::Started(url) => {
                if was_live {
                    warn!(target: "termul::web::listeners", "cloudflared for the Troupe Connect address {url} exited; restarted it");
                } else {
                    info!(target: "termul::web::listeners", "Troupe Connect address {url} is up");
                }
                was_live = true;
                failures = 0;
                every
            }
            Pass::Failed(error) => {
                was_live = false;
                failures = failures.saturating_add(1);
                let delay = retry_delay(failures);
                warn!(
                    target: "termul::web::listeners",
                    "Troupe Connect address failed to start: {error}; retrying in {}s",
                    delay.as_secs()
                );
                delay
            }
        };
        tokio::time::sleep(wait).await;
    }
}

#[cfg(all(test, unix))]
#[path = "listeners_connect_tunnel_tests.rs"]
mod tests;
