//! Crew approvals on the client: the `crew` watch's `requests` scope, the host's newer
//! commands (`crew_always_asks`, `crew_rules`, `crew_rule_from_request`, `crew_request_edit`,
//! `crew_request_check` in `approval_check`)
//! and the answers Today and the member chat send. An older host answers any of these with
//! `unknown command`; the matching control then hides and nothing shows broken.

use std::collections::{BTreeMap, BTreeSet};

use model::acp::Event;
use model::acp::approvals::PendingPermission;
use model::crew_request_words::room_words;
use model::crew_requests::{
    APPROVE_NOT_ALLOWED, Act, ApprovalRequest, FOLLOW_UP_NOT_DELIVERED, Heard, Support,
    file_was_another, not_delivered_copy, unknown_command,
};
use rune::TextEdit;
use serde_json::{Map, Value, json};
use troupe_protocol::ws::{WsError, WsRequestType, WsWatchName};

use super::approval_lost::{MAYBE_ALLOWED, MAYBE_SENT};
use super::members::Call;
use crate::State;
use crate::sync::{CLOSED, Pending};

/// The watch scope that carries the request ledger.
pub const SCOPE: &str = "requests";

/// Seconds an answered request's line stays on Today.
pub const RESULT_SECS: f64 = 4.0;
/// And one that also says where the words went that were being written.
const KEPT_SECS: f64 = 4.0 * RESULT_SECS;

/// Per-card UI, keyed by request id so it survives a reconnect to the same host.
#[derive(Default)]
pub struct CardUi {
    /// The Today card shown in full. Pinned while Today is on screen, so a request that
    /// arrives never swaps the card under the pointer.
    pub expanded: Option<String>,
    /// A card was open since Today came on screen. From then on only Look opens another: one
    /// that opened by itself would put its Send under a pointer aimed at the last card's.
    pub opened: bool,
    /// Requests whose "without asking" switch is on.
    pub rule_on: BTreeSet<String>,
    /// Requests whose Edit field is open. The text lives in `edits`: a field can still write
    /// its blur after it closes, which must not open it again.
    pub editing: BTreeSet<String>,
    pub edits: BTreeMap<String, TextEdit>,
    /// Phone previews shown past their three lines.
    pub preview_open: BTreeSet<String>,
    /// Requests that show all that looks wrong in them, past the first three.
    pub checks_open: BTreeSet<String>,
    /// Requests with an answer on the wire.
    pub busy: BTreeSet<String>,
    /// Prompts of a chat on screen that were answered from the card, until the ledger says so.
    pub sent: BTreeMap<String, Sent>,
    /// What each answered card says should the link drop before the host does (`approval_lost`).
    pub going: BTreeMap<String, &'static str>,
    /// Requests whose answer was lost with its link, and what their card says until the next list.
    pub unsure: BTreeMap<String, &'static str>,
    /// Requests whose half-written version is in the message box now, which their line says.
    pub kept: BTreeSet<String>,
    /// Since when each card stands where it is (`approval_guard`).
    pub stood: super::approval_guard::Stood,
    /// The last version that left: its request, its text and its command id, reused while the same
    /// text is retried after a dropped link. It stays after a yes, so that the list knows the words.
    pub edit_command: Option<(String, String, String)>,
    pub rule_command: Option<(String, String)>,
    /// The same of the last "Ask Mia to check": its request and its command id.
    pub check_command: Option<(String, String)>,
    /// How wide the lines about what looks wrong are, by the list their card stands in.
    pub checks_width: BTreeMap<String, f32>,
    /// How wide the words of a draft are that has an earlier one, by its request, as drawn last.
    pub text_width: BTreeMap<String, f32>,
    /// The files that go along, on the cards.
    pub pictures: super::approval_picture::PicturesUi,
    /// Requests that resolved while this client watched, newest last.
    pub results: Vec<Shown>,
    /// This link asked what the host supports: after its first ledger frame, or when
    /// Settings → Approvals opened before one.
    pub probed: bool,
}

impl CardUi {
    /// A new link to the same host: the reader keeps their place and half-typed text; the
    /// answers in flight died with the old link.
    pub(crate) fn relink(&mut self) {
        self.busy.clear();
        self.sent.clear();
        self.pictures.pages.relink();
        self.probed = false;
    }

    fn drop_edit(&mut self, id: &str) {
        self.editing.remove(id);
        self.edits.remove(id);
    }
}

/// A chat's prompt that was answered here. The chat lets go of it with the press, and the ledger
/// has it answered only once the host said so: the card stands on this in between.
#[derive(Clone, Debug)]
pub struct Sent {
    pub prompt: PendingPermission,
    /// Host time (ms) of the newest thing in the chat at the press. What comes later goes under it.
    pub after: f64,
}

/// An answered request's one-line result, on Today for [`RESULT_SECS`] and in its chat until
/// the conversation moves on. A failure stays on Today until it is dismissed, and so does a file
/// that was changed after the yes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    pub id: String,
    /// It waited on the user first; Today only lists those.
    pub was_pending: bool,
    until: f64,
    expired: bool,
    /// Wall time it was last news (ms), to tell a later user message.
    since: f64,
    /// The chat has been idle since, so its next turn is a new one.
    idle: bool,
    chat_over: bool,
    failed: bool,
    dismissed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ApprovalCall {
    AlwaysAsks,
    Rules,
    Respond(String),
    Rule(String),
    Edit(String),
    Check(String),
}

/// `payload` with the ids of the files that an answer is for. An older host has none and is told of
/// none: it refuses a field that it does not know.
pub(crate) fn with_files(mut payload: Value, files: Option<Vec<String>>) -> Value {
    if let Some(files) = files {
        payload["seenFiles"] = json!(files);
    }
    payload
}

impl State {
    /// A new link: watch the request ledger (a push, never a poll).
    pub(crate) fn crew_requests_watch(&mut self) {
        self.send(client::ws::Command::Watch {
            watch: WsWatchName::Crew,
            scope: SCOPE.to_owned(),
        });
    }

    /// "Try again" after the host refused the list. What was read before stays on screen.
    pub(super) fn crew_requests_again(&mut self) {
        let approvals = &mut self.crew_ui.approvals;
        approvals.heard = if approvals.loaded { Heard::Old } else { Heard::Nothing };
        log::info!("[crew.approvals] asking for the requests again");
        self.crew_requests_watch();
    }

    /// Ask what this host supports when a link's first ledger frame arrives or Settings →
    /// Approvals opens, and again later only if a read failed. Both get the one answer. The
    /// boot reads keep their call numbers.
    pub(crate) fn crew_approvals_probe(&mut self) {
        if std::mem::replace(&mut self.crew_ui.approval.probed, true) {
            return;
        }
        log::info!("[crew.approvals] reading the rules and the always-asks list");
        self.raw_call("crew_always_asks", json!({}), Pending::Crew(Call::Approval(ApprovalCall::AlwaysAsks)));
        self.raw_call("crew_rules", json!({}), Pending::Crew(Call::Approval(ApprovalCall::Rules)));
    }

    /// A `requests` frame. An older host that ignores the scope sends the Crew view here,
    /// which has no ledger: the feature hides.
    pub(crate) fn crew_requests_watched(&mut self, value: &Value) {
        if let Some(can) = value.get("canApprove").and_then(Value::as_bool) {
            self.crew_ui.approvals.view_only = !can;
        }
        // The card on screen stays open when this frame brings a newer request.
        self.crew_today_pin();
        let waiting = self.crew_waiting_ids();
        let typed = self.crew_typed();
        let files = self.crew_files_known();
        match self.crew_ui.approvals.apply(value) {
            Ok(resolved) => {
                self.crew_files_changed(&files);
                self.crew_notify_new_requests(waiting);
                let pending = self.crew_ui.approvals.pending_count();
                log::debug!("[crew.approvals] ledger: {pending} pending, {} resolved", resolved.len());
                self.crew_approvals_probe();
                self.crew_ui.done.changed();
                let approvals = &self.crew_ui.approvals;
                let ui = &mut self.crew_ui.approval;
                let waits = |id: &String| approvals.get(id).is_some_and(ApprovalRequest::is_pending);
                ui.busy.retain(waits);
                ui.sent.retain(|id, _| waits(id));
                // The list knows what became of them.
                ui.unsure.clear();
                ui.going.retain(|id, _| approvals.get(id).is_some());
                ui.rule_on.retain(waits);
                ui.editing.retain(waits);
                ui.edits.retain(|id, _| waits(id));
                ui.preview_open.retain(waits);
                ui.checks_open.retain(waits);
                ui.text_width.retain(|id, _| waits(id));
                if ui.expanded.as_ref().is_some_and(|id| !waits(id)) {
                    ui.expanded = None;
                }
                self.crew_typed_keep(typed);
                let ui = &mut self.crew_ui.approval;
                for r in resolved {
                    ui.results.retain(|x| x.id != r.id);
                    ui.results.push(Shown {
                        until: self.now + if ui.kept.contains(&r.id) { KEPT_SECS } else { RESULT_SECS },
                        id: r.id,
                        was_pending: r.was_pending,
                        since: crate::ids::now_ms(),
                        ..Shown::default()
                    });
                }
                self.crew_results_watch_queued();
                self.crew_results_note_failures();
            }
            Err(e) => {
                log::warn!("[crew.approvals] the requests frame has no ledger ({e}); hiding approvals");
                self.crew_approvals_unsupported();
            }
        }
    }

    /// The host refused the `requests` watch. Only an older host has no ledger; any other
    /// refusal leaves what is known alone; the client asks again by itself.
    pub(crate) fn crew_requests_refused(&mut self, error: &WsError) {
        log::warn!("[crew.approvals] requests watch refused: {}", error.code);
        if error.code == "unsupported" || unknown_command(&error.code, &error.message) {
            self.crew_approvals_unsupported();
        } else {
            self.crew_ui.approvals.heard.refuse();
        }
    }

    pub(crate) fn crew_approval_name(&self, r: &ApprovalRequest) -> String {
        // Somebody who left can still ask, and the host keeps their name.
        let left = || self.crew.seat(&r.session_id).and_then(|seat| seat.name);
        self.crew_approval_member(r).map(|m| m.name.as_str()).or_else(left).unwrap_or("Your crew").to_owned()
    }

    /// The id this device answers under. The computer's own window is no paired device: it signs in
    /// under its own.
    pub(super) fn crew_own_device(&self) -> &str {
        self.device_trust.list.current_device_id.as_deref().unwrap_or(&self.session.device_id)
    }

    pub(crate) fn crew_approval_member(&self, r: &ApprovalRequest) -> Option<&model::crew::CrewMemberView> {
        let members = &self.crew.members;
        members
            .iter()
            .find(|m| Some(&m.id) == r.member_id.as_ref())
            .or_else(|| self.crew.crew_chat(&r.session_id).map(|chat| chat.member))
    }

    /// Whether a teammate made this request. The ledger has those of every other chat too.
    fn crew_made(&self, r: &ApprovalRequest) -> bool {
        r.member_id.is_some() || self.crew.seat(&r.session_id).is_some_and(|seat| seat.on_crew())
    }

    /// The crew's requests that wait for an answer, oldest first.
    pub(crate) fn crew_requests(&self) -> impl Iterator<Item = &ApprovalRequest> {
        self.crew_ui.approvals.pending().filter(|r| self.crew_made(r))
    }

    /// An edit or a check already queued when this client first saw it (it reloaded, say) shows no line,
    /// but is followed so that a later failure is news.
    fn crew_results_watch_queued(&mut self) {
        let results = &mut self.crew_ui.approval.results;
        for r in self.crew_ui.approvals.requests.iter().filter(|r| r.is_follow_up_queued()) {
            if results.iter().all(|x| x.id != r.request_id) {
                results.push(Shown {
                    id: r.request_id.clone(),
                    was_pending: true,
                    expired: true,
                    chat_over: true,
                    ..Shown::default()
                });
            }
        }
    }

    /// A result that turned into a failure (an edit's follow-up can fail minutes after it was
    /// queued) is news again, wherever its line had already gone. So is a check that is tried again.
    fn crew_results_note_failures(&mut self) {
        let mut results = std::mem::take(&mut self.crew_ui.approval.results);
        results.retain(|x| self.crew_ui.approvals.get(&x.id).is_some_and(|r| !r.is_pending()));
        for x in &mut results {
            let Some(r) = self.crew_ui.approvals.get(&x.id) else { continue };
            let changed = r.changed_after_yes.is_some();
            let failed = changed || self.crew_ui.approvals.failure(r, "").is_some();
            if x.failed && !failed {
                *x = Shown { failed: false, expired: false, until: self.now + RESULT_SECS, ..x.clone() };
            }
            if !x.failed && failed {
                let what = if changed { "has a file that was changed after the yes" } else { "did not reach its member" };
                log::warn!("[crew.approvals] an answered request {what}");
                *x = Shown {
                    failed: true,
                    since: crate::ids::now_ms(),
                    idle: false,
                    chat_over: false,
                    ..x.clone()
                };
            }
        }
        self.crew_ui.approval.results = results;
    }

    fn crew_today_on(&self) -> bool {
        self.code_home_on() || self.in_crew() && self.crew.crew_page == model::crew::CrewPage::Today
    }

    /// The card Today, or Crew's page in Code, has open while it is on screen.
    pub(super) fn crew_today_card(&self) -> Option<&ApprovalRequest> {
        self.crew_today_open().filter(|_| self.crew_today_on())
    }

    /// Keep the card Today, or Crew's page in Code, shows open until it is answered or another
    /// is picked. Leaving lets the next visit open its first card again.
    fn crew_today_pin(&mut self) {
        let today = self.crew_today_on();
        let open = self.crew_today_card().map(|r| r.request_id.clone());
        let ui = &mut self.crew_ui.approval;
        ui.opened = today && (ui.opened || open.is_some());
        ui.expanded = open;
    }

    /// Pin Today's open card, note since when each card stands, keep the words around a card still,
    /// and retire the result lines that had their time.
    pub(crate) fn crew_approvals_tick(&mut self, now: f64, tx: &mut rune::Tx) -> bool {
        self.crew_today_pin();
        let mut changed = self.crew_cards_look(now, tx);
        changed |= self.crew_words_tick(now, tx);
        changed |= self.crew_request_pages_tick(now, tx);
        changed |= self.crew_pictures_wait_tick(now, tx);
        if self.crew_ui.approval.results.is_empty() {
            return changed;
        }
        let mut results = std::mem::take(&mut self.crew_ui.approval.results);
        for x in &mut results {
            if !x.expired {
                if now >= x.until {
                    x.expired = true;
                    changed = true;
                } else {
                    tx.wake_at(x.until);
                }
            }
            if x.chat_over {
                continue;
            }
            let Some(chat) = self.crew_ui.approvals.get(&x.id).map(|r| r.session_id.as_str()) else { continue };
            let acp = &self.session.chat.acp;
            let busy = acp.sessions.get(chat).filter(|_| self.session.chat.loaded.contains(chat)).map(model::acp::types::Session::turn_busy);
            let new_turn = x.idle && busy == Some(true);
            x.idle |= busy == Some(false);
            let spoke = acp
                .messages
                .get(chat)
                .is_some_and(|list| list.iter().any(|m| m.role == model::acp::types::Role::User && m.timestamp > x.since));
            if new_turn || spoke {
                x.chat_over = true;
                changed = true;
            }
        }
        self.crew_ui.approval.results = results;
        changed
    }

    /// Today's open card: the pinned one. Before any was open on this visit, one being
    /// edited, else the one that waits the longest.
    pub(crate) fn crew_today_open(&self) -> Option<&ApprovalRequest> {
        let a = &self.crew_ui.approvals;
        let ui = &self.crew_ui.approval;
        let waits = |id: &String| a.get(id).filter(|r| r.is_pending() && self.crew_made(r));
        let pinned = ui.expanded.as_ref().and_then(waits);
        if pinned.is_some() || ui.opened {
            return pinned;
        }
        ui.editing.iter().find_map(waits).or_else(|| self.crew_requests().next())
    }

    /// The results Today still shows, newest first.
    pub(crate) fn crew_today_results(&self) -> impl Iterator<Item = &ApprovalRequest> {
        self.crew_ui
            .approval
            .results
            .iter()
            .rev()
            .filter(|x| x.was_pending && !x.dismissed && (x.failed || !x.expired))
            .filter_map(|x| self.crew_ui.approvals.get(&x.id))
            .filter(|r| self.crew_made(r))
    }

    /// The newest result in a chat, until its conversation moves on.
    pub(crate) fn crew_chat_result(&self, session: &str) -> Option<&ApprovalRequest> {
        self.crew_ui
            .approval
            .results
            .iter()
            .rev()
            .filter(|x| !x.chat_over && !x.dismissed)
            .filter_map(|x| self.crew_ui.approvals.get(&x.id))
            .find(|r| r.session_id == session)
    }

    /// Whether an answer to this request is on its way or may have arrived, so that the card takes
    /// no second one.
    pub(crate) fn crew_answer_out(&self, id: &str) -> bool {
        let ui = &self.crew_ui.approval;
        ui.busy.contains(id) || ui.sent.contains_key(id) || ui.unsure.contains_key(id)
    }

    /// An answer leaves. When the chat on screen holds the prompt, the card keeps it to stand on.
    /// `lost` is what it says should the link drop now.
    pub(super) fn crew_answer_leaves(&mut self, id: &str, lost: &'static str) {
        let acp = &self.session.chat.acp;
        if let Some(prompt) = acp.pending_permissions.get(id) {
            let said = acp.messages.get(&prompt.session_id).into_iter().flatten().map(|m| m.timestamp);
            let did = acp.tool_calls.get(&prompt.session_id).into_iter().flatten().filter_map(|tool| tool.get("timestamp")?.as_f64());
            let sent = Sent { prompt: prompt.clone(), after: said.chain(did).fold(0.0, f64::max) };
            self.crew_ui.approval.sent.insert(id.to_owned(), sent);
        }
        self.crew_ui.approval.busy.insert(id.to_owned());
        self.crew_ui.approval.going.insert(id.to_owned(), lost);
        self.crew_ui.approvals.errors.remove(id);
    }

    /// The call behind a request, when its chat is here: it has everything. Also while the answer
    /// is on its way, when the chat has let go of its own prompt.
    pub(super) fn crew_call(&self, id: &str) -> Option<&Map<String, Value>> {
        let here = self.session.chat.acp.pending_permissions.get(id);
        let prompt = here.or_else(|| self.crew_ui.approval.sent.get(id).map(|sent| &sent.prompt));
        prompt.and_then(|p| p.tool_call.as_ref())
    }

    /// Whether an answered request still has its line: it resolved while this window watched, and
    /// nobody put it away.
    pub(crate) fn crew_result_shown(&self, id: &str) -> bool {
        self.crew_ui.approval.results.iter().any(|x| x.id == id && !x.dismissed)
    }

    pub(crate) fn crew_result_dismiss(&mut self, id: &str) {
        for x in &mut self.crew_ui.approval.results {
            x.dismissed |= x.id == id;
        }
    }

    fn crew_approvals_unsupported(&mut self) {
        let a = &mut self.crew_ui.approvals;
        a.unsupported = true;
        a.heard = Heard::Answer;
        a.requests.clear();
        a.edit = Support::No;
        a.rules = Support::No;
        self.crew_ui.approval.unsure.clear();
    }

    /// Send, Allow, Don't send. Only the press on a card whose switch was on saves a rule; the host
    /// then answers `allow_once` itself.
    pub fn crew_approval_act(&mut self, id: &str, act: Act) {
        let a = &self.crew_ui.approvals;
        if a.view_only || self.crew_answer_out(id) {
            return;
        }
        let Some(request) = a.get(id).filter(|r| r.is_pending()).cloned() else {
            return;
        };
        let offer = request.offer(a.edit == Support::Yes);
        let files = self.crew_files_answered(id);
        if act == Act::AllowAndRule && request.rule_switch(a.rules, &a.always_asks) {
            let command = match &self.crew_ui.approval.rule_command {
                Some((rid, command)) if rid == id => command.clone(),
                _ => crate::ids::uuid(),
            };
            self.crew_ui.approval.rule_command = Some((id.to_owned(), command.clone()));
            self.crew_answer_leaves(id, MAYBE_ALLOWED);
            log::info!("[crew.approvals] save a rule from a request and allow it once");
            self.raw_call_with_command_id(
                "crew_rule_from_request",
                with_files(json!({"requestId": id}), files),
                command,
                |_| Pending::Crew(Call::Approval(ApprovalCall::Rule(id.to_owned()))),
            );
            return;
        }
        let option = match act {
            Act::Allow | Act::AllowAndRule => offer.allow.map(|(o, _)| o),
            Act::Reject => offer.reject.map(|(o, _)| o),
        };
        let Some(option) = option else { return };
        self.crew_answer_leaves(id, self.crew_lost_words(id, Some(&option)));
        log::info!("[crew.approvals] answer a request: {act:?}");
        // The chat on screen holds this prompt: answer through it so its card drops too.
        if self.session.chat.acp.pending_permissions.contains_key(id) {
            self.acp_step(Event::RespondPermission(id.to_owned(), Some(option)));
            return;
        }
        self.command(
            WsRequestType::RespondPermission,
            with_files(json!({"agentId": request.agent_id, "requestId": id, "optionId": option}), files),
            Pending::Crew(Call::Approval(ApprovalCall::Respond(id.to_owned()))),
        );
    }

    pub fn crew_approval_rule_toggle(&mut self, id: &str) {
        let on = &mut self.crew_ui.approval.rule_on;
        if !on.remove(id) {
            on.insert(id.to_owned());
        }
    }

    /// Edit: an inline field seeded with the draft, when the host sent one. It takes focus.
    pub fn crew_approval_edit_open(&mut self, id: &str) {
        if self.crew_ui.approvals.view_only {
            return;
        }
        let Some(seed) = self.crew_ui.approvals.get(id).map(ApprovalRequest::edit_seed) else {
            return;
        };
        self.crew_ui.approvals.errors.remove(id);
        let mut edit = TextEdit::new(&seed);
        edit.focused = true;
        self.crew_ui.approval.edits.insert(id.to_owned(), edit);
        self.crew_ui.approval.editing.insert(id.to_owned());
    }

    /// Close the field and drop its text. Not while that text is on its way to the host.
    pub fn crew_approval_edit_cancel(&mut self, id: &str) {
        if self.crew_answer_out(id) {
            return;
        }
        self.crew_ui.approvals.errors.remove(id);
        self.crew_ui.approval.drop_edit(id);
    }

    /// Send edited: the host rejects the tool and queues the text as the user's follow-up.
    pub fn crew_approval_edit_submit(&mut self, id: &str) {
        let ui = &self.crew_ui.approval;
        if self.crew_ui.approvals.view_only || !ui.editing.contains(id) || self.crew_answer_out(id) {
            return;
        }
        let text = ui.edits.get(id).map(|e| e.text.clone()).unwrap_or_default();
        let id = id.to_owned();
        if text.trim().is_empty() {
            self.crew_ui.approvals.errors.insert(id, "Write your version first.".into());
            return;
        }
        if let Some((over, true)) = room_words(&text) {
            self.crew_ui.approvals.errors.insert(id, format!("{over}. Shorten it first."));
            return;
        }
        let command = match &self.crew_ui.approval.edit_command {
            Some((rid, t, command)) if rid == &id && t == &text => command.clone(),
            _ => crate::ids::uuid(),
        };
        self.crew_ui.approval.edit_command = Some((id.clone(), text.clone(), command.clone()));
        self.crew_answer_leaves(&id, MAYBE_SENT);
        log::info!("[crew.approvals] send an edited version ({} bytes)", text.len());
        self.raw_call_with_command_id(
            "crew_request_edit",
            json!({"requestId": id, "text": text}),
            command,
            |_| Pending::Crew(Call::Approval(ApprovalCall::Edit(id.clone()))),
        );
    }

    /// An `answer` through the chat's prompt was refused: a device that may not approve
    /// turns the cards read-only. True when the card says what became of it: the link dropped, or a
    /// file is another one now.
    pub(crate) fn crew_answer_refused(&mut self, request_id: &str, error: &WsError) -> bool {
        self.crew_ui.approval.busy.remove(request_id);
        self.crew_ui.approval.sent.remove(request_id);
        if error.code == CLOSED {
            return self.crew_answer_lost(request_id);
        }
        if file_was_another(&error.code) {
            self.crew_yes_did_not_count(request_id);
            return self.crew_ui.approvals.get(request_id).is_some_and(ApprovalRequest::is_pending);
        }
        if error.code == APPROVE_NOT_ALLOWED {
            log::warn!("[crew.approvals] this device may not approve");
            self.crew_ui.approvals.view_only = true;
        }
        false
    }

    pub(crate) fn crew_approval_reply(&mut self, call: ApprovalCall, result: Result<Option<Value>, WsError>) {
        match &call {
            ApprovalCall::AlwaysAsks => self.crew_always_asks_read(&result),
            ApprovalCall::Rules => self.crew_rules_read(&result),
            // Refused, so the card asks again. A version whose message was not sent did answer it.
            ApprovalCall::Respond(id) | ApprovalCall::Rule(id) | ApprovalCall::Edit(id) | ApprovalCall::Check(id) => {
                if result.as_ref().is_err_and(|e| e.code != FOLLOW_UP_NOT_DELIVERED) {
                    self.crew_ui.approval.sent.remove(id);
                }
            }
        }
        let a = &mut self.crew_ui.approvals;
        match call {
            ApprovalCall::AlwaysAsks => match result {
                Ok(Some(v)) => a.set_always_asks(&v),
                Ok(None) => {}
                Err(e) => log::info!("[crew.approvals] no always-asks list: {}", e.code),
            },
            ApprovalCall::Rules => match result {
                Ok(_) => {
                    a.rules = Support::Yes;
                    // These mutations ship together on the host (B9).
                    if a.edit == Support::Unknown {
                        a.edit = Support::Yes;
                    }
                }
                Err(e) if e.code == CLOSED => {}
                Err(e) if unknown_command(&e.code, &e.message) => {
                    log::info!("[crew.approvals] rules unavailable: {}", e.code);
                    a.rules = Support::No;
                    a.edit = Support::No;
                }
                // The host has the command, this read failed: the next ledger frame asks again.
                Err(e) => {
                    log::warn!("[crew.approvals] could not read the rules: {}", e.code);
                    self.crew_ui.approval.probed = false;
                }
            },
            ApprovalCall::Respond(id) => {
                self.crew_ui.approval.busy.remove(&id);
                if let Err(e) = result {
                    self.crew_approval_failed(&id, &e, "Could not send your answer. Try again.");
                }
            }
            ApprovalCall::Check(id) => self.crew_check_reply(&id, result.err()),
            ApprovalCall::Rule(id) => {
                self.crew_ui.approval.busy.remove(&id);
                match result {
                    Ok(v) => {
                        self.crew_ui.approval.rule_command = None;
                        self.crew_ui.approval.rule_on.remove(&id);
                        if let Some(v) = v {
                            self.crew_rules_learned(&v);
                        }
                    }
                    Err(e) => {
                        if e.code != CLOSED {
                            self.crew_ui.approval.rule_command = None;
                        }
                        if unknown_command(&e.code, &e.message) {
                            self.crew_ui.approvals.rules = Support::No;
                            self.crew_ui.approval.rule_on.remove(&id);
                        }
                        self.crew_approval_failed(&id, &e, "Could not save that, so nothing was allowed. Try again.");
                    }
                }
            }
            ApprovalCall::Edit(id) => {
                self.crew_ui.approval.busy.remove(&id);
                match result {
                    // The watch carries the new ledger; this reply's copy can be older.
                    Ok(_) => {
                        // The field a chat still shows leaves with the card, when the ledger says so.
                        if !self.crew_answer_out(&id) {
                            self.crew_ui.approval.drop_edit(&id);
                        }
                    }
                    Err(e) => {
                        let command = self.crew_ui.approval.edit_command.clone().filter(|(of, ..)| *of == id);
                        if e.code != CLOSED {
                            self.crew_ui.approval.edit_command = None;
                        }
                        if e.code == FOLLOW_UP_NOT_DELIVERED {
                            log::warn!("[crew.approvals] edit answered but its follow-up was not sent");
                            let name = self.crew_ui.approvals.get(&id).map(|r| self.crew_approval_name(r)).unwrap_or_default();
                            self.crew_ui.approval.drop_edit(&id);
                            self.crew_ui.approvals.errors.insert(id.clone(), not_delivered_copy(&name));
                            self.crew_results_note_failures();
                            let chat = self.crew_ui.approvals.get(&id).map(|r| r.session_id.clone());
                            if let (Some(chat), Some((_, words, _))) = (chat, command) {
                                self.crew_words_keep(&id, &chat, &words);
                            }
                            return;
                        }
                        if unknown_command(&e.code, &e.message) {
                            self.crew_ui.approvals.edit = Support::No;
                            self.crew_ui.approval.drop_edit(&id);
                            return;
                        }
                        if e.code == APPROVE_NOT_ALLOWED {
                            self.crew_ui.approval.drop_edit(&id);
                        }
                        self.crew_approval_failed(&id, &e, "Could not send your version. Try again.");
                    }
                }
            }
        }
    }

    /// A file is another one than the one the yes was given for. The request still waits, and its
    /// buttons take no press for a moment: a second one would answer what nobody looked at.
    fn crew_yes_did_not_count(&mut self, id: &str) {
        log::info!("[crew.approvals] a yes did not count: a file is another one now");
        self.crew_ui.approval.stood.again(id);
    }

    pub(super) fn crew_approval_failed(&mut self, id: &str, e: &WsError, fallback: &str) {
        log::warn!("[crew.approvals] refused: {}", e.code);
        self.crew_ui.approval.sent.remove(id);
        if e.code == CLOSED {
            self.crew_answer_lost(id);
            return;
        }
        if e.code == APPROVE_NOT_ALLOWED {
            self.crew_ui.approvals.view_only = true;
            return;
        }
        // The frame says it, and the buttons stay.
        if file_was_another(&e.code) {
            self.crew_yes_did_not_count(id);
            return;
        }
        // Someone else answered first: the card is a result line now, and it says so.
        let answered = self.crew_ui.approvals.get(id).is_some_and(|r| !r.is_pending());
        if answered || unknown_command(&e.code, &e.message) {
            return;
        }
        let message = if e.message.is_empty() { fallback } else { e.message.as_str() };
        self.crew_ui.approvals.errors.insert(id.to_owned(), message.to_owned());
    }
}
