//! What watchers read about groups: the `groups` scope of the `crew` watch
//! for the list, and one `group:<id>` scope per open group.

use serde_json::{json, Value};
use troupe_crew_words::talks::Talk;

use super::live::Live;
use super::model::{Entry, Turn, TurnState, DEFAULT_PAGE};
use super::store::{Page, RoomStore};
use crate::crew::long_talk::MESSAGES;
use crate::crew::model::{validate_slug, CrewGroup, CrewState};
use crate::crew::place::Place;
use crate::crew::routine_chat::summary_line;
use crate::crew::CrewStore;
use crate::web::watch::WatchKind;
use crate::web::WsRelaySink;

/// Every group's last message and how many members work in it.
pub const GROUPS_SCOPE: &str = "groups";
/// Starts the scope of one group's transcript.
const GROUP_PREFIX: &str = "group:";

/// The scope of the transcript of `group`.
#[must_use]
pub fn group_scope(group: &str) -> String {
    format!("{GROUP_PREFIX}{group}")
}

/// The group whose transcript `scope` names.
#[must_use]
pub fn scope_group(scope: &str) -> Option<&str> {
    scope
        .strip_prefix(GROUP_PREFIX)
        .filter(|id| validate_slug("group", id).is_ok())
}

/// Whether the talk in `group` is long since its newest topic: by the member whose
/// AI has the most in use, and by the messages of people when no AI there says it.
/// Until the logs were read nobody knows whether one does.
fn is_long(
    crew: &CrewStore,
    state: &CrewState,
    store: &RoomStore,
    group: &CrewGroup,
) -> rusqlite::Result<bool> {
    let place = Place::Group {
        id: group.id.clone(),
    };
    let mut is_told = !crew.long_talks().were_read();
    for member in group.members.iter().filter_map(|id| state.member(id)) {
        let Some(chat) = state.chat_in(member, &place) else {
            continue;
        };
        let size = crew.long_talks().size(chat);
        if !(size.is_told || size.is_long()) || !store.is_in_newest_topic(&group.id, chat)? {
            continue;
        }
        if size.is_long() {
            return Ok(true);
        }
        is_told = true;
    }
    Ok(!is_told && store.written_in_topic(&group.id)? >= MESSAGES)
}

/// The state and every delta of the `groups` scope. A group nobody wrote in
/// has `lastAt` 0 and no `last`. A `last` that a routine posted has `routine: true`,
/// so nobody reads it as the person's own words. `unread`, `readRev` and `saidRev` are how far
/// it was read, and are left out when that is not known. `isLong` is there when the
/// talk is long since its newest topic. `topic` is the message that began this
/// one, and is left out before the first. `routineEnded` is the run
/// that ended last ([`routine_ended`]). `handoffsRev` changes
/// when a hand-off is stored or ends. `unseen` are the talks with words from the
/// messenger that nobody looked at in Troupe, each with the ids of these
/// messages; a client names the talk and its `rev` in `crew_talk_seen` once each
/// of them was on a person's screen.
#[must_use]
pub fn groups_value(crew: &CrewStore, store: &RoomStore) -> Value {
    let state = crew.state();
    let groups: Vec<Value> = state
        .groups
        .iter()
        .map(|group| {
            let summary = store.summary(&group.id).unwrap_or_else(|error| {
                log::warn!("[crew-rooms] group {} could not be read: {error}", group.id);
                Default::default()
            });
            let mut value = json!({
                "groupId": group.id,
                "running": summary.running,
                "lastAt": summary.last.as_ref().map_or(0, |last| last.at),
            });
            if let Some(last) = summary.last {
                // The answer to a routine is by the member, and not marked.
                let is_routines = last.by_routine && last.member.is_none();
                value["last"] = json!({
                    "memberId": last.member.map(|by| by.id),
                    "line": summary_line(&last.text).unwrap_or_default(),
                });
                if is_routines {
                    value["last"]["routine"] = json!(true);
                }
            }
            if let Some(ended) = routine_ended(store, group) {
                value["routineEnded"] = ended;
            }
            match is_long(crew, &state, store, group) {
                Ok(true) => value["isLong"] = json!(true),
                Ok(false) => {}
                Err(error) => {
                    log::warn!(
                        "[crew-rooms] whether the talk in {} is long is not known: {error}",
                        group.id
                    );
                }
            }
            match store.newest_topic(&group.id) {
                Ok(Some(message)) => value["topic"] = json!(message),
                Ok(None) => {}
                Err(error) => {
                    log::warn!(
                        "[crew-rooms] the topic of {} is not known: {error}",
                        group.id
                    );
                }
            }
            match store.read_mark(&group.id) {
                Ok(mark) => {
                    value["unread"] = json!(mark.is_unread());
                    value["readRev"] = json!(mark.read_rev);
                    value["saidRev"] = json!(mark.said_rev);
                }
                Err(error) => {
                    log::warn!(
                        "[crew-rooms] how far {} was read is not known: {error}",
                        group.id
                    );
                }
            }
            value
        })
        .collect();
    let hand_offs = store.hand_offs_rev().unwrap_or_else(|error| {
        log::warn!("[crew-rooms] the hand-offs could not be read: {error}");
        0
    });
    let mut value = json!({ "groups": groups, "handoffsRev": hand_offs });
    let is_shown = |talk: &Talk, chat: &str| match talk {
        Talk::Member(member) => crew.shows_chat(member, chat),
        Talk::Group(_) => true,
    };
    match store.unseen(is_shown) {
        Ok(unseen) => value["unseen"] = json!(unseen),
        Err(error) => log::warn!("[crew-rooms] unseen words could not be read: {error}"),
    }
    value
}

/// The run of a routine in `group` that ended last, for the notice of the app. A
/// group that keeps to itself tells nobody outside of it.
fn routine_ended(store: &RoomStore, group: &CrewGroup) -> Option<Value> {
    if group.keeps_to_itself {
        return None;
    }
    let turn = store.last_run(&group.id).unwrap_or_else(|error| {
        log::warn!(
            "[crew-rooms] the last run in {} is not known: {error}",
            group.id
        );
        None
    })?;
    let by = turn.routine?;
    let mut ended = json!({
        "runId": by.run_id,
        "id": by.id,
        "name": by.name,
        "at": turn.finished_at,
        "how": turn.state,
    });
    if turn.state == TurnState::Failed {
        ended["reason"] = json!(turn.reason);
    }
    if let Some(times) = turn.times {
        ended["times"] = json!(times);
    }
    Some(ended)
}

/// The newest entries of a `group:<id>` scope, and that this host takes a
/// message back, takes files, a new topic and who wrote the words. The scope's state has the words of
/// the running turns too ([`RoomsEngine::group_state`](super::RoomsEngine::group_state)).
#[must_use]
pub fn group_value(store: &RoomStore, group: &str) -> Value {
    let page = store
        .page(group, None, DEFAULT_PAGE)
        .unwrap_or_else(|error| {
            log::warn!("[crew-rooms] group {group} could not be read: {error}");
            Page {
                entries: Vec::new(),
                has_more: false,
                older_turns: Vec::new(),
            }
        });
    json!({
        "groupId": group,
        "entries": page.entries,
        "hasMore": page.has_more,
        "olderTurns": page.older_turns,
        "canTakeBack": true,
        "takesNewTopic": true,
        "takesWrittenBy": true,
        "takesFiles": true,
    })
}

/// The message `id` left `group` with its `turns`. `entries` has the turns as
/// ended, for a client that does not know `removed`.
pub(super) fn send_removed(relay: &WsRelaySink, group: &str, id: &str, turns: Vec<Turn>) {
    relay
        .watches()
        .publish(WatchKind::Crew, &group_scope(group), || {
            let removed: Vec<&str> = std::iter::once(id)
                .chain(turns.iter().map(|turn| turn.id.as_str()))
                .collect();
            let removed = json!(removed);
            let entries: Vec<Entry> = turns
                .into_iter()
                .map(|turn| Entry::Turn(Box::new(turn)))
                .collect();
            json!({ "groupId": group, "entries": entries, "removed": removed })
        });
}

/// Sends the entries `ids` of `group` as they are now. The rows are read as
/// the delta goes out, so a later delta never carries an older row.
pub(super) fn send_entries(relay: &WsRelaySink, store: &RoomStore, group: &str, ids: &[String]) {
    relay
        .watches()
        .publish(WatchKind::Crew, &group_scope(group), || {
            let entries: Vec<Entry> = store.entries(ids).unwrap_or_else(|error| {
                log::warn!("[crew-rooms] a change in {group} was not sent: {error}");
                Vec::new()
            });
            json!({ "groupId": group, "entries": entries })
        });
}

/// Sends what the running turns of `group` said since the last time. `entries`
/// is there for a client that does not know `live`.
pub(super) fn send_live(relay: &WsRelaySink, live: &Live, group: &str) {
    relay.watches().publish(
        WatchKind::Crew,
        &group_scope(group),
        || json!({ "groupId": group, "entries": [], "live": live.take_news(group) }),
    );
}

pub(super) fn send_groups(relay: &WsRelaySink, crew: &CrewStore, store: &RoomStore) {
    relay
        .watches()
        .publish(WatchKind::Crew, GROUPS_SCOPE, || groups_value(crew, store));
}

/// The last delta of a group that was deleted; the subscriptions end.
pub(super) fn send_deleted(relay: &WsRelaySink, group: &str) {
    relay.watches().end(
        WatchKind::Crew,
        &group_scope(group),
        &json!({ "groupId": group, "entries": [], "deleted": true }),
    );
}
