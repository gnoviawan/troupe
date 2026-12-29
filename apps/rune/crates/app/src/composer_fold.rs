//! When a composer's prompt takes a row of its own, and where focus goes when a menu hands it back.

use rune::Tx;

use crate::State;
use crate::composer::{Draft, Host};

impl Draft {
    pub(crate) fn has_content(&self) -> bool {
        !self.edit.text.is_empty() || !self.attachments.is_empty()
    }
}

impl State {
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

    /// Hand focus back to the prompt: a menu or a picker closed.
    pub(crate) fn refocus_field(&mut self, host: &Host, tx: &mut Tx) {
        tx.focus(self.composer_field(host), false);
    }

    /// The key of a composer's field.
    pub(crate) fn composer_field(&self, host: &Host) -> String {
        match host {
            Host::Group(id) => self.group_field(id),
            Host::Today => crate::crew::intro::ASK_FIELD.to_owned(),
            _ => format!("{}-field", host.key()),
        }
    }
}
