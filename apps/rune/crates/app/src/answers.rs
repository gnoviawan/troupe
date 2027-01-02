//! The user's answers to the agent's prompts on their way to the host: the model drops the
//! prompt and asks for the command (`Effect::Answer`); a refusal hands it back. Also the
//! subagent panel's Stop (`useStopSubagent`), which React sends outside the store too.

use model::log_ids::redact_session_id;
use model::acp::Event;
use rune::{Key, KeyEvent};
use model::acp::answer::Answer;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::crew::approvals::with_files;
use crate::sync::Pending;

impl State {
    /// `respond_permission`, `answer_question` or `respond_elicitation`, ledgered.
    pub(crate) fn send_answer(&mut self, answer: Answer) {
        let agent_id = answer.agent_id().to_owned();
        let (kind, payload) = match &answer {
            Answer::Permission { pending, option_id } => (
                WsRequestType::RespondPermission,
                with_files(
                    json!({ "agentId": agent_id, "requestId": pending.request_id, "optionId": option_id }),
                    self.crew_files_answered(&pending.request_id),
                ),
            ),
            Answer::Question { pending, values } => (
                WsRequestType::AnswerQuestion,
                json!({ "agentId": agent_id, "questionId": pending.question_id, "values": (!values.is_empty()).then_some(values) }),
            ),
            Answer::Elicitation { pending, action, content } => (
                WsRequestType::RespondElicitation,
                json!({ "agentId": agent_id, "requestId": pending.request_id, "action": action, "content": content }),
            ),
        };
        log::info!("[chat] send {kind:?} to {agent_id}");
        self.command(kind, payload, Pending::Answer(Box::new(answer)));
    }

    /// The host's reply to an answer: a refusal puts the prompt back and says so.
    pub(crate) fn answer_settled(&mut self, answer: Answer, result: Result<Option<Value>, WsError>) {
        let Err(e) = result else { return };
        log::warn!("[chat] an answer was refused: {}: {}", e.code, e.message);
        let resolved = e.code == "already_resolved";
        let is_permission = matches!(&answer, Answer::Permission { .. });
        // The crew's card says what became of it.
        let mut on_a_card = false;
        if let Answer::Permission { pending, .. } = &answer {
            on_a_card = self.crew_answer_refused(&pending.request_id, &e);
        }
        // The host closed the request while the answer was out: there is nothing to try again.
        let closed = self.session.chat.acp.closed_consents.iter().any(|id| id == answer.request().0);
        if let Answer::Question { pending, .. } = &answer
            && !resolved
            && !closed
        {
            self.turn_answer_refused(&pending.question_id);
        }
        let title = match &answer {
            Answer::Permission { .. } => Some("Could not send the permission response. Try again."),
            Answer::Question { .. } => Some("Could not send your answer. Try again."),
            Answer::Elicitation { .. } => None,
        };
        self.acp_step(Event::AnswerFailed(answer, e.message.clone(), Some(e.code.clone())));
        if on_a_card || closed && !resolved {
            return;
        }
        if resolved && is_permission {
            let msg = if e.message.is_empty() {
                "This permission request was already answered."
            } else {
                e.message.as_str()
            };
            self.toasts.push(self.now, ui::overlay::ToastKind::Info, msg, None);
            return;
        }
        if let Some(title) = title.filter(|_| !resolved) {
            self.toast_error(title, "");
        }
    }

    /// `stop_subagent` for the record `subagent_id` of the chat `session_id`; the agent confirms
    /// by ending the record as cancelled.
    pub(crate) fn stop_subagent(&mut self, session_id: String, subagent_id: String) {
        let agent_id = self.session.chat.acp.sessions.get(&session_id).map(|s| s.agent_id.clone()).filter(|a| !a.is_empty());
        let Some(agent_id) = agent_id.filter(|_| !subagent_id.is_empty()) else {
            log::warn!("[chat] stop of a subagent without an agent or id in chat {session_id}", session_id = redact_session_id(&session_id));
            return;
        };
        log::info!("[chat] stopping subagent {} in chat {session_id}", subagent_id.chars().take(128).collect::<String>(), session_id = redact_session_id(&session_id));
        self.session.chat.reader.set_stopping(&subagent_id, true);
        let payload = json!({ "agentId": agent_id, "rootSessionId": session_id, "subagentId": subagent_id });
        self.call(WsRequestType::StopSubagent, payload, Pending::StopSubagent(subagent_id));
    }

    /// `respondBrowserConsent`: send exactly the option the user pressed for the host's ticket.
    /// The card leaves at once; a refusal other than a stale ticket brings it back.
    pub(crate) fn respond_browser_consent(&mut self, request_id: String, option_id: String) {
        let Some(ticket) = self.session.chat.acp.pending_browser_consents.remove(&request_id) else { return };
        let session = ticket.get("sessionId").and_then(Value::as_str).unwrap_or_default();
        let agent_id = self.session.chat.acp.sessions.get(session).map(|s| s.agent_id.clone()).unwrap_or_default();
        log::info!("[chat] browser consent {option_id} for {request_id}");
        let payload = json!({ "agentId": agent_id, "requestId": request_id, "optionId": option_id });
        self.command(WsRequestType::RespondPermission, payload, Pending::BrowserConsent(Box::new(ticket)));
    }

    /// The host's reply to a consent answer (`classify`): a stale ticket stays gone, a too-early
    /// or refused answer restores the card and says why.
    pub(crate) fn browser_consent_settled(&mut self, ticket: Value, result: Result<Option<Value>, WsError>) {
        let Err(e) = result else { return };
        let request_id = ticket.get("requestId").and_then(Value::as_str).unwrap_or_default().to_owned();
        log::warn!("[chat] browser consent answer refused: requestId={request_id} code={}", e.code);
        let message = match e.code.as_str() {
            "TICKET_NOT_FOUND" | "TICKET_ALREADY_RESOLVED" | "stale" | "already_resolved" => return,
            "TICKET_TOO_EARLY" | "rate_limited" => "That was too quick. Check the request, then choose again.",
            _ => "Could not send the browser consent answer. Try again.",
        };
        // The host closed the ticket while the answer was out: it stays gone.
        if self.session.chat.acp.closed_consents.contains(&request_id) {
            return;
        }
        self.session.chat.acp.pending_browser_consents.entry(request_id).or_insert(ticket);
        self.toast_error(message, "");
    }

    /// The host's answer to a stop: `already_ended` frees the button, a refusal says why.
    pub(crate) fn subagent_stop_settled(&mut self, subagent_id: String, result: Result<Option<Value>, WsError>) {
        match result {
            Ok(reply) => {
                if reply.as_ref().and_then(|r| r.get("outcome")).and_then(Value::as_str) == Some("already_ended") {
                    self.session.chat.reader.set_stopping(&subagent_id, false);
                }
            }
            Err(e) => {
                log::warn!("[chat] stop of subagent {subagent_id} failed: {}: {}", e.code, e.message);
                self.session.chat.reader.set_stopping(&subagent_id, false);
                self.toast_error("Couldn't stop the subagent", &e.message);
            }
        }
    }

    /// The question card's keys (`QuestionStepper`): a digit picks that option and the one after
    /// the last focuses Other; Enter sends the picks (the card moves between rows itself). Only while the chat on screen shows a question that is not
    /// minimised; the card's own Escape cancels it.
    pub(crate) fn question_key(&mut self, key: &KeyEvent, tx: &mut rune::Tx) -> bool {
        use ui::chat::approvals::{other_key, question_is_multi};
        if key.mods != rune::Mods::default() {
            return false;
        }
        let active = model::workspace::query(&self.session.workspace.store, model::workspace::Query::GetActiveTab);
        let model::workspace::Reply::Tab(Some(model::workspace::Tab::AgentChat { session_id, .. })) = active else {
            return false;
        };
        let Some(question) = self.session.chat.acp.pending_questions.values().find(|q| q.session_id == session_id).cloned() else {
            return false;
        };
        let id = question.question_id.clone();
        if self.session.chat.reader.picks.is_minimized(&id) {
            return false;
        }
        let count = question.options.as_array().map_or(0, Vec::len);
        let free = question.allow_free_text == Some(true);
        match &key.key {
            Key::Enter => {
                let multi = question_is_multi(&question);
                let values = self.session.chat.reader.picks.answer(&id, multi);
                if values.is_empty() {
                    return true;
                }
                log::info!("[chat] answer question {id}");
                self.session.chat.reader.picks.forget(&id);
                self.acp_step(Event::AnswerQuestion(id, values));
            }
            Key::Text(digit) => {
                let Some(n) = digit.parse::<usize>().ok().filter(|n| (1..=9).contains(n)) else {
                    return false;
                };
                if free && n == count + 1 {
                    tx.focus(other_key(&id), true);
                    return true;
                }
                let Some(value) = question.options.get(n - 1).and_then(|o| o.get("value")).and_then(Value::as_str) else {
                    return false;
                };
                let multi = question_is_multi(&question);
                self.session.chat.reader.picks.toggle(&id, value, multi);
            }
            _ => return false,
        }
        true
    }

    /// Stamps the permission request on screen for the phone's tap guard
    /// (`APPROVAL_ACTIVATION_GUARD_MS`): the one card the shown chat (the quick chat, else the
    /// active pane's) draws, while the window is visible. One that leaves the screen is
    /// stamped again when it returns. Notes as well which request each ordinary chat asks now, for
    /// the pause of one that takes the place of another.
    pub(crate) fn approval_guard_tick(&mut self, window_visible: bool) {
        let shown = if !window_visible {
            None
        } else if self.new_chat.quick.is_some() {
            match self.quick_chat_tab() {
                Some(model::workspace::Tab::AgentChat { session_id, .. }) => Some(session_id),
                _ => None,
            }
        } else {
            crate::view::active_chat_session(self)
        };
        let asks = shown.and_then(|id| crate::chat_docks::permission_request(self, &id).map(|p| p.request_id.clone()));
        let visible: Vec<String> = asks.into_iter().collect();
        // A chat of the crew has its own pause (`crew::approval_guard`).
        let acp = &self.session.chat.acp;
        let chats: std::collections::BTreeSet<&String> = acp.pending_permissions.values().map(|p| &p.session_id).collect();
        let ordinary = chats.into_iter().filter(|chat| !self.crew_asks_in(chat));
        let asked = ordinary.filter_map(|chat| Some((chat.clone(), crate::chat_docks::permission_request(self, chat)?.request_id.clone()))).collect();
        let now = ui::chat::subagents::now_ms();
        let picks = &mut self.session.chat.reader.picks;
        picks.stamp_shown(&visible, now);
        picks.note_asked(asked, now);
    }
}
