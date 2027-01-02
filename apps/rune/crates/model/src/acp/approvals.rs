//! Prompts that wait on the user: permission requests, `ask_user`
//! questions, elicitations, and the host's browser consent tickets. Port of
//! the request handlers in `slices/prompt.ts`, of `child-approvals.ts`, and
//! of `parseBrowserConsentTicket` in `lib/browser-consent-api.ts`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::subagent::{Reader, SubagentState};
use super::types::Object;
use super::{Effect, State, clamp, js};

pub const HOST_TICKET_PREFIX: &str = "host:";
const OPTION_IDS: [&str; 3] = ["allow_session", "allow_project", "deny"];
const ACTIONS: [&str; 7] = [
    "navigate",
    "local_network",
    "password_submit",
    "payment_submit",
    "upload",
    "download",
    "tainted_exfil",
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingPermission {
    pub request_id: String,
    pub agent_id: String,
    pub session_id: String,
    pub options: Value,
    /// The call the request is about, clamped; `null` when it could not be kept.
    pub tool_call: Option<Object>,
    /// Counts up with each request that comes to wait ([`State::hold_permission`]).
    #[serde(skip)]
    pub arrived: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingQuestion {
    pub question_id: String,
    pub agent_id: String,
    pub session_id: String,
    pub question: Value,
    pub options: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_free_text: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multi_select: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingElicitation {
    pub request_id: String,
    pub agent_id: String,
    pub session_id: String,
    pub mode: Value,
    pub message: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub fields: Vec<Object>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_other: Option<bool>,
}

/// Something that raised a prompt in a session, as an agent.
trait Raised {
    fn session_id(&self) -> &str;
    fn agent_id(&self) -> &str;
}

macro_rules! raised {
    ($($kind:ty),*) => {$(
        impl Raised for $kind {
            fn session_id(&self) -> &str {
                &self.session_id
            }
            fn agent_id(&self) -> &str {
                &self.agent_id
            }
        }
    )*};
}
raised!(PendingPermission, PendingQuestion, PendingElicitation);

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRequestEvent {
    #[serde(default)]
    pub agent_id: String,
    pub session_id: String,
    pub request_id: String,
    #[serde(default)]
    pub tool_call: Option<Object>,
    #[serde(default)]
    pub options: Value,
    #[serde(rename = "_meta", default)]
    pub meta: Option<Value>,
    /// The native subagent this request belongs to (`child_requests`).
    #[serde(default)]
    pub subagent_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionRequestEvent {
    #[serde(default)]
    pub agent_id: String,
    pub session_id: String,
    pub question_id: String,
    #[serde(default)]
    pub question: Value,
    #[serde(default)]
    pub options: Value,
    #[serde(default)]
    pub allow_free_text: Option<bool>,
    #[serde(default)]
    pub multi_select: Option<bool>,
    /// The native subagent this request belongs to (`child_requests`).
    #[serde(default)]
    pub subagent_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionResolvedEvent {
    pub request_id: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionCancelledEvent {
    pub question_id: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ElicitationRequestEvent {
    #[serde(default)]
    pub agent_id: String,
    #[serde(default)]
    pub session_id: String,
    pub request_id: String,
    #[serde(default)]
    pub mode: Value,
    #[serde(default)]
    pub message: Value,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub fields: Option<Vec<Object>>,
    #[serde(default)]
    pub allow_other: Option<bool>,
    /// The native subagent this request belongs to (`child_requests`).
    #[serde(default)]
    pub subagent_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserTicketClosedEvent {
    #[serde(default)]
    pub request_id: Value,
}

/// `parseBrowserConsentTicket`: a host-originated browser consent ticket
/// riding the permission request contract, or `None`.
fn browser_ticket(event: &PermissionRequestEvent) -> Option<Value> {
    if !event.request_id.starts_with(HOST_TICKET_PREFIX) || event.session_id.is_empty() {
        return None;
    }
    let browser = event
        .meta
        .as_ref()?
        .get("termul")
        .filter(|termul| termul.get("origin_kind").and_then(Value::as_str) == Some("browser"))?
        .get("browser")
        .filter(|browser| browser.is_object() || browser.is_array())?;
    let origin = browser.get("origin")?.as_str()?;
    let target_url = browser.get("targetUrl")?.as_str()?;
    let action = browser
        .get("action")
        .and_then(Value::as_str)
        .filter(|action| ACTIONS.contains(action))
        .unwrap_or("navigate");
    let offered: Vec<&str> = event
        .options
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|option| option.get("optionId")?.as_str())
        .filter_map(|id| OPTION_IDS.iter().find(|known| **known == id).copied())
        .collect();
    let mut ticket = json!({
        "requestId": event.request_id,
        "sessionId": event.session_id,
        "origin": origin,
        "targetKind": if browser.get("targetKind").and_then(Value::as_str) == Some("file") { "file" } else { "web" },
        "targetUrl": target_url,
        "targetUrlBytes": browser.get("targetUrlBytes").filter(|n| n.is_number()).cloned()
            .unwrap_or_else(|| json!(js::len(target_url))),
        "action": action,
        "profile": if browser.get("profile").and_then(Value::as_str) == Some("ephemeral") { "ephemeral" } else { "global" },
        "options": if offered.is_empty() { OPTION_IDS.to_vec() } else { offered },
    });
    if let Some(name) = browser.get("fileName").and_then(Value::as_str) {
        ticket["fileName"] = json!(name);
    }
    if let Some(element) = browser.get("element").and_then(Value::as_str) {
        ticket["element"] = json!(element);
    }
    let file = browser
        .get("file")
        .filter(|file| file.is_object() || file.is_array());
    if let Some((name, bytes)) = file.and_then(|file| {
        Some((
            file.get("name")?.as_str()?,
            file.get("bytes").filter(|b| b.is_number())?,
        ))
    }) {
        ticket["file"] = json!({ "name": name, "bytes": bytes });
    }
    Some(ticket)
}

/// Drop the prompts `agent_id` raised in `session_id`; how many went.
fn drop_agent_prompts<T: Raised>(
    pending: &mut BTreeMap<String, T>,
    session_id: &str,
    agent_id: &str,
) -> usize {
    let before = pending.len();
    pending
        .retain(|_, prompt| !(prompt.session_id() == session_id && prompt.agent_id() == agent_id));
    before - pending.len()
}

impl State {
    /// `dismissSettledChildApprovals`: the card of an orchestrated run that
    /// settled dismisses the prompts its agent still had up in the session.
    pub(crate) fn dismiss_settled_child_approvals(
        &mut self,
        session_id: &str,
        call: &Object,
        fx: &mut Vec<Effect>,
    ) {
        let record = Reader {
            book: &mut self.book,
            fx,
        }
        .subagent(call);
        let Some(record) = record else {
            return;
        };
        let (true, SubagentState::Idle { .. }, Some(agent)) = (
            record.source == "orchestrated",
            &record.state,
            &record.agent,
        ) else {
            return;
        };
        let agent_id = agent.agent_id.as_str();
        let permissions = drop_agent_prompts(&mut self.pending_permissions, session_id, agent_id);
        let questions = drop_agent_prompts(&mut self.pending_questions, session_id, agent_id);
        let elicitations = drop_agent_prompts(&mut self.pending_elicitations, session_id, agent_id);
        if permissions + questions + elicitations == 0 {
            return;
        }
        fx.push(Effect::info(
            "acp.childApprovals",
            format!(
                "Dismissed {permissions} approval(s), {questions} question(s) and {elicitations} elicitation(s) of a settled orchestrated subagent"
            ),
        ));
    }

    pub(crate) fn on_permission_request(
        &mut self,
        event: PermissionRequestEvent,
        event_seq: Option<f64>,
        fx: &mut Vec<Effect>,
    ) {
        if self.book.history_covered(&event.session_id, event_seq) {
            return;
        }
        let child = event.subagent_id.as_deref();
        if !self.admit_child_request(&event.session_id, &event.request_id, child, event_seq) {
            return;
        }
        if let Some(ticket) = browser_ticket(&event) {
            self.on_browser_consent_ticket(ticket, fx);
            return;
        }
        if let Some(ticket) = super::comu_consent::comu_ticket(&event) {
            self.on_comu_consent_ticket(ticket, fx);
            return;
        }
        let asked = Err("Error: The ACP agent requested permission".to_owned());
        if self.settle_collector(&event.session_id, asked) {
            return;
        }
        if self.pending_permissions.contains_key(&event.request_id) {
            return;
        }
        let tool_call = event
            .tool_call
            .and_then(|call| clamp::tool_call(&mut self.book, fx, &event.session_id, call));
        self.hold_permission(PendingPermission {
            request_id: event.request_id,
            agent_id: event.agent_id,
            session_id: event.session_id,
            options: event.options,
            tool_call,
            arrived: 0,
        });
    }

    /// Put `pending` behind every request that waits already.
    pub(crate) fn hold_permission(&mut self, mut pending: PendingPermission) {
        self.book.permissions_arrived += 1;
        pending.arrived = self.book.permissions_arrived;
        self.pending_permissions
            .insert(pending.request_id.clone(), pending);
    }

    /// The permission requests that wait in `session_id`, the oldest first. The map has them by
    /// their ids, which say nothing about when they came.
    pub fn waiting_permissions(&self, session_id: &str) -> Vec<&PendingPermission> {
        let mut waiting: Vec<_> = self
            .pending_permissions
            .values()
            .filter(|pending| pending.session_id == session_id)
            .collect();
        waiting.sort_by_key(|pending| pending.arrived);
        waiting
    }

    /// `_onBrowserConsentTicket`: hold the ticket and, when a pane shows the
    /// session's chat tab, ask the workspace to bring it forward. The model
    /// does not know which tab is active, so the app skips an active one.
    fn on_browser_consent_ticket(&mut self, ticket: Value, fx: &mut Vec<Effect>) {
        let request_id = ticket["requestId"].as_str().unwrap_or_default().to_owned();
        let session_id = ticket["sessionId"].as_str().unwrap_or_default().to_owned();
        self.pending_browser_consents
            .insert(request_id.clone(), ticket);
        if self.book.open_chat_tabs.contains(&session_id) {
            fx.push(Effect::info(
                "acp-store:_onBrowserConsentTicket",
                format!(
                    "[acp] browser consent ticket activated chat tab (requestId={request_id}, sessionId={session_id})"
                ),
            ));
            fx.push(Effect::RevealChatTab { session_id });
        }
    }

    /// The host no longer waits for this request: an answer that fails later leaves its card gone.
    pub fn note_request_closed(&mut self, request_id: &str) {
        self.closed_consents.retain(|id| id != request_id);
        self.closed_consents.push_back(request_id.to_owned());
        if self.closed_consents.len() > 512 {
            self.closed_consents.pop_front();
        }
    }

    pub(crate) fn on_browser_ticket_closed(&mut self, event: BrowserTicketClosedEvent) {
        if let Some(request_id) = event.request_id.as_str() {
            self.note_request_closed(request_id);
            self.pending_comu_consents.remove(request_id);
            self.pending_browser_consents.remove(request_id);
        }
    }

    pub(crate) fn on_question_request(
        &mut self,
        event: QuestionRequestEvent,
        event_seq: Option<f64>,
    ) {
        if self.book.history_covered(&event.session_id, event_seq) {
            return;
        }
        let child = event.subagent_id.as_deref();
        if !self.admit_child_request(&event.session_id, &event.question_id, child, event_seq) {
            return;
        }
        let asked = Err("Error: The ACP agent asked an interactive question".to_owned());
        if self.settle_collector(&event.session_id, asked)
            || self.pending_questions.contains_key(&event.question_id)
        {
            return;
        }
        self.pending_questions.insert(
            event.question_id.clone(),
            PendingQuestion {
                question_id: event.question_id,
                agent_id: event.agent_id,
                session_id: event.session_id,
                question: event.question,
                options: event.options,
                allow_free_text: event.allow_free_text,
                multi_select: event.multi_select,
            },
        );
    }

    pub(crate) fn on_permission_resolved(&mut self, event: PermissionResolvedEvent) {
        self.note_request_closed(&event.request_id);
        self.forget_child_request(&event.request_id);
        self.pending_permissions.remove(&event.request_id);
    }

    pub(crate) fn on_question_cancelled(&mut self, event: QuestionCancelledEvent) {
        self.note_request_closed(&event.question_id);
        self.forget_child_request(&event.question_id);
        self.pending_questions.remove(&event.question_id);
    }

    pub(crate) fn on_elicitation_request(
        &mut self,
        event: ElicitationRequestEvent,
        event_seq: Option<f64>,
    ) {
        if !event.session_id.is_empty() && self.book.history_covered(&event.session_id, event_seq) {
            return;
        }
        let child = event.subagent_id.as_deref();
        if !self.admit_child_request(&event.session_id, &event.request_id, child, event_seq) {
            return;
        }
        let asked = Err("Error: The ACP agent requested more information".to_owned());
        if (!event.session_id.is_empty() && self.settle_collector(&event.session_id, asked))
            || self.pending_elicitations.contains_key(&event.request_id)
        {
            return;
        }
        // An older host sends options as strings; the contract is objects.
        let fields = event
            .fields
            .unwrap_or_default()
            .into_iter()
            .map(|mut field| {
                let options: Vec<Value> = field
                    .get("options")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|option| match option {
                        Value::String(text) => json!({ "value": text, "label": text }),
                        other => other,
                    })
                    .collect();
                field.insert("options".into(), Value::Array(options));
                field
            })
            .collect();
        self.pending_elicitations.insert(
            event.request_id.clone(),
            PendingElicitation {
                request_id: event.request_id,
                agent_id: event.agent_id,
                session_id: event.session_id,
                mode: event.mode,
                message: event.message,
                url: event.url,
                fields,
                allow_other: event.allow_other,
            },
        );
    }
}

/// `_onBrowserStopChanged`: the Stop control of the session's agent browser.
pub(crate) fn on_browser_stop_changed(event: &Value, fx: &mut Vec<Effect>) {
    let Some(session_id) = event
        .get("sessionId")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
    else {
        return;
    };
    fx.push(Effect::SetBrowserStopped {
        session_id: session_id.to_owned(),
        stopped: event.get("stopped") == Some(&Value::Bool(true)),
    });
}

const CONSENT_FAILED: &str = "Could not send the browser consent answer. Try again.";
const CONSENT_TOO_EARLY: &str = "That was too quick. Check the request, then choose again.";

impl State {
    /// `respondBrowserConsent`: the ticket leaves the queue while its answer
    /// is in flight.
    pub(crate) fn respond_browser_consent(
        &mut self,
        request_id: String,
        option_id: String,
        fx: &mut Vec<Effect>,
    ) {
        let Some(ticket) = self.pending_browser_consents.remove(&request_id) else {
            return;
        };
        let session_id = ticket["sessionId"].as_str().unwrap_or_default();
        let agent_id = self
            .sessions
            .get(session_id)
            .map(|session| session.agent_id.clone())
            .unwrap_or_default();
        fx.push(Effect::AnswerBrowserConsent {
            request_id,
            option_id,
            agent_id,
            ticket,
        });
    }

    /// The answer is over, with the host's reply or `None` for a failed
    /// call. A refused one puts the ticket back so the user can answer
    /// again; one that lost to another surface stays gone.
    pub(crate) fn on_browser_consent_answered(
        &mut self,
        command: Effect,
        reply: Option<&Value>,
        fx: &mut Vec<Effect>,
    ) {
        let Effect::AnswerBrowserConsent {
            request_id, ticket, ..
        } = command
        else {
            return;
        };
        let result = reply.map(|reply| reply.as_str().unwrap_or_default());
        let message = match result {
            Some("ok" | "stale") => return,
            Some("too_early") => CONSENT_TOO_EARLY,
            Some(_) | None => CONSENT_FAILED,
        };
        self.pending_browser_consents
            .entry(request_id.clone())
            .or_insert(ticket);
        fx.push(Effect::Toast {
            level: "error".into(),
            message: message.into(),
            detail: None,
        });
        if let Some(result) = result {
            fx.push(Effect::warn(
                "acp-store:respondBrowserConsent",
                format!("browser consent answer refused: requestId={request_id} result={result}"),
            ));
        }
    }
}
