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
//! A member can go on with a job round after round until it is done ([`works`]).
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
mod pass;
pub mod sink;
pub mod steps;
pub mod store;
pub mod text;
pub mod watch;
pub(crate) mod who_first;
pub mod works;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

pub(super) use engine::routine::{NotPosted, Stops};
pub use engine::{
    Answered, HandOffError, LookBack, LookBackError, Quote, Received, RoomsEngine, UntilDone,
    UntilDoneError, UntilDonePart, Upload,
};
pub(crate) use sink::goes_on;
pub use sink::RoomsSink;

pub(crate) use engine::{
    asks_first, at_work_in, began_alone, began_on_phone, cannot_tell_work, chat_turn_of,
    goes_on_with, has_job_that_goes_on, helper_works, installed_work_for, is_for_a_group, job_in,
    left_something_in, may_be_alone, may_be_unseen, member_turn_of, must_ask, news_for,
    news_of_cut_off, open_work_asks_for, own_work_in, place_for, place_for_turn_in, reported_in,
    reports_to, shown_in, stopped_in_chat, tells_later, turn_asks_for, turn_begins, unseen_in,
    unseen_without_a_turn, wakes_for, will_not_resume, work_turn, AsksFor, InGroup, Limit, News,
    Own, PhoneEnd, RoutineEnd, Said, Starting, Taken, ToGroup, Unseen, WhyNot, WorkFor,
};

use crate::acp::AcpManager;
use crate::automation::service::AutomationService;
use crate::web::WsRelaySink;

static INSTALLED: OnceLock<Arc<RoomsEngine>> = OnceLock::new();
/// The transcripts are there and cannot be read.
static DID_NOT_OPEN: AtomicBool = AtomicBool::new(false);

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
            DID_NOT_OPEN.store(true, Ordering::Release);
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

/// Whether this host has transcripts that did not open, so that nobody knows
/// what they say.
pub(crate) fn did_not_open() -> bool {
    DID_NOT_OPEN.load(Ordering::Acquire)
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
