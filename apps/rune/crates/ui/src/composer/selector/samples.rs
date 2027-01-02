//! The panel's states with sample data, for the gallery and the panel's own tests.

use std::collections::{BTreeMap, BTreeSet};

use model::selector::{
    AgentStatus, CatalogModel, CatalogSource, ChoiceSection, FavoriteModel, ModelCatalog, ModelStatus, OptionChoice, PanelInputs,
    PanelUiState, PrepareError, SetupPhase, StoredConfig, SupportedEntry, SwitchModelPick, favorite_model_id, project_panel,
};
use model::settings::accounts::UsageTone;
use rune::TextEdit;
use serde_json::{Value, json};

use super::{AuthMethodView, SelectorSpec, SetupView, SignInView, tab_icon_data};
use crate::composer::account_chip::{AccountChipView, AccountRow, ChipDot, ChipReading};

pub const CLAUDE: &str = "acp-registry:claude-acp";
pub const CODEX: &str = "acp-registry:codex-acp";
pub const GEMINI: &str = "acp-registry:gemini";
pub const DROID: &str = "acp-registry:factory-droid";
pub const OPENCODE: &str = "acp-registry:opencode";
pub const CURSOR: &str = "acp-registry:cursor";

/// The states of the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sample {
    Main,
    Favorites,
    NoFavorites,
    ManyModels,
    Families,
    MoreOptions,
    PinnedModel,
    AccountWarning,
    NoOptions,
    OtherAgent,
    KeepsAgent,
    Busy,
    BusyWait,
    Search,
    NoMatch,
    MoreAgents,
    Loading,
    Error,
    Stale,
    SignIn,
    NoModelChoice,
    Install,
    Setup,
    SetupSignIn,
    Accounts,
    LongName,
    StartsChat,
    Installing,
    Unavailable,
    SettingUp,
    Starting,
    SigningIn,
    Gateway,
    FactoryKey,
}

impl Sample {
    pub const ALL: [Self; 34] = [
        Self::Main,
        Self::Favorites,
        Self::NoFavorites,
        Self::ManyModels,
        Self::Families,
        Self::MoreOptions,
        Self::PinnedModel,
        Self::AccountWarning,
        Self::NoOptions,
        Self::OtherAgent,
        Self::KeepsAgent,
        Self::Busy,
        Self::BusyWait,
        Self::Search,
        Self::NoMatch,
        Self::MoreAgents,
        Self::Loading,
        Self::Error,
        Self::Stale,
        Self::SignIn,
        Self::NoModelChoice,
        Self::Install,
        Self::Setup,
        Self::SetupSignIn,
        Self::Accounts,
        Self::LongName,
        Self::StartsChat,
        Self::Installing,
        Self::Unavailable,
        Self::SettingUp,
        Self::Starting,
        Self::SigningIn,
        Self::Gateway,
        Self::FactoryKey,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Main => "Models, options and account",
            Self::Favorites => "Favorites",
            Self::NoFavorites => "No favorites",
            Self::ManyModels => "Many models and options",
            Self::Families => "A long list in families",
            Self::MoreOptions => "More options",
            Self::PinnedModel => "Current model not in the list",
            Self::AccountWarning => "Account near its limit",
            Self::NoOptions => "Agent without options",
            Self::OtherAgent => "Another provider",
            Self::KeepsAgent => "Chat's own agent while a switch waits",
            Self::Busy => "Switch while a turn runs",
            Self::BusyWait => "Switch while the chat is busy",
            Self::Search => "Search",
            Self::NoMatch => "Search without a match",
            Self::MoreAgents => "Add provider",
            Self::Loading => "Loading",
            Self::Error => "Models could not load",
            Self::Stale => "Models from the last session",
            Self::SignIn => "Another agent asks for a sign-in",
            Self::NoModelChoice => "No model choice",
            Self::Install => "Agent to install",
            Self::Setup => "Agent to set up",
            Self::SetupSignIn => "Sign-in",
            Self::Accounts => "Accounts",
            Self::LongName => "Agent with a long name",
            Self::StartsChat => "Switch of an empty chat",
            Self::Installing => "Agent being installed",
            Self::Unavailable => "Agent that cannot be installed",
            Self::SettingUp => "Agent being set up",
            Self::Starting => "Agent starting",
            Self::SigningIn => "Sign-in running",
            Self::Gateway => "Sign-in through a gateway",
            Self::FactoryKey => "Factory API key",
        }
    }
}

/// The text fields a sample's spec borrows.
pub struct Fields {
    pub search: TextEdit,
    pub empty: TextEdit,
}

impl Fields {
    pub fn of(sample: Sample) -> Self {
        let query = match sample {
            Sample::Search => "sonnet",
            Sample::NoMatch => "gpt-9",
            _ => "",
        };
        Self { search: TextEdit::new(query), empty: TextEdit::new("") }
    }
}

fn stored(id: &str, name: &str) -> StoredConfig {
    StoredConfig {
        id: id.to_owned(),
        config_id: Some(id.to_owned()),
        name: name.to_owned(),
        template_id: id.strip_prefix("acp-registry:").map(str::to_owned),
        command: "opencode".to_owned(),
        args: vec!["acp".to_owned()],
        env: BTreeMap::new(),
        allow_terminal: false,
        icon: None,
        raw: Value::Null,
    }
}

fn entry(id: &str, name: &str, status: AgentStatus) -> SupportedEntry {
    SupportedEntry {
        id: id.trim_start_matches("acp-registry:").to_owned(),
        config_id: id.to_owned(),
        agent_name: name.to_owned(),
        version: "1.0.0".to_owned(),
        description: String::new(),
        config: (status == AgentStatus::Ready).then(|| stored(id, name)),
        status,
        installable: status == AgentStatus::InstallRequired,
        runtime_launcher: Some("npx".to_owned()),
        unavailable_reason: None,
        installed_version: None,
        external_version: None,
    }
}

const CLAUDE_MODELS: [(&str, &str); 9] = [
    ("Opus 4.5", "Most capable for hard work"),
    ("Sonnet 4.5", "Fast and strong for daily tasks"),
    ("Haiku 4.5", "Quickest answers"),
    ("Opus 4.1", "Previous Opus for hard work"),
    ("Sonnet 4", "Previous Sonnet for daily tasks"),
    ("Opus 4", "Older Opus"),
    ("Sonnet 3.7", "Older Sonnet"),
    ("Haiku 3.5", "Older Haiku"),
    ("Sonnet 4.5 (1M context)", "Long sessions"),
];

fn models(list: &[(&str, &str)]) -> Vec<CatalogModel> {
    list.iter().map(|(n, d)| CatalogModel { value: (*n).to_owned(), name: (*n).to_owned(), description: Some((*d).to_owned()) }).collect()
}

fn catalog(options: Vec<CatalogModel>) -> ModelCatalog {
    ModelCatalog { id: "model".to_owned(), source: CatalogSource::Config, options, current_value: None }
}

fn codex_catalog() -> ModelCatalog {
    catalog(models(&[
        ("GPT-5.2-Codex", "Tuned for long coding tasks"),
        ("GPT-5.2", "General reasoning"),
        ("GPT-5.1-Codex-Mini", "Cheaper and faster"),
    ]))
}

/// A provider that lists other makers' models: a small family, two larger ones, and one so long
/// that it starts folded.
fn families() -> Vec<CatalogModel> {
    let model = |name: String| CatalogModel { value: name.clone(), name, description: None };
    let named = |family: &str, count: usize| (1..=count).map(|n| model(format!("{family} {n}"))).collect::<Vec<_>>();
    let mut out = vec![model("Auto".to_owned())];
    out.extend(named("Claude", 5));
    out.extend(named("GPT", 4));
    out.extend(named("Fusion", 40));
    out
}

pub(super) fn radio(id: &str, label: &str, value: &str, names: &[&str]) -> ChoiceSection {
    let choices = names.iter().map(|n| OptionChoice { value: (*n).to_owned(), name: (*n).to_owned(), description: None, unavailable: false });
    ChoiceSection::Radio {
        id: id.to_owned(),
        option_id: id.to_owned(),
        label: label.to_owned(),
        value: Some(value.to_owned()),
        choices: choices.collect(),
    }
}

fn toggle(id: &str, label: &str) -> ChoiceSection {
    ChoiceSection::Toggle { id: id.to_owned(), option_id: id.to_owned(), label: label.to_owned(), checked: false }
}

/// The account of the sample chat; near its limit and pinned to the chat with `warning`.
pub fn account(warning: bool) -> AccountChipView {
    let reading = |short: &str, percent, tone| ChipReading { short: short.to_owned(), label: if short == "5h" { "5-hour" } else { "Weekly" }.to_owned(), percent, tone };
    let row = |id: Option<&str>, title: &str, detail: &str| AccountRow {
        id: id.map(str::to_owned),
        title: title.to_owned(),
        detail: detail.to_owned(),
        checked: id == if warning { Some("personal") } else { None },
        disabled: id == Some("client"),
    };
    AccountChipView {
        provider: "claude",
        name: if warning { "Personal" } else { "Work" }.to_owned(),
        chat_only: warning,
        readings: if warning {
            vec![reading("5h", 86, UsageTone::Warning), reading("Wk", 81, UsageTone::Warning)]
        } else {
            vec![reading("5h", 42, UsageTone::Normal)]
        },
        dot: if warning { ChipDot::Warning } else { ChipDot::Ok },
        not_ready: None,
        aria: if warning { "Claude account: Personal, this chat only. 5h 86%, Wk 81%" } else { "Claude account: Work. 5h 42%" }.to_owned(),
        switching: false,
        open: false,
        heading: "Account for this chat".to_owned(),
        rows: vec![
            row(None, "Follow project", "Uses Work"),
            row(Some("work"), "Work", "Max · 5-hour 42% · Weekly 12%"),
            row(Some("personal"), "Personal", "Pro · 5-hour 8% · Weekly 31%"),
            row(Some("client"), "Client", "Signed out · sign in from Manage accounts"),
        ],
    }
}

fn sign_in(sample: Sample, fields: &Fields) -> SignInView<'_> {
    let method = |id: &str, name: &str, kind: &str| AuthMethodView {
        id: id.to_owned(),
        name: name.to_owned(),
        description: None,
        kind: kind.to_owned(),
    };
    SignInView {
        config_id: CODEX.to_owned(),
        agent_name: "Codex".to_owned(),
        methods: match sample {
            Sample::SigningIn => vec![method("chatgpt", "Sign in with ChatGPT", "agent")],
            Sample::Gateway => vec![method("gateway", "Use a gateway", "gateway")],
            Sample::FactoryKey => vec![method("factory-api-key", "Factory API key", "api-key")],
            _ => vec![method("chatgpt", "Sign in with ChatGPT", "agent"), method("key", "Use API key", "api-key")],
        },
        signing_in_method: (sample == Sample::SigningIn).then(|| "chatgpt".to_owned()),
        cancellable: false,
        api_key_edit: &fields.empty,
        gateway_url_edit: &fields.empty,
        gateway_key_edit: &fields.empty,
        factory_open: sample == Sample::FactoryKey,
        factory_saving: false,
        factory_key_edit: &fields.empty,
    }
}

/// `sample` as the composer keyed `key` hands it to the selector.
pub fn spec<'a>(sample: Sample, key: &str, fields: &'a Fields) -> SelectorSpec<'a> {
    use Sample as S;
    let cursor = match sample {
        S::Install | S::Installing => AgentStatus::InstallRequired,
        S::Unavailable => AgentStatus::Unavailable,
        _ => AgentStatus::NeedsRuntime,
    };
    let gemini = if sample == S::LongName { "Gemini Enterprise CLI" } else { "Gemini" };
    let configs = [stored(CLAUDE, "Claude Code"), stored(CODEX, "Codex"), stored(GEMINI, gemini), stored(DROID, "Factory Droid")];
    let entries = [
        entry(CLAUDE, "Claude Code", AgentStatus::Ready),
        entry(CODEX, "Codex", AgentStatus::Ready),
        entry(GEMINI, gemini, AgentStatus::Ready),
        entry(DROID, "Factory Droid", AgentStatus::Ready),
        entry(OPENCODE, "OpenCode", AgentStatus::Ready),
        entry(CURSOR, "Cursor Agent", cursor),
    ];
    let current = match sample {
        S::NoOptions | S::KeepsAgent => GEMINI,
        S::Install | S::Installing | S::Unavailable => CURSOR,
        _ => CLAUDE,
    };
    let armed = (sample == S::KeepsAgent).then_some(CODEX);

    let mut ui = PanelUiState { query: fields.search.text.clone(), ..PanelUiState::default() };
    match sample {
        S::OtherAgent | S::StartsChat | S::Busy | S::BusyWait | S::SignIn => ui.view = Some(CODEX.to_owned()),
        S::KeepsAgent | S::LongName => ui.view = Some(GEMINI.to_owned()),
        S::Favorites | S::NoFavorites => ui.show_favorites(),
        S::MoreAgents => ui.show_more(),
        S::MoreOptions => ui.options_open = true,
        S::Setup | S::SettingUp | S::Starting => ui.open_setup(OPENCODE.to_owned()),
        S::SetupSignIn | S::SigningIn | S::Gateway | S::FactoryKey => ui.open_setup(CODEX.to_owned()),
        _ => {}
    }
    let confirm = SwitchModelPick { model_id: "GPT-5.2-Codex".to_owned(), model_config_id: None, values: None };
    if matches!(sample, S::Busy | S::BusyWait) {
        ui.confirm = Some((CODEX.to_owned(), confirm));
    }

    let own = match sample {
        S::NoOptions => models(&[("Gemini 3 Pro", "Largest model"), ("Gemini 3 Flash", "Faster answers")]),
        S::ManyModels | S::Search => models(&CLAUDE_MODELS),
        S::Families => families(),
        _ => models(&CLAUDE_MODELS[..3]),
    };
    let model_value = if sample == S::PinnedModel { "Opus 4.1".to_owned() } else { own[0].value.clone() };
    let option = json!({ "id": "model", "options": own });
    let has_models = !matches!(sample, S::Loading | S::Error | S::NoModelChoice);
    let failed = |category: &str, label: &str, detail: &str| PrepareError {
        category: category.to_owned(),
        label: label.to_owned(),
        detail: detail.to_owned(),
    };
    let status = match sample {
        S::Loading => Some((None, false)),
        S::Error => Some((Some(failed("auth", "Authentication required", "Sign in to Claude Code to list its models.")), false)),
        S::Stale => Some((Some(failed("auth", "Authentication required", "Sign in to list this account's models.")), true)),
        _ => None,
    };
    let status = status.map(|(error, stale)| ModelStatus {
        loading: error.is_none(),
        can_sign_in: error.is_some(),
        sign_in_label: None,
        can_retry: error.is_some(),
        error,
        stale,
    });
    let favorite = |config_id: &str, model_id: &str| FavoriteModel {
        config_id: config_id.to_owned(),
        model_id: model_id.to_owned(),
        options: None,
        added_at: "2026-12-01T00:00:00.000Z".to_owned(),
    };
    let favorites = if matches!(sample, S::Favorites) { vec![favorite(CLAUDE, "Opus 4.5"), favorite(CODEX, "GPT-5.2-Codex")] } else { Vec::new() };
    let other_error = failed("auth", "Authentication required", "Authentication required");
    let projection = project_panel(&PanelInputs {
        ui: &ui,
        is_draft: false,
        current_config_id: Some(current),
        armed_config_id: armed,
        blocked: false,
        installing_config_id: (sample == S::Installing).then_some(CURSOR),
        entries: &entries,
        agent_configs: &configs,
        model_option: has_models.then_some(&option),
        model_value: Some(&model_value),
        live_catalog: None,
        live_values: &BTreeMap::new(),
        effective_options: &[],
        model_status: status.as_ref(),
        other_catalog: (sample != S::SignIn).then(codex_catalog),
        other_error: (sample == S::SignIn).then_some(&other_error),
        favorites: &favorites,
        update_agent_ids: &BTreeSet::new(),
        known_catalog: &|id| match id {
            CODEX => Some(codex_catalog()),
            DROID => Some(catalog(models(&[("Sonnet 4.5", "Runs in Factory Droid")]))),
            _ => None,
        },
        cached_options_of: &|_| Vec::new(),
        usual: None,
    });

    let options = !matches!(sample, S::NoOptions | S::Loading | S::Error | S::NoModelChoice | S::Install | S::Installing | S::Unavailable);
    let tab = |id: &str| projection.all_tabs.iter().find(|t| t.config_id == id).cloned().expect("a sample agent");
    let setup = match sample {
        S::Setup | S::SettingUp | S::Starting => Some(SetupView {
            tab: tab(OPENCODE),
            phase: match sample {
                S::Setup => SetupPhase::Confirm,
                S::SettingUp => SetupPhase::Saving,
                _ => SetupPhase::Starting,
            },
            command: Some("opencode acp".to_owned()),
            sign_in: None,
        }),
        S::SetupSignIn | S::SigningIn | S::Gateway | S::FactoryKey => Some(SetupView {
            tab: tab(CODEX),
            phase: SetupPhase::SignIn { error: other_error.clone() },
            command: None,
            sign_in: Some(sign_in(sample, fields)),
        }),
        _ => None,
    };
    let mut account = (current == CLAUDE).then(|| account(sample == S::AccountWarning));
    if let Some(account) = account.as_mut() {
        account.open = sample == S::Accounts;
    }
    let chip = armed.unwrap_or(current);
    SelectorSpec {
        key: key.to_owned(),
        open: true,
        disabled: false,
        touch: crate::pointer::coarse(),
        search_edit: &fields.search,
        effort_name: options.then(|| "High".to_owned()),
        pill_label: if armed.is_some() { "→ GPT-5.2-Codex".to_owned() } else { model_value.clone() },
        pill_aria: "Agent and model".to_owned(),
        armed: armed.is_some(),
        armed_name: armed.map(|_| "Codex".to_owned()),
        current_config_id: Some(current.to_owned()),
        opens_below: current == CURSOR,
        pinned: None,
        account,
        connect: None,
        edit_sections: if options {
            vec![
                radio("thinking", "Thinking", "High", &["Low", "Medium", "High", "Max"]),
                radio("context", "Context", if sample == S::PinnedModel { "1M" } else { "200K" }, &["200K", "1M"]),
                toggle("fast", "Fast mode"),
            ]
        } else {
            Vec::new()
        },
        rest_sections: if matches!(sample, S::Favorites | S::ManyModels | S::MoreOptions) {
            vec![radio("style", "Output style", "Explanatory", &["Concise", "Explanatory"]), toggle("verbose", "Verbose tool output")]
        } else {
            Vec::new()
        },
        capabilities: None,
        pinned_name: model_value.clone(),
        model_value: Some(model_value),
        starred_ids: favorites.iter().map(favorite_model_id).collect(),
        open_flyout: None,
        options_open: ui.options_open,
        setup,
        other_sign_in: (sample == S::SignIn).then(|| sign_in(sample, fields)),
        badges: [(CURSOR.to_owned(), "Needs Node".to_owned())].into_iter().collect(),
        not_set_up: [OPENCODE.to_owned()].into_iter().collect(),
        search_loading: (sample == S::Search).then(|| GEMINI.to_owned()).into_iter().collect(),
        update_agent_ids: BTreeSet::new(),
        can_refresh_models: matches!(sample, S::OtherAgent | S::Busy | S::ManyModels | S::Loading | S::Stale),
        models_refreshing: sample == S::Loading,
        empty_chat: sample == S::StartsChat,
        turn_busy: sample == S::Busy,
        current_agent_name: "Claude Code".to_owned(),
        phone_sheet: false,
        agent_icons: None,
        chip_icon: Some(tab_icon_data(&tab(chip))),
        picks_for: None,
        projection,
    }
}
