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
use crate::automation::routines::{CrewRoutine, RoutineRun};
use crate::automation::scope::{Owner, Scope};
use crate::automation::service::{AutomationService, ServiceResult};
use crate::web::watch::WatchKind;
use crate::web::WsRelaySink;

/// The watch scope, next to `""` (the crew) and `"requests"`.
pub const ROUTINES_SCOPE: &str = "routines";
/// The least time between two deltas.
const COALESCE: Duration = Duration::from_millis(500);
/// How long after a delta could not be read it is tried again, when no change
/// comes before.
pub(crate) const LOOKUP_RETRY: Duration = Duration::from_secs(30);

/// `routine` as clients read it, a proposal signed with the name of the member
/// who made it.
#[must_use]
pub fn routine_view(
    service: &AutomationService,
    crew: &CrewState,
    routine: &Automation,
) -> Option<CrewRoutine> {
    let name = proposer(crew, routine).map(|m| m.name.as_str());
    let view = CrewRoutine::of(routine, name, service.engine().now_ms())?;
    Some(service.with_events(view, routine))
}

/// Who proposed `routine`, when a member did: its owner, or for a group the one
/// who suggested it there.
fn proposer<'a>(crew: &'a CrewState, routine: &Automation) -> Option<&'a CrewMember> {
    match Owner::of(&routine.project_id)? {
        Owner::Member(member) => crew.member(member.as_str()),
        Owner::Group(_) => {
            let chat = routine.suggested_in.as_ref()?.chat_id.as_deref()?;
            let placed = crew.place_chats.iter().find(|it| it.chat_id == chat);
            match placed {
                Some(placed) => crew.member(&placed.member_id),
                None => {
                    let mut members = crew.members.iter();
                    members.find(|member| member.chat_id.as_deref() == Some(chat))
                }
            }
        }
    }
}

/// Leaves out of `runs` what was said in a group that is gone or keeps to itself
/// now, whatever it did when the run ended.
pub fn without_private_words(crew: &CrewState, mut runs: Vec<RoutineRun>) -> Vec<RoutineRun> {
    for run in &mut runs {
        if let Owner::Group(id) = &run.owner {
            let is_open = crew.group(id).is_some_and(|group| !group.keeps_to_itself);
            run.summary = run.summary.take().filter(|_| is_open);
        }
    }
    runs
}

/// The routines of the groups, or of `group`: in the crew's order of the
/// groups, then by name. Those of groups that are gone are left out.
pub fn group_routines(
    service: &AutomationService,
    crew: &CrewState,
    group: Option<&str>,
) -> ServiceResult<Vec<CrewRoutine>> {
    let place = |owner: &Owner| match owner {
        Owner::Group(id) if group.is_none_or(|group| group == id) => {
            crew.groups.iter().position(|group| group.id == *id)
        }
        _ => None,
    };
    listed(service, crew, place)
}

/// The routines of `member`, or of everyone: in the crew's member order,
/// then by name. Routines of members who are not on the crew are left out.
pub fn routines(
    service: &AutomationService,
    crew: &CrewState,
    member: Option<&MemberId>,
) -> ServiceResult<Vec<CrewRoutine>> {
    let place = |owner: &Owner| match owner {
        Owner::Member(id) if member.is_none_or(|member| member == id) => {
            crew.members.iter().position(|m| m.id == id.as_str())
        }
        _ => None,
    };
    listed(service, crew, place)
}

/// The routines whose owner has a `place`, in that order and then by name.
fn listed(
    service: &AutomationService,
    crew: &CrewState,
    place: impl Fn(&Owner) -> Option<usize>,
) -> ServiceResult<Vec<CrewRoutine>> {
    let all = service.routines()?;
    let mut listed: Vec<(usize, CrewRoutine)> = all
        .iter()
        .filter_map(|routine| {
            let view = routine_view(service, crew, routine)?;
            Some((place(&view.owner)?, view))
        })
        .collect();
    listed.sort_by_cached_key(|(place, view)| (*place, view.name.to_lowercase()));
    Ok(listed.into_iter().map(|(_, view)| view).collect())
}

/// Deletes the routines, looks and ideas of members who were let go while no
/// automation service ran, or whose let-go crashed before it reached them, and
/// the routines of groups that are gone. Call before the engine starts, so none
/// of them fires. Only what was made before a proven let-go goes, and a group is
/// only gone when the crew's record names everybody: a leftover routine is
/// hidden and fails harmlessly, a deleted one is lost.
pub fn delete_orphans(service: &AutomationService, crew: &CrewStore) {
    let store = service.engine().store();
    let kept = store
        .list_crew_scopes()
        .and_then(|routines| Ok((routines, store.initiative_members()?)));
    let (routines, members) = match kept {
        Ok(kept) => kept,
        Err(error) => {
            log::warn!("[crew-routines] leftover routines could not be looked for: {error}");
            return;
        }
    };
    let state = crew.state();
    let groups: HashSet<Owner> = routines
        .iter()
        .filter_map(|routine| Owner::of(&routine.project_id))
        .filter(|owner| matches!(owner, Owner::Group(id) if state.group(id).is_none()))
        .collect();
    for group in groups.iter().filter(|_| crew.names_everybody()) {
        if let Err(error) = service.delete_routines_of(group, u64::MAX) {
            log::warn!("[crew-routines] leftover routines were not all deleted: {error}");
        }
    }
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

/// Deletes what a deleted group left before `group` is made with its id: a
/// client makes the id from the name, so a later group may have the same. Does
/// nothing for a group that is there, or while the crew's record may miss one.
pub fn before_group(service: &AutomationService, crew: &CrewStore, group: &str) {
    if crew.state().group(group).is_some() || !crew.names_everybody() {
        return;
    }
    if let Err(error) = service.delete_routines_of(&Owner::Group(group.to_string()), u64::MAX) {
        log::warn!("[crew-routines] leftover routines were not all deleted: {error}");
    }
}

/// The state and every delta of the `routines` scope. An empty list for an
/// error would say that there are none.
pub fn watch_value(service: &AutomationService, crew: &CrewState) -> ServiceResult<Value> {
    Ok(json!({
        "watchesPages": true,
        "routines": routines(service, crew, None)?,
        "groupRoutines": group_routines(service, crew, None)?,
    }))
}

/// Member names by id.
fn names_in(crew: &CrewState) -> HashMap<String, String> {
    let named = |m: &CrewMember| (m.id.clone(), m.name.clone());
    crew.members.iter().map(named).collect()
}

/// Whether a member who has or proposed routines is called something else in
/// `crew` than in `names`: a proposed routine is signed with that name. `names` becomes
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
        proposer(crew, routine).is_some_and(|member| renamed.contains(&member.id))
    };
    let owner = !renamed.is_empty() && service.routines()?.iter().any(owns);
    *names = now;
    Ok(owner)
}

/// Sends the routines and the initiative to their watchers after each change
/// of one, a burst of changes as one delta. Both also follow the crew: the
/// routines a new name of their member, the initiative who is on the crew and
/// who is paused, and the looks of a member who was paused stop. The answers
/// in the approval ledger make the initiative's rule offers. Returns when the
/// service is gone.
pub async fn forward_changes(
    mut changes: broadcast::Receiver<AutomationChanged>,
    service: std::sync::Weak<AutomationService>,
    relay: Arc<WsRelaySink>,
) {
    let (crew_changed, mut crew_changes) = mpsc::channel(1);
    let mut names = HashMap::new();
    if let Some(crew) = super::installed() {
        // One that waits already says it.
        let ledger_changed = crew_changed.clone();
        crew.on_change(move |_| {
            let _ = crew_changed.try_send(());
        });
        crew.requests.on_change(move |_| {
            let _ = ledger_changed.try_send(());
        });
        names = names_in(&crew.state());
    }
    let mut retry_at: Option<Instant> = None;
    // Whether the routines changed since the last delta of them.
    let mut unsent = false;
    let of_crew = |change: &AutomationChanged| Scope::is_crews(&change.project_id);
    loop {
        unsent |= tokio::select! {
            change = changes.recv() => match change {
                Ok(change) if !of_crew(&change) => continue,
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
                Ok(change) => unsent |= of_crew(&change),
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
        let sent = renamed_an_owner(&service, &state, &mut names).and_then(|renamed| {
            unsent |= renamed;
            if !unsent {
                return Ok(());
            }
            watches.try_publish(WatchKind::Crew, ROUTINES_SCOPE, || {
                watch_value(&service, &crew.state())
            })
        });
        unsent &= sent.is_err();
        // Sent each time, so it needs no mark of its own.
        let initiative = watches.try_publish(WatchKind::Crew, INITIATIVE_SCOPE, || {
            initiative::watch_value(&service, &crew)
        });
        retry_at = sent.and(initiative).err().map(|error| {
            log::warn!("[crew-routines] a change waits, it could not be read: {error}");
            Instant::now() + LOOKUP_RETRY
        });
    }
}
