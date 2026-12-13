//! The status rail at a chat's top right (`ChatStatusChips`): its Subagents, Background and
//! Changes segments, each in a slot that fades out as it leaves, and the polite live region
//! that says what runs.

use std::rc::Rc;

use rune::{El, col, el};
use theme::Tokens;
use ui::chat::subagents_pill::{self, Actions, Pill, Spec, StopAsk};

use crate::State;

/// The status rail, top to bottom: its Subagents segment while the turn has subagents (or
/// background ones still run), its Background segment while the chat's agent holds a command
/// list, and its Changes segment while the chat has changed files (or the panel is open). A
/// segment fades out as it leaves.
pub(crate) fn status_rail(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> Option<El> {
    let session = s.session.chat.acp.sessions.get(session_id)?;
    let mut layer = Vec::new();
    let mut segments = Vec::new();
    let commands = ui::chat::background::commands(session);
    let pill = ui::chat::subagents_pill::pill(&s.session.chat.acp, session_id);
    if let Some(segment) = subagents_segment(s, t, session_id, &pill, phone, &mut layer) {
        segments.push(slot("subagents", session_id, segment));
    }
    if !commands.is_empty() {
        let spec = ui::chat::background::Spec {
            key: format!("chat-background-{session_id}"),
            commands: &commands,
            open: s.session.chat.background_open.as_deref() == Some(session_id),
            now_ms: crate::ids::now_ms(),
            phone,
        };
        let id = session_id.to_owned();
        segments.push(ui::chat::background::segment(
            t,
            spec,
            move |s: &mut State, open: bool| {
                s.session.chat.background_open = open.then(|| id.clone());
                s.session.chat.subagents_open = s.session.chat.subagents_open.take().filter(|_| !open);
            },
            |s: &mut State, tx: &mut rune::Tx, tool: String| {
                // The row closes the panel and shows its tool call card in the chat.
                s.session.chat.background_open = None;
                tx.scroll_into_view(format!("tool-{tool}"));
            },
            &mut layer,
        ));
        let segment = segments.pop().expect("just pushed");
        segments.push(slot("background", session_id, segment));
    }
    if let Some(segment) = changes_segment(s, t, session_id, phone, &mut layer) {
        segments.push(slot("changes", session_id, segment));
    }
    if segments.is_empty() {
        return None;
    }
    let running = commands.iter().filter(|c| c.running).count();
    layer.push(live_region(session_id, ui::chat::subagents_pill::live_status(&pill, running)));
    let rail = ui::chat::background::frame(t, &format!("chat-status-rail-{session_id}"), phone, segments, layer);
    Some(rail.transition(rune::Transition::opacity()))
}

/// One rail segment in its keyed slot, which fades out when the segment leaves.
fn slot(kind: &str, session_id: &str, segment: El) -> El {
    col().key(format!("chat-status-slot-{kind}-{session_id}")).w_full().transition(rune::Transition::opacity()).child(segment)
}

/// The Changes segment and its panel (`ChangesChip`).
fn changes_segment(s: &State, t: &'static Tokens, session_id: &str, phone: bool, layer: &mut Vec<El>) -> Option<El> {
    use std::rc::Rc;
    use ui::chat::changes::{Actions, Mark, Spec};
    let view = s.chat_changes(session_id)?;
    let open = s.session.chat.changes.open.as_deref() == Some(session_id);
    if view.changes.files.is_empty() && !open {
        return None;
    }
    let mark = if view.status_error.is_some() {
        Some(Mark::Failed)
    } else {
        s.chat_changes_new(session_id, &view.changes).then_some(Mark::New)
    };
    let error = s.session.chat.changes.errors.get(session_id).cloned().or(view.status_error.clone());
    let spec = Spec {
        key: format!("chat-changes-{session_id}"),
        changes: &view.changes,
        open,
        phone,
        mark,
        first_read: view.first_read,
        skeleton: s.changes_skeleton_shown(session_id),
        error: error.as_deref(),
        phase: if open { s.session.chat.changes.phase(session_id) } else { ui::chat::changes::Phase::Idle },
        turn_active: ui::chat::turn_active(&s.session.chat.acp, session_id),
        // A git write on this chat's repository blocks the discard in the driver
        // (`discard_chat_changes`); the button says so instead of letting the click do nothing.
        // A write in another project's folder leaves it alone (issue #2751).
        git_busy: s.git_write_busy_in(&view.changes.row_base),
        // `useServerAdmitsRemoteWrites`: a read-only server hides Discard all.
        writable: s.writes_admitted(),
    };
    let id = |s: &str| s.to_owned();
    let (a, b, c, d, e) = (id(session_id), id(session_id), id(session_id), id(session_id), id(session_id));
    let actions = Actions {
        open: Rc::new(move |s: &mut State, open| {
            s.session.chat.subagents_open = s.session.chat.subagents_open.take().filter(|_| !open);
            s.set_changes_open(&a, open)
        }),
        file: Rc::new(|s: &mut State, path: String| {
            s.session.chat.changes.open = None;
            s.open_file(&path);
        }),
        open_git: Some(Rc::new(move |s: &mut State| s.open_git_changes(&e, phone))),
        phase: Rc::new(move |s: &mut State, phase| s.set_changes_phase(&b, phase)),
        discard: Rc::new(move |s: &mut State| s.discard_chat_changes(&c)),
        retry: Rc::new(move |s: &mut State| s.retry_chat_changes(&d)),
    };
    Some(ui::chat::changes::segment(t, &spec, &actions, layer))
}


/// The Subagents segment (`SubagentsChip`) while the pill has rows. Opening it closes the
/// other panels (one at a time); a row closes it and opens the subagent's panel.
fn subagents_segment(s: &State, t: &'static Tokens, session_id: &str, pill: &Pill<'_>, phone: bool, layer: &mut Vec<El>) -> Option<El> {
    if pill.rows.is_empty() {
        return None;
    }
    let spec = Spec {
        key: format!("chat-subagents-{session_id}"),
        session: session_id,
        pill,
        open: s.session.chat.subagents_open.as_deref() == Some(session_id),
        phone,
        asking: s.session.chat.subagent_stop_ask.as_ref(),
    };
    let id = session_id.to_owned();
    let actions = Actions {
        open: Rc::new(move |s: &mut State, open: bool| s.set_subagents_open(&id, open)),
        ask: Rc::new(|s: &mut State, ask: Option<StopAsk>| {
            log::info!("[subagents] stop confirm {}", if ask.is_some() { "asked" } else { "settled" });
            s.session.chat.subagent_stop_ask = ask;
        }),
    };
    Some(subagents_pill::segment(t, s, spec, crate::chat_view::lenses(), actions, layer))
}

/// The rail's live region (`aria-live="polite"`): no paint, only the words it says.
fn live_region(session_id: &str, words: String) -> El {
    el().key(format!("chat-status-live-{session_id}")).role("status").label(words).size(0.0, 0.0)
}

impl State {
    /// Opens or closes the Subagents panel of `session_id`; opening closes the rail's others.
    pub(crate) fn set_subagents_open(&mut self, session_id: &str, open: bool) {
        if open {
            self.session.chat.background_open = None;
            self.session.chat.changes.open = None;
            self.session.chat.subagents_open = Some(session_id.to_owned());
        } else if self.session.chat.subagents_open.as_deref() == Some(session_id) {
            self.session.chat.subagents_open = None;
        }
    }

    /// A Subagents panel open on a chat whose pill emptied closes, so it does not open again
    /// when subagents come back (`useOpenChip`); a Stop confirm whose subagent settled or left
    /// goes too. A status panel (Subagents, Background) of a chat that is not on screen (the
    /// last view build did not draw it: another tab, Snapshots; or Settings covers it) closes
    /// and stays closed when the chat shows again (`useOpenChip`'s `available`); the hidden
    /// panel's Stop confirm goes with it (`SubagentRowStop` unmounts).
    pub(crate) fn settle_subagents_panel(&mut self) {
        let shown = |s: &Self, id: &str| s.settings_window().is_none() && s.session.chat.drawn.borrow().iter().any(|d| d == id);
        if let Some(id) = self.session.chat.subagents_open.clone()
            && !shown(self, &id)
        {
            log::debug!("[subagents] its chat is not on screen; closing its panel");
            self.session.chat.subagents_open = None;
        }
        if let Some(ask) = self.session.chat.subagent_stop_ask.as_ref()
            && !shown(self, &ask.session)
        {
            log::debug!("[subagents] its chat is not on screen; dropping its Stop confirm");
            self.session.chat.subagent_stop_ask = None;
        }
        if let Some(id) = self.session.chat.background_open.clone()
            && !shown(self, &id)
        {
            log::debug!("[background] its chat is not on screen; closing its panel");
            self.session.chat.background_open = None;
        }
        let empty = |s: &Self, id: &str| subagents_pill::pill(&s.session.chat.acp, id).rows.is_empty();
        if let Some(id) = self.session.chat.subagents_open.clone()
            && empty(self, &id)
        {
            log::debug!("[subagents] the pill emptied; closing its panel");
            self.session.chat.subagents_open = None;
        }
        if let Some(ask) = self.session.chat.subagent_stop_ask.clone()
            && !subagents_pill::pill(&self.session.chat.acp, &ask.session).stoppable(&ask.subagent_id)
        {
            log::debug!("[subagents] the asked subagent can no longer stop; dropping its confirm");
            self.session.chat.subagent_stop_ask = None;
        }
    }
}

#[cfg(test)]
#[path = "chat_status_rail_tests.rs"]
mod tests;
