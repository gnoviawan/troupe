//! A chat composer's own keys (`ChatInputBar.handleKeyDown`): ArrowUp and ArrowDown recall the
//! chat's earlier prompts (`useComposerPromptHistory`), Escape stops a running turn, and a
//! queued prompt's drag handle moves it (`PromptQueuePanel`'s `onMove`).

use model::acp::Event;
use model::prompt_history::{self, Direction, Nav};
use rune::{Key, KeyEvent, Tx};
use serde_json::Value;
use ui::composer::field;

use crate::State;
use crate::composer::Host;

/// A running browse: where it stands, the prompts it walks (read from the transcript on the
/// ArrowUp that starts it and kept, so a prompt landing mid-browse does not shift the place),
/// and the composer text that means "the recalled prompt, unedited".
#[derive(Clone, Debug, Default)]
pub(crate) struct Browse {
    pub(crate) nav: Nav,
    pub(crate) entries: Vec<String>,
    pub(crate) shown: String,
}

/// A queued prompt's typed text (its display blocks, else its blocks), and whether it is
/// text only, so Edit can take it back. A prompt recorded under other words cannot: Edit would
/// send those words in its place.
pub(crate) fn queued_text(item: &Value) -> (String, bool) {
    let blocks = item
        .get("displayBlocks")
        .and_then(Value::as_array)
        .or_else(|| item.get("blocks").and_then(Value::as_array));
    let blocks = blocks.map(Vec::as_slice).unwrap_or_default();
    let text = blocks
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|b| b.get("text").and_then(Value::as_str))
        .collect();
    let editable = !blocks.is_empty()
        && item.get(model::acp::prompt::RECORD_DISPLAY) != Some(&Value::Bool(true))
        && blocks
            .iter()
            .all(|b| b.get("type").and_then(Value::as_str) == Some("text"));
    (text, editable)
}

impl State {
    /// A chat runs a turn, or its agent works on its own while the chat is live
    /// (`sessionTurnBusy`): Send turns into Stop and Escape stops it.
    pub(crate) fn chat_busy(&self, session_id: &str) -> bool {
        self.session.chat.acp.sessions.get(session_id).is_some_and(|session| session.turn_busy())
    }

    /// The browse holds while the composer still shows its recalled prompt.
    fn browsing(&self, host: &Host) -> bool {
        self.draft(host).is_some_and(|d| d.history.nav.index.is_some() && field::doc_of(&d.edit).display_text() == d.history.shown)
    }

    /// The recalled prompt's place (1-based) and the history's length, while one shows.
    pub(crate) fn history_position(&self, host: &Host) -> Option<(usize, usize)> {
        let draft = self.draft(host)?;
        let index = draft.history.nav.index?;
        self.browsing(host).then_some((index + 1, draft.history.entries.len()))
    }

    /// An edit to a recalled prompt ends the browse: the edited text is the new draft, and an
    /// undo back to the prompt does not bring the browse back.
    pub(crate) fn end_stale_history(&mut self, host: &Host) {
        if self.draft(host).is_some_and(|d| d.history.nav.index.is_some()) && !self.browsing(host) {
            log::info!("[composer-prompt-history] browse ended (composer changed)");
            self.draft_mut(host).history = Browse::default();
        }
    }

    /// A chat switch ends the browse (`useComposerPromptHistory` keys it to the chat): a chat
    /// no longer on screen keeps the recalled text as its ordinary draft, without the hint, and
    /// ArrowDown no longer walks back to the pre-browse draft when the chat shows again. "On
    /// screen" is what the last view build drew (`ChatUi::drawn`), so a quick chat that another
    /// quick chat replaced ends its browse too, and so does a workspace chat under an open quick
    /// view (`WorkspaceMain` renders `QuickChatMain` in place of the panes, unmounting them).
    pub(crate) fn end_unseen_history(&mut self) {
        let drawn = self.drawn_chats();
        for (host, draft) in self.session.composer.drafts.iter_mut() {
            let Host::Chat(session) = host else { continue };
            if draft.history.nav.index.is_some() && !drawn.contains(session) {
                log::info!("[composer-prompt-history] browse ended (chat switched)");
                draft.history = Browse::default();
            }
        }
    }

    /// ArrowUp on the field's first visual line recalls the chat's earlier prompts; ArrowDown
    /// on its last visual line walks back and finally restores the unsent draft. A soft-wrapped
    /// line moves the caret first, the same way React's `endOfTextblock` does. An open menu
    /// keeps the arrows unless a browse runs.
    pub(crate) fn composer_history_key(&mut self, host: &Host, key: &KeyEvent, tx: &mut Tx) -> bool {
        let Host::Chat(session) = host else { return false };
        let plain = !key.mods.shift && !key.mods.cmd && !key.mods.ctrl && !key.mods.alt;
        let direction = match key.key {
            Key::Up if plain => Direction::Older,
            Key::Down if plain => Direction::Newer,
            _ => return false,
        };
        if self.composer_locked(host) {
            return false;
        }
        // A chat no one typed in yet has no draft: its composer is an empty one.
        self.draft_mut(host);
        let Some(draft) = self.draft(host) else { return false };
        let field = format!("{}-field", host.key());
        if draft.edit.preedit().is_some() || !caret_on_edge_line(&draft.edit, &field, direction, tx) {
            return false;
        }
        let browsing = self.browsing(host);
        if !browsing && (direction == Direction::Newer || self.menu_view(host).is_some()) {
            return false;
        }
        let current = field::doc_of(&draft.edit).display_text();
        let (nav, entries) = if browsing {
            (draft.history.nav.clone(), draft.history.entries.clone())
        } else {
            let messages = self.session.chat.acp.messages.get(session).map(Vec::as_slice).unwrap_or_default();
            (Nav::default(), prompt_history::entries(messages, self.crew_chat_member(session).is_some()))
        };
        let Some(step) = prompt_history::step(&nav, &entries, direction, &current) else {
            return false;
        };
        let Some(text) = step.text else { return self.history_took(host) };
        self.note_sent_before(host, &text);
        if !browsing {
            log::info!("[composer-prompt-history] browse started ({} prompts)", entries.len());
        } else if step.nav.index.is_none() {
            log::info!("[composer-prompt-history] browse ended (draft restored)");
        }
        let draft = self.draft_mut(host);
        draft.edit = field::edit_of(&ui::composer::parse_display(&text));
        let end = draft.edit.text.len();
        draft.edit.set_caret(end);
        let shown = field::doc_of(&draft.edit).display_text();
        draft.history = match step.nav.index {
            Some(_) => Browse { nav: step.nav, entries, shown },
            None => Browse::default(),
        };
        // A recalled `/command` prompt opens the slash menu, as typed text would.
        self.composer_changed(host);
        // The field holds a new edit now: keep the caret in it, as Edit on a queued prompt does.
        tx.focus(field, true);
        self.history_took(host)
    }

    /// The history hook took the key. Tests count these. The live key path does not return
    /// the hook's bool to the test.
    fn history_took(&mut self, host: &Host) -> bool {
        #[cfg(test)]
        {
            self.draft_mut(host).history_hits += 1;
        }
        #[cfg(not(test))]
        let _ = (self, host);
        true
    }

    /// Escape in a running chat's field stops the turn, as the Stop button does.
    pub(crate) fn composer_stop_key(&mut self, host: &Host, key: &KeyEvent) -> bool {
        let Host::Chat(session) = host else { return false };
        if key.key != Key::Escape || !self.chat_busy(session) {
            return false;
        }
        log::info!("[composer] Escape stops the running turn");
        self.acp_step(Event::CancelPrompt(session.clone()));
        true
    }

    /// A queued prompt's handle moved it to `to` (a drag or ArrowUp and ArrowDown). A move to
    /// its own place, or past the list, does nothing.
    pub(crate) fn move_queued(&mut self, session_id: &str, id: String, to: usize) {
        let Some(queue) = self.session.chat.acp.prompt_queues.get(session_id) else { return };
        let from = queue.iter().position(|item| item.get("id").and_then(Value::as_str) == Some(id.as_str()));
        let count = queue.len();
        if from.is_none_or(|from| from == to) || to >= count {
            return;
        }
        self.acp_step(Event::MoveQueuedPrompt(session_id.to_owned(), Value::String(id), to as f64));
        self.draft_mut(&Host::Chat(session_id.to_owned())).queue_announcement = format!("Moved to place {} of {count}", to + 1);
    }
}

/// The caret is collapsed on the first visual line (ArrowUp) or the last (ArrowDown) of the field
/// keyed `field`, soft wraps and pills included. A field without a layout has hard lines only, as
/// in React when it cannot measure.
pub(crate) fn caret_on_edge_line(edit: &rune::TextEdit, field: &str, direction: Direction, tx: &Tx) -> bool {
    let (a, b) = edit.range();
    if a != b {
        return false;
    }
    let up = direction == Direction::Older;
    tx.input_at_visual_edge(field, up).unwrap_or_else(|| {
        let past = if up { &edit.text[..a] } else { &edit.text[a..] };
        !past.contains('\n')
    })
}

#[cfg(test)]
#[path = "composer_keys_tests.rs"]
mod tests;
