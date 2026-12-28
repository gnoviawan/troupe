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
//! Each member has one home chat, opened in its home folder ([`chat`]).
//! Every turn of that chat carries the member's role, and host-started
//! turns wait while the member or the crew is paused ([`turns`]). A
//! stopped crew chat reopens in its member's home, or in the parked folder
//! of a member who was let go ([`reopen`]). Chat lists keep a member's chat
//! apart from quick chats ([`listing`]). The member's MCP server list is
//! resolved on launch and saved on its chat for host reopens.
//!
//! A member's routines are automations in its scope
//! (`crate::automation::routines`); [`routine_chat`] starts their turns
//! and [`routine_watch`] sends their state to watchers. What members suggest
//! by themselves is in [`initiative`].
//!
//! A group has a conversation but no agent: [`rooms`] keeps its transcript
//! and has its members answer in their own home chats.

mod act;
pub mod approvals;
pub mod asking;
mod cannot_ask;
mod chat_modes;
pub(crate) mod session_asking;
pub mod follow_up;
pub mod requests;
pub mod chat;
pub mod draft;
mod harmless;
pub mod host_tools;
mod secrets;
mod tool_name;
pub mod home;
pub mod listing;
pub mod initiative;
mod let_go;
mod load;
pub mod model;
pub mod memory;
pub mod offers;
pub mod post;
pub mod reopen;
pub mod rooms;
pub mod routine_chat;
pub mod routine_watch;
pub mod rule_uses;
pub mod store;
pub mod turns;

use std::path::Path;
use std::sync::{Arc, OnceLock};

use serde_json::Value;

pub use model::{
    CrewError, CrewGroup, CrewGroupEdit, CrewMember, CrewState, Initiative, MemberBrain, MemberId, Notify,
    PendingMove, RetainedChat,
};
pub use reopen::{reopen_cwd, reopen_home, CrewReopen};
pub use store::{CrewStore, CrewView};
pub(crate) use tool_name::word_parts;
pub use turns::PausedTurn;

use crate::web::watch::{publish_chat_history, WatchKind};
use crate::web::WsRelaySink;

static INSTALLED: OnceLock<Arc<CrewStore>> = OnceLock::new();

/// The JSON a `crew` watch frame and a `/ws` reply carry.
#[must_use]
pub fn view_value(view: &CrewView) -> Value {
    serde_json::to_value(view).unwrap_or(Value::Null)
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
/// delta carrying the whole view. A let-go also tells the `chat_history`
/// watchers: the member's chat is listed differently from then on (see
/// [`listing`]).
pub fn attach_watch(store: &CrewStore, relay: Arc<WsRelaySink>) {
    let request_relay = Arc::clone(&relay);
    store.requests.on_change(move |requests| {
        request_relay.watches().publish(WatchKind::Crew, "requests", || requests.clone());
    });
    let listed = parking_lot::Mutex::new(listing::let_go_chats(&store.view()));
    store.on_change(move |view| {
        relay
            .watches()
            .publish(WatchKind::Crew, "", || view_value(view));
        let now = listing::let_go_chats(view);
        let before = std::mem::replace(&mut *listed.lock(), now.clone());
        let let_go: Vec<&str> = now.difference(&before).map(String::as_str).collect();
        if !let_go.is_empty() {
            log::info!(
                "[crew] {} let-go chat(s) moved to the quick chats",
                let_go.len()
            );
            publish_chat_history(&relay, &let_go);
        }
    });
}

/// The host's Crew store, when the binary installed one.
#[must_use]
pub fn installed() -> Option<Arc<CrewStore>> {
    INSTALLED.get().cloned()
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
/// of members and groups.
#[cfg(test)]
pub(crate) fn installed_for_test() -> Arc<CrewStore> {
    Arc::clone(INSTALLED.get_or_init(|| {
        let dir = tempfile::tempdir().expect("a crew test folder").keep();
        let mut store = CrewStore::open(&dir);
        store.max_members = usize::MAX;
        store.max_groups = usize::MAX;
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
#[path = "reopen_order_tests.rs"]
mod reopen_order_tests;
#[cfg(test)]
#[path = "watch_tests.rs"]
mod watch_tests;
