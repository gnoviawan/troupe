//! The composer's agent and model selector: the desktop panel (search, agent tabs, one model
//! list, the active model's options, the context bar and the account) and the phone's sheet.
//!
//! Shared by both the chat composer and the launcher composer. Pure projection state comes
//! from `model::selector`; this module renders the Rune view and forwards user actions via
//! [`SelectorHooks`].

pub mod account;
pub mod chip;
pub mod flyout;
pub mod options;
pub mod panel;
pub mod rows;
#[doc(hidden)]
pub mod samples;
pub mod setup;
pub mod sheet;
pub mod states;
pub mod tabs;

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use model::selector::{AgentTab, ChoiceSection, PanelProjection, SetupPhase};
use rune::{TextEdit, Tx};

use super::account_chip::{AccountAct, AccountChipView};
use crate::agent_icon::{AgentIconData, AgentIcons};

pub(super) use chip::chip_size;
pub use chip::{ChipRoom, handoff_line, selector_chip};
pub use flyout::flyout_focus_keys;
pub use panel::selector_panel;
pub use rows::tab_icon_data;
pub use tabs::{tab_room, tab_width};

/// One advertised auth method for in-picker sign-in (`AuthMethod`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthMethodView {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    /// `"agent"`, `"terminal"`, `"api-key"`, `"gateway"`, or guidance-only.
    pub kind: String,
}

/// Sign-in controls shown inside `PanelAgentSetup` or `OtherAgentSignIn`.
pub struct SignInView<'a> {
    pub config_id: String,
    pub agent_name: String,
    pub methods: Vec<AuthMethodView>,
    pub signing_in_method: Option<String>,
    pub api_key_edit: &'a TextEdit,
    pub gateway_url_edit: &'a TextEdit,
    pub gateway_key_edit: &'a TextEdit,
    /// The Factory API key form is open under the auth methods.
    pub factory_open: bool,
    pub factory_saving: bool,
    pub factory_key_edit: &'a TextEdit,
}

impl SignInView<'_> {
    /// The methods a button runs: those the agent runs in place first, then a terminal's; each
    /// group keeps the agent's order (`byInPlaceFirst`).
    fn runnable(&self) -> Vec<&AuthMethodView> {
        let mut runnable: Vec<_> =
            self.methods.iter().filter(|m| (m.kind == "agent" || m.kind == "terminal") && m.id != "factory-api-key").collect();
        runnable.sort_by_key(|m| m.kind == "terminal");
        runnable
    }

    /// What the first button does, said under the buttons.
    fn note(&self) -> Option<String> {
        Some(if self.runnable().first()?.kind == "terminal" {
            "Opens a sign-in terminal on this server.".to_owned()
        } else {
            format!("{} opens its sign-in page. Come back here when you are done.", self.agent_name)
        })
    }
}

/// In-picker agent setup view (`PanelAgentSetup`).
pub struct SetupView<'a> {
    pub tab: AgentTab,
    pub phase: SetupPhase,
    pub command: Option<String>,
    pub sign_in: Option<SignInView<'a>>,
}

/// Context window summary row inside the panel (`ContextSummary`).
#[derive(Clone, Debug, PartialEq)]
pub struct ContextSummaryView {
    pub conversation_used: f64,
    pub conversation_size: f64,
    pub percent: f64,
    /// The whole window (`totalSize`), setup included.
    pub total_size: f64,
    /// The reported cost, formatted, for the row's hover text.
    pub cost: Option<String>,
}

impl ContextSummaryView {
    /// The row's `title`: "Context window: 200K tokens. 150K remaining. Reported cost: $0.12."
    pub fn title(&self) -> String {
        let remaining = (self.conversation_size - self.conversation_used).max(0.0);
        let cost = self.cost.as_ref().map(|c| format!(" Reported cost: {c}.")).unwrap_or_default();
        format!(
            "Context window: {} tokens. {} remaining.{cost}",
            super::controls::token_count(self.total_size),
            super::controls::token_count(remaining)
        )
    }
}

/// Everything the selector's chip and its desktop panel draw.
pub struct SelectorSpec<'a> {
    pub key: String,
    pub open: bool,
    pub disabled: bool,
    pub touch: bool,
    pub search_edit: &'a TextEdit,
    pub projection: PanelProjection,
    pub model_value: Option<String>,
    /// Shown on the trigger pill beside the model name when not armed.
    pub effort_name: Option<String>,
    pub pill_label: String,
    pub pill_aria: String,
    pub armed: bool,
    /// The armed target's name: whom the next message goes to.
    pub armed_name: Option<String>,
    /// The composer's own agent, armed or not: its tab carries the dot while another is viewed.
    pub current_config_id: Option<String>,
    /// The panel opens under the chip (the launcher, whose composer has the room there).
    pub opens_below: bool,
    /// The account the composer's own agent runs; none for an agent without accounts.
    pub account: Option<AccountChipView>,
    /// Effort, Context window and Fast mode of the active model.
    pub edit_sections: Vec<ChoiceSection>,
    /// Remaining generic session options in the panel footer.
    pub rest_sections: Vec<ChoiceSection>,
    pub context_summary: Option<ContextSummaryView>,
    pub capabilities: Option<String>,
    pub pinned_name: String,
    /// Set of `favorite_id` keys currently starred.
    pub starred_ids: BTreeSet<String>,
    /// The option whose flyout is open.
    pub open_flyout: Option<String>,
    /// When set, replaces the list body with `PanelAgentSetup`.
    pub setup: Option<SetupView<'a>>,
    /// The model a busy chat asks about before it switches to it.
    pub confirm_model: Option<String>,
    /// The sign-in of the viewed agent whose models could not load, when it asks for one.
    pub other_sign_in: Option<SignInView<'a>>,
    /// Per-config status badge (`"Not set up"`, `"Install"`, `"Update"`, etc.).
    pub badges: BTreeMap<String, String>,
    /// Configs whose group is `AgentGroup::Setup`.
    pub not_set_up: BTreeSet<String>,
    /// Configs with an available registry update.
    pub update_agent_ids: BTreeSet<String>,
    /// The viewed provider may re-read its cached catalog.
    pub can_refresh_models: bool,
    /// A model-catalog refresh for the viewed provider is in flight.
    pub models_refreshing: bool,
    /// Highlighted row index in search results.
    pub highlight: usize,
    pub empty_chat: bool,
    pub turn_busy: bool,
    pub current_agent_name: String,
    /// Phone composers open `MobileModelSheet` instead of the desktop popover.
    pub phone_sheet: bool,
    /// The shared agent-logo cache (`State::agent_icons`); `None` draws uncached.
    pub agent_icons: Option<&'a AgentIcons>,
    /// The trigger's agent (`AgentGlyph`'s `templateId`/`icon`): the armed target, else the
    /// composer's own agent.
    pub chip_icon: Option<AgentIconData>,
}

impl SelectorSpec<'_> {
    /// The account to show with the models: none while a switch waits, since it belongs to the
    /// agent that runs the chat now, not to the armed one.
    fn shown_account(&self) -> Option<&AccountChipView> {
        self.account.as_ref().filter(|_| !self.armed)
    }
}

/// A key the search field hands to the panel (`onSearchKeyDown`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavKey {
    Enter,
    Down,
    Up,
    Escape,
}

/// Every user interaction emitted by the desktop selector chip and panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SelectorAct {
    Open(bool),
    SearchChanged,
    SearchKey(NavKey),
    SelectTab(String),
    ShowMore,
    OpenSetup(String),
    SetupBack,
    SetupStart,
    SetupRetry,
    Install(String),
    PickModel {
        config_id: Option<String>,
        model_id: String,
        values: Option<BTreeMap<String, String>>,
    },
    ToggleFavorite {
        config_id: String,
        model_id: String,
        options: Option<BTreeMap<String, String>>,
        in_favorites: bool,
    },
    ToggleFlyout(Option<String>),
    SetOption {
        option_id: String,
        value: String,
    },
    ToggleOption {
        option_id: String,
        checked: bool,
    },
    RetryModels,
    RefreshModels,
    StatusSignIn,
    SignInMethod {
        config_id: String,
        method_id: String,
    },
    SignInApiKey {
        config_id: String,
        method_id: String,
    },
    SignInGateway {
        config_id: String,
        method_id: String,
    },
    /// Show the inline Factory API key form.
    OpenFactoryKey { config_id: String },
    /// Validate and store the typed Factory key, then reconnect.
    SaveFactoryKey { config_id: String },
    /// Hide the form and drop the typed key.
    CancelFactoryKey,
    Wait,
    CancelTurnAndSwitch,
    CancelSwitch,
    OpenSheet,
    /// The account row or a row of its list, for the provider the row names.
    Account { provider: &'static str, act: AccountAct },
}

type EditAccess<S> = Rc<dyn for<'a> Fn(&'a mut S) -> &'a mut TextEdit>;
pub type OnSelector<S> = Rc<dyn Fn(&mut S, SelectorAct, &mut Tx)>;

/// Callbacks wiring the desktop selector panel into app state.
pub struct SelectorHooks<S> {
    pub act: OnSelector<S>,
    pub search_edit: EditAccess<S>,
    pub api_key_edit: EditAccess<S>,
    pub gateway_url_edit: EditAccess<S>,
    pub gateway_key_edit: EditAccess<S>,
    pub factory_key_edit: EditAccess<S>,
}

impl<S> Clone for SelectorHooks<S> {
    fn clone(&self) -> Self {
        Self {
            act: self.act.clone(),
            search_edit: self.search_edit.clone(),
            api_key_edit: self.api_key_edit.clone(),
            gateway_url_edit: self.gateway_url_edit.clone(),
            gateway_key_edit: self.gateway_key_edit.clone(),
            factory_key_edit: self.factory_key_edit.clone(),
        }
    }
}

#[cfg(test)]
#[path = "panel_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "sheet_tests.rs"]
mod sheet_tests;
