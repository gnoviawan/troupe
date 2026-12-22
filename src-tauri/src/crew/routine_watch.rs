//! What Crew clients read about routines, and the `routines` scope of the
//! `crew` watch that keeps it current.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::sync::broadcast::{self, error::RecvError};

use super::model::{CrewState, MemberId};
use crate::automation::model::{Automation, AutomationChanged};
use crate::automation::routines::CrewRoutine;
use crate::automation::scope::Scope;
use crate::automation::service::{AutomationService, ServiceResult};
use crate::web::watch::WatchKind;
use crate::web::WsRelaySink;

/// The watch scope, next to `""` (the crew) and `"requests"`.
pub const ROUTINES_SCOPE: &str = "routines";
/// The least time between two deltas.
const COALESCE: Duration = Duration::from_millis(500);

/// `routine` as clients read it, signed with its member's name.
#[must_use]
pub fn routine_view(
    service: &AutomationService,
    crew: &CrewState,
    routine: &Automation,
) -> Option<CrewRoutine> {
    let member = Scope::member(&routine.project_id)?;
    let name = crew.member(member.as_str()).map(|m| m.name.as_str());
    CrewRoutine::of(routine, name, service.engine().now_ms())
}

/// The routines of `member`, or of everyone: in the crew's member order,
/// then by name. Routines of members who are not on the crew are left out.
pub fn routines(
    service: &AutomationService,
    crew: &CrewState,
    member: Option<&MemberId>,
) -> ServiceResult<Vec<CrewRoutine>> {
    let all = service.routines()?;
    let mut listed: Vec<(usize, CrewRoutine)> = all
        .iter()
        .filter_map(|routine| {
            let view = routine_view(service, crew, routine)?;
            let place = crew.members.iter().position(|m| m.id == view.member_id)?;
            Some((place, view))
        })
        .filter(|(_, view)| member.is_none_or(|m| m.as_str() == view.member_id))
        .collect();
    listed.sort_by_cached_key(|(place, view)| (*place, view.name.to_lowercase()));
    Ok(listed.into_iter().map(|(_, view)| view).collect())
}

/// The state and every delta of the `routines` scope.
#[must_use]
pub fn watch_value(service: &AutomationService, crew: &CrewState) -> Value {
    let routines = routines(service, crew, None).unwrap_or_else(|error| {
        log::warn!("[crew-routines] the watch could not read the routines: {error}");
        Vec::new()
    });
    json!({ "routines": routines })
}

/// Sends the routines to the watchers after each change of one, a burst of
/// changes as one delta. Returns when the service is gone.
pub async fn forward_changes(
    mut changes: broadcast::Receiver<AutomationChanged>,
    service: std::sync::Weak<AutomationService>,
    relay: Arc<WsRelaySink>,
) {
    loop {
        match changes.recv().await {
            Ok(change) if Scope::member(&change.project_id).is_none() => continue,
            // Dropped events may have been a routine's.
            Ok(_) | Err(RecvError::Lagged(_)) => {}
            Err(RecvError::Closed) => return,
        }
        // Everything that changes until the wait ends is in the state the
        // delta reads.
        tokio::time::sleep(COALESCE).await;
        while !matches!(
            changes.try_recv(),
            Err(broadcast::error::TryRecvError::Empty | broadcast::error::TryRecvError::Closed)
        ) {}
        let (Some(service), Some(crew)) = (service.upgrade(), super::installed()) else {
            return;
        };
        relay
            .watches()
            .publish(WatchKind::Crew, ROUTINES_SCOPE, || {
                watch_value(&service, &crew.state())
            });
    }
}
