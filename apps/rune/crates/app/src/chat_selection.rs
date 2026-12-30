//! A chat's transcript selection (`SelectionContextLayer`), wired to the app: a selection in the
//! messages becomes a context pill in the chat's composer ("Add to context", Ctrl+L), or a note.
//! The per-frame tick also closes a full-window table or diagram and lets a selection of a chat
//! that is no longer shown go.

use std::cell::{Cell, RefCell};

use model::workspace::Tab;
use ui::composer::{Context, Pill};

use crate::State;
use crate::composer::Host;

/// Focused keys inside a transcript that a selection shortcut may come from: its rows' toggles
/// and cards, and the "Add to context" button.
const TRANSCRIPT_KEYS: [&str; 5] = ["activity-toggle-", "run-", "chat-selection-add", "chat-selection-save-note", "md-"];

/// A transcript selection that can become a context.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    pub session: String,
    pub context: Context,
    pub source: Option<ui::chat::SelectionSource>,
    pub dragging: bool,
    /// The text selection cleared while the pointer was on "Add to context": a press on the
    /// button clears it before its release lands.
    pub cleared: bool,
}

#[derive(Default)]
pub struct ChatSelection {
    pub held: Option<Held>,
    /// Where the button last stood, for the press that cleared the selection.
    pub anchor: Cell<Option<(f32, f32)>>,
    pub hover: bool,
    /// The chat whose transcript the last frame laid out under the held selection.
    pub laid_out: RefCell<Option<String>>,
    /// The last frame laid out the phone shell, which has no Notes panel to open.
    pub phone: Cell<bool>,
    /// The message the phone actions sheet is open on.
    pub sheet: Option<ui::chat::MessageSheet>,
    /// The chat whose message select-text mode is on for.
    pub selecting_in: Option<String>,
    /// The sheet Copy row's tick and the close it leads to (`SHEET_COPY_TICK_MS`).
    pub sheet_copy: Option<crate::chat_select::SheetCopy>,
    /// Where the visible chat's Notes list and cards were last laid out, for a drop.
    pub note_zone: RefCell<Option<crate::chat_select::NoteZone>>,
    /// The Save to Notes chip being dragged toward the Notes panel.
    pub note_drag: Option<crate::chat_select::NoteDrag>,
}

impl ChatSelection {
    /// Lets the selection go, and the button with it.
    pub fn drop_held(&mut self) {
        self.held = None;
        self.anchor.set(None);
        self.laid_out.replace(None);
    }
}

/// Whether a key with `focused` may add a selection of `session`: nothing focused, its
/// transcript, or its own composer.
pub(crate) fn selection_focus_ok(focused: Option<&str>, session: &str) -> bool {
    let Some(key) = focused else { return true };
    let field = format!("{}-field", Host::Chat(session.to_owned()).key());
    key == field
        || key == format!("chat-scroll-{session}")
        || key == format!("chat-latest-{session}")
        || (key.starts_with("tool-") && !key.starts_with("tool-strip-"))
        || TRANSCRIPT_KEYS.iter().any(|prefix| key.starts_with(prefix))
}

impl State {
    /// A chat's own folder; None for a quick chat (no Git view).
    pub(crate) fn chat_cwd(&self, session: &str) -> Option<String> {
        self.file_link_roots(Some(session)).0
    }

    /// Each frame: closes a full-window table or diagram, reads the skill index, drops a prompt
    /// suggestion of a chat no longer shown, and lets a selection of a chat no longer shown go.
    /// Cards' countdowns move here too, and their formulas and pages draw once ready. Returns whether anything changed, and when the tick wants
    /// to run next.
    pub(crate) fn selection_tick(&mut self) -> (bool, Option<f64>) {
        let changed = self.table_zoom_tick() | self.diagram_zoom_tick();
        self.suggestion_left_tick();
        self.skill_index_tick();
        // Shown means drawn last frame anywhere (a pane that isn't active, a quick chat), as
        // `selection_visible` counts it, not only the active pane's tab.
        if self.session.chat.selection.held.as_ref().is_some_and(|h| !self.session.chat.drawn.borrow().iter().any(|d| *d == h.session)) {
            log::info!("[chat] selection dropped: its chat is no longer shown");
            self.session.chat.selection.drop_held();
        }
        let (cards_changed, next_card) = self.cards_tick(self.now);
        (changed | cards_changed | self.formulas.changed() | self.session.chat.card_pages.changed(), next_card)
    }

    /// The transcript's selection changed. A clear while the pointer is on the button keeps it
    /// for the press; any other clear lets it and the button go.
    pub(crate) fn transcript_selected(&mut self, session: &str, selected: Option<ui::chat::Selected>) {
        let sel = &mut self.session.chat.selection;
        match selected {
            Some(s) => sel.held = Some(Held { session: session.to_owned(), context: s.context, source: s.source, dragging: s.dragging, cleared: false }),
            None if sel.hover && sel.held.is_some() => {
                if let Some(held) = &mut sel.held {
                    held.cleared = true;
                }
            }
            None => sel.drop_held(),
        }
    }

    /// Reads the held selection again as it is now, before it is used: the change that held it may
    /// have carried the text from before the drag's last move.
    pub(crate) fn reread_held(&mut self, tx: &rune::Tx) {
        let Some(held) = self.session.chat.selection.held.as_mut().filter(|h| !h.cleared) else { return };
        // The window has one selection: only one in this chat's transcript is the held one.
        let rows = format!("chat-rows-{}", held.session);
        let here = |s: &&rune::TextSelection| s.texts().iter().filter(|t| t.is_selected()).all(|t| t.path().split('/').any(|part| part == rows));
        let Some(selection) = tx.text_selection().filter(|s| !s.truncated()).filter(here) else { return };
        let Some(context) = ui::chat::selection_context(selection) else { return };
        let messages = self.session.chat.acp.messages.get(&held.session).map_or(&[][..], Vec::as_slice);
        held.source = ui::chat::selection_source(selection, messages);
        held.context = context;
    }

    /// The pointer entered or left "Add to context".
    pub(crate) fn selection_button_hover(&mut self, on: bool) {
        self.session.chat.selection.hover = on;
        // A drag of Save to Notes leaves the chip with the selection in hand.
        if !on && self.session.chat.selection.note_drag.is_none() && self.session.chat.selection.held.as_ref().is_some_and(|h| h.cleared) {
            self.session.chat.selection.drop_held();
        }
    }

    /// The held selection's chat is the visible one, its transcript was laid out last frame
    /// and its composer shows.
    pub(crate) fn selection_shown(&self, held: &Held) -> bool {
        self.selection_visible(held) && crate::chat_view::composer_shown(self, &held.session)
    }

    /// Whether the held selection's chat is on screen and laid out: drawn last frame in any
    /// pane, not only the active one, as React's per-chat `SelectionContextLayer` acts in
    /// whichever pane holds it. Save to Notes needs only this: a question card in the
    /// composer's place does not stop it.
    pub(crate) fn selection_visible(&self, held: &Held) -> bool {
        self.session.chat.drawn.borrow().iter().any(|d| *d == held.session)
            && self.session.chat.selection.laid_out.borrow().as_deref() == Some(held.session.as_str())
    }

    /// Makes the pane holding `session`'s chat the active one, as a press inside it does: the
    /// selection bar floats above the panes, so a press on it reaches no pane. A caller with a
    /// view in hand passes its pane; a caller without one (the selection bar) finds the chat's.
    pub(crate) fn focus_chat_pane(&mut self, session: &str) {
        self.focus_chat_pane_in(None, session);
    }

    /// [`Self::focus_chat_pane`] from the view drawn in `pane`: that pane when it still holds
    /// `session`'s chat, else the pane that does. A thread window shows its chat on its own
    /// route, so the workspace behind it (the opener's layout) must not move.
    pub(crate) fn focus_chat_pane_in(&mut self, pane: Option<&str>, session: &str) {
        if matches!(&self.route, crate::Route::ThreadWindow(_)) {
            return;
        }
        let holds = |leaf: &model::workspace::Leaf| {
            leaf.tabs.iter().any(|tab| matches!(tab, Tab::AgentChat { session_id, .. } if session_id == session))
        };
        let pane = pane
            .filter(|id| model::workspace::find_leaf(self.session.workspace.root(), id).is_some_and(|leaf| holds(leaf)))
            .map(str::to_owned)
            .or_else(|| {
                // No view in hand, or its pane is gone: the pane holding the chat.
                model::workspace::leaves(self.session.workspace.root()).into_iter().find(|leaf| holds(leaf)).map(|leaf| leaf.id.clone())
            });
        if let Some(pane) = pane
            && self.session.workspace.tree().active_pane_id != pane
        {
            self.session.workspace.focus_pane(&pane);
        }
    }

    /// Whether Cmd/Ctrl+L, arriving with `focused` focused, has a selection to add.
    pub(crate) fn can_add_selection(&self, focused: Option<&str>) -> bool {
        self.session.chat
            .selection
            .held
            .as_ref()
            .is_some_and(|h| !h.cleared && !h.dragging && self.selection_shown(h) && selection_focus_ok(focused, &h.session))
    }

    /// Adds the held selection to its chat's composer as a context pill at the caret.
    pub(crate) fn add_selection_context(&mut self, tx: &mut rune::Tx) -> bool {
        self.reread_held(tx);
        let Some(held) = self.session.chat.selection.held.clone() else { return false };
        if self.composer_locked(&Host::Chat(held.session.clone())) {
            log::info!("[chat] the composer is locked; the selection stays");
            return false;
        }
        if !self.selection_shown(&held) {
            self.session.chat.selection.drop_held();
            return false;
        }
        self.session.chat.selection.drop_held();
        self.session.chat.selection.hover = false;
        // The composer takes the keyboard, so its pane becomes the active one.
        self.focus_chat_pane(&held.session);
        let kind = if held.context.language.is_some() { "code" } else { "text" };
        log::info!("[chat] added a selection context ({kind}, {} chars)", held.context.text.chars().count());
        let pill = Pill::Context { text: held.context.text, language: held.context.language };
        let host = Host::Chat(held.session);
        ui::composer::field::insert_pill_at_caret(&mut self.draft_mut(&host).edit, &pill);
        // Same as a note pill: the browse must end, or Undo revives it (#2471).
        self.composer_changed(&host);
        tx.clear_text_selection();
        tx.focus(format!("{}-field", host.key()), true);
        true
    }
}

#[cfg(test)]
#[path = "chat_selection_tests.rs"]
mod tests;
