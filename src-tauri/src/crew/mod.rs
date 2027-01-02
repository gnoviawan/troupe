//! Crew: the host-owned record of crew members and groups, with a home
//! folder per member (`<data dir>/crew/<member-id>/`, holding ROLE.md and
//! MEMORY.md).
//!
//! Clients read and change the record over `/ws` (`crew_list`,
//! `crew_member_upsert`, `crew_member_let_go`, `crew_group_upsert`,
//! `crew_group_delete`, `crew_set_paused`, `crew_member_open_chat`; see
//! `web::ws::crew`). Every change sends the new [`CrewView`] to each `crew`
//! watcher.
//!
//! Each member has a personal chat, opened in its home folder ([`chat`]), and
//! may have more, each for one [`place`] such as a group. [`seats`] answers
//! whose chat a chat is and what for, and [`open_agents`] how many of those
//! others may have an agent at a time.
//! Every session of such a chat is told the member's role and notes, and again
//! when they change ([`told`]). Host-started turns wait while the member or the
//! crew is paused ([`turns`]). A
//! stopped crew chat reopens in its member's home, or in the parked folder
//! of a member who was let go ([`reopen`]). Chat lists keep a member's chats
//! apart from quick chats ([`listing`]). A member may also be given
//! [`folders`] of the user to work in, and everybody knows the [`projects`] that
//! the user picked. The member's MCP server list is
//! resolved on launch and saved on its chats for host reopens. What is
//! changed for the member reaches each open chat before its next turn
//! ([`picks`]). What a member wrote into its notes while it worked is told and
//! can be undone ([`remembered`]), and so are the files it made ([`made`]). Its
//! own picture, when it has one, is in [`pictures`]. How a member does a kind of work is in its
//! [`skills`]. Whom a member suggests to hire waits in [`teams`].
//!
//! A member's routines are automations in its scope
//! (`crate::automation::routines`); [`routine_chat`] starts their turns
//! and [`routine_watch`] sends their state to watchers. What members suggest
//! by themselves is in [`initiative`].
//!
//! A group has a conversation but no agent: [`rooms`] keeps its transcript
//! and has its members answer in their own home chats.

mod act;
mod addresses;
pub mod another_ai;
pub mod approvals;
pub mod asking;
mod cannot_ask;
mod chat_modes;
pub(crate) mod circles;
pub(crate) mod check;
pub(crate) mod session_asking;
pub mod follow_up;
pub mod requests;
pub mod chat;
pub mod draft;
mod failed_opens;
pub mod folders;
mod for_group;
pub(crate) mod from_phone;
mod given;
mod gone;
mod group_routine;
mod harmless;
pub mod host_tools;
mod tool_name;
pub mod home;
pub mod listing;
pub(crate) mod made;
pub(crate) mod in_push;
pub mod initiative;
mod let_go;
mod load;
pub(crate) mod long_talk;
pub mod model;
pub mod memory;
pub(crate) mod messenger;
pub mod offers;
mod open_agents;
pub(crate) mod picks;
pub mod pictures;
pub mod place;
pub mod post;
mod private;
pub mod projects;
pub mod remembered;
pub mod reopen;
pub mod rooms;
pub mod routine_chat;
pub mod routine_watch;
pub mod rule_uses;
mod seats;
pub mod skills;
pub mod store;
pub mod teams;
pub(crate) mod told;
pub mod tidy;
pub mod turns;
mod view;
pub(crate) mod waiting;

use std::path::Path;
use std::sync::{Arc, OnceLock};

use serde_json::{json, Value};
use troupe_crew_words::secrets;
use troupe_protocol::ws::CrewRetainedChat;

pub use check::read_saved_talks;
pub use made::look_after_a_cut;
pub use model::{
    Answers, CrewError, CrewGroup, CrewGroupEdit, CrewMember, CrewMemberEdit, CrewState, Initiative, MemberBrain, MemberId,
    Notify, PendingMove, RetainedChat,
};
pub(crate) use open_agents::{
    edit_goes_first, is_for_places, room_to_reopen, IDLE_WINDOW as PLACE_IDLE_WINDOW,
};
pub use reopen::{reopen_cwd, reopen_home, CrewReopen};
pub(crate) use seats::is_over;
pub use seats::{
    is_place_chat, may_read, place_title, NOT_THE_PERSONAL_CHAT, NOT_YOURS_TO_READ,
    ONLY_THE_HOST_DELETES, ONLY_THE_HOST_WRITES,
};
pub use store::CrewStore;
pub(crate) use tool_name::word_parts;
pub use turns::{EndedChat, NotAdmitted, PausedTurn};
pub use view::CrewView;

use crate::web::watch::{publish_chat_history, WatchKind};
use crate::web::WsRelaySink;

static INSTALLED: OnceLock<Arc<CrewStore>> = OnceLock::new();

/// The JSON a `crew` watch frame and a `/ws` reply carry. Clients get the
/// chats of a member on that member, not as the record keeps them.
#[must_use]
pub fn view_value(view: &CrewView) -> Value {
    let mut value = serde_json::to_value(view).unwrap_or(Value::Null);
    let Some(fields) = value.as_object_mut() else {
        return value;
    };
    fields.remove("placeChats");
    fields.remove("privateWork");
    // `crew_member_open_chat` takes another AI.
    fields.insert("takesAnotherAi".to_string(), Value::Bool(true));
    // Its `goOn` takes `newTopic`.
    fields.insert("takesNewTopic".to_string(), Value::Bool(true));
    // `crew_folder_add` and `crew_folder_remove` are known.
    fields.insert("takesFolders".to_string(), Value::Bool(true));
    // `crew_picture_add` and `crew_picture_get` are known.
    fields.insert("takesPictures".to_string(), Value::Bool(true));
    // `crew_projects_set` is known.
    fields.insert("takesProjects".to_string(), Value::Bool(true));
    // `crew_team_answer` is known, and the `teams` scope.
    fields.insert("takesTeams".to_string(), Value::Bool(true));
    let members = fields.get_mut("members").and_then(Value::as_array_mut);
    for (member, of) in members.into_iter().flatten().zip(&view.state.members) {
        let mut chats = view.state.chats_of(of);
        for chat in &mut chats {
            chat.is_long = view.long.contains(&chat.chat_id);
        }
        member["chats"] = json!(chats);
    }
    if fields.remove("retainedChats").is_some() {
        let kept = view.state.retained_chats.iter().filter(|kept| !kept.gone);
        let kept: Vec<CrewRetainedChat> = kept.map(retained_on_the_wire).collect();
        if !kept.is_empty() {
            fields.insert("retainedChats".to_string(), json!(kept));
        }
    }
    value
}

fn retained_on_the_wire(kept: &RetainedChat) -> CrewRetainedChat {
    let parked = || {
        let id = MemberId::parse(&kept.member_id).ok()?;
        home::let_go_stamp(&id, kept.home.as_deref()?)
    };
    CrewRetainedChat {
        chat_id: kept.chat_id.clone(),
        member_id: kept.member_id.clone(),
        home: kept.home.clone(),
        place: Some(kept.place.clone()),
        name: kept.name.clone(),
        avatar: kept.avatar.clone(),
        picture: kept.picture.clone(),
        left_at: kept.left_at.or_else(parked),
    }
}

/// Open the host's Crew store in `data_dir`, wire every change to the
/// `crew` watch of `relay`, and install it. The first call wins.
pub fn install(data_dir: &Path, relay: Arc<WsRelaySink>) -> Arc<CrewStore> {
    if let Some(store) = INSTALLED.get() {
        log::warn!("[crew] a store was already installed");
        return Arc::clone(store);
    }
    let store = Arc::new(CrewStore::open(data_dir));
    attach_watch(&store, relay);
    if INSTALLED.set(Arc::clone(&store)).is_err() {
        log::warn!("[crew] a store was already installed");
    }
    store
}

/// Send each change of `store` to every `crew` watcher of `relay`, as one
/// delta carrying the whole view. The `chat_history` watchers hear of a chat
/// that is listed differently from then on: that of a member who was let go,
/// and one that is for a place (see [`listing`]).
pub fn attach_watch(store: &CrewStore, relay: Arc<WsRelaySink>) {
    let request_relay = Arc::clone(&relay);
    store.requests.on_change(move |requests| {
        request_relay.watches().publish(WatchKind::Crew, "requests", || requests.clone());
    });
    let remembered_relay = Arc::clone(&relay);
    store.remembered.on_change(move |delta| {
        let watches = remembered_relay.watches();
        watches.publish(WatchKind::Crew, remembered::REMEMBERED_SCOPE, || {
            delta.clone()
        });
    });
    let made_relay = Arc::clone(&relay);
    store.made.on_change(move |delta| {
        let watches = made_relay.watches();
        watches.publish(WatchKind::Crew, made::MADE_SCOPE, || json!(delta));
    });
    let skills_relay = Arc::clone(&relay);
    store.skills.on_change(move |all| {
        let watches = skills_relay.watches();
        watches.publish(WatchKind::Crew, skills::SKILLS_SCOPE, || all.clone());
    });
    let teams_relay = Arc::clone(&relay);
    store.teams.on_change(move |all| {
        let watches = teams_relay.watches();
        watches.publish(WatchKind::Crew, teams::TEAMS_SCOPE, || all.clone());
    });
    let listed = parking_lot::Mutex::new(listing::listed_otherwise(&store.view()));
    store.on_change(move |view| {
        relay
            .watches()
            .publish(WatchKind::Crew, "", || view_value(view));
        let now = listing::listed_otherwise(view);
        let before = std::mem::replace(&mut *listed.lock(), now.clone());
        let moved: Vec<&str> = now.difference(&before).map(String::as_str).collect();
        if !moved.is_empty() {
            log::info!(
                "[crew] {} chat(s) are listed otherwise from now on",
                moved.len()
            );
            publish_chat_history(&relay, &moved);
        }
    });
}

/// The host's Crew store, when the binary installed one.
#[must_use]
pub fn installed() -> Option<Arc<CrewStore>> {
    INSTALLED.get().cloned()
}

/// Whether the host made the folder `path` as the home of a member.
#[must_use]
pub fn is_home(path: &Path) -> bool {
    installed().is_some_and(|store| store.homes().is_home(path))
}

/// A member with only the required fields, for tests.
#[cfg(test)]
pub(crate) fn test_member(id: &str) -> CrewMember {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "name": format!("Member {id}"),
        "brain": { "agentId": "claude-acp" },
    }))
    .expect("a member with only the required fields parses")
}

/// The process-wide store for tests that go through [`installed`], in a
/// folder kept for the life of the test binary. Tests sharing it use
/// their own member and chat ids and leave them there, so it has no limit
/// of members, groups and open agents.
#[cfg(test)]
pub(crate) fn installed_for_test() -> Arc<CrewStore> {
    Arc::clone(INSTALLED.get_or_init(|| {
        let dir = tempfile::tempdir().expect("a crew test folder").keep();
        let mut store = CrewStore::open(&dir);
        store.max_members = usize::MAX;
        store.max_groups = usize::MAX;
        store.open_agents.limit = usize::MAX;
        Arc::new(store)
    }))
}

#[cfg(test)]
#[path = "ask_rules_tests.rs"]
mod ask_rules_tests;
#[cfg(test)]
#[path = "ask_options_tests.rs"]
mod ask_options_tests;
#[cfg(test)]
#[path = "request_words_tests.rs"]
mod request_words_tests;
#[cfg(test)]
#[path = "reopen_order_tests.rs"]
mod reopen_order_tests;
#[cfg(test)]
#[path = "watch_tests.rs"]
mod watch_tests;
