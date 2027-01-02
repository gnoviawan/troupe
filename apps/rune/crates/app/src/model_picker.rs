//! The composer's agent and model selector where no chat is picked for: a sub-agent profile in
//! Settings, and in Crew a teammate, somebody being hired and a teammate's looks. One is open at a
//! time. What the panel's presses and keys do to the panel is the same for all of them and lives
//! here. What a pick changes is theirs: `settings_subagent_picker` saves a profile, and
//! `crew::ai_pick` a teammate.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use model::crew_brain::Brain;
use model::selector::{self as sel, ModelStatus, PanelProjection};
use rune::{El, TextEdit, Tx};
use serde_json::{Value, json};
use theme::Tokens;
use ui::composer::selector::sheet::{self as phone};
use ui::composer::selector::{NavKey, PicksFor, SelectorAct, SelectorHooks, SelectorSpec, pin_panel};

use crate::State;
use crate::composer::edit_access;
use crate::composer_selector::{KeyStep, flyout_focus_step, fresh_search, key_step, reveal_highlight};
use crate::composer_selector_view::{SelectorCtx, option_of, option_sections, tab_in};

/// The overlay key of the phone's sheet.
pub(crate) const SHEET: &str = "model-picker-sheet";

/// What a model is picked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PickFor {
    /// A sub-agent profile, by id.
    Profile(String),
    /// What a teammate thinks with, by the teammate's id.
    Teammate(String),
    /// Somebody being hired.
    Hire,
    /// What a teammate looks around with: a model of the same AI.
    Looks(String),
}

impl PickFor {
    /// The prefix of every key its chip and its panel draw.
    pub(crate) fn key(&self) -> String {
        match self {
            Self::Profile(id) => format!("subagent-profile-{id}"),
            Self::Teammate(_) => "crew-brain".to_owned(),
            Self::Hire => "crew-hire".to_owned(),
            Self::Looks(_) => "crew-looks".to_owned(),
        }
    }

    fn search_key(&self) -> String {
        format!("{}-selector-search", self.key())
    }
}

/// The open picker, and the picks of it that are on their way.
#[derive(Default)]
pub struct ModelPicker {
    pub(crate) open: Option<PickFor>,
    pub(crate) panel: sel::PanelUiState,
    pub(crate) search: TextEdit,
    /// The open flyout focus has been inside (`selector_flyout_focus_tick`).
    flyout_focused: Option<String>,
    /// Where the panel's sign-in fields point. None of these pickers shows them.
    unused_field: TextEdit,
    /// The agents this opening started to list their models.
    pub(crate) asked: BTreeSet<String>,
    /// What each teammate was given to think with and the computer has not confirmed.
    pub(crate) brains: BTreeMap<String, BrainPick>,
}

/// A pick for a teammate. One goes out at a time, so the newest waits for the answer to the one
/// before and is never lost to it.
pub(crate) struct BrainPick {
    pub want: Brain,
    pub sent: Option<Brain>,
}

impl ModelPicker {
    /// A fresh panel. What is on its way stays.
    fn reset(&mut self, open: Option<PickFor>) {
        *self = Self { open, search: fresh_search(), brains: std::mem::take(&mut self.brains), ..Self::default() };
    }

    /// The panel's state for `of`: none of another one's.
    pub(crate) fn panel_of(&self, of: &PickFor) -> sel::PanelUiState {
        if self.open.as_ref() == Some(of) { self.panel.clone() } else { sel::PanelUiState::default() }
    }

    /// One open picker's flyout against the focused key. The phone's sheet has no keys to follow.
    pub(crate) fn flyout_step(&mut self, sheet: bool, focused: Option<&str>) -> bool {
        let Some(key) = self.open.as_ref().map(PickFor::key) else { return false };
        flyout_focus_step(&key, !sheet, &mut self.panel.open_flyout, &mut self.flyout_focused, focused)
    }
}

/// How a picker's chip and panel differ from a composer's.
#[derive(Default)]
pub(crate) struct Look {
    /// The agent's name, where no tab has it.
    pub agent_name: Option<String>,
    /// The chip's words, where more is known than the list says.
    pub model_words: Option<String>,
    pub opens_below: bool,
    pub phone: bool,
    pub touch: bool,
    pub disabled: bool,
    pub picks_for: Option<PicksFor>,
}

impl State {
    /// The open project's folder and id: where an agent starts that only shows what it has.
    pub(crate) fn listing_place(&self) -> (String, Option<String>) {
        match self.active_project() {
            Some(p) => (p.path.clone().unwrap_or_default(), Some(p.id.clone())),
            None => (String::new(), None),
        }
    }

    /// An agent's options and models as the composer knows them, [with its saved
    /// list](Self::with_saved_list).
    pub(crate) fn agent_known_options(&self, agent: &str, cwd: &str) -> (Vec<Value>, Option<Value>) {
        let (options, models) = self.known_options(agent, cwd);
        self.with_saved_list(options, models, agent, cwd)
    }

    /// `options` and `models` of `agent` with its saved list merged in when they list no models (a
    /// warm session or cache with only a Thinking option, say). The list keeps its own shape: one
    /// the agent listed through `models` stays a model list, so a pick never saves a config option
    /// the agent lacks.
    pub(crate) fn with_saved_list(&self, mut options: Vec<Value>, models: Option<Value>, agent: &str, cwd: &str) -> (Vec<Value>, Option<Value>) {
        let Some(catalog) = sel::known_catalog(&self.session.chat.acp, &self.session.composer.selector.catalogs, cwd, agent) else {
            return (options, models);
        };
        // With nothing else known, `known_options` hands the saved list on as its lone `model`
        // config option; drop that copy. A real option from a session or cache stays.
        let as_option = option_of(&catalog);
        if models.is_none() && options == [as_option.clone()] {
            options.clear();
        }
        if sel::catalog_from_session_state(models.as_ref(), Some(options.as_slice())).is_some() {
            return (options, models);
        }
        match catalog.source {
            sel::CatalogSource::Models => {
                let list: Vec<Value> = catalog.options.iter().map(|m| json!({ "modelId": m.value, "name": m.name, "description": m.description })).collect();
                (options, Some(json!({ "currentModelId": catalog.current_value, "availableModels": list })))
            }
            sel::CatalogSource::Config => {
                options.push(as_option);
                (options, models)
            }
        }
    }

    /// The selector of `of`. None when it is gone.
    pub(crate) fn picker_ctx(&self, of: &PickFor) -> Option<SelectorCtx> {
        match of {
            PickFor::Profile(id) => self.subagent_picker_ctx(id).map(|(_, ctx)| ctx),
            PickFor::Teammate(_) | PickFor::Hire | PickFor::Looks(_) => self.teammate_ctx(of),
        }
    }

    fn picker_status(&self, of: &PickFor, ctx: &SelectorCtx) -> ModelStatus {
        match of {
            PickFor::Profile(_) => self.subagent_model_status(ctx),
            PickFor::Teammate(_) | PickFor::Hire | PickFor::Looks(_) => self.listing_status(ctx),
        }
    }

    /// The open picker's projection, and the selector it is over.
    pub(crate) fn picker_projection(&self, of: &PickFor) -> Option<(PanelProjection, SelectorCtx)> {
        let ctx = self.picker_ctx(of)?;
        let status = self.picker_status(of, &ctx);
        Some((self.project_selector(&ctx, &self.model_picker.panel, false, Some(&status)), ctx))
    }

    /// The chip and the panel of `of`: the composer's selector over its [`Self::picker_ctx`].
    pub(crate) fn picker_spec(&self, of: &PickFor, ctx: &SelectorCtx, look: Look) -> SelectorSpec<'_> {
        let ui = &self.model_picker;
        let panel = ui.panel_of(of);
        let status = self.picker_status(of, ctx);
        let projection = self.project_selector(ctx, &panel, false, Some(&status));
        let status_text = if status.loading { Some("Loading model…".to_owned()) } else { status.error.as_ref().map(|e| e.label.clone()) };
        let pill = self.selector_pill(ctx, &projection, status_text);
        let agent = ctx.current.clone().unwrap_or_default();
        let Look { agent_name, model_words, opens_below, phone, touch, disabled, picks_for } = look;
        SelectorSpec {
            key: of.key(),
            open: ui.open.as_ref() == Some(of),
            disabled,
            touch: phone || touch,
            search_edit: &ui.search,
            model_value: pill.model_value,
            effort_name: pill.effort_name,
            pill_label: model_words.clone().unwrap_or(pill.label),
            pill_aria: pill.aria,
            armed: false,
            armed_name: None,
            current_config_id: ctx.current.clone(),
            opens_below,
            pinned: panel.pinned,
            account: None,
            connect: None,
            edit_sections: pill.edit_sections,
            rest_sections: pill.rest_sections,
            capabilities: None,
            pinned_name: model_words.or(pill.model_name).unwrap_or_default(),
            starred_ids: pill.starred_ids,
            open_flyout: panel.open_flyout.clone(),
            options_open: panel.options_open,
            setup: None,
            other_sign_in: None,
            badges: pill.badges,
            not_set_up: pill.not_set_up,
            update_agent_ids: BTreeSet::new(),
            can_refresh_models: false,
            models_refreshing: false,
            search_loading: BTreeSet::new(),
            empty_chat: false,
            turn_busy: false,
            current_agent_name: pill.agent_name.or_else(|| agent_name.clone()).unwrap_or_else(|| "The agent".to_owned()),
            phone_sheet: phone,
            agent_icons: Some(&self.agent_icons),
            chip_icon: Some(crate::agent_icons::agent_ref_data(self, &agent, agent_name.as_deref())),
            picks_for,
            projection,
        }
    }

    pub(crate) fn picker_close(&mut self) {
        self.model_picker.reset(None);
        self.close(SHEET);
    }

    /// The sheet went, by its own ways or Back.
    pub(crate) fn picker_sheet_closed(&mut self) {
        self.model_picker.reset(None);
    }

    /// The search takes the keys again after a press in the panel; not for a finger, whose keyboard
    /// it would raise.
    fn picker_focus_search(&self, of: &PickFor, tx: &mut Tx) {
        if !ui::pointer::coarse() && !self.overlays.is_open(SHEET) {
            tx.focus(of.search_key(), false);
        }
    }

    fn picker_opens(&mut self, of: &PickFor) {
        self.model_picker.reset(Some(of.clone()));
        self.read_favorites();
        self.fetch_acp_catalog();
        match of {
            PickFor::Profile(id) => self.subagent_picker_opened(id),
            PickFor::Teammate(_) | PickFor::Hire | PickFor::Looks(_) => self.teammate_picker_opened(of),
        }
    }

    /// One press, key or edit in the selector of `of` (`useProfilePicker`'s source and callbacks).
    /// Install, setup and sign-in are not offered here (`onInstall: noop`, `canSignIn: false`), and
    /// there is no turn to wait on or switch to cancel.
    pub(crate) fn picker_act(&mut self, of: &PickFor, act: SelectorAct, tx: &mut Tx) {
        match act {
            SelectorAct::Open(true) => {
                if !self.picker_locked(of) {
                    self.picker_opens(of);
                    pin_panel(&of.key(), tx, |s: &mut State, at| s.model_picker.panel.pinned = Some(at));
                    tx.focus(of.search_key(), false);
                }
            }
            SelectorAct::OpenSheet => {
                if !self.picker_locked(of) {
                    self.picker_opens(of);
                    self.overlays.open(SHEET);
                }
            }
            SelectorAct::Open(false) => self.picker_close(),
            SelectorAct::SearchChanged => {
                let query = self.model_picker.search.text.clone();
                self.model_picker.panel.set_query(query);
                self.picker_announce(of, tx);
            }
            SelectorAct::SearchKey(key) => self.picker_search_key(of, key, tx),
            SelectorAct::SelectTab(config_id) => {
                self.picker_select_tab(of, &config_id);
                self.picker_focus_search(of, tx);
            }
            SelectorAct::ShowFavorites | SelectorAct::ShowMore => {
                self.model_picker.search = fresh_search();
                let panel = &mut self.model_picker.panel;
                if act == SelectorAct::ShowMore { panel.show_more() } else { panel.show_favorites() }
                self.picker_focus_search(of, tx);
            }
            SelectorAct::ToggleSection { key, open } => self.model_picker.panel.fold_section(key, open),
            SelectorAct::ShowOptions(open) => {
                self.model_picker.panel.open_flyout = None;
                self.model_picker.panel.options_open = open;
            }
            SelectorAct::PickModel { config_id, model_id, values } => {
                if let Some((before, _)) = self.picker_projection(of) {
                    self.model_picker.panel.hold_sections(&before);
                }
                self.picker_pick_model(of, config_id.as_deref(), &model_id, values);
                if let Some((after, _)) = self.picker_projection(of) {
                    self.model_picker.panel.highlight = after.row_of(config_id.as_deref(), &model_id).filter(|_| after.searching);
                }
                self.picker_focus_search(of, tx);
            }
            SelectorAct::ToggleFavorite { config_id, model_id, options, in_favorites: _ } => {
                let before = self.picker_projection(of).map(|(p, _)| p);
                self.toggle_favorite(config_id, model_id, options);
                let after = self.picker_projection(of).map(|(p, _)| p);
                if let Some(at) = before.zip(after).and_then(|(before, after)| after.highlight_kept(&before)) {
                    self.model_picker.panel.highlight = Some(at);
                }
            }
            SelectorAct::ToggleFlyout(flyout) => self.model_picker.panel.open_flyout = flyout,
            SelectorAct::SetOption { option_id, value } => {
                self.model_picker.panel.open_flyout = None;
                let Some(ctx) = self.picker_ctx(of) else { return };
                let option = ctx.option(&option_id);
                let context = option.is_some_and(sel::is_context_option);
                if !context && option.and_then(|o| ctx.effective_value(o)).as_deref() == Some(value.as_str()) {
                    return;
                }
                self.picker_set_option(of, &option_id, &value);
            }
            SelectorAct::ToggleOption { option_id, checked } => {
                let Some(ctx) = self.picker_ctx(of) else { return };
                // `onSetConfig` stores a boolean as its string (`String(value)`).
                let next = match ctx.option(&option_id) {
                    Some(o) if o.get("type").and_then(Value::as_str) == Some("boolean") => Some(checked.to_string()),
                    Some(o) => sel::opposite_fast_mode_value(o, ctx.effective_value(o).as_deref()),
                    None => None,
                };
                if let Some(next) = next {
                    self.picker_set_option(of, &option_id, &next);
                }
            }
            SelectorAct::RetryModels => match of {
                PickFor::Profile(id) => self.subagent_retry_models(id),
                PickFor::Teammate(_) | PickFor::Hire | PickFor::Looks(_) => self.teammate_retry_models(of),
            },
            SelectorAct::Guide(act) => self.install_guide_act(act),
            SelectorAct::RefreshModels
            | SelectorAct::OpenSetup(_)
            | SelectorAct::SetupBack
            | SelectorAct::SetupStart
            | SelectorAct::SetupRetry
            | SelectorAct::Install(_)
            | SelectorAct::StatusSignIn
            | SelectorAct::SignInMethod { .. }
            | SelectorAct::SignInApiKey { .. }
            | SelectorAct::SignInGateway { .. }
            | SelectorAct::CancelSignIn { .. }
            | SelectorAct::OpenFactoryKey { .. }
            | SelectorAct::SaveFactoryKey { .. }
            | SelectorAct::CancelFactoryKey
            | SelectorAct::Account { .. }
            | SelectorAct::Wait
            | SelectorAct::CancelTurnAndSwitch
            | SelectorAct::CancelSwitch => {}
        }
    }

    /// A key of the panel's search field.
    fn picker_search_key(&mut self, of: &PickFor, key: NavKey, tx: &mut Tx) {
        let Some((projection, ctx)) = self.picker_projection(of) else { return };
        match key_step(&mut self.model_picker.panel, &projection, &option_sections(&ctx).0, key) {
            KeyStep::None => {}
            KeyStep::Moved => {
                if let Some((projection, _)) = self.picker_projection(of) {
                    reveal_highlight(&of.key(), &projection, tx);
                }
            }
            KeyStep::Provider(sel::RailStop::Favorites) => self.picker_act(of, SelectorAct::ShowFavorites, tx),
            KeyStep::Provider(sel::RailStop::Agent(agent)) => match of {
                // A provider opened here is saved to the profile with its defaults: the keys only
                // reach its tile, and Enter there opens it.
                PickFor::Profile(_) => tx.focus(format!("{}-tab-{agent}", of.key()), true),
                PickFor::Teammate(_) | PickFor::Hire | PickFor::Looks(_) => self.picker_act(of, SelectorAct::SelectTab(agent), tx),
            },
            KeyStep::Act(act, words) => {
                self.picker_act(of, act, tx);
                tx.announce(words, rune::LiveRegion::Polite);
            }
            KeyStep::Pick(row) => match *row {
                sel::ListRow::Agent(tab) => self.picker_select_tab(of, &tab.config_id),
                sel::ListRow::Model(model) => {
                    let values = model.favorite.and_then(|fav| fav.favorite.options);
                    self.picker_pick_model(of, model.config_id.as_deref(), &model.model.value, values);
                    self.picker_close();
                }
            },
            KeyStep::Close => self.picker_close(),
            KeyStep::Cleared => self.model_picker.search = fresh_search(),
        }
    }

    /// `Enter picks <row>` for a screen reader while the search box has focus.
    fn picker_announce(&self, of: &PickFor, tx: &mut Tx) {
        let projection = self.picker_projection(of).map(|(projection, _)| projection);
        if let Some(words) = projection.as_ref().and_then(sel::highlight_announcement) {
            tx.announce(words, rune::LiveRegion::Polite);
        }
    }

    /// An agent's tile or its row in a search. A profile moves to that agent at once
    /// (`onSelectAgent`). Anywhere else the panel only shows its models, as a chat's does.
    fn picker_select_tab(&mut self, of: &PickFor, config_id: &str) {
        let Some((projection, ctx)) = self.picker_projection(of) else { return };
        let Some(tab) = tab_in(&projection, config_id) else { return };
        if sel::agent_group(&tab, &ctx.configs, ctx.current.as_deref()) == sel::AgentGroup::Setup {
            return;
        }
        self.model_picker.search = fresh_search();
        match of {
            PickFor::Profile(id) => {
                self.model_picker.panel.show(None);
                self.subagent_move_to(id, &tab.config_id);
            }
            PickFor::Teammate(_) | PickFor::Hire | PickFor::Looks(_) => {
                self.model_picker.panel.open_agent_view(&tab, ctx.current.as_deref());
                self.read_catalog(&tab.config_id);
            }
        }
    }

    fn picker_pick_model(&mut self, of: &PickFor, config_id: Option<&str>, model: &str, values: Option<BTreeMap<String, String>>) {
        match of {
            PickFor::Profile(id) => self.subagent_pick_model(id, config_id, model, values),
            PickFor::Teammate(_) | PickFor::Hire | PickFor::Looks(_) => self.teammate_pick_model(of, config_id, model, values),
        }
    }

    fn picker_set_option(&mut self, of: &PickFor, option_id: &str, value: &str) {
        match of {
            PickFor::Profile(id) => self.subagent_set_option(id, option_id, value),
            PickFor::Teammate(_) | PickFor::Hire | PickFor::Looks(_) => self.teammate_set_option(of, option_id, value),
        }
    }

    /// Whether nothing may be picked now.
    fn picker_locked(&self, of: &PickFor) -> bool {
        match of {
            PickFor::Profile(_) => false,
            PickFor::Teammate(_) | PickFor::Hire | PickFor::Looks(_) => self.teammate_pick_locked(of),
        }
    }
}

/// The hooks of a picker: its acts, and its search field. Setup and sign-in are never shown here,
/// so their fields point at one unused field.
pub(crate) fn picker_hooks(of: &PickFor) -> SelectorHooks<State> {
    let of = of.clone();
    let field = |f: fn(&mut State) -> &mut TextEdit| Rc::new(edit_access(f)) as Rc<dyn for<'a> Fn(&'a mut State) -> &'a mut TextEdit>;
    let unused = field(|s| &mut s.model_picker.unused_field);
    SelectorHooks {
        act: Rc::new(move |s: &mut State, act, tx: &mut Tx| s.picker_act(&of, act, tx)),
        search_edit: field(|s| &mut s.model_picker.search),
        api_key_edit: unused.clone(),
        gateway_url_edit: unused.clone(),
        gateway_key_edit: unused.clone(),
        factory_key_edit: unused,
    }
}

/// The phone's sheet, when it is open: the one the phone's composer has.
pub(crate) fn sheet(s: &State, t: &'static Tokens, window: (f32, f32), layer: &mut Vec<El>) {
    let Some(of) = s.model_picker.open.clone() else { return };
    let Some((title, mut spec)) = s.teammate_sheet(&of) else { return };
    spec.key = phone::KEY.to_owned();
    spec.edit_sections = sel::sheet_options(&spec.edit_sections, &spec.rest_sections, None);
    spec.rest_sections = Vec::new();
    // What the body opens above itself, an option's choices, goes over the sheet.
    let mut above = Vec::new();
    let body = phone::sheet_body(t, &spec, None, window.0, &picker_hooks(&of), Rc::new(|_: &mut State, _: &mut Tx| {}), &mut above);
    crate::phone::sheet(SHEET, title, s).height(phone::HEIGHT.min(window.1 * 0.85)).fill().child(body).build(t, window, layer);
    layer.extend(above);
}
