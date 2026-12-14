//! A saved chat of an offline computer, read only. The Projects list opens it
//! from the computer's section while the computer is out of reach.

use rune::{El, col, text};
use theme::Tokens;
use ui::overlay::Dialog;
use ui::type_::sans;
use ui::{Button, ButtonVariant};

use crate::State;

/// The overlay key of the saved chat dialog.
pub(crate) const KEY: &str = "saved-chat";

pub fn layer(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    if !s.overlays.is_open(KEY) {
        return;
    }
    // The copy taken when it opened: the cache may evict the chat while it is read.
    let Some(crate::fleet::SavedChatRead { host_id, chat }) = s.fleet.reading.as_ref() else { return };
    let c = &t.colors;
    let label = crate::rail_hosts_view::computer_label(s, host_id);
    let body = col()
        .key("saved-chat-body")
        .w_full()
        .gap(8.0)
        .child(
            text(format!("Saved on this device. {label} is offline, so this chat is read only."))
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .wrap(),
        )
        .child(crate::offline_host_view::saved_messages(t, chat).max_h(420.0));
    Dialog::new(KEY, chat.title.clone())
        .width(640.0)
        .child(body)
        .footer(
            Button::new("Close")
                .variant(ButtonVariant::Secondary)
                .build(t)
                .key("saved-chat-close")
                .on_press(|s: &mut State| s.close_saved_chat()),
        )
        .open(true)
        .on_close(|s: &mut State| s.close_saved_chat())
        .build(t, layer);
}
