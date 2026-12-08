//! Host-minted Computer Use consent tickets (`parseComuConsentTicket` in
//! `lib/comu-policy-api.ts`, `addPendingConsent` / `removePendingConsent` in
//! `stores/comu-control-store.ts`). They ride the permission request contract, but the agent
//! never sees them: the chat shows `ComuConsentCard` instead of an approval card.

use serde_json::{Value, json};

use super::approvals::PermissionRequestEvent;
use super::{Effect, State};

const HOST_TICKET_PREFIX: &str = "host:";
const OPTION_IDS: [&str; 3] = ["allow_session", "allow_project", "deny"];
const ACTIONS: [&str; 3] = ["drive_app", "foreground_desktop", "clipboard_read"];

/// `parseComuConsentTicket`: the ticket a permission request carries, or None for an agent's
/// or the browser's request.
pub(crate) fn comu_ticket(event: &PermissionRequestEvent) -> Option<Value> {
    if !event.request_id.starts_with(HOST_TICKET_PREFIX) || event.session_id.is_empty() {
        return None;
    }
    let comu = event
        .meta
        .as_ref()?
        .get("termul")
        .filter(|termul| termul.get("origin_kind").and_then(Value::as_str) == Some("comu"))?
        .get("comu")
        .filter(|comu| comu.is_object())?;
    let app_name = comu.get("appName")?.as_str()?;
    let app_id = comu.get("appId")?.as_str()?;
    let action = comu.get("action").and_then(Value::as_str).filter(|a| ACTIONS.contains(a)).unwrap_or("drive_app");
    let tool_name = comu.get("toolName").and_then(Value::as_str).unwrap_or("comu_click");
    let offered: Vec<&str> = event
        .options
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|o| o.get("optionId")?.as_str())
        .filter_map(|id| OPTION_IDS.iter().find(|known| **known == id).copied())
        .collect();
    Some(json!({
        "requestId": event.request_id,
        "sessionId": event.session_id,
        "appName": app_name,
        "appId": app_id,
        "action": action,
        "toolName": tool_name,
        "options": if offered.is_empty() { OPTION_IDS.to_vec() } else { offered },
    }))
}

impl State {
    /// `addPendingConsent`: hold the ticket and, when a pane holds the session's chat tab,
    /// bring it forward.
    pub(crate) fn on_comu_consent_ticket(&mut self, ticket: Value, fx: &mut Vec<Effect>) {
        let request_id = ticket["requestId"].as_str().unwrap_or_default().to_owned();
        let session_id = ticket["sessionId"].as_str().unwrap_or_default().to_owned();
        self.pending_comu_consents.insert(request_id, ticket);
        if self.book.open_chat_tabs.contains(&session_id) {
            fx.push(Effect::info("comu-control-store", "[comu] consent ticket activated its chat tab".to_owned()));
            fx.push(Effect::RevealChatTab { session_id });
        }
    }
}

#[cfg(test)]
#[path = "comu_consent_tests.rs"]
mod tests;
