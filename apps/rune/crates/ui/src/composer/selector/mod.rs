//! The composer's agent and model selector: the desktop panel (a search over every provider,
//! the providers by icon beside one list, and the active model with its options) and the
//! phone's sheet, which is the same panel at a finger's size.
//!
//! Shared by both the chat composer and the launcher composer. Pure projection state comes
//! from `model::selector`; this module renders the Rune view and forwards user actions via
//! [`SelectorHooks`].

pub mod account;
pub mod chip;
pub mod flyout;
pub mod list;
pub mod opencode_connect;
mod options;
pub mod panel;
mod rail;
pub mod rows;
#[doc(hidden)]
pub mod samples;
pub mod setup;
pub mod sheet;
mod states;
mod strip;

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use model::selector::{AgentTab, ChoiceSection, PanelProjection, SetupPhase};
use rune::{TextEdit, Tx};

use super::account_chip::{AccountAct, AccountChipView};
use crate::agent_icon::{AgentIconData, AgentIcons};

pub(super) use chip::chip_size;
pub use chip::{ChipRoom, chip_words, handoff_line, pin_panel, selector_chip, selector_popover};
pub use flyout::flyout_focus_keys;
pub use list::row_key;
pub use panel::{PANEL_HEIGHT, PANEL_WIDTH, selector_panel};
pub use rows::tab_icon_data;

/// The option id of the chat's mode among the phone's options: it is no option of the agent, so
/// a pick of it sets the mode.
pub const MODE_OPTION: &str = "\0mode";

/// The method and kind of the button that signs in to a provider Account Troupe manages.
pub const ACCOUNT_SIGN_IN: &str = "troupe-account";
pub const ACCOUNT_KIND: &str = "account";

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
    /// The running sign-in can be cancelled.
    pub cancellable: bool,
    pub api_key_edit: &'a TextEdit,
    pub gateway_url_edit: &'a TextEdit,
    pub gateway_key_edit: &'a TextEdit,
    /// The Factory API key form is open under the auth methods.
    pub factory_open: bool,
    pub factory_saving: bool,
    pub factory_key_edit: &'a TextEdit,
}

impl SignInView<'_> {
    /// The method that signs in to the account outside the picker.
    fn account_method(&self) -> Option<&AuthMethodView> {
        self.methods.iter().find(|m| m.kind == ACCOUNT_KIND)
    }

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

/// A selector that picks for a teammate of Crew, and not for a chat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PicksFor {
    /// Crew's pages call an agent an AI. Code keeps its own words.
    pub crew_words: bool,
    /// The agent's options are known, so a model without effort levels has none.
    pub options_known: bool,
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
    /// The composer's own agent, armed or not: its tile carries a dot while another is viewed.
    pub current_config_id: Option<String>,
    /// The panel opens under the chip (the launcher, whose composer has the room there).
    pub opens_below: bool,
    /// The chip's right edge and the window's width as the panel opened. A pick can change the
    /// chip's words and the chips after it; the panel stays where it opened.
    pub pinned: Option<[i32; 2]>,
    /// The account the composer's own agent runs; none for an agent without accounts.
    pub account: Option<AccountChipView>,
    /// "Connect a provider" under an OpenCode model list.
    pub connect: Option<opencode_connect::Connect>,
    /// Effort, Context window and Fast mode of the active model.
    pub edit_sections: Vec<ChoiceSection>,
    /// Remaining generic session options.
    pub rest_sections: Vec<ChoiceSection>,
    pub capabilities: Option<String>,
    pub pinned_name: String,
    /// Set of `favorite_id` keys currently starred.
    pub starred_ids: BTreeSet<String>,
    /// The option whose flyout is open.
    pub open_flyout: Option<String>,
    /// The options the strip has no room for show in the list's place.
    pub options_open: bool,
    /// When set, replaces the list body with `PanelAgentSetup`.
    pub setup: Option<SetupView<'a>>,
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
    /// The agents a search waits for: they are starting, or about to, to list their models.
    pub search_loading: BTreeSet<String>,
    /// A model-catalog refresh for the viewed provider is in flight.
    pub models_refreshing: bool,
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
    /// Set where no chat is picked for.
    pub picks_for: Option<PicksFor>,
}

impl SelectorSpec<'_> {
    fn crew_words(&self) -> bool {
        self.picks_for.as_ref().is_some_and(|picks| picks.crew_words)
    }

    /// What one of the agents is called, with its article.
    fn a_provider(&self) -> &'static str {
        if self.crew_words() { "an AI" } else { "a provider" }
    }

    /// What the agents are called.
    fn providers(&self) -> &'static str {
        if self.crew_words() { "AIs" } else { "providers" }
    }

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
    PreviousProvider,
    NextProvider,
    LessEffort,
    MoreEffort,
    Escape,
}

/// Every user interaction emitted by the desktop selector chip and panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SelectorAct {
    Open(bool),
    SearchChanged,
    SearchKey(NavKey),
    SelectTab(String),
    ShowFavorites,
    /// "Add provider".
    ShowMore,
    /// A press on the heading of a list section that folds.
    ToggleSection { key: String, open: bool },
    /// "More options" opened or closed.
    ShowOptions(bool),
    OpenSetup(String),
    SetupBack,
    SetupStart,
    SetupRetry,
    Install(String),
    /// A press under the guide of an agent whose CLI the user installs.
    Guide(setup::GuideAct),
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
    /// Stop the sign-in that waits.
    CancelSignIn { config_id: String },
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
