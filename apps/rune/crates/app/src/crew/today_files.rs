//! The files that go with the words of Today's field. They wait under [`Host::Today`], as those of
//! a chat wait in its box, and go into the chat of whoever the words are for.

use std::rc::Rc;

use model::acp::Event;
use rune::{El, Tx};
use serde_json::json;
use theme::Tokens;
use theme::icons as i;
use ui::composer::Attachment;
use ui::composer::attachments::{Chips, attachments};
use ui::composer::view::OnAttachment;
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::composer::Host;
use crate::composer_attach::PickKind;

impl State {
    pub(super) fn today_files(&self) -> &[Attachment] {
        self.draft(&Host::Today).map_or(&[], |draft| draft.attachments.as_slice())
    }

    /// The words of Today with their files, for this chat. The AI behind it is known only now, so
    /// the refusal says who can't take them.
    pub(super) fn today_message(&self, chat: &str, name: &str, words: &str) -> Result<Event, String> {
        let files = self.today_files();
        if files.is_empty() {
            return Ok(Event::SendPrompt(chat.to_owned(), words.to_owned()));
        }
        let host = Host::Chat(chat.to_owned());
        let takes = self.attach_caps(&host);
        if !takes.image && files.iter().any(|file| matches!(file, Attachment::Image { .. })) {
            return Err(format!("{name}'s AI can't look at pictures"));
        }
        if !takes.embed && files.iter().any(|file| matches!(file, Attachment::FileEmbed { .. })) {
            return Err(format!("{name}'s AI can't take files from this device"));
        }
        let files = self.attachments_for_send(&host, files)?;
        let words = (!words.is_empty()).then(|| json!({ "type": "text", "text": words }));
        Ok(Event::SendPromptBlocks(chat.to_owned(), words.into_iter().chain(files.iter().map(Attachment::block)).collect(), None))
    }

    /// The message is on its way: its files leave the field. The agent reads them during its turn.
    pub(super) fn today_files_went_out(&mut self, chat: &str) -> Vec<Attachment> {
        let draft = self.draft_mut(&Host::Today);
        draft.attachment_hover = None;
        let files = std::mem::take(&mut draft.attachments);
        self.register_sent_temps(chat, &files);
        files
    }
}

/// What waits to go with the words, over them, and the cards its pictures open under a pointer.
/// The field is on screen, so a file dropped on the page may go here.
pub(super) fn staged(s: &State, t: &'static Tokens) -> (Option<El>, Vec<El>) {
    s.session.composer.attach.shown.borrow_mut().push(Host::Today);
    let mut layer = Vec::new();
    let Some(draft) = s.draft(&Host::Today) else { return (None, layer) };
    let act: OnAttachment<State> = Rc::new(|s: &mut State, act| s.composer_attachment(&Host::Today, act));
    let chips = Chips {
        key: &Host::Today.key(),
        attachments: &draft.attachments,
        thumbs: &s.attachment_thumbs(&draft.attachments),
        hover: draft.attachment_hover,
        phone: false,
        disabled: false,
    };
    (attachments(t, &chips, &act, &mut layer), layer)
}

/// "+", as in a teammate's box, for files alone.
pub(super) fn add(t: &'static Tokens, locked: bool) -> El {
    Button::icon_only(&i::PLUS, "Add files or photos", ButtonSize::IconSm)
        .variant(ButtonVariant::Ghost)
        .side(32.0)
        .reach(if ui::pointer::coarse() { ui::pointer::TOUCH_TARGET } else { 32.0 })
        .glyph(18.0)
        .rest_ink(t.colors.muted_foreground)
        .disabled(locked)
        .build(t)
        .key("crew-today-add")
        // The plus is in line with the words over it.
        .ml(-7.0)
        .on_press(|s: &mut State, tx: &mut Tx| s.composer_pick_files(&Host::Today, PickKind::Files, tx, true))
}
