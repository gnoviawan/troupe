//! Whether an Antigravity agent exists to sign a new account in with: a saved config, or a
//! ready entry of the host's catalog, which the host resolves itself. The Add flow checks
//! this before it creates the account.

use model::selector::{AgentStatus, StoredConfig};
use model::settings::accounts::Provider;
use rune::{El, row};
use theme::Tokens;
use ui::settings::{Tone, toned_notice};
use ui::{Button, ButtonSize, ButtonVariant};

use super::Step;
use crate::State;
use crate::composer_selector::SelectorCall;
use crate::settings_accounts::sign_in_config_id;
use crate::sync::Pending;

pub(super) const MISSING: &str = "The Antigravity agent is not installed on this host. Install it in Settings → Agents, then add the account.";
const UNCHECKED: &str = "Troupe could not check whether the Antigravity agent is installed. Try again.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Availability {
    Ready,
    /// The catalog read is out.
    Checking,
    Missing,
    /// No catalog could be read.
    Unknown,
}

impl State {
    /// The launch config of the catalog's ready Antigravity entry.
    pub(super) fn antigravity_catalog_config(&self) -> Option<StoredConfig> {
        let id = sign_in_config_id(Provider::Antigravity);
        self.agent_entries()
            .into_iter()
            .find(|entry| entry.config_id == id && entry.status == AgentStatus::Ready)
            .and_then(|entry| entry.config)
    }

    fn catalog_read_out(&self) -> bool {
        self.session.sync.pending.values().any(|call| matches!(call, Pending::Selector(SelectorCall::ReadAcpCatalog)))
    }

    pub(super) fn antigravity_availability(&self) -> Availability {
        if self.provider_sign_in_config(Provider::Antigravity).is_ok() || self.antigravity_catalog_config().is_some() {
            Availability::Ready
        } else if self.catalog_read_out() {
            Availability::Checking
        } else if self.session.composer.selector.acp_catalog.is_some() {
            Availability::Missing
        } else {
            Availability::Unknown
        }
    }

    /// The Accounts page opened. A catalog without a ready Antigravity agent is read again,
    /// since the agent may have been installed since.
    pub(crate) fn accounts_load_catalog(&mut self) {
        match self.antigravity_availability() {
            Availability::Missing => self.refresh_acp_catalog(),
            _ => self.fetch_acp_catalog(),
        }
    }

    /// Whether the Add flow may create its account now. When it may not, the flow waits for
    /// the catalog or says why.
    pub(super) fn accounts_agent_ready_for_add(&mut self) -> bool {
        if self.antigravity_availability() == Availability::Unknown {
            self.fetch_acp_catalog();
        }
        self.settle_add_availability()
    }

    fn settle_add_availability(&mut self) -> bool {
        let availability = self.antigravity_availability();
        let Some(flow) = &mut self.accounts_ui.add else {
            return false;
        };
        flow.awaiting_agent = availability == Availability::Checking;
        flow.busy = flow.awaiting_agent;
        flow.error = match availability {
            Availability::Ready => return true,
            Availability::Checking => None,
            Availability::Missing => {
                log::info!("[settings.Accounts] antigravity add refused: no agent is installed");
                Some(MISSING.to_owned())
            }
            Availability::Unknown => {
                log::warn!("[settings.Accounts] antigravity add held: the agent catalog is not available");
                Some(UNCHECKED.to_owned())
            }
        };
        false
    }

    /// The catalog read answered: an Add flow that waited for it goes on.
    pub(crate) fn accounts_catalog_settled(&mut self) {
        let waiting = self.accounts_ui.add.as_ref().is_some_and(|flow| flow.awaiting_agent && flow.step == Step::Name);
        if waiting && self.settle_add_availability() {
            self.accounts_submit_name();
        }
    }

    /// Leave the dialog for Settings → Agents.
    fn accounts_open_agents(&mut self) {
        log::info!("[settings.Accounts] opening the Agents page to install Antigravity");
        self.accounts_close_sign_in();
        self.accounts_close_add();
        self.open_settings(Some(model::settings::agents::PAGE));
    }
}

fn install_button(t: &'static Tokens, variant: ButtonVariant) -> El {
    Button::new("Open Settings → Agents")
        .variant(variant)
        .size(ButtonSize::Sm)
        .build(t)
        .key("open-agents")
        .on_press(|s: &mut State| s.accounts_open_agents())
}

/// Only the Accounts page offers the way to install a missing agent: onboarding and
/// project settings have their own way out.
fn on_accounts_page(s: &State) -> bool {
    s.overlays.is_open(crate::settings_view::APP) && s.settings_page().id == crate::settings_accounts::PAGE
}

/// The way to install a missing agent, under an error.
pub(super) fn install_action(s: &State, t: &'static Tokens) -> Option<El> {
    on_accounts_page(s).then(|| row().key("install-agent").child(install_button(t, ButtonVariant::Outline)))
}

/// The way to install a missing agent, in place of the Add flow's Continue.
pub(super) fn install_instead(s: &State, t: &'static Tokens) -> Option<El> {
    on_accounts_page(s).then(|| install_button(t, ButtonVariant::Default))
}

/// What the Add flow's name step says about a missing agent.
pub(super) fn missing_notice(t: &'static Tokens) -> El {
    toned_notice(t, "agent-missing", Tone::Warning, MISSING)
}
