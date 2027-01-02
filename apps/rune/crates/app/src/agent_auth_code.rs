//! The paste-a-code form of the browser prompt (`pasteCode`): the sign-in page shows an
//! authorization code, and the user pastes that code or the full address the browser
//! landed on. The code is a credential: it goes to the host and is never logged.

use model::acp::Event;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::overlay::ToastKind;

use crate::State;
use crate::sync::Pending;

pub(super) const LABEL: &str = "Authorization code or full URL";
pub(super) const PLACEHOLDER: &str = "Paste the code or the full URL";
pub(super) const HINT: &str = "Copy the authorization code the page shows after you sign in. You can also paste the full address from the browser's address bar.";
const EMPTY: &str = "Paste the authorization code or the full URL from your browser.";

pub(super) fn asks_for_code(prompt: &Value) -> bool {
    prompt.get("pasteCode") == Some(&Value::Bool(true))
}

pub(super) fn description(name: &str) -> String {
    format!("Open the sign-in page in any browser and sign in to {name}. Then paste the authorization code, or the full URL your browser lands on, here.")
}

impl State {
    pub(super) fn agent_auth_asks_for_code(&self, agent_id: &str) -> bool {
        self.session.chat.acp.pending_sign_in.get(agent_id).is_some_and(asks_for_code)
    }

    pub(super) fn agent_auth_send_code(&mut self, agent_id: String, code: String) {
        if code.is_empty() {
            self.toasts.push(self.now, ToastKind::Error, EMPTY, None);
            return;
        }
        let browser = self.agent_auth.browsers.entry(agent_id.clone()).or_default();
        if browser.delivering {
            return;
        }
        browser.delivering = true;
        self.agent_auth.codes_out.insert(agent_id.clone());
        log::info!("[agent-auth] sending a pasted authorization code");
        self.command(WsRequestType::AcpDeliverAuthRedirect, json!({ "agentId": agent_id, "url": code }), Pending::AgentAuthRedirect(agent_id));
    }

    /// The host took the code, and `authenticate` settles next; or it refused the code and
    /// the user can correct it.
    pub(super) fn agent_auth_code_settled(&mut self, agent_id: String, result: Result<Option<Value>, WsError>) {
        if !self.agent_auth_asks_for_code(&agent_id) {
            // The sign-in ended or was cancelled first; its own outcome speaks.
            return;
        }
        let refusal = match result {
            Ok(reply) => {
                let status = reply.as_ref().and_then(|r| r.get("status")).and_then(Value::as_i64).unwrap_or_default();
                (!(200..400).contains(&status)).then(|| "Troupe could not use that code. Check it and try again.".to_owned())
            }
            Err(e) => {
                log::warn!("[agent-auth] the host refused a pasted authorization code: {}", e.code);
                Some(e.message)
            }
        };
        if let Some(refusal) = refusal {
            if let Some(browser) = self.agent_auth.browsers.get_mut(&agent_id) {
                browser.delivering = false;
            }
            self.toasts.push(self.now, ToastKind::Error, refusal, None);
            return;
        }
        log::info!("[agent-auth] the host took the authorization code");
        self.agent_auth.browsers.remove(&agent_id);
        self.accounts_code_sent(&agent_id);
        // A wrong code still fails `authenticate`, so the agent is not marked signed in here.
        self.acp_step(Event::ClearPendingSignIn(agent_id));
    }
}
