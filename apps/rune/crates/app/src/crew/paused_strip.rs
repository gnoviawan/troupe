//! One line under a conversation's bar while the crew is paused or its computer does not answer.
//! The card of the other pages ([`super::member_view::banner`]) would take the room of three
//! messages here. All of these lines are as tall, and a talk that is read further up stays where it
//! is as one comes or goes (`crew_apart_tick`).

use rune::{El, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::{computers, member_view};
use crate::State;

/// Its height, and on a phone the height of its button. Two lines of words go into that.
const HEIGHT: f32 = 36.0;
const TOUCH: f32 = 44.0;

/// What a line says. The `detail` is for a desktop window: a phone has no room for it.
pub(super) struct Said {
    pub key: &'static str,
    pub glyph: &'static rune::Icon,
    pub title: String,
    pub detail: &'static str,
}

fn paused(s: &State) -> bool {
    !s.crew.read_only && s.crew.paused_at(crate::ids::now_ms() as u64)
}

/// How tall the line over a conversation is now, or 0 without one.
pub(super) fn height(s: &State, phone: bool) -> f32 {
    match (computers::is_off(s) || paused(s), phone) {
        (false, _) => 0.0,
        (true, true) => TOUCH,
        (true, false) => HEIGHT,
    }
}

pub(super) fn view(s: &State, t: &'static Tokens, phone: bool) -> El {
    if computers::is_off(s) {
        return computers::off_line(s, t, phone);
    }
    if !paused(s) {
        return member_view::banner(s, t, phone);
    }
    let words = member_view::paused_words(s, crate::ids::now_ms() as u64);
    // A phone has no room for all of it beside the button.
    let title = if phone { words.replacen("Your crew is paused", "Paused", 1) } else { words };
    let resume = button(t, "Resume now", s.crew_ui.mutation_pending, phone)
        .key("crew-resume-now")
        .on_press(|s: &mut State| s.set_crew_paused(false));
    line(t, Said { key: "crew-record-banner", glyph: &i::PAUSE, title, detail: "You can still chat with anyone." }, Some(resume), phone)
}

pub(super) fn button(t: &'static Tokens, words: &str, disabled: bool, phone: bool) -> El {
    Button::new(words)
        .variant(ButtonVariant::Ghost)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
        .disabled(disabled)
        .build(t)
        .shrink_by(0.0)
}

pub(super) fn line(t: &'static Tokens, said: Said, button: Option<El>, phone: bool) -> El {
    let c = &t.colors;
    let (size, tall) = if phone { (15.0, 20.0) } else { (12.0, 16.0) };
    let words = |words: String, weight: f32, ink: rune::Color| text(words).font(sans(size, weight, tall)).color(ink).min_w(0.0);
    let title = words(said.title, 500.0, c.foreground);
    let out = row()
        .key(said.key)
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
        .child(icon(said.glyph, 14.0).color(c.muted_foreground).a11y_hidden());
    let out = if phone {
        // The narrowest phone needs two lines beside the button. The row is as tall as both.
        out.child(title.wrap().max_lines(2).grow(1.0))
    } else {
        let detail = words(said.detail.to_owned(), 400.0, c.muted_foreground);
        out.child(title.single_line().truncate().shrink()).child(detail.single_line().truncate().shrink()).child(rune::el().grow(1.0))
    };
    out.children(button)
}
