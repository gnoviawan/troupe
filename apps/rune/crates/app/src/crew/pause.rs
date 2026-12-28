//! "Pause crew": the dialog that asks until when, and says what a pause does.

use rune::{El, col, el, row, text};
use theme::Tokens;
use ui::overlay::{Dialog, Minute};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::local_time::{minute, moment_ms, weekday};
use crate::State;

const DAY_MS: i64 = 86_400_000;
/// When work starts again on the day a pause ends.
const MORNING: u8 = 8;
/// "Until I turn it back on": the host keeps one deadline, so this one is in the year 9999.
pub(super) const OPEN_END: u64 = 253_370_764_800_000;

/// When a pause of the whole crew ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum PauseFor {
    #[default]
    Tomorrow,
    Monday,
    TurnedOn,
}

impl PauseFor {
    /// The choices of the day `now` is in. On a Sunday, Monday is tomorrow.
    fn choices(now: i64) -> Vec<Self> {
        let tomorrow_is_monday = morning_in(now, 1).map(weekday) == Some("Monday");
        [Self::Tomorrow, Self::Monday, Self::TurnedOn]
            .into_iter()
            .filter(|pick| !(tomorrow_is_monday && *pick == Self::Monday))
            .collect()
    }

    fn label(self) -> &'static str {
        match self {
            Self::Tomorrow => "Until tomorrow 08:00",
            Self::Monday => "Until Monday 08:00",
            Self::TurnedOn => "Until I turn it back on",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Tomorrow => "crew-pause-tomorrow",
            Self::Monday => "crew-pause-monday",
            Self::TurnedOn => "crew-pause-open",
        }
    }

    pub(super) fn until(self, now: i64) -> u64 {
        let at = match self {
            Self::Tomorrow => morning_in(now, 1),
            Self::Monday => (1..=7).filter_map(|days| morning_in(now, days)).find(|at| weekday(*at) == "Monday"),
            Self::TurnedOn => return OPEN_END,
        };
        at.unwrap_or(now + DAY_MS) as u64
    }
}

/// 08:00 of the day that is `days` after the day of `now`. Counted from noon, so a day of 23 or
/// 25 hours is still one day.
fn morning_in(now: i64, days: i64) -> Option<i64> {
    let noon = moment_ms(Minute { hour: 12, minute: 0, ..minute(now) })?;
    moment_ms(Minute { hour: MORNING, minute: 0, ..minute(noon + days * DAY_MS) })
}

pub(super) fn dialog(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    if !s.crew_ui.pause_all {
        return;
    }
    let size = if phone { ButtonSize::Touch } else { ButtonSize::Sm };
    let choices = PauseFor::choices(crate::ids::now_ms() as i64);
    Dialog::new("crew-pause-all", "Pause crew")
        .child(
            col()
                .key("crew-pause-for")
                .role("radiogroup")
                .label("Pause until")
                .directional_focus()
                .w_full()
                .gap(2.0)
                .children(choices.into_iter().map(|pick| choice(t, pick, s.crew_ui.pause_for == pick, phone))),
        )
        .child(
            col()
                .key("crew-pause-means")
                .w_full()
                .gap(6.0)
                .child(line(t, "Messages", "You can still write to anyone, and they answer.", phone))
                .child(line(t, "Routines", "They wait. One that comes up is skipped.", phone))
                .child(line(t, "Work under way", "It is finished. Nothing new starts by itself.", phone)),
        )
        .footer(
            Button::new("Cancel")
                .variant(ButtonVariant::Secondary)
                .size(size)
                .build(t)
                .key("crew-pause-cancel")
                .on_press(|s: &mut State| s.crew_ui.pause_all = false),
        )
        .footer(
            Button::new("Pause crew")
                .size(size)
                .disabled(s.crew.read_only || s.crew_ui.mutation_pending)
                .build(t)
                .key("crew-pause-save")
                .on_press(|s: &mut State| s.set_crew_paused(true)),
        )
        .open(true)
        .on_close(|s: &mut State| s.crew_ui.pause_all = false)
        .build(t, layer);
}

fn choice(t: &Tokens, pick: PauseFor, picked: bool, phone: bool) -> El {
    let c = &t.colors;
    let out = row()
        .key(pick.key())
        .role("radio")
        .label(pick.label())
        .checked(picked)
        .focusable(true)
        .focus_ring(2.0, -2.0, c.focus_ring)
        .w_full()
        .h(if phone { 44.0 } else { 32.0 })
        .px(12.0)
        .items_center()
        .radius(8.0)
        .hover(c.row_hover)
        .child(
            text(pick.label())
                .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0))
                .color(c.foreground)
                .single_line(),
        )
        .on_press(move |s: &mut State| s.crew_ui.pause_for = pick);
    if picked { out.fill(c.foreground.alpha(0.10)) } else { out }
}

/// What a pause means for one kind of work.
fn line(t: &Tokens, what: &str, means: &str, phone: bool) -> El {
    let word = |words: &str, ink: rune::Color| {
        text(words.to_owned()).font(sans(if phone { 15.0 } else { 12.0 }, 400.0, if phone { 20.0 } else { 16.0 })).color(ink).wrap()
    };
    row()
        .w_full()
        .gap(12.0)
        .items_start()
        .child(el().w(if phone { 116.0 } else { 96.0 }).shrink_by(0.0).child(word(what, t.colors.foreground)))
        .child(word(means, t.colors.muted_foreground).grow(1.0).min_w(0.0))
}

#[cfg(test)]
#[path = "pause_tests.rs"]
mod tests;
