//! The composer's agent and model selector at work (`AgentModelSelector`, `SelectorPanelV2`,
//! `useSelectorPanelState`, `useAgentSwitch`): opening the panel, search and its keys, the
//! providers' rail, model picks (on the composer's agent, on the chat's own agent while a switch is
//! armed, or on another agent, which arms the switch), the option flyouts, and favorites.
//!
//! Favorites keep React's key and shape (`termul.favoriteModels.v1`, one JSON array on this
//! device) with one write in flight; a newer toggle while it runs goes out after it. Saved model
//! lists (`agents/model-catalog/<config>`) are read on demand, and a failed read is asked again.

use std::collections::{BTreeMap, BTreeSet};

use model::acp::Event;
use model::selector::{
    self as sel, EscapeOutcome, FAVORITES_STORAGE_KEY, FavoriteWrite, FavoritesStore, PanelProjection,
    PersistedCatalogs, SwitchModelPick,
};
use rune::{TextEdit, Tx};
use serde_json::{Map, Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::composer::selector::{NavKey, SelectorAct, pin_panel};

use crate::State;
use crate::composer::Host;
use crate::composer_selector_view::{SelectorCtx, model_config_id, option_sections, tab_in};
use crate::sync::{CLOSED, Pending, stored_value};

/// The selector's app-wide state: favorites, saved model lists, the host's agent catalog.
#[derive(Default)]
pub struct SelectorUi {
    pub favorites: FavoritesStore,
    favorites_asked: bool,
    /// The favorites read landed: only then may a write go out, or it would replace the
    /// stored list with this session's toggles alone.
    favorites_loaded: bool,
    /// When a failed favorites read is asked again.
    favorites_retry_at: Option<f64>,
    /// The toggles the write on the wire carries; settled together.
    fav_inflight: Vec<FavoriteWrite>,
    /// Toggles made while a write was out: the next write carries them.
    fav_queued: Vec<FavoriteWrite>,
    pub catalogs: PersistedCatalogs,
    /// The host's agent catalog.
    pub acp_catalog: Option<Value>,
    pub(crate) acp_catalog_asked: bool,
    /// The read under way goes past the host's cache.
    acp_catalog_fresh: bool,
    /// The launcher's picks before its chat exists, by host: (config, `LauncherPicks` JSON).
    pub launcher_picks: BTreeMap<Host, (String, Value)>,
    /// The agent whose saved picks a launcher was seeded from (`AgentLauncher`'s restore).
    pub(crate) launcher_restored: BTreeMap<Host, String>,
    /// The agent each launcher last selected: `launcher_warm` selects again only when the
    /// shown agent changes, the timing of React's `warm` effect (its deps change).
    pub(crate) launcher_selected: BTreeMap<Host, String>,
    /// A model pick a cancel-then-switch arms with, by session.
    pub(crate) arm_picks: BTreeMap<String, SwitchModelPick>,
    /// The setup screen's `acp/agents` write on the wire.
    pub(crate) setup_save: Option<crate::composer_selector_setup::SetupSave>,
    /// The host install the picker started (`useAgentSwitch.install`); one at a time.
    pub(crate) installing: Option<crate::composer_selector_setup::SelectorInstall>,
    /// The sign-ins running from the selector, by their live agent as the account
    /// dialogs key theirs (`accounts_agent_auth_settled`); sign-ins to two agents run
    /// side by side and each settles its own.
    pub(crate) signing_in:
        std::collections::BTreeMap<String, crate::composer_selector_setup::SelectorSignIn>,
    /// A live chat's Thinking, Fast mode and on/off picks shown before the agent answers
    /// (`useOptimisticSelect`, `useOptimisticSwitch`), by (session, option): the wire value
    /// and the call that sent it. That call's answer drops it; a refusal drops it too, so the
    /// advertised value shows again. An earlier pick's answer leaves it (its generation).
    pub(crate) optimistic: BTreeMap<(String, String), (Value, client::CallId)>,
    /// Option values each agent refused (`useRejectedOptionValues`).
    pub(crate) rejected: crate::composer_selector_rejected::RejectedValues,
    /// Catalog refresh keys already checked automatically in this app run (`autoRefreshRequested`).
    pub(crate) catalog_refreshes: BTreeSet<String>,
    /// Warm keys whose catalog refresh the user asked for; a non-spawn failure toasts when it settles.
    pub(crate) manual_catalog_refreshes: BTreeSet<String>,
    pub(crate) opencode_recents: crate::composer_opencode_controls::HeldRecents,
}

/// `MODEL_CATALOG_STALE_MS`: a cached provider list is re-read after five minutes.
const MODEL_CATALOG_STALE_MS: f64 = 5.0 * 60_000.0;

/// How long a failed favorites read waits before it is asked again.
const FAVORITES_RETRY_S: f64 = 3.0;

/// A selector read or write on the wire.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum SelectorCall {
    ReadFavorites,
    WriteFavorites,
    ReadCatalog(String),
    ReadAcpCatalog,
    /// The picker's `install_acp_agent`, by config.
    Install(String),
}

/// One composer's panel state (kept in its draft).
pub(crate) fn fresh_search() -> TextEdit {
    TextEdit::new("")
}

/// `new Date().toISOString()` for a time in seconds since the epoch.
fn iso_now(now: f64) -> String {
    model::snapshots::iso(now * 1000.0)
}

impl State {
    /// The agent the launcher's chip names: the pick, else the first config.
    pub(crate) fn shown_agent_id(&self, host: &Host) -> Option<String> {
        match host {
            Host::Group(_) | Host::Today => None,
            Host::Chat(id) => self.chat_config_id(id),
            Host::Launcher(_) => {
                let agents = &self.session.composer.agents;
                self.session.composer
                    .picked
                    .as_deref()
                    .and_then(|id| agents.iter().find(|a| a.id == id))
                    .or_else(|| agents.first())
                    .map(|a| a.id.clone())
            }
        }
    }

    /// Opening the panel: a fresh panel per opening (`generation`), and the reads it lists from.
    pub(crate) fn selector_opened(&mut self, host: &Host) {
        let draft = self.draft_mut(host);
        draft.selector.reset();
        draft.selector_search = fresh_search();
        self.read_favorites();
        self.opencode_picker_opened();
        self.fetch_acp_catalog();
        let ids: Vec<String> = self.session.composer.agents.iter().map(|a| a.id.clone()).collect();
        for id in ids {
            self.read_catalog(&id);
        }
        self.selector_load_models(host);
        self.selector_refresh_stale(host);
        self.load_rejected(host);
    }

    /// The agent whose model list the open panel waits on: the launcher's own agent, or the
    /// other agent a chat's tab shows.
    fn selector_list_target(&self, host: &Host) -> Option<String> {
        match host {
            Host::Launcher(_) | Host::Group(_) | Host::Today => self.shown_agent_id(host),
            Host::Chat(_) => self.draft(host).and_then(|d| d.selector.viewed_agent().map(str::to_owned)),
        }
    }

    /// `AgentLauncher`'s warm and `useOtherAgentCatalog`'s auto-load: an open panel waiting on a
    /// list nothing is fetching (no live session, cache or saved list, no start in flight and
    /// no recorded failure) starts that agent silently in the composer's folder. A saved list
    /// still being read is waited for, so an agent with one is never started for it.
    pub(crate) fn selector_load_models(&mut self, host: &Host) {
        if !self.open_selector_hosts().contains(host) {
            return;
        }
        let ctx = self.selector_ctx(host);
        let projection = self.selector_projection(host, &ctx);
        if !matches!(projection.view, sel::PanelView::Loading { .. }) {
            return;
        }
        let Some(target) = self.selector_list_target(host) else {
            return;
        };
        if self.session.composer.selector.catalogs.reading.contains(&target) {
            return;
        }
        let status = self.session.chat.acp.prepare_status(&target, &ctx.cwd);
        if status.preparing || status.prepared || status.error.is_some() {
            return;
        }
        log::info!("[composer] starting an agent silently to read its models");
        self.selector_setup_prepare(host, &target, false);
    }

    /// `AgentLauncher`'s warm: a launcher on screen selects its agent (`useLauncherPlace`) and
    /// starts it silently in the project folder, so the agent's whole option list (effort,
    /// modes) shows before the first send. A saved model list alone has no effort. A quick
    /// chat's launcher has no folder: it shows the agent's saved picks instead. A key already
    /// preparing, prepared or failed is left alone, so this can run every poll.
    pub(crate) fn launcher_warm(&mut self) {
        let shown: Vec<Host> = self
            .session.composer
            .attach
            .shown
            .borrow()
            .iter()
            .filter(|h| matches!(h, Host::Launcher(_)))
            .cloned()
            .collect();
        // A launcher that left the screen is selected again from scratch when it returns.
        self.session.composer.selector.launcher_selected.retain(|host, _| shown.contains(host));
        for host in shown {
            let Host::Launcher(project) = &host else {
                continue;
            };
            if !self.launcher_ready(project) || self.session.composer.launching.is_some() {
                continue;
            }
            let Some(config_id) = self
                .shown_agent_id(&host)
                .filter(|id| self.session.composer.agents.iter().any(|a| &a.id == id))
            else {
                continue;
            };
            // React selects from the effect's deps (`activeConfigId`): the poll selects only
            // when the launcher's shown agent changed, not on every pass.
            if self.session.composer.selector.launcher_selected.get(&host) != Some(&config_id) {
                self.launcher_selects(&host, &config_id);
            }
            if project == crate::new_chat::QUICK {
                self.quick_launcher_restore(&host, &config_id);
            }
            let ctx = self.selector_ctx(&host);
            // React warms only a `ready` entry (`selectedEntry.status === 'ready'`). The
            // selection above is not gated: the shown agent stays selected; only the silent
            // start is skipped.
            if !launcher_agent_ready(&ctx, &config_id) {
                continue;
            }
            let cwd = ctx.cwd;
            let status = self.session.chat.acp.prepare_status(&config_id, &cwd);
            if cwd.is_empty() || status.preparing || status.prepared || status.error.is_some() {
                continue;
            }
            log::info!("[composer] warming the launcher's agent for its options");
            self.selector_setup_prepare(&host, &config_id, false);
        }
    }

    /// The open panels, for a reply that may unblock their lists.
    pub(crate) fn open_selector_hosts(&self) -> Vec<Host> {
        let mut hosts: Vec<Host> = self
            .session
            .composer
            .drafts
            .iter()
            .filter(|(_, d)| d.agent_open)
            .map(|(h, _)| h.clone())
            .collect();
        // The phone sheet reads the same panel without setting `agent_open`; its host
        // outlives the overlay, so a read settling after close must not re-check.
        if self.overlays.is_open(crate::model_sheet::MODEL_SHEET)
            && let Some(sheet) = &self.session.composer.sheet_host
            && !hosts.contains(sheet)
        {
            hosts.push(sheet.clone());
        }
        hosts
    }

    /// One press, key or edit in a composer's selector.
    pub(crate) fn selector_act(&mut self, host: &Host, act: SelectorAct, tx: &mut Tx) {
        if leaves_accounts(&act) {
            self.session.composer.account_chips.open = None;
        }
        match act {
            SelectorAct::Open(open) => {
                if open && self.composer_locked(host) {
                    return;
                }
                self.composer_agent_menu(host, open);
                if open {
                    self.selector_opened(host);
                    let opened = host.clone();
                    pin_panel(&host.key(), tx, move |s: &mut State, at| s.draft_mut(&opened).selector.pinned = Some(at));
                    tx.focus(format!("{}-selector-search", host.key()), false);
                } else {
                    self.draft_mut(host).selector.reset();
                }
            }
            SelectorAct::SearchChanged => {
                let draft = self.draft_mut(host);
                let query = draft.selector_search.text.clone();
                draft.selector.set_query(query);
                // Clearing a search can bring back a loading view nothing started yet.
                self.selector_load_models(host);
                self.selector_refresh_stale(host);
                self.selector_announce(host, tx);
            }
            SelectorAct::SearchKey(key) => self.selector_key(host, key, tx),
            SelectorAct::SelectTab(config_id) => {
                self.selector_open_agent(host, &config_id);
                self.selector_focus_search(host, tx);
            }
            SelectorAct::ShowFavorites | SelectorAct::ShowMore => {
                let draft = self.draft_mut(host);
                draft.selector_search = fresh_search();
                if act == SelectorAct::ShowMore { draft.selector.show_more() } else { draft.selector.show_favorites() }
                self.selector_focus_search(host, tx);
            }
            SelectorAct::ToggleSection { key, open } => self.draft_mut(host).selector.fold_section(key, open),
            SelectorAct::ShowOptions(open) => {
                // The options take the place of a setup too.
                if open && self.draft(host).is_some_and(|d| d.selector.setup_config_id.is_some()) {
                    self.selector_act(host, SelectorAct::SetupBack, tx);
                }
                let ui = &mut self.draft_mut(host).selector;
                ui.open_flyout = None;
                ui.options_open = open;
            }
            SelectorAct::OpenSetup(config_id) => {
                self.open_agent_setup(host, config_id);
                self.selector_setup_opened(host);
            }
            SelectorAct::SetupBack => {
                self.clear_setup_keys(host);
                let ui = &mut self.draft_mut(host).selector;
                ui.setup_config_id = None;
                ui.setup_save = sel::SaveState::Idle;
            }
            SelectorAct::PickModel {
                config_id,
                model_id,
                values,
            } => {
                let before = self.selector_projection(host, &self.selector_ctx(host));
                self.draft_mut(host).selector.hold_sections(&before);
                self.selector_pick(host, config_id.as_deref(), &model_id, values, tx);
                // Enter in a search goes on from the row that was pressed.
                let after = self.selector_projection(host, &self.selector_ctx(host));
                self.draft_mut(host).selector.highlight = after.row_of(config_id.as_deref(), &model_id).filter(|_| after.searching);
                self.selector_focus_search(host, tx);
            }
            SelectorAct::ToggleFavorite {
                config_id,
                model_id,
                options,
                in_favorites: _,
            } => {
                let highlighted = |s: &Self| s.draft(host).filter(|d| d.selector.highlight.is_some()).map(|_| s.selector_projection(host, &s.selector_ctx(host)));
                let before = highlighted(self);
                self.toggle_favorite(config_id, model_id, options);
                if let Some(at) = before.zip(highlighted(self)).and_then(|(before, after)| after.highlight_kept(&before)) {
                    self.draft_mut(host).selector.highlight = Some(at);
                }
            }
            SelectorAct::ToggleFlyout(id) => self.draft_mut(host).selector.open_flyout = id,
            SelectorAct::SetOption { option_id, value } => {
                self.draft_mut(host).selector.open_flyout = None;
                // The value already shown is not set again (`if (next !== value)`, and
                // `useOptimisticSelect`'s no-op), whatever its category; the Context list
                // sets it regardless (`trySet` with no check).
                let ctx = self.selector_ctx(host);
                let option = ctx.option(&option_id);
                let context = option.is_some_and(sel::is_context_option);
                if !context && option.and_then(|o| ctx.effective_value(o)).as_deref() == Some(value.as_str()) {
                    return;
                }
                self.selector_try_set(host, &option_id, Value::String(value))
            }
            SelectorAct::ToggleOption { option_id, checked } => {
                let ctx = self.selector_ctx(host);
                let option = ctx.option(&option_id);
                let wire = match option {
                    Some(o) if o.get("type").and_then(Value::as_str) == Some("boolean") => {
                        Some(Value::Bool(checked))
                    }
                    // The next value follows the one shown, a pick on its way included.
                    Some(o) => {
                        let shown = ctx.effective_value(o);
                        sel::opposite_fast_mode_value(o, shown.as_deref())
                            .and_then(|next| sel::wire_config_value(o, &next))
                    }
                    None => None,
                };
                if let Some(wire) = wire {
                    self.selector_try_set(host, &option_id, wire);
                }
            }
            SelectorAct::RetryModels => {
                let ids: Vec<String> = self.session.composer.agents.iter().map(|a| a.id.clone()).collect();
                for id in ids {
                    self.read_catalog(&id);
                }
                // "Try again" is a new intent: drop the recorded failure and start again.
                let cwd = self.selector_ctx(host).cwd;
                if let Some(target) = self.selector_list_target(host)
                    && self.session.chat.acp.prepare_status(&target, &cwd).error.is_some()
                {
                    self.selector_setup_prepare(host, &target, true);
                }
                self.selector_load_models(host);
            }
            SelectorAct::RefreshModels => self.selector_refresh_models(host),
            SelectorAct::Wait => {
                self.draft_mut(host).selector.confirm = None;
                self.selector_close(host, tx);
            }
            SelectorAct::CancelTurnAndSwitch => {
                let Some((config_id, pick)) = self.draft_mut(host).selector.confirm.take() else {
                    return;
                };
                let Host::Chat(session) = host else { return };
                self.selector_close(host, tx);
                log::info!("[composer] a chat stops its turn to switch agents");
                self.session.composer
                    .selector
                    .arm_picks
                    .insert(session.clone(), pick);
                self.acp_step(Event::CancelPrompt(session.clone()));
                self.session.chat.pending_arm.insert(
                    session.clone(),
                    (
                        config_id,
                        self.now + crate::agent_switch::TURN_CLEAR_TIMEOUT_S,
                    ),
                );
                self.arm_when_turn_cleared();
            }
            SelectorAct::CancelSwitch => {
                self.composer_switch(host, ui::composer::agent_menu::SwitchAct::Cancel, tx)
            }
            SelectorAct::OpenSheet => self.open_model_sheet(host),
            SelectorAct::SetupStart => self.selector_setup_start(host),
            SelectorAct::SetupRetry => self.selector_setup_retry(host),
            SelectorAct::Install(config_id) => self.selector_install(host, &config_id),
            SelectorAct::Guide(act) => self.install_guide_act(act),
            SelectorAct::StatusSignIn => {
                if let Some(config_id) = self.selector_ctx(host).effective().map(str::to_owned) {
                    self.open_agent_setup(host, config_id);
                    self.selector_setup_opened(host);
                }
            }
            SelectorAct::SignInMethod { config_id, method_id }
                if method_id == ui::composer::selector::ACCOUNT_SIGN_IN && self.setup_offers_account_sign_in(host, &config_id) =>
            {
                self.selector_close(host, tx);
                if self.overlays.is_open(crate::model_sheet::MODEL_SHEET) {
                    self.close_model_sheet();
                }
                self.recover_setup_sign_in(host, &config_id);
            }
            SelectorAct::SignInMethod {
                config_id,
                method_id,
            } => self.selector_sign_in(host, &config_id, &method_id, None),
            SelectorAct::SignInApiKey {
                config_id,
                method_id,
            } => {
                if let Some(input) = self.selector_api_key_input(host) {
                    self.selector_sign_in(host, &config_id, &method_id, Some(input));
                }
            }
            SelectorAct::SignInGateway {
                config_id,
                method_id,
            } => {
                if let Some(input) = self.selector_gateway_input(host) {
                    self.selector_sign_in(host, &config_id, &method_id, Some(input));
                }
            }
            SelectorAct::CancelSignIn { config_id } => self.selector_cancel_sign_in(host, &config_id),
            SelectorAct::OpenFactoryKey { .. } => {
                let draft = self.draft_mut(host);
                draft.factory_key_open = true;
                draft.factory_key = crate::composer_selector::fresh_search();
            }
            SelectorAct::CancelFactoryKey => {
                let draft = self.draft_mut(host);
                draft.factory_key_open = false;
                draft.factory_key_saving = false;
                draft.factory_key = crate::composer_selector::fresh_search();
            }
            SelectorAct::SaveFactoryKey { config_id } => self.save_factory_key(host, &config_id),
            SelectorAct::Account { provider, act } => {
                if act == ui::composer::account_chip::AccountAct::Manage {
                    self.composer_agent_menu(host, false);
                    self.draft_mut(host).selector.reset();
                }
                self.account_chip_act(host, provider, act);
            }
        }
    }

    /// A model's star pressed: the shared favorites gain or lose it.
    pub(crate) fn toggle_favorite(&mut self, config_id: String, model_id: String, options: Option<BTreeMap<String, String>>) {
        let key = sel::favorite_key(config_id, model_id, options);
        let on = !self.session.composer.selector.favorites.contains(&key);
        let added_at = iso_now(self.now);
        if let Some(write) = self
            .session.composer
            .selector
            .favorites
            .begin_set(key, on, added_at)
        {
            self.session.composer.selector.fav_queued.push(write);
            self.flush_favorites();
        }
    }

    /// Clears the typed API and gateway keys when a setup opens or closes, so a key typed
    /// for one agent can never be sent to another agent's sign-in.
    fn clear_setup_keys(&mut self, host: &Host) {
        if let Some(draft) = self.session.composer.drafts.get_mut(host) {
            draft.selector_api_key = fresh_search();
            draft.selector_gateway_key = fresh_search();
        }
    }

    fn open_agent_setup(&mut self, host: &Host, config_id: String) {
        self.clear_setup_keys(host);
        let draft = self.draft_mut(host);
        draft.selector.open_setup(config_id);
        draft.selector_search = fresh_search();
    }

    /// After a press in the rail or on a model the search takes the keys again, so the arrows go
    /// on in the list. Not for a finger: the search would raise its keyboard.
    fn selector_focus_search(&self, host: &Host, tx: &mut Tx) {
        if self.draft(host).is_some_and(|d| d.agent_open) && !ui::pointer::coarse() {
            tx.focus(format!("{}-selector-search", host.key()), false);
        }
    }

    fn selector_close(&mut self, host: &Host, tx: &mut Tx) {
        self.composer_agent_menu(host, false);
        self.draft_mut(host).selector.reset();
        self.refocus_field(host, tx);
    }

    /// A key of the search field (`onSearchKeyDown`).
    fn selector_key(&mut self, host: &Host, key: NavKey, tx: &mut Tx) {
        // The accounts cover the list: Escape goes back to it, and its rows take no key.
        if self.account_view(host).is_some_and(|account| account.open) {
            match key {
                NavKey::Escape => {
                    self.session.composer.account_chips.open = None;
                    return;
                }
                NavKey::Enter | NavKey::Down | NavKey::Up => return,
                _ => {}
            }
        }
        let ctx = self.selector_ctx(host);
        let projection = self.selector_projection(host, &ctx);
        let edit = option_sections(&ctx).0;
        match key_step(&mut self.draft_mut(host).selector, &projection, &edit, key) {
            KeyStep::None => {}
            KeyStep::Moved => {
                let projection = self.selector_projection(host, &ctx);
                reveal_highlight(&host.key(), &projection, tx);
            }
            KeyStep::Provider(sel::RailStop::Favorites) => self.selector_act(host, SelectorAct::ShowFavorites, tx),
            KeyStep::Provider(sel::RailStop::Agent(id)) => match host {
                Host::Chat(_) => self.selector_act(host, SelectorAct::SelectTab(id), tx),
                // The launcher takes and starts the agent it opens, so the keys only reach its
                // tile, and Enter there opens it.
                Host::Launcher(_) | Host::Group(_) | Host::Today => tx.focus(format!("{}-tab-{id}", host.key()), true),
            },
            KeyStep::Act(act, words) => {
                self.selector_act(host, act, tx);
                tx.announce(words, rune::LiveRegion::Polite);
            }
            KeyStep::Pick(row) => match *row {
                sel::ListRow::Agent(tab) => self.selector_open_agent(host, &tab.config_id),
                sel::ListRow::Model(model) => {
                    let values = model.favorite.and_then(|fav| fav.favorite.options);
                    self.selector_pick(host, model.config_id.as_deref(), &model.model.value, values, tx);
                    // A busy chat asks first, in the panel.
                    if self.draft(host).is_some_and(|d| d.selector.confirm.is_none()) {
                        self.selector_close(host, tx);
                    }
                }
            },
            KeyStep::Close => self.selector_close(host, tx),
            KeyStep::Cleared => self.draft_mut(host).selector_search = fresh_search(),
        }
    }

    /// `Enter picks <row>` for a screen reader while the search box has focus.
    fn selector_announce(&self, host: &Host, tx: &mut Tx) {
        let ctx = self.selector_ctx(host);
        if let Some(words) = sel::highlight_announcement(&self.selector_projection(host, &ctx)) {
            tx.announce(words, rune::LiveRegion::Polite);
        }
    }

    /// The provider whose cached catalog the open panel may re-read (`useCatalogRefresh`).
    /// A live chat's own current agent is excluded: its running session owns the advertised list.
    pub(crate) fn selector_refresh_target(
        &self,
        ctx: &SelectorCtx,
        projection: &PanelProjection,
    ) -> Option<String> {
        if projection.searching {
            return None;
        }
        let view_id = projection.view_id.as_deref()?;
        let is_other = !sel::same_config(Some(view_id), ctx.effective())
            && !sel::same_config(Some(view_id), ctx.current.as_deref());
        if !is_other && !ctx.is_draft {
            return None;
        }
        let tab = projection.view_tab.as_ref()?;
        let ready = tab
            .entry
            .as_ref()
            .map(|entry| entry.status == sel::AgentStatus::Ready)
            .unwrap_or_else(|| tab.config.is_some());
        ready.then(|| tab.config_id.clone())
    }

    /// `useCatalogRefresh`'s automatic stale-while-revalidate check: the saved list stays on
    /// screen while one silent fresh prepare replaces it. Each key is checked at most once.
    fn selector_refresh_stale(&mut self, host: &Host) {
        let ctx = self.selector_ctx(host);
        let projection = self.selector_projection(host, &ctx);
        let Some(target) = self.selector_refresh_target(&ctx, &projection) else {
            return;
        };
        if sel::known_catalog(
            &self.session.chat.acp,
            &self.session.composer.selector.catalogs,
            &ctx.cwd,
            &target,
        )
        .is_none()
        {
            return;
        }
        if ctx.cwd.is_empty() {
            return;
        }
        let key = model::acp::State::prepare_key(&target, &ctx.cwd);
        if self.session.composer.selector.catalog_refreshes.contains(&key) {
            return;
        }
        let status = self.session.chat.acp.prepare_status(&target, &ctx.cwd);
        if status.preparing || status.error.is_some() {
            return;
        }
        let updated_at = self
            .session
            .chat
            .acp
            .agent_options_cache
            .get(&target)
            .and_then(|entry| entry.get("updatedAt"))
            .and_then(serde_json::Value::as_f64)
            .or_else(|| {
                self.session
                    .composer
                    .selector
                    .catalogs
                    .by_config
                    .get(&target)
                    .and_then(|raw| raw.as_ref())
                    .and_then(|raw| raw.get("updatedAt"))
                    .and_then(serde_json::Value::as_f64)
            });
        let stale = updated_at.is_none_or(|at| crate::ids::now_ms() - at > MODEL_CATALOG_STALE_MS);
        if !stale {
            return;
        }
        log::info!("[composer] refreshing a stale model catalog in the background");
        self.session.composer.selector.catalog_refreshes.insert(key);
        self.selector_setup_prepare(host, &target, true);
    }

    /// The agents an open search still waits for: listing their models now, or next to. An agent
    /// that failed, or that this panel already asked, is not waited for.
    pub(crate) fn selector_search_waits(&self, ctx: &SelectorCtx, ui: &sel::PanelUiState, projection: &PanelProjection) -> Vec<String> {
        if ctx.cwd.is_empty() {
            return Vec::new();
        }
        let waits = |id: &String| {
            let status = self.session.chat.acp.prepare_status(id, &ctx.cwd);
            status.preparing
                || self.session.chat.acp.listing_models(id, &ctx.cwd)
                || (!ui.late.contains(id) && !status.prepared && status.error.is_none() && self.session.composer.agents.iter().any(|a| a.id == *id))
        };
        projection.unsearched.iter().map(|tab| tab.config_id.clone()).filter(waits).collect()
    }

    /// Runs every poll. An open search starts the agents that never listed their models, silently
    /// and one at a time, so it can look through every provider. The lists are saved, so a later
    /// search needs no start.
    pub(crate) fn selector_search_tick(&mut self) -> bool {
        let mut changed = false;
        for host in self.open_selector_hosts() {
            let Some(ui) = self.draft(&host).map(|d| &d.selector).filter(|ui| !ui.query.is_empty()) else {
                continue;
            };
            let ctx = self.selector_ctx(&host);
            let projection = self.selector_projection(&host, &ctx);
            let waits = self.selector_search_waits(&ctx, ui, &projection);
            let acp = &self.session.chat.acp;
            if waits.iter().any(|id| acp.listing_models(id, &ctx.cwd) || acp.prepare_status(id, &ctx.cwd).preparing) {
                continue;
            }
            // The composer's own agent is the launcher's or the chat's to start, and a saved
            // list still being read may need no start.
            let reading = &self.session.composer.selector.catalogs.reading;
            let next = waits.into_iter().find(|id| !reading.contains(id) && !sel::same_config(Some(id), projection.effective_id.as_deref()));
            let Some(id) = next else {
                continue;
            };
            log::info!("[composer] starting an agent silently to list its models for a search");
            self.draft_mut(&host).selector.late.push(id.clone());
            let project = self.project_of(&host);
            self.acp_step(Event::ListAgentModels(id, ctx.cwd, project));
            changed = true;
        }
        changed
    }

    /// The refresh control's press: cancel the prepared probe and start it again.
    fn selector_refresh_models(&mut self, host: &Host) {
        let ctx = self.selector_ctx(host);
        let projection = self.selector_projection(host, &ctx);
        let Some(target) = self.selector_refresh_target(&ctx, &projection) else {
            return;
        };
        if ctx.cwd.is_empty() {
            return;
        }
        log::info!("[composer] refreshing a provider's model catalog");
        self.selector_refresh_prepare(host, &target);
    }

    /// Manual catalog refresh failures the warm pool does not toast itself (`spawn` already
    /// does when the prepare is not silent). Runs after every ACP step, like React's effect.
    pub(crate) fn settle_manual_catalog_refreshes(&mut self) {
        let keys: Vec<String> = self
            .session
            .composer
            .selector
            .manual_catalog_refreshes
            .iter()
            .filter(|key| !self.session.chat.acp.preparing_chat_keys.contains_key(*key))
            .cloned()
            .collect();
        for key in keys {
            self.session.composer.selector.manual_catalog_refreshes.remove(&key);
            let Some(error) = self.session.chat.acp.prepare_chat_errors.get(&key) else {
                continue;
            };
            if error.get("category").and_then(Value::as_str) == Some("spawn") {
                continue;
            }
            let detail = error
                .get("detail")
                .and_then(Value::as_str)
                .filter(|detail| !detail.is_empty())
                .or_else(|| error.get("label").and_then(Value::as_str))
                .unwrap_or("Could not refresh the models.")
                .to_owned();
            self.toast_error(&detail, "");
        }
    }

    /// `openAgent`: the launcher selects that agent; a chat only shows its models. An agent not
    /// set up opens its setup. One not installed cannot be selected yet: the launcher shows its
    /// install view and starts the install its row offers.
    pub(crate) fn selector_open_agent(&mut self, host: &Host, config_id: &str) {
        let ctx = self.selector_ctx(host);
        let projection = self.selector_projection(host, &ctx);
        let Some(tab) = tab_in(&projection, config_id) else {
            return;
        };
        if sel::agent_group(&tab, &ctx.configs, ctx.current.as_deref()) == sel::AgentGroup::Setup {
            self.open_agent_setup(host, tab.config_id);
            return;
        }
        let launcher = matches!(host, Host::Launcher(_));
        if launcher && sel::is_installed_tab(&tab) {
            let draft = self.draft_mut(host);
            draft.selector.show(None);
            draft.selector_search = fresh_search();
            self.select_launcher_agent(host, &tab.config_id);
            self.read_catalog(&tab.config_id);
            self.selector_load_models(host);
            self.selector_refresh_stale(host);
            return;
        }
        let current = ctx.current.clone();
        let draft = self.draft_mut(host);
        draft.selector.open_agent_view(&tab, current.as_deref());
        draft.selector_search = fresh_search();
        if launcher {
            if tab.entry.as_ref().is_some_and(|entry| entry.installable) {
                self.selector_install(host, &tab.config_id);
            }
            return;
        }
        self.read_catalog(&tab.config_id);
        self.selector_load_models(host);
        self.selector_refresh_stale(host);
    }

    /// The launcher's agent for its next chat (`rememberLastSelectedAgent`).
    pub(crate) fn select_launcher_agent(&mut self, host: &Host, config_id: &str) {
        if !self.session.composer.agents.iter().any(|a| a.id == config_id) {
            return;
        }
        log::info!("[composer] the launcher picked an agent");
        self.session.composer.picked = Some(config_id.to_owned());
        self.launcher_selects(host, config_id);
        self.session.composer
            .selector
            .launcher_picks
            .retain(|h, (cfg, _)| h != host || cfg == config_id);
        let key = "agents/last-selected";
        self.write(
            key,
            json!({ "agentId": config_id, "mode": "acp" }),
            Pending::Write(key.to_owned()),
        );
    }

    /// `pick`: a model on the composer's agent, on the chat's own agent while a switch is armed
    /// (keeps the agent), or on another agent (arms the switch, or holds it while busy). The
    /// panel stays open: the model's effort levels come next.
    fn selector_pick(
        &mut self,
        host: &Host,
        config_id: Option<&str>,
        model_id: &str,
        values: Option<BTreeMap<String, String>>,
        tx: &mut Tx,
    ) {
        let ctx = self.selector_ctx(host);
        let Some(config_id) = config_id
            .map(str::to_owned)
            .or_else(|| ctx.effective().map(str::to_owned))
        else {
            return;
        };
        let values_map = values.clone().map(|v| {
            v.into_iter()
                .map(|(k, v)| (k, Value::String(v)))
                .collect::<Map<_, _>>()
        });
        if sel::same_config(Some(&config_id), ctx.effective()) {
            match host {
                Host::Chat(session) => {
                    if ctx.armed.is_some() {
                        let option = model_config_id(ctx.catalog().as_ref());
                        self.arm_model_pick(
                            session,
                            &config_id,
                            SwitchModelPick {
                                model_id: model_id.to_owned(),
                                model_config_id: option,
                                values,
                            },
                        );
                    } else {
                        log::info!("[composer] a chat picked a model");
                        self.acp_step(Event::PickModel(
                            session.clone(),
                            model_id.to_owned(),
                            values_map,
                        ));
                    }
                }
                Host::Launcher(_) => {
                    self.launcher_model_pick(host, &config_id, model_id, values, &ctx.catalog())
                }
                Host::Group(_) | Host::Today => {}
            }
            return;
        }
        let known = sel::known_catalog(
            &self.session.chat.acp,
            &self.session.composer.selector.catalogs,
            &ctx.cwd,
            &config_id,
        );
        if let Host::Chat(session) = host
            && sel::same_config(Some(&config_id), ctx.current.as_deref())
        {
            // `pickCurrentModel`: keep the chat's agent, then pick on it.
            log::info!("[composer] a chat keeps its agent and picks a model");
            self.composer_switch(host, ui::composer::agent_menu::SwitchAct::Cancel, tx);
            self.acp_step(Event::PickModel(
                session.clone(),
                model_id.to_owned(),
                values_map,
            ));
            self.draft_mut(host).selector.follow_pick();
            return;
        }
        let pick = SwitchModelPick {
            model_id: model_id.to_owned(),
            model_config_id: model_config_id(known.as_ref()),
            values,
        };
        match host {
            Host::Chat(session) => {
                if self.selector_gate(host).0 {
                    let ui = &mut self.draft_mut(host).selector;
                    ui.show(Some(config_id.clone()));
                    ui.confirm = Some((config_id, pick));
                    self.draft_mut(host).selector_search = fresh_search();
                    return;
                }
                let session = session.clone();
                log::info!("[composer] a chat arms an agent switch with a model");
                self.acp_step(Event::ArmAgentSwitch(session.clone(), config_id.clone(), 0));
                self.remember_armed_agent(&session);
                self.arm_model_pick(&session, &config_id, pick);
            }
            Host::Launcher(_) => {
                self.select_launcher_agent(host, &config_id);
                self.launcher_model_pick(host, &config_id, model_id, pick.values, &known);
                self.draft_mut(host).selector.follow_pick();
            }
            Host::Group(_) | Host::Today => {}
        }
    }

    /// `armModelPick`: the armed switch takes the model and its values (the pick's, else the
    /// values saved for that model), with the model in its config option when the list came
    /// from one.
    pub(crate) fn arm_model_pick(&mut self, session: &str, config_id: &str, pick: SwitchModelPick) {
        // A favorite may hold the alias form of the armed agent's id (`sameConfig`).
        let Some(armed) = self
            .armed_config(session)
            .filter(|a| sel::same_config(Some(a), Some(config_id)))
        else {
            return;
        };
        let config_id = armed.as_str();
        let mut values: Map<String, Value> = match pick.values {
            Some(v) => v.into_iter().map(|(k, v)| (k, Value::String(v))).collect(),
            None => self.saved_values_json(config_id, &pick.model_id),
        };
        if let Some(option) = &pick.model_config_id {
            values.insert(option.clone(), Value::String(pick.model_id.clone()));
        }
        let mut picks = json!({ "modelId": pick.model_id });
        if !values.is_empty() {
            picks["configValues"] = Value::Object(values);
        }
        match serde_json::from_value(picks) {
            Ok(picks) => self.acp_step(Event::SetSwitchPendingOption(session.to_owned(), picks)),
            Err(e) => log::warn!("[composer] unreadable switch pick: {e}"),
        }
    }

    fn saved_values_json(&self, config_id: &str, model_id: &str) -> Map<String, Value> {
        match self.session.chat.saved_picks.get(config_id) {
            Some(crate::controls::SavedPicks::Read(saved)) => saved
                .get("modelValues")
                .and_then(|m| m.get(model_id))
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default(),
            _ => Map::new(),
        }
    }

    /// The launcher's model pick (`handleSetModel` with no prepared session): held for the
    /// launch and saved as the agent's choice (`persistComposerOptions`).
    fn launcher_model_pick(
        &mut self,
        host: &Host,
        config_id: &str,
        model_id: &str,
        values: Option<BTreeMap<String, String>>,
        catalog: &Option<sel::ModelCatalog>,
    ) {
        let option = model_config_id(catalog.as_ref());
        let mut patch = json!({ "modelId": model_id });
        let mut config_values = Map::new();
        if let Some(option) = &option {
            config_values.insert(option.clone(), json!(model_id));
        }
        if let Some(values) = &values {
            patch["modelValues"] = json!({ model_id: values });
            for (k, v) in values {
                config_values.insert(k.clone(), json!(v));
            }
        }
        if let Some(option) = &option {
            patch["configValues"] = json!({ option: model_id });
        }
        let options = self.selector_ctx(host).options;
        let entry = self
            .session.composer
            .selector
            .launcher_picks
            .entry(host.clone())
            .or_insert_with(|| (config_id.to_owned(), json!({})));
        if entry.0 != config_id {
            *entry = (config_id.to_owned(), json!({}));
        }
        // `pendingWithModel`: the last model's scoped values do not carry over; mode-category
        // values stay.
        let prev = entry
            .1
            .get("configValues")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let mut merged = model::acp::agent_wide_values(prev, &options);
        merged.extend(config_values);
        entry.1["modelId"] = json!(model_id);
        if merged.is_empty() {
            if let Some(obj) = entry.1.as_object_mut() {
                obj.remove("configValues");
            }
        } else {
            entry.1["configValues"] = Value::Object(merged);
        }
        log::info!("[composer] the launcher picked a model");
        self.save_picks(config_id.to_owned(), patch);
    }

    /// The launcher's mode pick (`handleSetMode` with no prepared session): held for the
    /// launch and saved as the agent's choice.
    pub(crate) fn launcher_mode_pick(&mut self, host: &Host, mode_id: String) {
        let Some(config_id) = self.shown_agent_id(host) else {
            return;
        };
        let entry = self
            .session.composer
            .selector
            .launcher_picks
            .entry(host.clone())
            .or_insert_with(|| (config_id.clone(), json!({})));
        if entry.0 != config_id {
            *entry = (config_id.clone(), json!({}));
        }
        entry.1["modeId"] = json!(mode_id);
        log::info!("[composer] the launcher picked a mode");
        self.save_picks(config_id, json!({ "modeId": mode_id }));
    }

    /// An option from the footer or the Edit flyout: the chat's agent sets it (an armed switch
    /// holds it for its target); the launcher keeps it for the launch and saves it.
    pub(crate) fn selector_set_option(&mut self, host: &Host, option_id: &str, value: Value) {
        match host {
            Host::Chat(session) => {
                if self.armed_config(session).is_some() {
                    let picks = json!({ "configValues": { option_id: value } });
                    match serde_json::from_value(picks) {
                        Ok(picks) => {
                            self.acp_step(Event::SetSwitchPendingOption(session.clone(), picks))
                        }
                        Err(e) => log::warn!("[composer] unreadable switch pick: {e}"),
                    }
                    return;
                }
                log::info!("[composer] a chat set an option");
                let shows = self.shows_before_ack(host, option_id);
                let before = self.session.sync.last_call();
                self.acp_step(Event::SetConfigOption(
                    session.clone(),
                    option_id.to_owned(),
                    value.clone(),
                    None,
                ));
                // The set goes out at once as the next call: the pick shows until that call
                // settles (`useOptimisticSelect`'s generation); one never sent shows nothing.
                if shows && self.session.sync.last_call() != before {
                    let call = self.session.sync.last_call();
                    self.session.composer.selector.optimistic.insert((session.clone(), option_id.to_owned()), (value, call));
                }
            }
            Host::Group(_) | Host::Today => {}
            Host::Launcher(_) => {
                let Some(config_id) = self.shown_agent_id(host) else {
                    return;
                };
                let stored = match &value {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                let entry = self
                    .session.composer
                    .selector
                    .launcher_picks
                    .entry(host.clone())
                    .or_insert_with(|| (config_id.clone(), json!({})));
                if entry.0 != config_id {
                    *entry = (config_id.clone(), json!({}));
                }
                let mut values = entry
                    .1
                    .get("configValues")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                values.insert(option_id.to_owned(), value);
                entry.1["configValues"] = Value::Object(values);
                let ctx = self.selector_ctx(host);
                let model = ctx.catalog().and_then(|c| c.current_value);
                // `modelValuesPatch`: only an option that follows the model is saved per model;
                // the model and mode options are agent-wide.
                let scoped = ctx.options.iter().any(|o| {
                    o.get("id").and_then(Value::as_str) == Some(option_id)
                        && !matches!(o.get("category").and_then(Value::as_str), Some("model" | "mode"))
                });
                let mut patch = json!({ "configValues": { option_id: stored } });
                if let Some(model) = model.filter(|_| scoped) {
                    patch["modelValues"] = json!({ model: { option_id: stored } });
                }
                self.save_picks(config_id, patch);
            }
        }
    }

    /// Whether a live chat shows the option's pick before the agent answers: Thinking and Fast
    /// mode (`useOptimisticSelect`) and an on/off option (`useOptimisticSwitch`), not Context
    /// or a footer choice, which show the agent's answer.
    fn shows_before_ack(&self, host: &Host, option_id: &str) -> bool {
        let ctx = self.selector_ctx(host);
        let controls = ctx.controls();
        let id_of = |o: &Option<Value>| o.as_ref().and_then(|o| o.get("id")).and_then(Value::as_str).map(str::to_owned);
        id_of(&controls.thought_level).as_deref() == Some(option_id)
            || id_of(&controls.fast_mode).as_deref() == Some(option_id)
            || ctx.options.iter().any(|o| {
                o.get("id").and_then(Value::as_str) == Some(option_id)
                    && o.get("type").and_then(Value::as_str) == Some("boolean")
            })
    }

    /// The agent answered the set sent as `call` (`ok`) or refused it: the pick it showed is
    /// dropped, for the answer's value or, refused, the advertised one. A later pick stays
    /// shown, whatever its value: a newer selection soft-replaces the older one's settlement
    /// (`useOptimisticSelect` ignores a superseded generation).
    pub(crate) fn settle_optimistic(&mut self, call: client::CallId, session_id: &str, option_id: &str) {
        let key = (session_id.to_owned(), option_id.to_owned());
        if self.session.composer.selector.optimistic.get(&key).is_some_and(|(_, sent)| *sent == call) {
            self.session.composer.selector.optimistic.remove(&key);
        }
    }

    /// Drops the open flyout once focus, having been inside it, lands elsewhere but its
    /// trigger: a press outside it (the search field, another model) or a Tab out. The press
    /// itself goes on to what it landed on (Radix `onInteractOutside` on a non-modal popover).
    pub(crate) fn selector_flyout_focus_tick(&mut self, focused: Option<&str>) -> bool {
        let mut changed = false;
        for (host, draft) in &mut self.session.composer.drafts {
            let open = draft.agent_open;
            changed |= flyout_focus_step(&host.key(), open, &mut draft.selector.open_flyout, &mut draft.flyout_focused, focused);
        }
        let sheet = self.overlays.is_open(crate::model_picker::SHEET);
        changed | self.model_picker.flyout_step(sheet, focused)
    }

    /// The picks a launcher held for `config_id`, taken for its new chat.
    pub(crate) fn take_launcher_picks(
        &mut self,
        project_id: &str,
        config_id: &str,
    ) -> Option<Value> {
        let host = Host::Launcher(project_id.to_owned());
        self.session.composer.selector.launcher_restored.remove(&host);
        let (cfg, picks) = self.session.composer.selector.launcher_picks.remove(&host)?;
        (cfg == config_id).then_some(picks)
    }

    // ----- favorites -----

    pub(crate) fn read_favorites(&mut self) {
        let ui = &mut self.session.composer.selector;
        if ui.favorites_asked || ui.favorites_loaded {
            return;
        }
        ui.favorites_asked = true;
        ui.favorites_retry_at = None;
        let key = self.device_key(FAVORITES_STORAGE_KEY);
        self.call(
            WsRequestType::StoreRead,
            json!({ "key": key }),
            Pending::Selector(SelectorCall::ReadFavorites),
        );
    }

    /// A new link: reads sent before it (or lost with the old one) never answer, so they are
    /// asked again, toggles waiting on the favorites read get it, and a refusal whose save never
    /// reached the store is written again.
    pub(crate) fn selector_reconnected(&mut self) {
        let ui = &mut self.session.composer.selector;
        ui.favorites_asked = false;
        ui.catalogs.reading.clear();
        if !ui.favorites_loaded && !ui.fav_queued.is_empty() {
            self.read_favorites();
        }
        for config_id in self.session.composer.selector.rejected.queued() {
            self.read_rejected(&config_id, crate::composer_selector_rejected::RejectedCall::Read);
        }
    }

    /// The timed retry of a failed favorites read; returns when to wake.
    pub(crate) fn selector_tick(&mut self, now: f64) -> Option<f64> {
        let due = self.session.composer.selector.favorites_retry_at?;
        if due > now {
            return Some(due);
        }
        self.session.composer.selector.favorites_retry_at = None;
        self.read_favorites();
        None
    }

    /// One favorites write at a time: the whole list, as the localStorage adapter writes it.
    fn flush_favorites(&mut self) {
        let ui = &mut self.session.composer.selector;
        if !ui.fav_inflight.is_empty() || ui.fav_queued.is_empty() {
            return;
        }
        if !ui.favorites_loaded {
            // Held until the stored list is read: the write carries the whole list.
            self.read_favorites();
            return;
        }
        ui.fav_inflight = std::mem::take(&mut ui.fav_queued);
        let list = serde_json::to_value(ui.favorites.list()).unwrap_or(Value::Array(Vec::new()));
        log::info!(
            "[composer] saving {} favorite models",
            ui.favorites.list().len()
        );
        self.write(
            FAVORITES_STORAGE_KEY,
            list,
            Pending::Selector(SelectorCall::WriteFavorites),
        );
    }

    // ----- saved model lists and the host catalog -----

    pub(crate) fn read_catalog(&mut self, config_id: &str) {
        if !self.session.composer.selector.catalogs.request_read(config_id) {
            return;
        }
        let key = self.device_key(&sel::model_catalog_key(config_id));
        self.call(
            WsRequestType::StoreRead,
            json!({ "key": key }),
            Pending::Selector(SelectorCall::ReadCatalog(config_id.to_owned())),
        );
    }

    /// `PersistModelCatalog`: the list a live chat advertised, saved for this device.
    pub(crate) fn persist_model_catalog(&mut self, config_id: String, catalog: Value) {
        self.session.composer
            .selector
            .catalogs
            .on_persisted(&config_id, catalog.clone());
        let key = sel::model_catalog_key(&config_id);
        self.write(&key, catalog, Pending::Write(key.clone()));
    }

    pub(crate) fn fetch_acp_catalog(&mut self) {
        self.ask_acp_catalog(false);
    }

    fn retry_acp_catalog(&mut self) {
        self.ask_acp_catalog(self.session.composer.selector.acp_catalog_fresh);
    }

    fn ask_acp_catalog(&mut self, fresh: bool) {
        if self.session.host.is_none() || self.session.composer.selector.acp_catalog_asked {
            return;
        }
        self.session.composer.selector.acp_catalog_asked = true;
        self.session.composer.selector.acp_catalog_fresh = fresh;
        let payload = if fresh { json!({ "refresh": true }) } else { json!({}) };
        log::debug!("[composer] reading the agent catalog over the control socket");
        self.call(
            WsRequestType::ListAcpCatalog,
            payload,
            Pending::Selector(SelectorCall::ReadAcpCatalog),
        );
    }

    pub(crate) fn refresh_acp_catalog(&mut self) {
        self.clear_acp_catalog_request();
        self.session.composer.selector.acp_catalog_asked = false;
        self.fetch_acp_catalog();
    }

    /// "Check again": the host looks for the agents anew, past its cache.
    pub(crate) fn recheck_acp_catalog(&mut self) {
        log::info!("[composer] checking the agent catalog again");
        self.clear_acp_catalog_request();
        self.session.composer.selector.acp_catalog_asked = false;
        self.ask_acp_catalog(true);
    }

    pub(crate) fn install_guide_act(&mut self, act: ui::composer::selector::setup::GuideAct) {
        use ui::composer::selector::setup::GuideAct;
        match act {
            GuideAct::Copied => {
                self.toasts.push(self.now, ui::overlay::ToastKind::Success, "Command copied", None);
            }
            GuideAct::CheckAgain => self.recheck_acp_catalog(),
        }
    }

    /// A viewed agent that a check found installed goes on to its setup or its models.
    fn selector_catalog_rechecked(&mut self, waited: &[String]) {
        for host in self.open_selector_hosts() {
            // A search or another view the user went to meanwhile stays.
            let shown = self.draft(&host).map(|d| &d.selector).filter(|p| p.query.is_empty() && !p.list_covered() && p.confirm.is_none());
            let Some(id) = shown.and_then(|p| p.viewed_agent()).filter(|id| waited.iter().any(|w| w == id)).map(str::to_owned) else {
                continue;
            };
            let ctx = self.selector_ctx(&host);
            if tab_in(&self.selector_projection(&host, &ctx), &id).is_some_and(|tab| sel::is_installed_tab(&tab)) {
                self.selector_open_agent(&host, &id);
            }
        }
    }

    pub(crate) fn acp_catalog_link_replaced(&mut self) {
        let had_read = self.clear_acp_catalog_request();
        let ui = &mut self.session.composer.selector;
        // A host switch drops the pending map but not the asked flag, so an asked read with no
        // catalog is lost too.
        if had_read || (ui.acp_catalog_asked && ui.acp_catalog.is_none()) {
            ui.acp_catalog_asked = false;
            self.retry_acp_catalog();
        }
    }

    fn clear_acp_catalog_request(&mut self) -> bool {
        let pending = &mut self.session.sync.pending;
        let before = pending.len();
        pending.retain(|_, call| !matches!(call, Pending::Selector(SelectorCall::ReadAcpCatalog)));
        before != pending.len()
    }

    pub(crate) fn acp_catalog_fetched(&mut self, result: Result<Value, String>) {
        self.onboarding_catalog_settled();
        match result {
            Ok(catalog) => {
                self.agents_catalog_read(&Ok(catalog.clone()));
                let waited: Vec<String> = self.agent_entries().into_iter().filter(|e| sel::entries::install_guide(e).is_some()).map(|e| e.config_id).collect();
                self.session.composer.selector.acp_catalog = Some(catalog);
                if !waited.is_empty() {
                    self.selector_catalog_rechecked(&waited);
                }
            }
            Err(e) => {
                log::warn!("[composer] the agent catalog read failed: {e}");
                self.session.composer.selector.acp_catalog_asked = false;
                self.agents_catalog_read(&Err(e));
            }
        }
        self.folder_picker_catalog_settled();
        self.accounts_catalog_settled();
    }

    pub(crate) fn selector_replied(
        &mut self,
        call: SelectorCall,
        result: Result<Option<Value>, WsError>,
    ) {
        match call {
            SelectorCall::ReadFavorites => match result {
                Ok(reply) => {
                    let raw = stored_value(reply).map(|v| match v {
                        Value::String(s) => s,
                        other => other.to_string(),
                    });
                    let loaded = sel::parse_favorites(raw.as_deref());
                    // Keeps the toggles made before the read (`reload` keeps keys in flight).
                    self.session.composer.selector.favorites.reload(loaded);
                    self.session.composer.selector.favorites_asked = false;
                    self.session.composer.selector.favorites_loaded = true;
                    self.flush_favorites();
                }
                Err(e) => {
                    log::warn!("[composer] reading the favorite models failed: {}", e.code);
                    let ui = &mut self.session.composer.selector;
                    ui.favorites_asked = false;
                    ui.favorites_retry_at = Some(self.now + FAVORITES_RETRY_S);
                }
            },
            SelectorCall::WriteFavorites => {
                let writes = std::mem::take(&mut self.session.composer.selector.fav_inflight);
                match result {
                    Ok(_) => writes
                        .iter()
                        .for_each(|w| self.session.composer.selector.favorites.confirm(w)),
                    Err(e) => {
                        log::warn!("[composer] saving the favorite models failed: {}", e.code);
                        writes
                            .iter()
                            .for_each(|w| self.session.composer.selector.favorites.rollback(w));
                        self.toast_error("Could not update favorites", &e.message);
                    }
                }
                self.flush_favorites();
            }
            SelectorCall::Install(config_id) => self.selector_installed(&config_id, result),
            SelectorCall::ReadAcpCatalog => match result {
                Ok(Some(catalog)) if catalog["agents"].is_array() => {
                    self.acp_catalog_fetched(Ok(catalog));
                }
                Ok(_) => {
                    self.acp_catalog_fetched(Err("The host returned an unreadable agent catalog.".to_owned()));
                }
                Err(e) if e.code == CLOSED => {
                    log::debug!("[composer] retrying the agent catalog after the control socket closed");
                    self.session.composer.selector.acp_catalog_asked = false;
                    self.retry_acp_catalog();
                }
                Err(e) => self.acp_catalog_fetched(Err(e.code)),
            },
            SelectorCall::ReadCatalog(config_id) => {
                match result {
                    Ok(reply) => self
                        .session.composer
                        .selector
                        .catalogs
                        .on_read(&config_id, stored_value(reply)),
                    Err(e) => {
                        log::warn!("[composer] reading a saved model list failed: {}", e.code);
                        self.session.composer.selector.catalogs.on_read_failed(&config_id);
                    }
                }
                for host in self.open_selector_hosts() {
                    if self.selector_list_target(&host).as_deref() == Some(config_id.as_str()) {
                        self.selector_load_models(&host);
                        self.selector_refresh_stale(&host);
                    }
                }
            }
        }
    }
}

/// React's `selectedEntry.status === 'ready'` with `warmSavedSelection`: a launcher warms only
/// an agent the panel's tabs group as ready, so a legacy saved id finds its entry and an agent
/// that still needs installing or setting up is left alone.
fn launcher_agent_ready(ctx: &SelectorCtx, config_id: &str) -> bool {
    let tabs = sel::all_agent_tabs(&sel::AgentTabSource {
        current_config_id: Some(config_id),
        armed_config_id: None,
        view_config_id: None,
        entries: &ctx.entries,
        agent_configs: &ctx.configs,
    });
    tabs.iter()
        .find(|tab| sel::agent_tab_selected(tab, Some(config_id)))
        .is_some_and(|tab| sel::agent_group(tab, &ctx.configs, Some(config_id)) == sel::AgentGroup::Ready)
}

/// One open selector's flyout against the focused key: focus inside marks it, and focus
/// leaving it for anything but its own trigger closes it. Whether the flyout closed.
pub(crate) fn flyout_focus_step(panel_key: &str, open: bool, open_flyout: &mut Option<String>, flyout_focused: &mut Option<String>, focused: Option<&str>) -> bool {
    let Some(id) = open_flyout.clone().filter(|_| open) else {
        *flyout_focused = None;
        return false;
    };
    let (scope, trigger) = ui::composer::selector::flyout_focus_keys(panel_key, &id);
    let inside = focused.is_some_and(|f| f == scope || f.strip_prefix(scope.as_str()).is_some_and(|r| r.starts_with('-')));
    if inside {
        *flyout_focused = Some(id);
        return false;
    }
    if flyout_focused.as_deref() == Some(id.as_str()) && focused != Some(trigger.as_str()) {
        *open_flyout = None;
        *flyout_focused = None;
        return true;
    }
    false
}

/// Whether `act` shows something else where the accounts are listed.
fn leaves_accounts(act: &SelectorAct) -> bool {
    matches!(
        act,
        SelectorAct::SearchChanged
            | SelectorAct::SelectTab(_)
            | SelectorAct::ShowFavorites
            | SelectorAct::ShowMore
            | SelectorAct::OpenSetup(_)
            | SelectorAct::ShowOptions(_)
    )
}

/// What a key of the search field asks of a selector, beyond what it did to the panel's state.
pub(crate) enum KeyStep {
    None,
    /// The highlight moved.
    Moved,
    /// The rail's stop before or after the open one.
    Provider(sel::RailStop),
    /// A press on something else in the panel, and what a reader hears of it.
    Act(SelectorAct, String),
    Pick(Box<sel::ListRow>),
    Close,
    /// Escape cleared the search.
    Cleared,
}

/// One key of the search field, for a composer's panel and every other picker's (`model_picker`). `edit`: the
/// options of the active model, with its effort.
pub(crate) fn key_step(ui: &mut sel::PanelUiState, projection: &PanelProjection, edit: &[sel::ChoiceSection], key: NavKey) -> KeyStep {
    match key {
        NavKey::Escape => match ui.on_escape() {
            EscapeOutcome::ClosePanel => KeyStep::Close,
            EscapeOutcome::ClearedQuery => KeyStep::Cleared,
            _ => KeyStep::None,
        },
        // The rows are out of sight.
        NavKey::Down | NavKey::Up | NavKey::Enter if ui.list_covered() => KeyStep::None,
        NavKey::Down | NavKey::Up => {
            ui.step_highlight(projection, key == NavKey::Down);
            KeyStep::Moved
        }
        NavKey::NextProvider | NavKey::PreviousProvider => projection.rail_step(key == NavKey::NextProvider).map_or(KeyStep::None, KeyStep::Provider),
        NavKey::LessEffort | NavKey::MoreEffort => match sel::step_effort(edit, key == NavKey::MoreEffort) {
            Some((option_id, level)) => {
                KeyStep::Act(SelectorAct::SetOption { option_id: option_id.to_owned(), value: level.value.clone() }, format!("Effort {}", level.name))
            }
            None => KeyStep::None,
        },
        NavKey::Enter => match projection.highlighted_row() {
            Some(row) => KeyStep::Pick(Box::new(row.clone())),
            None if projection.searching => KeyStep::None,
            None => KeyStep::Close,
        },
    }
}

/// Brings the highlighted row of the panel keyed `key` into sight and says what Enter picks.
pub(crate) fn reveal_highlight(key: &str, projection: &PanelProjection, tx: &mut Tx) {
    if let Some(row) = projection.highlighted_row() {
        tx.scroll_into_view(ui::composer::selector::row_key(key, projection, row));
    }
    if let Some(words) = sel::highlight_announcement(projection) {
        tx.announce(words, rune::LiveRegion::Polite);
    }
}
