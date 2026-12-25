//! What Crew clients read about routines, the `routines` scope of the `crew`
//! watch that keeps it current, and what sends that and the `initiative` scope.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::sync::broadcast::{
    self,
    error::{RecvError, TryRecvError},
};
use tokio::sync::mpsc;
use tokio::time::Instant;

use super::initiative::{self, INITIATIVE_SCOPE};
use super::model::{CrewMember, CrewState, MemberId};
use super::store::CrewStore;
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
/// How long after the routines could not be read it is tried again, when no
/// change comes before.
pub(crate) const LOOKUP_RETRY: Duration = Duration::from_secs(30);

/// `routine` as clients read it, signed with its member's name.
#[must_use]
pub fn routine_view(
    service: &AutomationService,
    crew: &CrewState,
    routine: &Automation,
) -> Option<CrewRoutine> {
    let member = Scope::member(&routine.project_id)?;
    let name = crew.member(member.as_str()).map(|m| m.name.as_str());
    let view = CrewRoutine::of(routine, name, service.engine().now_ms())?;
    Some(service.with_events(view, routine))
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

/// Deletes the routines, looks and ideas of members who were let go while no
/// automation service ran, or whose let-go crashed before it reached them.
/// Call before the engine starts, so none of them fires. Only what was made
/// before a proven let-go goes: a leftover routine is hidden and fails
/// harmlessly, a deleted one is lost.
pub fn delete_orphans(service: &AutomationService, crew: &CrewStore) {
    let store = service.engine().store();
    let kept = store
        .list_member_scopes()
        .and_then(|routines| Ok((routines, store.initiative_members()?)));
    let (routines, members) = match kept {
        Ok(kept) => kept,
        Err(error) => {
            log::warn!("[crew-routines] leftover routines could not be looked for: {error}");
            return;
        }
    };
    let owners: HashSet<MemberId> = routines
        .iter()
        .filter_map(|routine| Scope::member(&routine.project_id))
        .chain(members)
        .collect();
    for member in &owners {
        let Some(let_go_at) = crew.let_go_at(member) else {
            continue;
        };
        if let Err(error) = service.delete_member_routines(member, let_go_at) {
            log::warn!("[crew-routines] leftover routines were not all deleted: {error}");
        }
    }
}

/// The state of the `routines` scope; its deltas have the same shape. `None`
/// when the routines cannot be read now: an empty list would say there are none.
#[must_use]
pub fn watch_value(service: &AutomationService, crew: &CrewState) -> Option<Value> {
    match routines(service, crew, None) {
        Ok(routines) => Some(json!({ "routines": routines })),
        Err(error) => {
            log::warn!("[crew-routines] the watch could not read the routines: {error}");
            None
        }
    }
}

/// Member names by id.
fn names_in(crew: &CrewState) -> HashMap<String, String> {
    let named = |m: &CrewMember| (m.id.clone(), m.name.clone());
    crew.members.iter().map(named).collect()
}

/// Whether a member who has routines is called something else in `crew` than
/// in `names`: a proposed routine is signed with that name. `names` becomes
/// that of `crew`, unless the routines could not be read: then the next call
/// still sees the new name.
fn renamed_an_owner(
    service: &AutomationService,
    crew: &CrewState,
    names: &mut HashMap<String, String>,
) -> ServiceResult<bool> {
    let now = names_in(crew);
    let renamed: HashSet<String> = now
        .iter()
        .filter(|(id, name)| names.get(*id).is_some_and(|old| old != *name))
        .map(|(id, _)| id.clone())
        .collect();
    let owns = |routine: &Automation| {
        Scope::member(&routine.project_id).is_some_and(|m| renamed.contains(&m.to_string()))
    };
    let owner = !renamed.is_empty() && service.routines()?.iter().any(owns);
    *names = now;
    Ok(owner)
}

/// Sends the routines and the initiative to their watchers after each change
/// of one, a burst of changes as one delta. Both also follow the crew: the
/// routines a new name of their member, the initiative who is on the crew and
/// who is paused, and the looks of a member who was paused stop. Returns when
/// the service is gone.
pub async fn forward_changes(
    mut changes: broadcast::Receiver<AutomationChanged>,
    service: std::sync::Weak<AutomationService>,
    relay: Arc<WsRelaySink>,
) {
    let (crew_changed, mut crew_changes) = mpsc::channel(1);
    let mut names = HashMap::new();
    if let Some(crew) = super::installed() {
        // One that waits already says it.
        crew.on_change(move |_| {
            let _ = crew_changed.try_send(());
        });
        names = names_in(&crew.state());
    }
    let mut retry_at: Option<Instant> = None;
    // Whether the routines changed since the last delta of them.
    let mut unsent = false;
    let of_member = |change: &AutomationChanged| Scope::member(&change.project_id).is_some();
    loop {
        unsent |= tokio::select! {
            change = changes.recv() => match change {
                Ok(change) if !of_member(&change) => continue,
                // Dropped events may have been a routine's.
                Ok(_) | Err(RecvError::Lagged(_)) => true,
                Err(RecvError::Closed) => return,
            },
            Some(()) = crew_changes.recv() => false,
            () = tokio::time::sleep_until(retry_at.unwrap_or_else(Instant::now)),
                if retry_at.is_some() => false,
        };
        // Everything that changes until the wait ends is in the state the
        // delta reads.
        tokio::time::sleep(COALESCE).await;
        while crew_changes.try_recv().is_ok() {}
        loop {
            match changes.try_recv() {
                Ok(change) => unsent |= of_member(&change),
                Err(TryRecvError::Lagged(_)) => unsent = true,
                Err(TryRecvError::Empty | TryRecvError::Closed) => break,
            }
        }
        let (Some(service), Some(crew)) = (service.upgrade(), super::installed()) else {
            return;
        };
        let state = crew.state();
        initiative::stop_paused(&service, &state);
        let watches = relay.watches();
        let changed = renamed_an_owner(&service, &state, &mut names).and_then(|renamed| {
            unsent |= renamed;
            // Whoever subscribes later reads them then.
            if !unsent || watches.subscriber_count(WatchKind::Crew, ROUTINES_SCOPE) == 0 {
                return Ok(None);
            }
            routines(&service, &crew.state(), None).map(Some)
        });
        retry_at = match changed {
            Ok(changed) => {
                unsent = false;
                if let Some(routines) = changed {
                    watches.publish(
                        WatchKind::Crew,
                        ROUTINES_SCOPE,
                        || json!({ "routines": routines }),
                    );
                }
                None
            }
            Err(error) => {
                log::warn!("[crew-routines] a change waits, the routines are unread: {error}");
                Some(Instant::now() + LOOKUP_RETRY)
            }
        };
        watches.publish(WatchKind::Crew, INITIATIVE_SCOPE, || {
            initiative::watch_value(&service, &crew.state())
        });
    }
}
