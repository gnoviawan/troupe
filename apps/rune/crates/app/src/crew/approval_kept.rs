//! The words of "my version" when the request goes while they are written: nobody waits for them any
//! more, so they move to the message box of the chat that asked.

use model::crew_requests::ApprovalRequest;

use crate::State;
use crate::composer::Host;

/// A version that is being written.
pub(super) struct Typed {
    id: String,
    chat: String,
    words: String,
    /// The host has it, or may have it: these words left for it, whatever became of the link.
    sent: bool,
}

impl State {
    pub(super) fn crew_typed(&self) -> Vec<Typed> {
        let ui = &self.crew_ui.approval;
        let left = |id: &str, words: &str| {
            let command = ui.edit_command.as_ref();
            command.is_some_and(|(of, text, _)| of == id && text == words)
        };
        let sent = |id: &str| ui.busy.contains(id) || ui.sent.contains_key(id);
        let typed = ui.editing.iter().filter_map(|id| {
            let r = self.crew_ui.approvals.get(id)?;
            let words = &ui.edits.get(id)?.text;
            (!words.trim().is_empty() && *words != r.edit_seed()).then(|| Typed {
                id: id.clone(),
                chat: r.session_id.clone(),
                words: words.clone(),
                sent: sent(id) || left(id, words),
            })
        });
        typed.collect()
    }

    /// Keep each of `typed` whose request no longer waits, unless its words were the answer.
    pub(super) fn crew_typed_keep(&mut self, typed: Vec<Typed>) {
        for t in typed {
            let now = self.crew_ui.approvals.get(&t.id);
            let answer = now.and_then(|r| r.answer.as_ref());
            let went = t.sent && answer.is_some_and(|answer| answer.edited);
            if went || now.is_some_and(ApprovalRequest::is_pending) {
                continue;
            }
            self.crew_words_keep(&t.id, &t.chat, &t.words);
        }
    }

    pub(super) fn crew_words_keep(&mut self, id: &str, chat: &str, words: &str) {
        if self.crew.only_to_read(chat) {
            // The chat of a teammate for a group has no box. The group has.
            let Some(group) = self.chat_group(chat).map(|group| group.id.clone()) else {
                return;
            };
            self.group_words_add(&group, words);
        } else {
            self.composer_words_add(&Host::Chat(chat.to_owned()), words);
        }
        log::info!("[crew.approvals] a request went while its edit was written; kept the words");
        self.crew_ui.approval.kept.insert(id.to_owned());
    }
}
