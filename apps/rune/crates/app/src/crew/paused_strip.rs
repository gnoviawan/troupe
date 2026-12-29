//! One line under a conversation's bar while the crew is paused. The card of the other pages
//! ([`super::member_view::banner`]) would take the room of three messages here.

use rune::{El, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::member_view;
use crate::State;

/// Its height, and on a phone the height of its button.
const HEIGHT: f32 = 36.0;
const TOUCH: f32 = 44.0;

pub(super) fn view(s: &State, t: &'static Tokens, phone: bool) -> El {
    let now = crate::ids::now_ms() as u64;
    if s.crew.read_only || !s.crew.paused_at(now) || super::computers::is_off(s) {
        return member_view::banner(s, t, phone);
    }
    let c = &t.colors;
    let (size, line) = if phone { (15.0, 20.0) } else { (12.0, 16.0) };
    let words = member_view::paused_words(s, now);
    // A phone has no room for all of it beside the button.
    let words = if phone {
        words.replacen("Your crew is paused", "Paused", 1)
    } else {
        words
    };
    let title = text(words)
        .font(sans(size, 500.0, line))
        .color(c.foreground)
        .single_line()
        .truncate()
        .shrink()
        .min_w(0.0);
    let chat = (!phone).then(|| {
        text("You can still chat with anyone.")
            .font(sans(size, 400.0, line))
            .color(c.muted_foreground)
            .single_line()
            .truncate()
            .shrink()
            .min_w(0.0)
    });
    let resume = Button::new("Resume now")
        .variant(ButtonVariant::Ghost)
        .size(if phone {
            ButtonSize::Touch
        } else {
            ButtonSize::Xs
        })
        .disabled(s.crew_ui.mutation_pending)
        .build(t)
        .shrink_by(0.0)
        .key("crew-resume-now")
        .on_press(|s: &mut State| s.set_crew_paused(false));
    row()
        .key("crew-record-banner")
        .role("status")
        .w_full()
        .h(if phone { TOUCH } else { HEIGHT })
        .shrink_by(0.0)
        .pl(16.0)
        .pr(8.0)
        .gap(8.0)
        .items_center()
        .fill(c.card)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        .child(
            icon(&i::PAUSE, 14.0)
                .color(c.muted_foreground)
                .a11y_hidden(),
        )
        .child(title)
        .children(chat)
        .child(rune::el().grow(1.0))
        .child(resume)
}
