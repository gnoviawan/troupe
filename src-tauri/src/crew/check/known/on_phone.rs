//! What the person typed in a messenger on their phone. Whoever has the phone
//! can type there, and may not have the computer: an address from there is new
//! until a yes to it was given in Troupe.
//!
//! Whom they named and the amounts still count for the answer ([`ChatTalk`]), so
//! what goes elsewhere is told as ever.
//!
//! [`ChatTalk`]: super::talk::ChatTalk

use super::{Known, Row, Table, Words, MAX_STOOD};

/// Whether an address that was typed there is known from then on, as one typed
/// in Troupe is. To turn that round, change this line and nothing else.
pub(in crate::crew::check) const MAKES_KNOWN: bool = false;

impl Known {
    /// [`Self::adds`] for what was typed there.
    pub(in crate::crew) fn adds_from_phone(&self, chat: &str, words: &str) {
        let mut words = Words::of(words);
        if !MAKES_KNOWN {
            let new = std::mem::take(&mut words.addresses);
            if let Some(chat) = self.held.lock().chats.get_mut(chat) {
                for new in new {
                    chat.on_phone.put(Row {
                        keys: new.keys,
                        value: (),
                    });
                }
                if chat.on_phone.len() > MAX_STOOD {
                    chat.on_phone = Table::default();
                    chat.is_whole = false;
                }
            }
        }
        self.adds_all(chat, words);
    }
}
