//! The agents tray above a chat's composer, wired to the app (`AgentsTray.tsx`, `AgentsSheet.tsx`):
//! every subagent and background command of the chat in one tray, which replaces the status rail
//! and the inline subagent cards. Expanding it is local UI state (`Reader::set_tray_open`), not
//! persisted; on the phone the strip opens the bottom sheet instead, and Stop asks first.

use std::rc::Rc;

use rune::{El, Tx};
use theme::Tokens;
use ui::chat::agents_tray::{self, StopAsk};
use ui::chat::agents_tray_sheet as sheet;
use ui::chat::agents_tray_view as view;
use ui::chat::tray_motion;
use ui::composer::view::Place;

use crate::State;

/// The tray of `session_id` in its slot above the composer, or None while the chat has no
/// subagent and no background command.
pub(crate) fn agents_tray(s: &State, t: &'static Tokens, session_id: &str, place: Place) -> Option<El> {
    s.session.chat.acp.sessions.get(session_id)?;
    let tray = agents_tray::tray(&s.session.chat.acp, session_id);
    let phone = place == Place::Phone;
    let spec = view::Spec {
        key: format!("agents-tray-{session_id}"),
        session: session_id,
        tray: &tray,
        open: s.session.chat.reader.is_tray_open(session_id),
        phone,
        selected: s.session.chat.reader.subagent_panel(session_id),
        now_ms: ui::chat::subagents::now_ms(),
        still: ui::base::shimmer_text::reduced_motion(),
        narrow: s.session.composer.widths.get(&crate::composer::Host::Chat(session_id.to_owned())).copied().is_some_and(|w| w > 0.0 && w < view::HINT_MIN_W),
    };
    let (toggle_id, command_id, open_id) = (session_id.to_owned(), session_id.to_owned(), session_id.to_owned());
    let actions = view::Actions {
        toggle: Rc::new(move |s: &mut State, tx: &mut Tx, open: bool| {
            if phone {
                s.open_agents_sheet(&toggle_id);
            } else {
                s.set_tray_open(&toggle_id, open, tx);
            }
        }),
        command: Rc::new(move |s: &mut State, tx: &mut Tx, tool: String| {
            // The tray collapses as the scroll starts; the card's own row shows it.
            s.set_tray_open(&command_id, false, tx);
            s.reveal_tool_card(&command_id, &tool, tx);
        }),
        open: Rc::new(move |s: &mut State, tx: &mut Tx, tool: &str| s.subagent_opened(&open_id, tool, tx)),
    };
    view::tray(t, s, spec, crate::chat_view::lenses(), &actions)
}

/// The phone's agents sheet and, over it, the Stop confirm.
pub(crate) fn agents_sheet(s: &State, t: &'static Tokens, window: (f32, f32), layer: &mut Vec<El>) {
    let Some(session_id) = s.session.chat.agents_sheet.as_deref() else { return };
    let tray = agents_tray::tray(&s.session.chat.acp, session_id);
    let spec = sheet::Spec { session: session_id, tray: &tray, now_ms: ui::chat::subagents::now_ms(), still: ui::base::shimmer_text::reduced_motion() };
    let ask: sheet::OnAsk<State> = Rc::new(|s: &mut State, ask: Option<StopAsk>| {
        log::info!("[subagents] stop confirm {}", if ask.is_some() { "asked" } else { "settled" });
        s.session.chat.subagent_stop_ask = ask;
    });
    let sheet_id = session_id.to_owned();
    let actions = sheet::Actions {
        row: Rc::new(|s: &mut State, _: &mut Tx| s.close(sheet::KEY)),
        command: Rc::new(move |s: &mut State, tx: &mut Tx, tool: String| {
            s.close(sheet::KEY);
            s.reveal_tool_card(&sheet_id, &tool, tx);
        }),
        ask: ask.clone(),
    };
    let lenses = crate::chat_view::lenses();
    crate::phone::sheet(sheet::KEY, sheet::title_of(&tray), s).child(sheet::body(t, s, &spec, lenses, &actions)).build(t, window, layer);
    sheet::confirm(t, &tray, s.session.chat.subagent_stop_ask.as_ref(), session_id, lenses, &ask, layer);
}

impl State {
    /// Expands or collapses the tray of `session_id`. The rows area grows over 250 ms and shrinks
    /// over 150 ms (`trayRowsOpen`, `trayRowsClose`); the layout moves on the same tween.
    pub(crate) fn set_tray_open(&mut self, session_id: &str, open: bool, tx: &mut Tx) {
        if !self.session.chat.reader.set_tray_open(session_id, open) {
            return;
        }
        let still = ui::base::shimmer_text::reduced_motion();
        tx.motion_curve(if open { tray_motion::tray_rows_open(still) } else { tray_motion::tray_rows_close(still) });
    }

    /// Escape with focus inside an expanded tray collapses it and returns focus to its strip
    /// (`AgentsTray.tsx`'s `onKeyDown`). False when focus is elsewhere, so Escape passes on.
    pub(crate) fn collapse_focused_tray(&mut self, tx: &mut Tx) -> bool {
        let Some(focused) = tx.focused().map(str::to_owned) else { return false };
        let open = self.session.chat.reader.open_trays().find(|id| focused.starts_with(&format!("agents-tray-{id}")) || focused.starts_with("subagent-row-") || focused.starts_with("agents-tray-command-")).cloned();
        let Some(id) = open else { return false };
        self.set_tray_open(&id, false, tx);
        tx.focus(format!("agents-tray-{id}-toggle"), true);
        true
    }

    /// The phone strip: opens the agents sheet of `session_id`.
    pub(crate) fn open_agents_sheet(&mut self, session_id: &str) {
        self.session.chat.agents_sheet = Some(session_id.to_owned());
        self.overlays.open(sheet::KEY);
    }

    /// A tray command row was pressed: the card of its call opens, scrolls into view and wears the
    /// reveal ring (`useToolCallReveal`, `RevealRing`; Wonder "S15 Background Command Revealed").
    pub(crate) fn reveal_tool_card(&mut self, session_id: &str, tool: &str, tx: &mut Tx) {
        let key = format!("tool-{tool}");
        let (acp, reader) = (&self.session.chat.acp, &mut self.session.chat.reader);
        reader.reveal_tool(acp, session_id, tool, &key, ui::chat::subagents::now_ms(), ui::base::shimmer_text::reduced_motion());
        tx.scroll_into_view(key);
    }

    /// The chats whose tray shows its rows: expanded on the desktop, or the open phone sheet's.
    pub(crate) fn open_tray_sessions(&self) -> Vec<String> {
        let mut open: Vec<String> = self.session.chat.reader.open_trays().cloned().collect();
        if let Some(id) = self.session.chat.agents_sheet.as_ref().filter(|_| self.overlays.is_open(sheet::KEY)) {
            open.push(id.clone());
        }
        open
    }

    /// Closes what the tray left behind. An expanded tray of a chat whose tray emptied closes, so
    /// it does not open again when subagents come back; so does the phone sheet, and a Stop
    /// confirm whose subagent settled or left goes too. A tray of a chat that is not on screen
    /// (the last view build did not draw it: another tab, Snapshots; or Settings covers it)
    /// closes and stays closed when the chat shows again.
    pub(crate) fn settle_agents_tray(&mut self) {
        let shown = |s: &Self, id: &str| s.settings_window().is_none() && s.session.chat.drawn.borrow().iter().any(|d| d == id);
        let open: Vec<String> = self.session.chat.reader.open_trays().cloned().collect();
        for id in open {
            if !shown(self, &id) || agents_tray::tray(&self.session.chat.acp, &id).is_empty() {
                log::debug!("[subagents] its tray is gone or hidden; collapsing it");
                self.session.chat.reader.set_tray_open(&id, false);
            }
        }
        if let Some(id) = self.session.chat.agents_sheet.clone() {
            let gone = !self.overlays.is_open(sheet::KEY);
            if gone || !shown(self, &id) || agents_tray::tray(&self.session.chat.acp, &id).is_empty() {
                if !gone {
                    log::debug!("[subagents] the agents sheet's chat is gone or hidden; closing it");
                    self.close(sheet::KEY);
                }
                self.session.chat.agents_sheet = None;
            }
        }
        if let Some(ask) = self.session.chat.subagent_stop_ask.clone() {
            let stale = !shown(self, &ask.session) || !agents_tray::tray(&self.session.chat.acp, &ask.session).stoppable(&ask.subagent_id);
            if stale {
                log::debug!("[subagents] the asked subagent can no longer stop; dropping its confirm");
                self.session.chat.subagent_stop_ask = None;
            }
        }
    }
}

#[cfg(test)]
#[path = "chat_agents_tray_tests.rs"]
pub(crate) mod tests;
