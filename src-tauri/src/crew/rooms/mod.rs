//! Group conversations. A group has no agent of its own: it is a
//! [`CrewGroup`](crate::crew::CrewGroup), a transcript the host keeps
//! ([`store`]) and an engine that runs its turns ([`engine`]).
//!
//! A member answers in the chat it has for that group, with its role, memory,
//! apps and approval rules; what it said is copied into the transcript. Its
//! personal chat gets nothing of it and stays free meanwhile.
//! A turn is one piece of work by one member. Members hand work to each other
//! with the host MCP tool `crew_hand_off`, in a group and outside one.
//!
//! What a member did in other chats than its own one, its own chat is told with
//! its next turn there, each piece of work once ([`engine`], `elsewhere`).
//!
//! While a turn runs, those who watch its group read the answer as it is
//! written ([`live`]).
//!
//! Clients read and change it over `/ws` (`crew_group_messages`,
//! `crew_group_file`, `crew_group_send`, `crew_group_mark_read`,
//! `crew_message_take_back`, `crew_turn_stop`, `crew_turn_retry`, `crew_turn_continue`,
//! `crew_handoffs`; see `web::ws::crew_rooms`) and follow it on the `groups` and `group:<id>`
//! scopes of the `crew` watch ([`watch`]).

pub mod engine;
pub mod files;
mod live;
pub mod model;
pub mod sink;
pub mod steps;
pub mod store;
pub mod text;
pub mod watch;
pub(crate) mod who_first;

use std::path::Path;
use std::sync::{Arc, OnceLock};

pub use engine::{HandOffError, LookBack, LookBackError, RoomsEngine, Upload};
pub(crate) use sink::goes_on;
pub use sink::RoomsSink;

pub(crate) use engine::{
    asks_first, at_work_in, began_alone, cannot_tell_work, chat_turn_of, helper_works,
    installed_work_for, is_for_a_group, member_turn_of, news_for, open_work_asks_for, own_work_in,
    place_for, place_for_turn_in, reported_in, reports_to, shown_in, turn_asks_for, wakes_for,
    work_turn, AsksFor, News, Taken, WorkFor,
};

use crate::acp::AcpManager;
use crate::automation::service::AutomationService;
use crate::web::prompt_turn::TurnOrigin;
use crate::web::WsRelaySink;

static INSTALLED: OnceLock<Arc<RoomsEngine>> = OnceLock::new();

/// Opens the transcripts in `data_dir` for the installed crew. Their queue
/// waits for [`start_queue`]. `sink` is one of the sinks `acp` was made with. When the
/// store does not open the rest of Crew works without groups.
pub fn install(
    data_dir: &Path,
    acp: Arc<AcpManager>,
    relay: Arc<WsRelaySink>,
    sink: Arc<RoomsSink>,
) {
    let Some(crew) = super::installed() else {
        log::error!("[crew-rooms] no crew to open the groups of");
        return;
    };
    if INSTALLED.get().is_some() {
        log::warn!("[crew-rooms] already installed");
        return;
    }
    let store = match store::RoomStore::open(&data_dir.join(store::DB_FILE_NAME)) {
        Ok(store) => store,
        Err(error) => {
            log::error!("[crew-rooms] unavailable: {error}");
            return;
        }
    };
    let resolve = Box::new(super::post::host_agent);
    let engine = RoomsEngine::new(store, crew, acp, relay, sink, resolve);
    if INSTALLED.set(engine).is_err() {
        log::warn!("[crew-rooms] already installed");
    }
}

/// Installs the automation service, `None` when it did not open, then starts
/// on the queue of the installed transcripts. Both hosts start them here and
/// in this order: a member's chat reads its apps from that service when it
/// opens.
///
/// Without saved chat history a turn would end without its answer, so nothing
/// starts, what is queued stays, and messages are refused.
pub fn start_queue(automations: Option<Arc<AutomationService>>, runtime: &tokio::runtime::Handle) {
    if let Some(service) = automations {
        crate::automation::service::install(service);
    }
    let Some(engine) = installed() else {
        return;
    };
    if engine.can_read_replies() {
        engine.start_queue(runtime);
    } else {
        log::error!("[crew-rooms] the queue stays closed: this host saves no chat history");
    }
}

/// The host's group conversations, when their store opened.
#[must_use]
pub fn installed() -> Option<Arc<RoomsEngine>> {
    #[cfg(test)]
    if let Some(engine) = test_install::current() {
        return Some(engine);
    }
    INSTALLED.get().cloned()
}

/// The earlier turn that the turn `turn`, about to start in the member's chat
/// `chat`, goes on with.
pub(crate) fn goes_on_with(chat: &str, turn: &str, origin: TurnOrigin) -> Option<String> {
    let began = installed()?.sink.will_work_for(chat, turn, origin);
    (began != turn).then_some(began)
}

/// An installed engine for one test, seen only on the test's own thread. Use
/// a current-thread runtime.
#[cfg(test)]
pub(crate) mod test_install {
    use std::cell::RefCell;
    use std::sync::Arc;

    use super::RoomsEngine;

    thread_local! {
        static CURRENT: RefCell<Option<Arc<RoomsEngine>>> = const { RefCell::new(None) };
    }

    pub(super) fn current() -> Option<Arc<RoomsEngine>> {
        CURRENT.with(|current| current.borrow().clone())
    }

    /// Uninstalls when dropped.
    pub(crate) struct Installed;

    impl Drop for Installed {
        fn drop(&mut self) {
            CURRENT.with(|current| current.borrow_mut().take());
        }
    }

    pub(crate) fn install(engine: Arc<RoomsEngine>) -> Installed {
        CURRENT.with(|current| *current.borrow_mut() = Some(engine));
        Installed
    }
}
