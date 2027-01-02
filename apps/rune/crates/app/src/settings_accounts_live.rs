//! `claude_usage_update`: a running Claude agent reported new limits of its Account, or lost
//! its login.

use model::settings::accounts::Provider;
use serde_json::Value;

use crate::State;

/// Whether an `agents` watch delta carries live account usage.
pub(crate) fn is_usage_push(delta: &Value) -> bool {
    matches!(delta["event"].as_str(), Some("codex_usage_update" | "claude_usage_update"))
}

impl State {
    pub(crate) fn usage_pushed(&mut self, mut delta: Value) {
        let payload = delta["payload"].take();
        if delta["event"] == "claude_usage_update" {
            self.claude_usage_pushed(payload);
        } else {
            self.codex_usage_pushed(payload);
        }
    }

    fn claude_usage_pushed(&mut self, mut payload: Value) {
        let p = Provider::Claude;
        if let Some(id) = payload["invalidated"].as_str() {
            // The host dropped its read. Its own probes say whether the login is gone.
            log::info!("[accounts] the host dropped a Claude account's usage; reading it again");
            let group = self.account_group_mut(p);
            group.usage.remove(id);
            if group.snapshot.is_some() {
                self.accounts_reload(p);
                self.accounts_usage(p, false);
            }
            return;
        }
        let read = std::iter::once(payload["usage"].take());
        self.account_group_mut(p).take_usage(read, crate::ids::now_ms());
    }
}
