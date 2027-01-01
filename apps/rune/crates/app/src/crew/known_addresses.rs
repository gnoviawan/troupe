//! Crew Settings → Approvals, "Addresses Troupe knows": the list a person opens there, page by page,
//! what they search for in it, and what they take out of it and put back. The sheet is in
//! `known_addresses_view`.
//!
//! The first page is read when the settings page opens, for the number on the row. No address and
//! nothing that was searched for is in a log, so [`KnownCall`] names a request by its call only.

use client::link::Status;
use model::crew_addresses::{self as addresses, KnownAddress, Listing, Page};
use model::crew_remembered::short;
use model::crew_rules::{Support, unknown_command};
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsErrorCode};
use ui::overlay::ToastKind;

use super::approval_guard::SETTLE_SECS;
use super::members::Call;
use crate::State;
use crate::sync::{CLOSED, Pending};

const REMOVED: &str = "Removed from the addresses Troupe knows";
const NOT_REMOVED: &str = "Could not remove it";
const NOT_BACK: &str = "Could not put it back";
const TOO_LATE: &str = "It was removed too long ago. Troupe knows it again once you write it.";
const LOOKS: &str = "This device can only look.";

/// A request of this list, answered by its call id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KnownCall {
    Read,
    Set,
}

/// The read on the wire: one at a time, so an older search never answers after a newer one.
struct Reading {
    call: u64,
    /// What the first page is searched for. None when it is a page further down.
    first: Option<String>,
}

/// An address that is taken out, or put back.
struct Change {
    row: KnownAddress,
    /// What was searched for when it was pressed.
    words: String,
    undone: bool,
    /// The same one after a lost link, so the host does it once.
    command: String,
}

impl Change {
    /// The title of a notice that it was not done.
    fn failed(&self) -> &'static str {
        if self.undone { NOT_BACK } else { NOT_REMOVED }
    }
}

#[derive(Default)]
pub(crate) struct KnownUi {
    pub(super) support: Support,
    /// How many Troupe knows.
    pub(super) total: u64,
    /// None until the first page was read.
    pub(super) list: Option<Listing>,
    pub(super) open: bool,
    pub(crate) search: TextEdit,
    /// The first page could not be read, or a further one. Each waits for Try again.
    pub(super) failed: bool,
    pub(super) more_failed: bool,
    /// The end of what was read shows, or nearly.
    near_end: bool,
    reading: Option<Reading>,
    /// To be read again.
    stale: bool,
    sent: Vec<(u64, Change)>,
    /// When Remove last took one out.
    removed_at: Option<f64>,
    /// What the button of a notice sends, by the notice.
    offered: Vec<(u64, Change)>,
}

impl KnownUi {
    /// The link was replaced. A read on the old one gets no answer, and what was sent settles as
    /// `closed`. The computer can have a newer Troupe now.
    pub(crate) fn relink(&mut self) {
        self.reading = None;
        self.ask_again();
    }

    /// The page opened, or Try again was pressed.
    pub(super) fn ask_again(&mut self) {
        self.failed = false;
        self.more_failed = false;
        self.stale = true;
        if self.support == Support::No {
            self.support = Support::Unknown;
        }
    }

    /// Also when only the first read failed: the list then says so.
    pub(super) fn has_row(&self) -> bool {
        self.support != Support::No && (self.list.is_some() || self.failed)
    }

    pub(super) fn close(&mut self) {
        self.open = false;
        self.near_end = false;
        self.search = TextEdit::default();
    }

    /// Something else is typed in the search. It can work where the last one failed.
    pub(super) fn searched(&mut self) {
        self.failed = false;
        self.near_end = false;
    }

    /// The rows are for what is typed in the search.
    pub(super) fn is_for_search(&self) -> bool {
        self.list.as_ref().is_some_and(|list| list.words == self.search.text.trim())
    }

    /// The rows to draw: without what is on its way out.
    pub(super) fn rows(&self) -> impl Iterator<Item = &KnownAddress> {
        let leaves = move |row: &KnownAddress| self.sent.iter().any(|(_, change)| !change.undone && change.row.address == row.address);
        self.list.iter().flat_map(|list| &list.rows).filter(move |row| !leaves(row))
    }

    pub(super) fn has_more(&self) -> bool {
        self.list.as_ref().is_some_and(|list| list.next.is_some())
    }

    pub(super) fn unanswered(&self) -> bool {
        !self.sent.is_empty()
    }

    /// The scene is its own answer.
    pub(super) fn show(&mut self, value: &Value) {
        let page = addresses::page(value).expect("scene addresses");
        self.support = Support::Yes;
        self.total = page.total;
        self.list.get_or_insert_default().first(String::new(), page);
    }
}

impl State {
    /// Whether this device may only look at the list.
    pub(super) fn known_addresses_locked(&self) -> bool {
        self.crew.read_only || self.crew_apps_view_only().is_some()
    }

    /// Reads the first page while Settings → Approvals is on screen: once for each opening, link and
    /// change, and for what is searched for. Cheap when there is nothing to do.
    pub(crate) fn known_addresses_tick(&mut self) {
        if !self.crew_approval_settings_open() || self.session.status != Status::Live {
            return;
        }
        let ui = &mut self.crew_ui.known;
        if ui.support == Support::No || ui.reading.is_some() || ui.failed {
            return;
        }
        if !ui.stale && ui.is_for_search() {
            if ui.near_end {
                self.known_addresses_more();
            }
            return;
        }
        let words = ui.search.text.trim().to_owned();
        ui.stale = false;
        let payload = if words.is_empty() { json!({}) } else { json!({"query": words}) };
        self.read_known_addresses(payload, Some(words));
    }

    /// The list was scrolled, or laid out anew. Whether that asked for more of it.
    pub(super) fn known_addresses_scrolled(&mut self, near_end: bool) -> bool {
        self.crew_ui.known.near_end = near_end;
        near_end && self.known_addresses_more()
    }

    /// Try again under the list.
    pub(super) fn known_addresses_more_again(&mut self) {
        self.crew_ui.known.more_failed = false;
        self.known_addresses_more();
    }

    /// Reads the next page. False when there is none, or it can't be read now.
    fn known_addresses_more(&mut self) -> bool {
        let ui = &self.crew_ui.known;
        if self.session.status != Status::Live || ui.reading.is_some() || ui.stale || ui.failed || ui.more_failed {
            return false;
        }
        let Some(list) = &ui.list else { return false };
        let Some(after) = &list.next else { return false };
        let mut payload = json!({"after": after});
        if !list.words.is_empty() {
            payload["query"] = json!(list.words);
        }
        self.read_known_addresses(payload, None);
        true
    }

    fn read_known_addresses(&mut self, payload: Value, first: Option<String>) {
        let call = self.raw_call_with("crew_addresses", payload, |call| Pending::Crew(Call::Known(KnownCall::Read, call)));
        self.crew_ui.known.reading = Some(Reading { call, first });
    }

    /// Takes `address` out at once. The notice with the way back comes with the host's yes.
    pub(super) fn remove_known_address(&mut self, address: &str, now: f64) {
        if self.known_addresses_locked() {
            return;
        }
        let ui = &self.crew_ui.known;
        // The next row moves up under the finger, and the second half of a double press is not for it.
        if ui.removed_at.is_some_and(|at| (at..at + SETTLE_SECS).contains(&now)) {
            return;
        }
        let Some(list) = &ui.list else { return };
        let Some(row) = ui.rows().find(|row| row.address == address).cloned() else { return };
        let change = Change { row, words: list.words.clone(), undone: false, command: crate::ids::uuid() };
        self.crew_ui.known.removed_at = Some(now);
        self.send_known_change(change);
    }

    fn send_known_change(&mut self, change: Change) {
        log::info!("[crew.settings] {} a known address", if change.undone { "putting back" } else { "removing" });
        let mut payload = json!({"address": change.row.address});
        if change.undone {
            payload["undone"] = json!(true);
        }
        let call = self.raw_call_with_command_id("crew_address_forget", payload, change.command.clone(), |call| {
            Pending::Crew(Call::Known(KnownCall::Set, call))
        });
        self.crew_ui.known.sent.push((call, change));
    }

    pub(super) fn known_addresses_reply(&mut self, asked: KnownCall, call: u64, result: Result<Option<Value>, WsError>) {
        match asked {
            KnownCall::Read => self.known_addresses_read(call, result),
            KnownCall::Set => self.known_address_changed(call, result),
        }
    }

    fn known_addresses_read(&mut self, call: u64, result: Result<Option<Value>, WsError>) {
        let ui = &mut self.crew_ui.known;
        let Some(reading) = ui.reading.take_if(|reading| reading.call == call) else { return };
        let page: Result<Page, &str> = match &result {
            Ok(value) => value.as_ref().and_then(addresses::page).ok_or("unreadable"),
            // It says nothing of the list: the next link asks again.
            Err(e) if e.code == CLOSED => {
                ui.stale = true;
                return;
            }
            Err(e) if unknown_command(&e.code, &e.message) => {
                ui.support = Support::No;
                ui.close();
                return;
            }
            Err(e) => Err(&e.code),
        };
        match (page, reading.first) {
            (Ok(page), first) => {
                ui.support = Support::Yes;
                ui.total = page.total;
                let list = ui.list.get_or_insert_default();
                match first {
                    Some(words) => list.first(words, page),
                    None => {
                        let before = list.rows.len();
                        list.more(page);
                        // Longer now: the next layout says whether its end still shows.
                        ui.near_end &= list.rows.len() == before;
                    }
                }
            }
            (Err(code), first) => {
                log::warn!("[crew.settings] the known addresses could not be read: {code}");
                if first.is_some() {
                    ui.failed = true;
                } else {
                    ui.more_failed = true;
                }
            }
        }
    }

    fn known_address_changed(&mut self, call: u64, result: Result<Option<Value>, WsError>) {
        let ui = &mut self.crew_ui.known;
        let Some(at) = ui.sent.iter().position(|(sent, _)| *sent == call) else { return };
        let (_, mut change) = ui.sent.remove(at);
        let error = match result {
            Ok(value) => {
                ui.total = value.as_ref().and_then(addresses::total).unwrap_or(ui.total);
                // What a site says of the mail addresses there can be another thing now.
                ui.stale = true;
                let list = ui.list.get_or_insert_default();
                if !change.undone {
                    list.remove(&change.row.address);
                    self.offer_known_undo(change);
                } else if list.words == change.words {
                    list.put_back(change.row);
                }
                return;
            }
            Err(error) => error,
        };
        let title = change.failed();
        if change.undone && error.code == WsErrorCode::NotFound.as_str() {
            self.toast_error(title, TOO_LATE);
            return;
        }
        if error.code != CLOSED {
            // A refused command is over.
            change.command = crate::ids::uuid();
        }
        let toast = self.toast_try_again(title, &super::rooms::words(&error));
        self.crew_ui.known.offered.push((toast, change));
    }

    fn offer_known_undo(&mut self, removed: Change) {
        let row = &removed.row;
        let mut detail = short(&row.address);
        if row.stays {
            detail.push_str(". A mail address there is still known.");
        }
        let toast = self.toasts.push(self.now, ToastKind::Message, REMOVED, Some(&detail));
        self.toasts.action(toast, "Undo");
        let back = Change { undone: true, command: crate::ids::uuid(), ..removed };
        let offered = &mut self.crew_ui.known.offered;
        offered.retain(|(toast, _)| self.toasts.contains(*toast));
        offered.push((toast, back));
    }

    /// A notice's button was pressed; it does something here when the notice is one of these.
    pub(crate) fn run_known_undo(&mut self, toast: u64) {
        let Some(at) = self.crew_ui.known.offered.iter().position(|(on, _)| *on == toast) else { return };
        let (_, change) = self.crew_ui.known.offered.remove(at);
        self.toasts.dismiss(toast);
        if self.known_addresses_locked() {
            self.toast_error(change.failed(), LOOKS);
            return;
        }
        self.send_known_change(change);
    }

    /// Another computer opens, and knows other addresses.
    pub(super) fn forget_known_undos(&mut self) {
        for (toast, _) in std::mem::take(&mut self.crew_ui.known).offered {
            self.toasts.dismiss(toast);
        }
    }
}

#[cfg(test)]
#[path = "known_addresses_tests.rs"]
mod tests;
