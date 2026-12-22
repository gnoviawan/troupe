//! Crew approvals on the client: the `crew` watch's `requests` scope, the host's newer
//! commands (`crew_always_asks`, `crew_rules`, `crew_rule_from_request`, `crew_request_edit`)
//! and the answers Today and the member chat send. An older host answers any of these with
//! `unknown command`; the matching control then hides and nothing shows broken.

use model::acp::Event;
use model::crew_requests::{
    APPROVE_NOT_ALLOWED, Act, FOLLOW_UP_COPY, FOLLOW_UP_NOT_DELIVERED, MAX_EDIT_BYTES, Support,
    unknown_command,
};
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType, WsWatchName};

use super::members::Call;
use crate::State;
use crate::sync::{CLOSED, Pending};

/// The watch scope that carries the request ledger.
pub const SCOPE: &str = "requests";

/// Per-card UI: which Today card is open, the rule switches, and the one Edit field.
#[derive(Default)]
pub struct CardUi {
    /// The Today card shown in full; None shows the newest.
    pub expanded: Option<String>,
    /// Requests whose "without asking" switch is on.
    pub rule_on: std::collections::BTreeSet<String>,
    /// The request whose Edit field is open, and its text.
    pub editing: Option<String>,
    pub edit: TextEdit,
    /// Requests with an answer on the wire.
    pub busy: std::collections::BTreeSet<String>,
    /// An edit's command id, reused while the same text is retried after a dropped link.
    pub edit_command: Option<(String, String, String)>,
    pub rule_command: Option<(String, String)>,
    /// This link asked what the host supports (after its first ledger frame).
    pub probed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ApprovalCall {
    AlwaysAsks,
    Rules,
    Respond(String),
    Rule(String),
    Edit(String),
}

impl State {
    /// A new link: watch the request ledger (a push, never a poll).
    pub(crate) fn crew_requests_watch(&mut self) {
        self.send(client::ws::Command::Watch {
            watch: WsWatchName::Crew,
            scope: SCOPE.to_owned(),
        });
    }

    /// Ask what this host supports, once per link, when its first ledger frame arrives: a
    /// host without the ledger is never asked, and the boot reads keep their call numbers.
    fn crew_approvals_probe(&mut self) {
        if std::mem::replace(&mut self.crew_ui.approval.probed, true) {
            return;
        }
        self.raw_call("crew_always_asks", json!({}), Pending::Crew(Call::Approval(ApprovalCall::AlwaysAsks)));
        self.raw_call("crew_rules", json!({}), Pending::Crew(Call::Approval(ApprovalCall::Rules)));
    }

    /// A `requests` frame. An older host that ignores the scope sends the Crew view here,
    /// which has no ledger: the feature hides.
    pub(crate) fn crew_requests_watched(&mut self, value: &Value) {
        let had_auto = self.crew_ui.approvals.requests.iter().filter(|r| r.state == model::crew_requests::RequestState::AutoAllowed).count();
        if let Some(can) = value.get("canApprove").and_then(Value::as_bool) {
            self.crew_ui.approvals.view_only = !can;
        }
        match self.crew_ui.approvals.apply(value) {
            Ok(()) => {
                let pending = self.crew_ui.approvals.pending_count();
                log::info!("[crew.approvals] ledger: {pending} pending");
                self.crew_approvals_probe();
                let ui = &mut self.crew_ui.approval;
                let approvals = &self.crew_ui.approvals;
                ui.busy.retain(|id| approvals.get(id).is_some_and(|r| r.is_pending()));
                ui.rule_on.retain(|id| approvals.get(id).is_some_and(|r| r.is_pending()));
                if ui.editing.as_ref().is_some_and(|id| !approvals.get(id).is_some_and(|r| r.is_pending())) {
                    ui.editing = None;
                }
                if ui.expanded.as_ref().is_some_and(|id| !approvals.get(id).is_some_and(|r| r.is_pending())) {
                    ui.expanded = None;
                }
                // A rule allowed something new: read the rules so its line can name the rule.
                let auto = approvals.requests.iter().filter(|r| r.state == model::crew_requests::RequestState::AutoAllowed).count();
                if auto > had_auto && self.crew_ui.approvals.rules == Support::Yes {
                    self.raw_call("crew_rules", json!({}), Pending::Crew(Call::Approval(ApprovalCall::Rules)));
                }
            }
            Err(e) => {
                log::warn!("[crew.approvals] the requests frame has no ledger ({e}); hiding approvals");
                self.crew_approvals_unsupported();
            }
        }
    }

    /// The host refused the `requests` watch.
    pub(crate) fn crew_requests_refused(&mut self, error: &WsError) {
        log::warn!("[crew.approvals] requests watch refused: {}", error.code);
        self.crew_approvals_unsupported();
    }

    fn crew_approvals_unsupported(&mut self) {
        let a = &mut self.crew_ui.approvals;
        a.unsupported = true;
        a.requests.clear();
        a.edit = Support::No;
        a.rules = Support::No;
    }

    /// Send, Allow, Don't send. With the rule switch on, Send saves a rule and the host
    /// answers `allow_once` itself.
    pub fn crew_approval_act(&mut self, id: &str, act: Act) {
        let a = &self.crew_ui.approvals;
        if a.view_only || self.crew_ui.approval.busy.contains(id) {
            return;
        }
        let Some(request) = a.get(id).filter(|r| r.is_pending()).cloned() else {
            return;
        };
        let offer = request.offer(a.edit == Support::Yes);
        if act == Act::Allow
            && self.crew_ui.approval.rule_on.contains(id)
            && request.rule_switch(a.rules, &a.always_asks)
        {
            let command = match &self.crew_ui.approval.rule_command {
                Some((rid, command)) if rid == id => command.clone(),
                _ => crate::ids::uuid(),
            };
            self.crew_ui.approval.rule_command = Some((id.to_owned(), command.clone()));
            self.crew_ui.approval.busy.insert(id.to_owned());
            log::info!("[crew.approvals] save a rule from a request and allow it once");
            self.raw_call_with_command_id(
                "crew_rule_from_request",
                json!({"requestId": id}),
                command,
                |_| Pending::Crew(Call::Approval(ApprovalCall::Rule(id.to_owned()))),
            );
            return;
        }
        let option = match act {
            Act::Allow => offer.allow.map(|(o, _)| o),
            Act::Reject => offer.reject.map(|(o, _)| o),
        };
        let Some(option) = option else { return };
        self.crew_ui.approval.busy.insert(id.to_owned());
        self.crew_ui.approvals.errors.remove(id);
        log::info!("[crew.approvals] answer a request: {act:?}");
        // The chat on screen holds this prompt: answer through it so its card drops too.
        if self.session.chat.acp.pending_permissions.contains_key(id) {
            self.acp_step(Event::RespondPermission(id.to_owned(), Some(option)));
            return;
        }
        self.command(
            WsRequestType::RespondPermission,
            json!({"agentId": request.agent_id, "requestId": id, "optionId": option}),
            Pending::Crew(Call::Approval(ApprovalCall::Respond(id.to_owned()))),
        );
    }

    pub fn crew_approval_rule_toggle(&mut self, id: &str) {
        let on = &mut self.crew_ui.approval.rule_on;
        if !on.remove(id) {
            on.insert(id.to_owned());
        }
    }

    /// Edit: an inline field seeded with the draft, when the host sent one.
    pub fn crew_approval_edit_open(&mut self, id: &str) {
        if self.crew_ui.approvals.view_only {
            return;
        }
        let Some(seed) = self.crew_ui.approvals.get(id).map(|r| r.edit_seed()) else {
            return;
        };
        self.crew_ui.approvals.errors.remove(id);
        self.crew_ui.approval.editing = Some(id.to_owned());
        self.crew_ui.approval.edit = TextEdit::new(&seed);
    }

    pub fn crew_approval_edit_cancel(&mut self) {
        self.crew_ui.approval.editing = None;
        self.crew_ui.approval.edit = TextEdit::default();
    }

    /// Send edited: the host rejects the tool and queues the text as the user's follow-up.
    pub fn crew_approval_edit_submit(&mut self) {
        let Some(id) = self.crew_ui.approval.editing.clone() else { return };
        if self.crew_ui.approval.busy.contains(&id) {
            return;
        }
        let text = self.crew_ui.approval.edit.text.clone();
        if text.trim().is_empty() {
            self.crew_ui.approvals.errors.insert(id, "Write the version to send first.".into());
            return;
        }
        if text.len() > MAX_EDIT_BYTES {
            self.crew_ui.approvals.errors.insert(id, "Keep it under 8 KB.".into());
            return;
        }
        let command = match &self.crew_ui.approval.edit_command {
            Some((rid, t, command)) if rid == &id && t == &text => command.clone(),
            _ => crate::ids::uuid(),
        };
        self.crew_ui.approval.edit_command = Some((id.clone(), text.clone(), command.clone()));
        self.crew_ui.approval.busy.insert(id.clone());
        self.crew_ui.approvals.errors.remove(&id);
        log::info!("[crew.approvals] send an edited version ({} bytes)", text.len());
        self.raw_call_with_command_id(
            "crew_request_edit",
            json!({"requestId": id, "text": text}),
            command,
            |_| Pending::Crew(Call::Approval(ApprovalCall::Edit(id.clone()))),
        );
    }

    /// An `answer` through the chat's prompt was refused: a device that may not approve
    /// turns the cards read-only.
    pub(crate) fn crew_answer_refused(&mut self, request_id: &str, error: &WsError) {
        self.crew_ui.approval.busy.remove(request_id);
        if error.code == APPROVE_NOT_ALLOWED {
            log::warn!("[crew.approvals] this device may not approve");
            self.crew_ui.approvals.view_only = true;
        }
    }

    pub(crate) fn crew_approval_reply(&mut self, call: ApprovalCall, result: Result<Option<Value>, WsError>) {
        let a = &mut self.crew_ui.approvals;
        match call {
            ApprovalCall::AlwaysAsks => match result {
                Ok(Some(v)) => a.set_always_asks(&v),
                Ok(None) => {}
                Err(e) => log::info!("[crew.approvals] no always-asks list: {}", e.code),
            },
            ApprovalCall::Rules => match result {
                Ok(v) => {
                    a.rules = Support::Yes;
                    // The four mutations ship together on the host (B9).
                    if a.edit == Support::Unknown {
                        a.edit = Support::Yes;
                    }
                    if let Some(v) = v {
                        a.note_rules(&v);
                    }
                }
                Err(e) if e.code == CLOSED => {}
                Err(e) => {
                    log::info!("[crew.approvals] rules unavailable: {}", e.code);
                    a.rules = Support::No;
                    a.edit = Support::No;
                }
            },
            ApprovalCall::Respond(id) => {
                self.crew_ui.approval.busy.remove(&id);
                if let Err(e) = result {
                    self.crew_approval_failed(&id, &e, "Could not send your answer. Try again.");
                }
            }
            ApprovalCall::Rule(id) => {
                self.crew_ui.approval.busy.remove(&id);
                match result {
                    Ok(v) => {
                        self.crew_ui.approval.rule_command = None;
                        self.crew_ui.approval.rule_on.remove(&id);
                        if let Some(v) = v {
                            self.crew_ui.approvals.note_rules(&v);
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
                        self.crew_approval_failed(&id, &e, "Could not save the rule, so nothing was sent.");
                    }
                }
            }
            ApprovalCall::Edit(id) => {
                self.crew_ui.approval.busy.remove(&id);
                match result {
                    Ok(v) => {
                        self.crew_ui.approval.edit_command = None;
                        self.crew_approval_edit_cancel();
                        if let Some(v) = v.filter(|v| v.get("requests").is_some()) {
                            self.crew_requests_watched(&v);
                        }
                    }
                    Err(e) => {
                        if e.code != CLOSED {
                            self.crew_ui.approval.edit_command = None;
                        }
                        if e.code == FOLLOW_UP_NOT_DELIVERED {
                            log::warn!("[crew.approvals] edit answered but its follow-up was not sent");
                            self.crew_approval_edit_cancel();
                            self.crew_ui.approvals.errors.insert(id, FOLLOW_UP_COPY.to_owned());
                            return;
                        }
                        if unknown_command(&e.code, &e.message) {
                            self.crew_ui.approvals.edit = Support::No;
                            self.crew_approval_edit_cancel();
                            return;
                        }
                        self.crew_approval_failed(&id, &e, "Could not send the edited version. Try again.");
                    }
                }
            }
        }
    }

    fn crew_approval_failed(&mut self, id: &str, e: &WsError, fallback: &str) {
        log::warn!("[crew.approvals] refused: {}", e.code);
        if e.code == APPROVE_NOT_ALLOWED {
            self.crew_ui.approvals.view_only = true;
            return;
        }
        if unknown_command(&e.code, &e.message) {
            return;
        }
        let message = if e.code == CLOSED || e.message.is_empty() { fallback } else { e.message.as_str() };
        self.crew_ui.approvals.errors.insert(id.to_owned(), message.to_owned());
    }
}
