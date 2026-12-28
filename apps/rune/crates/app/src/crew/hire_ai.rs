//! The AI somebody new thinks with, and what is known about its sign-in. The hire form, the sheet
//! that changes an AI and About's Brain say it in the same words, from the account lists that
//! Settings and first run read.

use model::settings::account_chip::{account_for, find_account, provider_for_config};
use model::settings::accounts::Readiness;

use super::hire_form::Editor;
use crate::State;
use crate::composer::{AgentConfig, Host};
use crate::settings_accounts::Target;

/// The agent the hire form tags Recommended: the installed Claude agent.
pub(super) fn recommended_agent(agents: &[AgentConfig]) -> Option<&str> {
    agents
        .iter()
        .find(|a| a.id.to_lowercase().contains("claude") || a.name.to_lowercase().contains("claude"))
        .map(|a| a.id.as_str())
}

/// Whether an AI is signed in, and the words for it.
pub(super) struct SignInKnown {
    pub words: String,
    /// The account "Sign in" is for, when it is missing.
    pub missing: Option<Target>,
}

impl Editor {
    /// The user chose the AI, or something that comes with it.
    fn ai_chosen(&self) -> bool {
        self.agent_picked || self.profile.is_some() || !self.model.is_empty() || self.thinking.is_some()
    }
}

impl State {
    /// The AI somebody new starts on: the one the user picked or used last, which first run's
    /// Continue counts as. With none, the recommended one, then the first.
    pub(crate) fn new_hire_agent(&self) -> Option<&AgentConfig> {
        let agents = &self.session.composer.agents;
        let last = [self.session.composer.picked.as_deref(), self.first_run.agent.as_deref(), recommended_agent(agents)];
        last.into_iter().flatten().find_map(|id| agents.iter().find(|a| a.id == id)).or_else(|| agents.first())
    }

    pub(super) fn new_hire_agent_id(&self) -> String {
        self.new_hire_agent().map(|a| a.id.clone()).unwrap_or_default()
    }

    /// The saved agents or the last pick arrived, maybe after the form opened. A form on which
    /// nobody chose an AI starts on the right one.
    pub(crate) fn crew_agents_loaded(&mut self) {
        let agent = self.new_hire_agent_id();
        if agent.is_empty() {
            return;
        }
        if let Some(e) = self.open_hire().filter(|e| e.agent.is_empty() || !e.ai_chosen()) {
            e.pick_agent(&agent);
        }
    }

    /// Asks once for the accounts `agent` signs in with. The open page shows them when they come.
    pub(super) fn sign_in_read(&mut self, agent: &str) {
        let Some(provider) = provider_for_config(agent) else { return };
        let group = self.account_group_mut(provider);
        if group.snapshot.is_some() || group.loading || group.error.is_some() {
            return;
        }
        group.loading = true;
        self.accounts_reload(provider);
    }

    /// What is known about the sign-in of `agent`, called `name` on screen: for `chat` when it has
    /// an account of its own. None while nothing is known, and for an AI Troupe can't look into.
    pub(super) fn sign_in_known(&self, agent: &str, name: &str, chat: Option<&str>) -> Option<SignInKnown> {
        let provider = provider_for_config(agent)?;
        let group = self.account_group(provider);
        let snapshot = group.snapshot.as_ref().filter(|_| group.error.is_none())?;
        let project = chat.and_then(|chat| self.project_of(&Host::Chat(chat.to_owned()))).unwrap_or_default();
        let id = account_for(snapshot, &project, chat)?;
        let account = find_account(snapshot, &id)?;
        match Readiness::of(account, group.usage.get(&id)) {
            Readiness::Ready => Some(SignInKnown { words: format!("Uses the {name} sign-in on your computer"), missing: None }),
            Readiness::SignedOut => {
                let account = account.get("name").and_then(serde_json::Value::as_str).unwrap_or(&id).to_owned();
                Some(SignInKnown {
                    words: format!("{name} isn't signed in on your computer"),
                    missing: Some(Target { provider, id, name: account }),
                })
            }
            Readiness::Unconfirmed => None,
        }
    }
}

#[cfg(test)]
#[path = "hire_ai_tests.rs"]
mod tests;
