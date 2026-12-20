//! Crew: the host-owned record of crew members and groups, with a home
//! folder per member (`<data dir>/crew/<member-id>/`, holding ROLE.md and
//! MEMORY.md).
//!
//! Clients read and change the record over `/ws` (`crew_list`,
//! `crew_member_upsert`, `crew_member_let_go`, `crew_group_upsert`,
//! `crew_group_delete`, `crew_set_paused`; see `web::ws::crew`). Every
//! change sends the new [`CrewView`] to each `crew` watcher.
//!
//! This module stores the record only: it starts no chats, injects no
//! roles and enforces no MCP server list.

pub mod home;
mod load;
pub mod model;
pub mod store;

use std::path::Path;
use std::sync::{Arc, OnceLock};

use serde_json::Value;

pub use model::{
    CrewError, CrewGroup, CrewMember, CrewState, Initiative, MemberBrain, MemberId, Notify,
    PendingMove,
};
pub use store::{CrewStore, CrewView};

use crate::web::watch::WatchKind;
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
/// delta carrying the whole view.
pub fn attach_watch(store: &CrewStore, relay: Arc<WsRelaySink>) {
    store.on_change(move |view| {
        relay
            .watches()
            .publish(WatchKind::Crew, "", || view_value(view));
    });
}

/// The host's Crew store, when the binary installed one.
#[must_use]
pub fn installed() -> Option<Arc<CrewStore>> {
    INSTALLED.get().cloned()
}

#[cfg(test)]
#[path = "watch_tests.rs"]
mod watch_tests;
