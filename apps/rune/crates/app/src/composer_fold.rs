//! The docked chat composer opens on focus (`useComposerFold`): one line at rest, two rows
//! while its field has focus or it holds a draft. Rune has no focus events, so each frame reads
//! where focus is (`Tx::focused`) and steps every chat draft through [`next_open`].

use rune::Tx;

use crate::State;
use crate::composer::{Draft, Host};

/// Where focus is, seen from one composer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Focus {
    /// The composer's own field.
    Field,
    /// One of its controls (`+`, the mode chip, the model pill, Send).
    Control,
    /// Anywhere else, or nowhere.
    Outside,
}

impl Focus {
    pub(crate) fn of(focused: Option<&str>, key: &str) -> Focus {
        match focused.and_then(|f| f.strip_prefix(key)).and_then(|rest| rest.strip_prefix('-')) {
            Some("field") => Focus::Field,
            Some(_) => Focus::Control,
            None => Focus::Outside,
        }
    }
}

/// What a draft's fold needs besides focus.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FoldFacts {
    /// Text or attachments: a draft keeps it open.
    pub has_content: bool,
    /// One of its menus or cards is open; focus sits in that popup.
    pub menu_open: bool,
    /// Switching apps should not fold it.
    pub window_focused: bool,
    /// A menu handed focus back to the field (`focusQuietly`): it does not open.
    pub quiet: bool,
}

/// `onFocus` and `shouldFoldOnFocusLeave`: focus moved, so is the composer open now? Only the
/// field opens it; the controls work from the one-line row.
pub(crate) fn next_open(open: bool, focus: Focus, f: FoldFacts) -> bool {
    match focus {
        Focus::Field => open || !f.quiet,
        Focus::Control => open,
        Focus::Outside => open && (f.has_content || f.menu_open || !f.window_focused),
    }
}

impl Draft {
    pub(crate) fn has_content(&self) -> bool {
        !self.edit.text.is_empty() || !self.attachments.is_empty()
    }

    fn menu_open(&self) -> bool {
        self.add_open || self.tools_open || self.agent_open || self.mode_open || self.usage_open
    }

    /// The composer draws two rows: it opened, or it holds a draft.
    pub(crate) fn expanded(&self) -> bool {
        self.opened || self.has_content()
    }
}

impl State {
    /// A frame's fold bookkeeping. A draft opens the composer and keeps it open after it is
    /// cleared by hand (only focus leaving or a send folds it); a focus move steps each chat's
    /// composer. Returns whether a composer opened or folded; the glide is animated.
    pub(crate) fn composer_fold_tick(&mut self, focused: Option<&str>, tx: &mut Tx) -> bool {
        let moved = self.session.composer.fold_focus.as_deref() != focused;
        if moved {
            self.session.composer.fold_focus = focused.map(str::to_owned);
        }
        let window_focused = self.notify.focused;
        let mut changed = false;
        for (host, draft) in &mut self.session.composer.drafts {
            if !matches!(host, Host::Chat(_)) {
                continue;
            }
            let mut open = draft.opened || draft.has_content();
            if moved {
                // `Tx::focus` lands a frame after the handler asked, so the quiet mark waits for it.
                let quiet = std::mem::take(&mut draft.quiet_focus);
                let facts = FoldFacts { has_content: draft.has_content(), menu_open: draft.menu_open(), window_focused, quiet };
                open = next_open(open, Focus::of(focused, &host.key()), facts);
            }
            if open != draft.opened {
                log::debug!("[composer] {} {}", host.key(), if open { "opens" } else { "folds" });
                draft.opened = open;
                changed = true;
            }
        }
        if changed {
            tx.animated();
        }
        changed
    }

    /// A press around the field or on the one-line body's empty area: open, even when the field
    /// already has focus, and put focus in the field. (The field keeps its own presses.)
    pub(crate) fn composer_open(&mut self, host: &Host, tx: &mut Tx) {
        self.draft_mut(host).opened = true;
        tx.focus(format!("{}-field", host.key()), false);
    }

    /// The key of what holds `session_id`'s chat: the workspace pane with its tab, or the quick
    /// chat's main area. A question card takes focus as it appears only from inside there, where
    /// Rune put the focus its composer had (`ui::chat::Lenses::chat_scope`).
    pub(crate) fn chat_scope(&self, session_id: &str) -> Option<String> {
        if self.quick_chat_tab().is_some_and(|tab| matches!(&tab, model::workspace::Tab::AgentChat { session_id: id, .. } if id == session_id)) {
            return Some("quick-chat-main".to_owned());
        }
        let root = self.session.workspace.root();
        model::workspace::leaves(root)
            .into_iter()
            .find(|leaf| leaf.tabs.iter().any(|tab| matches!(tab, model::workspace::Tab::AgentChat { session_id: id, .. } if id == session_id)))
            .map(|leaf| format!("pane-{}", leaf.id))
    }

    /// Hand focus back to the field without opening a one-line composer: a menu closed.
    pub(crate) fn refocus_field_quietly(&mut self, host: &Host, tx: &mut Tx) {
        self.draft_mut(host).quiet_focus = true;
        tx.focus(format!("{}-field", host.key()), false);
    }
}
