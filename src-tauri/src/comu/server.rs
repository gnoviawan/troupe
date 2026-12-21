//! Computer Use on the Rune desktop's `troupe-server` (`--desktop`).
//!
//! Rune's desktop app runs the server as a child process in the user's
//! desktop session, so the server drives the desktop the way the Tauri app
//! does: the same [`DesktopComuHost`], the same consent tickets (shared with
//! the browser host through the permission rendezvous) and the same policy
//! store under the app data dir. A headless `troupe-server` never calls this
//! and keeps answering `capability_unavailable`.

use std::path::Path;
use std::sync::Arc;

use crate::acp::host_ticket::HostTickets;
use crate::acp::session_persistence::UNASSIGNED_PROJECT_ID;
use crate::acp::SessionPersistence;
use crate::web::WsRelaySink;

use super::host::{DesktopComuHost, ProjectResolver};
use super::policy::{self, ComuPolicyService};

/// Register the desktop Computer Use host. Same policy folder as the Tauri
/// app (`<app data dir>/comu-policy`), since `--desktop` runs on its data dir.
///
/// # Errors
/// The permission rendezvous is missing or the engine did not start.
pub fn install(
    state_dir: &Path,
    relay: &Arc<WsRelaySink>,
    persistence: &Arc<SessionPersistence>,
) -> Result<(), String> {
    let tickets = relay
        .rendezvous()
        .ok_or("the permission rendezvous is not attached")?
        .host_tickets_or_attach(|| Arc::new(HostTickets::for_relay(Arc::clone(relay))));
    let policy_service = Arc::new(ComuPolicyService::new(
        state_dir.join("comu-policy"),
        vec![relay.clone()],
    ));
    policy::install(Arc::clone(&policy_service));
    let host = DesktopComuHost::new(
        troupe_comu_engine::ComuEngineOptions::default(),
        vec![relay.clone()],
        tickets,
        policy_service,
        project_of(persistence),
    )?;
    super::set_comu_host(host);
    Ok(())
}

/// The session's project, as the Tauri app resolves it: a failed lookup is
/// the empty id, so no approval lands in the shared unassigned bucket.
fn project_of(persistence: &Arc<SessionPersistence>) -> ProjectResolver {
    let persistence = Arc::clone(persistence);
    Arc::new(move |session_id| match persistence.metadata(session_id) {
        Ok(meta) => meta
            .project_id
            .unwrap_or_else(|| UNASSIGNED_PROJECT_ID.to_string()),
        Err(_) => String::new(),
    })
}
