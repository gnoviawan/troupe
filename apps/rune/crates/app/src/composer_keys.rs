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
    nav: Nav,
    entries: Vec<String>,
    shown: String,
}

impl State {
    /// A chat runs a turn, or its agent works on its own while the chat is live
    /// (`sessionTurnBusy`): Send turns into Stop and Escape stops it.
    pub(crate) fn chat_busy(&self, session_id: &str) -> bool {
        self.chat
            .acp
            .sessions
            .get(session_id)
            .is_some_and(|session| session.turn_busy())
    }

    /// The browse holds while the composer still shows its recalled prompt.
    fn browsing(&self, host: &Host) -> bool {
        self.draft(host).is_some_and(|d| {
            d.history.nav.index.is_some()
                && field::doc_of(&d.edit).display_text() == d.history.shown
        })
    }

    /// The recalled prompt's place (1-based) and the history's length, while one shows.
    pub(crate) fn history_position(&self, host: &Host) -> Option<(usize, usize)> {
        let draft = self.draft(host)?;
        let index = draft.history.nav.index?;
        self.browsing(host)
            .then_some((index + 1, draft.history.entries.len()))
    }

    /// An edit to a recalled prompt ends the browse: the edited text is the new draft, and an
    /// undo back to the prompt does not bring the browse back.
    pub(crate) fn end_stale_history(&mut self, host: &Host) {
        if self
            .draft(host)
            .is_some_and(|d| d.history.nav.index.is_some())
            && !self.browsing(host)
        {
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
        for (host, draft) in self.composer.drafts.iter_mut() {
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
    pub(crate) fn composer_history_key(
        &mut self,
        host: &Host,
        key: &KeyEvent,
        tx: &mut Tx,
    ) -> bool {
        let Host::Chat(session) = host else {
            return false;
        };
        let plain = !key.mods.shift && !key.mods.cmd && !key.mods.ctrl && !key.mods.alt;
        let direction = match key.key {
            Key::Up if plain => Direction::Older,
            Key::Down if plain => Direction::Newer,
            _ => return false,
        };
        // A chat no one typed in yet has no draft: its composer is an empty one.
        self.draft_mut(host);
        let Some(draft) = self.draft(host) else {
            return false;
        };
        let width = draft.wrap_width;
        if draft.edit.preedit().is_some() || !caret_on_edge_line(&draft.edit, width, direction) {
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
            let messages = self
                .chat
                .acp
                .messages
                .get(session)
                .map(Vec::as_slice)
                .unwrap_or_default();
            (Nav::default(), prompt_history::entries(messages))
        };
        let Some(step) = prompt_history::step(&nav, &entries, direction, &current) else {
            return false;
        };
        let Some(text) = step.text else {
            return self.history_took(host);
        };
        if !browsing {
            log::info!(
                "[composer-prompt-history] browse started ({} prompts)",
                entries.len()
            );
        } else if step.nav.index.is_none() {
            log::info!("[composer-prompt-history] browse ended (draft restored)");
        }
        let draft = self.draft_mut(host);
        draft.edit = field::edit_of(&ui::composer::parse_display(&text));
        let end = draft.edit.text.len();
        draft.edit.set_caret(end);
        let shown = field::doc_of(&draft.edit).display_text();
        draft.history = match step.nav.index {
            Some(_) => Browse {
                nav: step.nav,
                entries,
                shown,
            },
            None => Browse::default(),
        };
        // A recalled `/command` prompt opens the slash menu, as typed text would.
        self.composer_changed(host);
        // The field holds a new edit now: keep the caret in it, as Edit on a queued prompt does.
        tx.focus(format!("{}-field", host.key()), true);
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
        let Host::Chat(session) = host else {
            return false;
        };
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
        let Some(queue) = self.chat.acp.prompt_queues.get(session_id) else {
            return;
        };
        let from = queue
            .iter()
            .position(|item| item.get("id").and_then(Value::as_str) == Some(id.as_str()));
        let count = queue.len();
        if from.is_none_or(|from| from == to) || to >= count {
            return;
        }
        self.acp_step(Event::MoveQueuedPrompt(
            session_id.to_owned(),
            Value::String(id),
            to as f64,
        ));
        self.draft_mut(&Host::Chat(session_id.to_owned()))
            .queue_announcement = format!("Moved to place {} of {count}", to + 1);
    }
}

/// The caret is collapsed on the first visual line (ArrowUp) or the last (ArrowDown).
/// `width` is the field's laid-out width in points. Zero means the field has no layout yet:
/// a hard line break is the line, as React does when it cannot measure.
fn caret_on_edge_line(edit: &rune::TextEdit, width: f32, direction: Direction) -> bool {
    let (a, b) = edit.range();
    if a != b {
        return false;
    }
    let down = direction == Direction::Newer;
    if width > 1.0 && edit.pills().next().is_none() {
        let (text, _) = edit.display();
        let at = edit.display_index(a).min(text.len());
        return on_visual_edge(
            &text,
            at,
            width,
            ui::composer::view::chat_field_style(),
            down,
        );
    }
    match direction {
        Direction::Older => !edit.text[..a].contains('\n'),
        Direction::Newer => !edit.text[a..].contains('\n'),
    }
}

const LINE_SLOP: f32 = 1.0;

/// `at` sits on the first visual line (`!down`) or the last (`down`) of `text` wrapped at
/// `width` points. This is the wrapped-line query. `TextEdit` stores no layout, so the query
/// measures with the same `rune::text::measure` the field uses.
fn on_visual_edge(text: &str, at: usize, width: f32, style: rune::TextStyle, down: bool) -> bool {
    if text.is_empty() {
        return true;
    }
    let one = text_height("M", width, style);
    let full = text_height(text, width, style);
    if !down {
        let second = line_start_past(text, width, style, one + LINE_SLOP).unwrap_or(usize::MAX);
        return at < second;
    }
    let last = line_start_past(text, width, style, (full - LINE_SLOP).max(0.0)).unwrap_or(0);
    at >= last
}

fn text_height(text: &str, width: f32, style: rune::TextStyle) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let spans: &[rune::Span] = &[];
    rune::text::measure(text, spans, style, Some(width)).1
}

/// The byte where a prefix first grows taller than `limit`. `None` when the whole text stays
/// at or under `limit`. The byte is the start of the character that crosses the limit, so a
/// caret on that character is on the new line.
fn line_start_past(text: &str, width: f32, style: rune::TextStyle, limit: f32) -> Option<usize> {
    if text_height(text, width, style) <= limit {
        return None;
    }
    let ends: Vec<usize> = std::iter::once(0)
        .chain(text.char_indices().map(|(i, c)| i + c.len_utf8()))
        .collect();
    let mut lo = 0usize;
    let mut hi = ends.len() - 1;
    while lo + 1 < hi {
        let mid = (lo + hi) / 2;
        if text_height(&text[..ends[mid]], width, style) > limit {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    Some(ends[lo])
}

#[cfg(test)]
#[path = "composer_keys_tests.rs"]
mod tests;
