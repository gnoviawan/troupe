//! The phone composer's model sheet: the desktop selector's panel at a finger's size
//! ([`ui::composer::selector::sheet`]), over the same state (`composer_selector`). Its own are
//! the chat's mode among the options, and the context window with the agent's Compact.

use std::rc::Rc;

use model::compact::{CompactRequest, CompactSignals};
use model::selector::{self as sel, ChoiceSection, OptionChoice};
use rune::{El, Tx};
use serde_json::Value;
use theme::Tokens;
use ui::composer::account_chip::AccountAct;
use ui::composer::controls::{ControlAct, chip_label};
use ui::composer::selector::sheet::{self as phone, CompactView, ContextUse};
use ui::composer::selector::{MODE_OPTION, SelectorAct, SelectorHooks};
use ui::composer::view::Place;

use crate::State;
use crate::composer::Host;

/// The sheet's overlay key.
pub const MODEL_SHEET: &str = "composer-model-sheet";

/// The sheet's own state: the Context row's Compact request, which lives as long as the sheet
/// is open (the card's `useCompactRequest`).
#[derive(Default)]
pub struct ModelSheetUi {
    pub compact: CompactRequest,
}

impl State {
    /// The phone pill of `host`'s composer: its model sheet, which reads what the desktop
    /// panel reads when it opens.
    pub(crate) fn open_model_sheet(&mut self, host: &Host) {
        if self.composer_locked(host) {
            return;
        }
        log::info!("[composer] model sheet opened");
        self.session.composer.sheet_host = Some(host.clone());
        self.session.composer.model_sheet = ModelSheetUi::default();
        self.overlays.open(MODEL_SHEET);
        self.selector_opened(host);
    }

    pub(crate) fn close_model_sheet(&mut self) {
        self.close(MODEL_SHEET);
        self.session.composer.model_sheet = ModelSheetUi::default();
        self.session.composer.account_chips.open = None;
        if let Some(host) = self.session.composer.sheet_host.clone()
            && self.session.composer.drafts.contains_key(&host)
        {
            let draft = self.draft_mut(&host);
            draft.selector.reset();
            draft.selector_search = crate::composer_selector::fresh_search();
            draft.selector_api_key = crate::composer_selector::fresh_search();
            draft.selector_gateway_key = crate::composer_selector::fresh_search();
        }
    }

    pub(crate) fn selector_act_plain(&mut self, host: &Host, act: SelectorAct) {
        let mut tx = Tx::default();
        self.selector_act(host, act, &mut tx);
    }

    /// A press in the sheet. A model pick keeps it open (effort and Fast follow the model, so
    /// they are set next, here); Wait and Cancel turn and switch close it, as they close the
    /// desktop panel.
    pub(crate) fn model_sheet_act(&mut self, act: SelectorAct, tx: &mut Tx) {
        let Some(host) = self.session.composer.sheet_host.clone() else { return };
        match act {
            SelectorAct::SetOption { option_id, value } if option_id == MODE_OPTION => {
                self.draft_mut(&host).selector.open_flyout = None;
                self.composer_control(&host, ControlAct::Mode(value));
            }
            SelectorAct::Account { act: AccountAct::Manage, .. } => {
                // Settings opens over the chat, not over the sheet.
                self.close_model_sheet();
                self.selector_act(&host, act, tx);
            }
            SelectorAct::Wait | SelectorAct::CancelTurnAndSwitch => {
                self.selector_act(&host, act, tx);
                self.close_model_sheet();
            }
            _ => self.selector_act(&host, act, tx),
        }
    }

    /// The Context row's Compact (`onSend('/compact')`): shown only when the agent lists
    /// `/compact`, it sends the command as a prompt, once while the request is pending.
    fn sheet_compact(&mut self, host: &Host) {
        let Host::Chat(session) = host else { return };
        let signals = self.sheet_compact_signals(session);
        if self.sheet_compact_view(host).is_none_or(|k| k.blocked) || !Self::request_compact(&mut self.session.composer.model_sheet.compact, &self.session.chat.acp, session, self.now, signals) {
            return;
        }
        log::info!("[composer] compact requested from the model sheet");
        self.acp_step(model::acp::Event::SendPrompt(session.clone(), "/compact".to_owned()));
    }

    /// `CompactSignals` of a chat: connected, its turn, the agent's compaction marker and the
    /// last usage report.
    pub(crate) fn sheet_compact_signals(&self, session: &str) -> CompactSignals {
        let acp = &self.session.chat.acp;
        let chat = acp.sessions.get(session);
        CompactSignals {
            connected: chat.is_some_and(|c| c.status == model::acp::types::SessionStatus::Active),
            active_turn: chat.is_some_and(|c| c.active_turn || (c.turn_busy() && acp.is_opencode(session))),
            compaction: chat.and_then(|c| c.opencode_notice.as_ref()).and_then(|n| n.compaction),
            usage_updated_at: acp.session_usage.get(session).and_then(|u| u.updated_at),
        }
    }

    /// The Compact button, when the chat's agent lists `/compact` (`hasCompactCommand`).
    fn sheet_compact_view(&self, host: &Host) -> Option<CompactView> {
        let Host::Chat(session) = host else { return None };
        let listed = self.session.chat.acp.commands.get(session).is_some_and(|list| list.iter().any(|c| c.get("name").and_then(Value::as_str) == Some("compact")));
        if !listed {
            return None;
        }
        let signals = self.sheet_compact_signals(session);
        Some(CompactView { phase: self.session.composer.model_sheet.compact.phase(), blocked: signals.active_turn || !signals.connected })
    }

    /// Returns when the Compact request's clock wants a look again.
    pub(crate) fn model_sheet_tick(&mut self, now: f64) -> Option<f64> {
        let host = self.session.composer.sheet_host.clone()?;
        if !self.overlays.is_open(MODEL_SHEET) {
            return None;
        }
        let Host::Chat(session) = &host else { return None };
        let signals = self.sheet_compact_signals(session);
        self.session.composer.model_sheet.compact.tick_with(now, signals, self.session.chat.acp.compaction_outcome(session))
    }

    /// The chat's modes as an option, named as the desktop's mode chip names them.
    fn sheet_mode(&self, host: &Host) -> Option<ChoiceSection> {
        let mode = self.mode_view(host).filter(|m| !m.modes.is_empty())?;
        if mode.opencode {
            use ui::composer::opencode_modes as oc;
            let choices = mode.modes.iter().map(|m| OptionChoice { value: m.id.clone(), name: oc::name(&m.id, &m.name), description: oc::description(&m.id, m.description.as_deref()), unavailable: false }).collect();
            return Some(ChoiceSection::Radio { id: "mode".into(), option_id: MODE_OPTION.into(), label: "OpenCode agent".into(), value: Some(mode.current), choices });
        }
        Some(ChoiceSection::Radio {
            id: "mode".into(),
            option_id: MODE_OPTION.into(),
            label: "Mode".into(),
            value: Some(mode.current.clone()),
            choices: mode
                .modes
                .iter()
                .map(|m| OptionChoice { value: m.id.clone(), name: chip_label(&m.id, &m.name), description: m.description.clone(), unavailable: false })
                .collect(),
        })
    }

    /// The chat's context window for the end of the options.
    pub(crate) fn sheet_context(&self, host: &Host) -> Option<ContextUse> {
        let usage = self.usage_view(host)?;
        let percent = usage.percent().round() as u32;
        Some(ContextUse { percent, compact: self.sheet_compact_view(host), stale: usage.stale })
    }
}

fn sheet_hooks(host: &Host) -> SelectorHooks<State> {
    SelectorHooks { act: Rc::new(|s: &mut State, act, tx: &mut Tx| s.model_sheet_act(act, tx)), ..State::selector_hooks(host) }
}

/// The sheet, when it is open.
pub fn model_sheet(s: &State, t: &'static Tokens, window: (f32, f32), layer: &mut Vec<El>) {
    let Some(host) = s.session.composer.sheet_host.clone() else { return };
    let Some(mut spec) = s.selector_spec(&host, Place::Phone) else { return };
    // The composer's own chip keeps the composer's keys.
    spec.key = phone::KEY.to_owned();
    spec.edit_sections = sel::sheet_options(&spec.edit_sections, &spec.rest_sections, s.sheet_mode(&host));
    spec.rest_sections = Vec::new();
    // What the body opens above itself, an option's choices, goes over the sheet.
    let mut above = Vec::new();
    let compact = {
        let host = host.clone();
        Rc::new(move |s: &mut State, _: &mut Tx| s.sheet_compact(&host))
    };
    let body = phone::sheet_body(t, &spec, s.sheet_context(&host), window.0, &sheet_hooks(&host), compact, &mut above);
    crate::phone::sheet(MODEL_SHEET, "Select model".to_owned(), s)
        .on_close(|s: &mut State| s.close_model_sheet())
        .height(phone::HEIGHT.min(window.1 * 0.85))
        .fill()
        .child(body)
        .build(t, window, layer);
    layer.extend(above);
}
