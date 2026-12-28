//! What the crew did without asking since midnight, and the counts of the rules that let it: when
//! they are read, and what turning a rule off from Today says. A rule's use changes neither the
//! crew view nor a watch of its own, so both are read again after the request ledger changed, at
//! most every [`EVERY`] seconds and only while they are on screen. Drawing is in
//! `done_alone_view` and `own_rules`.

use client::link::Status as Link;
use model::crew::CrewPage;
use model::crew_activity::Filter;
use model::crew_initiative::Status;
use model::crew_offers::{self as offers, DoneAlone};
use model::crew_rules::Support;
use serde_json::{Value, json};
use troupe_protocol::ws::WsError;

use super::members::Call;
use super::routines::unknown_read;
use crate::State;
use crate::ids::{day_start, now_ms};
use crate::sync::{CLOSED, Pending};

/// Seconds between two reads of the same thing.
pub(crate) const EVERY: f64 = 5.0;

/// The last midnight, in epoch ms.
fn today() -> i64 {
    day_start(now_ms()) as i64
}

/// A read on the wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DoneCall {
    Done,
    Rules,
}

/// When something on screen is read again.
#[derive(Default)]
struct Fresh {
    shown: bool,
    stale: bool,
    waits: bool,
    asked: Option<f64>,
}

impl Fresh {
    /// Whether to read now. Coming on screen makes it stale.
    fn due(&mut self, shown: bool, now: f64) -> bool {
        self.stale |= shown && !self.shown;
        self.shown = shown;
        if !shown || !self.stale || self.waits || self.at().is_some_and(|at| at > now) {
            return false;
        }
        (self.stale, self.waits, self.asked) = (false, true, Some(now));
        true
    }

    fn at(&self) -> Option<f64> {
        self.asked.map(|at| at + EVERY)
    }

    /// When a read that has to wait for its turn is due.
    fn wake(&self) -> Option<f64> {
        self.at().filter(|_| self.shown && self.stale && !self.waits)
    }

    /// The link closed before the answer: the next one reads again.
    fn answered(&mut self, closed: bool) {
        self.waits = false;
        self.stale |= closed;
    }

    fn relink(&mut self) {
        *self = Fresh { shown: self.shown, stale: true, ..Fresh::default() };
    }
}

#[derive(Default)]
pub(crate) struct DoneUi {
    /// What the last read said, newest first. It stays while the next one is on its way.
    pub groups: Vec<DoneAlone>,
    /// The midnight the groups count from, in epoch ms.
    since: i64,
    /// The last read failed and there is nothing from one before it.
    pub failed: bool,
    unsupported: bool,
    done: Fresh,
    rules: Fresh,
    /// The group whose menu is open.
    pub menu: Option<String>,
    /// On a phone: the page of all of them is open over Today.
    pub page: bool,
}

impl DoneUi {
    pub fn relink(&mut self) {
        self.unsupported = false;
        self.done.relink();
        self.rules.relink();
    }

    /// The request ledger changed, so what was allowed alone may have too.
    pub fn changed(&mut self) {
        self.done.stale = true;
        self.rules.stale = true;
    }

    /// Take what the host counted since midnight.
    pub fn fill(&mut self, value: &Value) {
        self.groups = offers::done_alone(value).unwrap_or_default();
        self.since = today();
        self.failed = false;
    }

    pub fn group(&self, key: &str) -> Option<&DoneAlone> {
        self.groups.iter().find(|group| group.key() == key)
    }

    pub fn wake(&self) -> Option<f64> {
        [self.done.wake(), self.rules.wake()].into_iter().flatten().reduce(f64::min)
    }
}

impl State {
    /// Reads what is on screen: Today's list, and a member's own rules. Never at boot: both wait
    /// for the crew's `initiative` view, which only a host that has them sends.
    pub(super) fn done_alone_tick(&mut self) {
        let on_today = self.on_today();
        if !on_today {
            self.crew_ui.done.menu = None;
            self.crew_ui.done.page = false;
            self.crew_ui.intro.all = super::intro::All::default();
        }
        let live = self.session.status == Link::Live && self.crew.loaded;
        if !live || self.crew_ui.initiative.list.status != Status::Ready {
            return;
        }
        let now = self.now;
        let own_rules = self.initiative_tab_member().is_some() && self.crew_ui.approval_settings.rules_support != Support::No;
        let ui = &mut self.crew_ui.done;
        let since = today();
        ui.done.stale |= ui.since != since;
        let read_done = ui.done.due(on_today && !ui.unsupported, now);
        let read_rules = ui.rules.due(own_rules, now);
        if read_done {
            if ui.since != since {
                // Yesterday's are not today's.
                ui.groups.clear();
                ui.since = since;
            }
            self.raw_call("crew_done_alone", json!({ "since": since }), Pending::Crew(Call::Done(DoneCall::Done)));
        }
        if read_rules {
            self.raw_call("crew_rules", json!({}), Pending::Crew(Call::Done(DoneCall::Rules)));
        }
    }

    /// Try again after an error.
    pub(crate) fn retry_done_alone(&mut self) {
        self.crew_ui.done.relink();
        self.crew_ui.done.failed = false;
        self.done_alone_tick();
    }

    pub(crate) fn crew_done_reply(&mut self, call: DoneCall, result: Result<Option<Value>, WsError>) {
        let closed = result.as_ref().is_err_and(|e| e.code == CLOSED);
        let ui = &mut self.crew_ui.done;
        match call {
            DoneCall::Rules => {
                ui.rules.answered(closed);
                self.crew_rules_read(&result);
            }
            DoneCall::Done => {
                ui.done.answered(closed);
                match result {
                    Ok(value) => ui.fill(&value.unwrap_or_default()),
                    Err(e) if e.code == CLOSED => {}
                    Err(e) => {
                        log::warn!("[crew.done] read refused: {}", e.code);
                        ui.unsupported = unknown_read(&e);
                        ui.failed = !ui.unsupported && ui.groups.is_empty();
                    }
                }
            }
        }
    }

    /// "Ask me again": turns the rule off. Its member asks again next time.
    pub(crate) fn stop_allowing(&mut self, rule: &str) {
        self.crew_ui.done.menu = None;
        self.crew_rule_set_enabled(rule, false);
    }

    /// Whether the rule rows that say how a change went are on screen.
    pub(super) fn rule_rows_shown(&self) -> bool {
        self.crew_approval_settings_open() || self.initiative_tab_member().is_some()
    }

    /// "Show all": every action of the week that went without asking, in Activity.
    pub(crate) fn open_done_in_activity(&mut self) {
        self.crew_ui.feeds.filter = Filter::Sent;
        self.crew_ui.feeds.member = None;
        self.open_crew_page(CrewPage::Activity);
    }

    /// The same list as a page over Today, on a phone.
    pub(crate) fn show_done_page(&mut self, open: bool) {
        self.crew_ui.done.menu = None;
        self.crew_ui.done.page = open;
    }
}

#[cfg(test)]
#[path = "done_alone_tests.rs"]
mod tests;
