//! The phone composer's model sheet (`MobileModelSheet`, Paper "2.6e"), drawn by
//! [`ui::composer::selector::sheet`]: the Provider row, the options card (Effort, Mode, Fast,
//! Context window and the rest), the search, the model list and the usage card at the root,
//! with sub-views on a route stack: every provider grouped by what a tap does
//! (`MobileProviderList`), an agent's install view, its setup screen
//! (`MobileProviderSetup`: save, start, sign in) and an option's choices. The panel's state is
//! the desktop selector's (`composer_selector`); only the routes and the provider search are
//! the sheet's own.

use std::collections::BTreeMap;
use std::rc::Rc;

use model::compact::{CompactRequest, CompactSignals};
use model::selector::{self as sel, AgentTab, ChoiceSection, OptionChoice, SetupPhase};
use model::settings::account_chip as chip;
use model::settings::accounts::{Provider, Readiness};
use rune::{El, TextEdit, Tx};
use serde_json::Value;
use theme::Tokens;
use ui::composer::selector::SelectorAct;
use ui::composer::selector::sheet::{
    self as phone, ClaudeUsage, CompactView, SheetAct, SheetRoute, SheetSpec, UsageCard,
};
use ui::composer::view::Place;

use crate::State;
use crate::composer::Host;

/// The sheet's overlay key.
pub const MODEL_SHEET: &str = "composer-model-sheet";

/// The sheet's own state: its route stack, the providers search and the Context row's
/// Compact request, which lives as long as the sheet is open (the card's `useCompactRequest`).
pub struct ModelSheetUi {
    pub routes: Vec<SheetRoute>,
    pub provider_search: TextEdit,
    pub compact: CompactRequest,
}

impl Default for ModelSheetUi {
    fn default() -> Self {
        Self {
            routes: Vec::new(),
            provider_search: crate::composer_selector::fresh_search(),
            compact: CompactRequest::default(),
        }
    }
}

impl State {
    /// The phone pill of `host`'s composer: its model sheet, which reads what the desktop
    /// panel reads when it opens.
    pub(crate) fn open_model_sheet(&mut self, host: &Host) {
        if self.composer_locked(host) {
            return;
        }
        log::info!("[composer] model sheet opened");
        self.composer.sheet_host = Some(host.clone());
        self.composer.model_sheet = ModelSheetUi::default();
        self.selector_opened(host);
        self.overlays.open(MODEL_SHEET);
    }

    pub(crate) fn close_model_sheet(&mut self) {
        self.close(MODEL_SHEET);
        self.composer.model_sheet = ModelSheetUi::default();
        if let Some(host) = self.composer.sheet_host.clone()
            && self.composer.drafts.contains_key(&host)
        {
            let draft = self.draft_mut(&host);
            draft.selector.reset();
            draft.selector_search = crate::composer_selector::fresh_search();
            draft.selector_api_key = crate::composer_selector::fresh_search();
            draft.selector_gateway_key = crate::composer_selector::fresh_search();
        }
    }

    fn sheet_push(&mut self, route: SheetRoute) {
        self.composer.model_sheet.routes.push(route);
    }

    fn sheet_pop(&mut self) {
        let host = self.composer.sheet_host.clone();
        if let Some(SheetRoute::Setup(_) | SheetRoute::Install(_)) =
            self.composer.model_sheet.routes.pop()
            && let Some(host) = host
        {
            self.selector_act_plain(&host, SelectorAct::SetupBack);
        }
        if !matches!(
            self.composer.model_sheet.routes.last(),
            Some(SheetRoute::Providers)
        ) {
            self.composer.model_sheet.provider_search = crate::composer_selector::fresh_search();
        }
    }

    /// Back to the model list.
    fn sheet_reset(&mut self) {
        while !self.composer.model_sheet.routes.is_empty() {
            self.sheet_pop();
        }
    }

    fn selector_act_plain(&mut self, host: &Host, act: SelectorAct) {
        let mut tx = Tx::default();
        self.selector_act(host, act, &mut tx);
    }

    /// A press in the sheet.
    pub(crate) fn model_sheet_act(&mut self, act: SheetAct, tx: &mut Tx) {
        let Some(host) = self.composer.sheet_host.clone() else {
            return;
        };
        match act {
            SheetAct::Selector(act) => {
                // A model pick keeps the sheet open (effort and Fast follow the model, so they
                // are set next, here); Wait and Cancel turn and switch close it, as they close
                // the desktop panel.
                let closes = matches!(act, SelectorAct::Wait | SelectorAct::CancelTurnAndSwitch);
                let shows_models = matches!(act, SelectorAct::SelectTab(_));
                self.selector_act(&host, act, tx);
                if closes {
                    self.close_model_sheet();
                } else if shows_models {
                    self.sheet_reset();
                }
            }
            SheetAct::Push(route) => {
                if let SheetRoute::Setup(config_id) = &route {
                    // `openSetup`: the query clears and the setup screen opens on the agent.
                    self.draft_mut(&host).selector.set_query(String::new());
                    self.selector_act(&host, SelectorAct::OpenSetup(config_id.clone()), tx);
                }
                self.sheet_push(route);
            }
            SheetAct::Pop => self.sheet_pop(),
            SheetAct::PickProvider(config_id) => self.sheet_pick_provider(&host, &config_id, tx),
            SheetAct::ProviderSearch => {}
            SheetAct::ManageAccounts => {
                self.close_model_sheet();
                self.open_settings(Some(crate::settings_accounts::PAGE));
            }
            SheetAct::PickMode(id) => {
                self.composer_control(&host, ui::composer::controls::ControlAct::Mode(id))
            }
            SheetAct::Compact => self.sheet_compact(&host),
        }
    }

    /// The Context row's Compact (`onSend('/compact')`): shown only when the agent lists
    /// `/compact`, it sends the command as a prompt, once while the request is pending.
    fn sheet_compact(&mut self, host: &Host) {
        let Host::Chat(session) = host else { return };
        let signals = self.sheet_compact_signals(session);
        if self.sheet_compact_view(host).is_none_or(|k| k.blocked)
            || !self.composer.model_sheet.compact.request(self.now, signals)
        {
            return;
        }
        log::info!("[composer] compact requested from the model sheet");
        self.acp_step(model::acp::Event::SendPrompt(
            session.clone(),
            "/compact".to_owned(),
        ));
    }

    /// `CompactSignals` of a chat: connected, its turn, the agent's compaction marker and the
    /// last usage report.
    pub(crate) fn sheet_compact_signals(&self, session: &str) -> CompactSignals {
        let acp = &self.chat.acp;
        let chat = acp.sessions.get(session);
        CompactSignals {
            connected: chat.is_some_and(|c| c.status == model::acp::types::SessionStatus::Active),
            active_turn: chat.is_some_and(|c| c.active_turn),
            compaction: chat
                .and_then(|c| c.opencode_notice.as_ref())
                .and_then(|n| n.compaction),
            usage_updated_at: acp.session_usage.get(session).and_then(|u| u.updated_at),
        }
    }

    /// The Compact button, when the chat's agent lists `/compact` (`hasCompactCommand`).
    fn sheet_compact_view(&self, host: &Host) -> Option<CompactView> {
        let Host::Chat(session) = host else {
            return None;
        };
        let listed = self.chat.acp.commands.get(session).is_some_and(|list| {
            list.iter()
                .any(|c| c.get("name").and_then(Value::as_str) == Some("compact"))
        });
        if !listed {
            return None;
        }
        let signals = self.sheet_compact_signals(session);
        Some(CompactView {
            phase: self.composer.model_sheet.compact.phase(),
            blocked: signals.active_turn || !signals.connected,
        })
    }

    /// `pickProvider`: an agent not set up opens its setup; a ready one shows its models; one
    /// not installed opens its install view.
    fn sheet_pick_provider(&mut self, host: &Host, config_id: &str, tx: &mut Tx) {
        let ctx = self.selector_ctx(host);
        let projection = self.selector_projection(host, &ctx, true);
        let Some(tab) = projection
            .all_tabs
            .iter()
            .find(|t| t.config_id == config_id)
            .cloned()
        else {
            return;
        };
        if sel::agent_group(&tab, &ctx.configs, ctx.current.as_deref()) == sel::AgentGroup::Setup {
            self.draft_mut(host).selector.set_query(String::new());
            self.selector_act(host, SelectorAct::OpenSetup(tab.config_id.clone()), tx);
            self.sheet_push(SheetRoute::Setup(tab.config_id));
            return;
        }
        self.draft_mut(host).selector.set_query(String::new());
        self.selector_act(host, SelectorAct::SelectTab(tab.config_id.clone()), tx);
        if sel::is_installed_tab(&tab) {
            self.sheet_reset();
        } else {
            // `SelectTab` on an agent to install opened its setup slot; the install view is
            // the list's own, so the sheet routes there instead.
            self.draft_mut(host).selector.setup_config_id = None;
            self.sheet_push(SheetRoute::Install(tab.config_id));
        }
    }

    /// The routes follow what the agent did: an installed agent moves on to its setup (on the
    /// launcher, back to the list), a set up one shows its models, and a dropped option leaves
    /// its sub-view.
    /// Returns when the Compact request's clock wants a look again.
    pub(crate) fn model_sheet_tick(&mut self, now: f64) -> Option<f64> {
        let host = self.composer.sheet_host.clone()?;
        if !self.overlays.is_open(MODEL_SHEET) {
            return None;
        }
        let next = match &host {
            Host::Chat(session) => {
                let signals = self.sheet_compact_signals(session);
                self.composer.model_sheet.compact.tick(now, signals)
            }
            Host::Launcher(_) => None,
        };
        self.model_sheet_routes_tick(&host);
        next
    }

    fn model_sheet_routes_tick(&mut self, host: &Host) {
        let host = host.clone();
        let Some(top) = self.composer.model_sheet.routes.last().cloned() else {
            return;
        };
        match top {
            SheetRoute::Install(config_id) => {
                let ctx = self.selector_ctx(&host);
                let projection = self.selector_projection(&host, &ctx, true);
                if projection
                    .all_tabs
                    .iter()
                    .any(|t| t.config_id == config_id && sel::is_installed_tab(t))
                {
                    if matches!(host, Host::Launcher(_)) {
                        // The launcher goes back to the list, which shows the picked agent's
                        // models and sign-in (`reset()`).
                        log::info!("[composer] the sheet's agent installed; showing the list");
                        self.sheet_reset();
                        return;
                    }
                    log::info!("[composer] the sheet's agent installed; opening its setup");
                    self.composer.model_sheet.routes.pop();
                    self.selector_act_plain(&host, SelectorAct::OpenSetup(config_id.clone()));
                    self.sheet_push(SheetRoute::Setup(config_id));
                }
            }
            SheetRoute::Setup(config_id) => {
                let ready = self
                    .selector_spec(&host, Place::Phone)
                    .and_then(|spec| spec.setup.map(|s| s.phase == SetupPhase::Ready))
                    .unwrap_or(false);
                if ready {
                    // `showSetupModels`: back to the list, which shows that agent's models.
                    log::info!("[composer] the sheet's agent is set up; showing its models");
                    self.sheet_reset();
                    self.selector_act_plain(&host, SelectorAct::SelectTab(config_id));
                }
            }
            SheetRoute::Option(id) => {
                let gone = self.selector_spec(&host, Place::Phone).is_none_or(|spec| {
                    let mode = self.sheet_mode(&host);
                    !sel::sheet_options(&spec.edit_sections, &spec.rest_sections, mode)
                        .iter()
                        .any(|o| o.id() == id)
                });
                if gone {
                    self.composer.model_sheet.routes.pop();
                }
            }
            SheetRoute::Providers => {}
        }
    }

    /// The chat's modes as the options card's Mode row (`sheetOptions`' `modeOption`).
    fn sheet_mode(&self, host: &Host) -> Option<ChoiceSection> {
        let mode = self.mode_view(host).filter(|m| !m.modes.is_empty())?;
        Some(ChoiceSection::Radio {
            id: "mode".into(),
            option_id: "mode".into(),
            label: "Mode".into(),
            value: Some(mode.current.clone()),
            choices: mode
                .modes
                .iter()
                .map(|m| OptionChoice {
                    value: m.id.clone(),
                    name: m.name.clone(),
                    description: m.description.clone(),
                    unavailable: false,
                })
                .collect(),
        })
    }

    /// `UsageCard`: the Claude account the chat (or the launcher's project) runs, and the
    /// chat's context window.
    pub(crate) fn sheet_usage(&self, host: &Host) -> Option<UsageCard> {
        let claude = self.sheet_claude_usage(host);
        let context_percent = self.usage_view(host).map(|u| u.percent().round() as u32);
        let compact = context_percent.and(self.sheet_compact_view(host));
        (claude.is_some() || context_percent.is_some()).then_some(UsageCard {
            claude,
            context_percent,
            compact,
        })
    }

    /// `useClaudeUsage`: not ready (with why), or its five-hour reading.
    fn sheet_claude_usage(&self, host: &Host) -> Option<ClaudeUsage> {
        let (config, session) = match host {
            Host::Chat(id) => (self.chat_config_id(id)?, Some(id.as_str())),
            Host::Launcher(_) => (self.shown_agent_id(host)?, None),
        };
        if chip::provider_for_config(&config)? != Provider::Claude {
            return None;
        }
        let project = self.project_of(host).filter(|p| !p.is_empty())?;
        let group = self.account_group(Provider::Claude);
        let snapshot = group.snapshot.as_ref()?;
        let id = chip::account_for(snapshot, &project, session)?;
        let account = chip::find_account(snapshot, &id)?;
        let name = account
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(&id)
            .to_owned();
        let usage = group.usage.get(&id);
        let readiness = Readiness::of(account, usage);
        if readiness != Readiness::Ready {
            return Some(ClaudeUsage::NotReady {
                reason: readiness.reason().to_owned(),
                account: name,
            });
        }
        let live = session
            .and_then(|s| self.chat.acp.session_usage.get(s))
            .and_then(|u| u.rate_limit.as_ref())
            .filter(|v| v.is_object());
        let (main, _) = chip::five_hour_usage(usage, live, self.now * 1000.0)?;
        Some(ClaudeUsage::Reading {
            label: main.label,
            percent: u32::try_from(main.percent.max(0)).unwrap_or(0),
            tone: main.tone,
            account: name,
        })
    }

    /// Model counts of the ready agents (`useKnownCatalogs`), for the providers list. The
    /// composer agent's own list counts first: the known lists may not hold it (`ownCatalog`).
    pub(crate) fn sheet_model_counts(
        &self,
        host: &Host,
        projection: &sel::PanelProjection,
    ) -> BTreeMap<String, usize> {
        let cwd = self.selector_ctx(host).cwd;
        let mut counts: BTreeMap<String, usize> = projection
            .all_tabs
            .iter()
            .filter(|tab| sel::is_installed_tab(tab))
            .filter_map(|tab| {
                let catalog = sel::known_catalog(
                    &self.chat.acp,
                    &self.composer.selector.catalogs,
                    &cwd,
                    &tab.config_id,
                )?;
                Some((tab.config_id.clone(), catalog.options.len()))
            })
            .collect();
        if let (Some(id), Some(own)) = (&projection.effective_id, &projection.effective_catalog) {
            counts.insert(id.clone(), own.options.len());
        }
        counts
    }
}

fn sheet_hooks(host: &Host) -> phone::SheetHooks<State> {
    phone::SheetHooks {
        selector: State::selector_hooks(host),
        act: Rc::new(|s: &mut State, act, tx: &mut Tx| s.model_sheet_act(act, tx)),
        provider_edit: Rc::new(crate::composer::edit_access(|s: &mut State| {
            &mut s.composer.model_sheet.provider_search
        })),
    }
}

/// The sheet, when it is open.
pub fn model_sheet(s: &State, t: &'static Tokens, window: (f32, f32), layer: &mut Vec<El>) {
    let Some(host) = s.composer.sheet_host.clone() else {
        return;
    };
    let Some(selector) = s.selector_spec(&host, Place::Phone) else {
        return;
    };
    let model_counts = s.sheet_model_counts(&host, &selector.projection);
    let glyph = |tab: &AgentTab, size: f32| -> El {
        crate::agent_icons::view(
            s,
            t,
            &crate::agent_icons::agent_ref_data(s, &tab.config_id, Some(&tab.name)),
            size,
        )
    };
    let spec = SheetSpec {
        selector,
        routes: &s.composer.model_sheet.routes,
        provider_edit: &s.composer.model_sheet.provider_search,
        mode: s.sheet_mode(&host),
        model_counts,
        usage: s.sheet_usage(&host),
        glyph: &glyph,
    };
    let hooks = sheet_hooks(&host);
    let body = phone::sheet_body(t, &spec, &hooks);
    let mut sheet = crate::phone::sheet(MODEL_SHEET, body.title, s)
        .depth(body.depth)
        .on_back(|s: &mut State| s.sheet_pop())
        .on_close(|s: &mut State| s.close_model_sheet());
    if body.depth > 0 {
        sheet = sheet.drag(s.phone.drag);
    }
    for e in body.children {
        sheet = sheet.child(e);
    }
    sheet.build(t, window, layer);
}
