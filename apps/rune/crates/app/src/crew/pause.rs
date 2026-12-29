//! "Pause everyone": the dialog that asks until when, and says what a pause does.

use model::crew_routines::Status;
use model::crew_schedule::{Skips, skips};
use rune::{El, col, row, text};
use theme::Tokens;
use ui::ThinBar as _;
use ui::overlay::{Dialog, Minute};
use ui::settings::card;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Segmented};

use super::local_time::{minute, moment_ms, weekday};
use super::routine_parts::held;
use crate::State;

const TITLE: &str = "Pause everyone";
const NOTE: &str = "Holiday, a busy day, or something looks wrong. You can still chat with anyone.";
/// The width of one of the times in the row a window has room for.
const TIME: f32 = 116.0;
/// What a phone's dialog has over, under and around the part that scrolls, with a note of three lines.
const AROUND: f32 = 316.0;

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
            Self::Tomorrow => "Tomorrow 08:00",
            Self::Monday => "Monday 08:00",
            Self::TurnedOn => "I turn it back on",
        }
    }

    /// What the button does then.
    fn act(self) -> &'static str {
        match self {
            Self::Tomorrow => "Pause until tomorrow",
            Self::Monday => "Pause until Monday",
            Self::TurnedOn => "Pause crew",
        }
    }

    /// What the pause does to the routines: how many would have run, where that is known.
    fn routines(self, counted: Option<Skips>) -> String {
        const PLAIN: &str = "They wait. One that comes up is skipped.";
        let before = match self {
            Self::Tomorrow => "tomorrow 08:00",
            Self::Monday => "Monday",
            Self::TurnedOn => return PLAIN.to_owned(),
        };
        match counted {
            None => PLAIN.to_owned(),
            Some(Skips { times: 0, .. }) => "None would run before then.".to_owned(),
            Some(Skips { times: 1, least: false }) => format!("1 would run before {before}. It is skipped."),
            Some(Skips { times, least }) => {
                let least = if least { "At least " } else { "" };
                format!("{least}{times} would run before {before}. They are skipped.")
            }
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
    let now = crate::ids::now_ms() as i64;
    let choices = PauseFor::choices(now);
    // On a Sunday a Monday that was picked earlier is tomorrow, the first one.
    let at = choices.iter().position(|pick| *pick == s.crew_ui.pause_for).unwrap_or(0);
    let picked = choices[at];
    let cancel = Button::new("Cancel").variant(ButtonVariant::Secondary);
    let go = Button::new(picked.act()).disabled(s.crew.read_only || s.crew_ui.mutation_pending);
    let button = |button: Button| button.size(if phone { ButtonSize::Touch } else { ButtonSize::Sm }).build(t);
    let cancel = button(cancel).key("crew-pause-cancel").on_press(|s: &mut State| s.crew_ui.pause_all = false);
    let go = button(go).key("crew-pause-save").on_press(|s: &mut State| s.set_crew_paused(true));
    let means = card(
        t,
        "crew-pause-means",
        vec![
            line(t, "Messages", "You can still write to anyone, and they answer.", phone),
            line(t, "Routines", &picked.routines(counted(s, picked, now)), phone),
            line(t, "Work under way", "It is finished. Nothing new starts by itself.", phone),
        ],
    );
    let out = Dialog::new("crew-pause-all", TITLE).width(560.0).header(header(t, phone));
    let out = if phone {
        // On a small phone this scrolls, and both buttons stay in sight.
        let room = (s.rail.window_height.get() - AROUND).max(160.0);
        let body = col().key("crew-pause-body").w_full().gap(16.0).items_stretch().child(until(t, choices, at, phone)).child(means);
        out.child(col().key("crew-pause-scroll").w_full().max_h(room).child(body).scroll(rune::ScrollSpec { stick_bottom: false }).thin_bar(t))
    } else {
        out.child(until(t, choices, at, phone)).child(means)
    };
    out.footer(cancel).footer(go).stacked(phone).open(true).on_close(|s: &mut State| s.crew_ui.pause_all = false).build(t, layer);
}

/// What the Schedule page has between now and the end of the pause. None while its list isn't read.
fn counted(s: &State, pick: PauseFor, now: i64) -> Option<Skips> {
    let list = &s.crew_ui.routines.list;
    let until = i64::try_from(pick.until(now)).ok()?;
    (list.status == Status::Ready).then(|| skips(list, now, until, |member, at| held(s, member, at))).flatten()
}

fn header(t: &Tokens, phone: bool) -> El {
    let (title, note) = if phone { (sans(17.0, 500.0, 25.5), sans(15.0, 400.0, 22.5)) } else { (sans(14.0, 500.0, 20.0), sans(12.0, 400.0, 16.0)) };
    col()
        .key("header")
        .w_full()
        .gap(if phone { 6.0 } else { 2.0 })
        .child(text(TITLE).font(title).color(t.colors.foreground).role("heading").wrap())
        .child(text(NOTE).font(note).color(t.colors.muted_foreground).wrap())
}

/// The times in one row. A phone has no room for that and lists them.
fn until(t: &'static Tokens, choices: Vec<PauseFor>, at: usize, phone: bool) -> El {
    const LABEL: &str = "Pause until";
    let label = text("Until").font(sans(if phone { 15.0 } else { 12.0 }, 500.0, if phone { 20.0 } else { 16.0 })).color(t.colors.secondary_foreground);
    let out = col().w_full().gap(6.0).child(label.a11y_hidden());
    if phone {
        let list = col().key("crew-pause-for").role("radiogroup").label(LABEL).directional_focus().w_full().gap(2.0);
        return out.child(list.children(choices.into_iter().enumerate().map(|(i, pick)| choice(t, pick, i == at))));
    }
    let names: Vec<&str> = choices.iter().map(|pick| pick.label()).collect();
    let can = vec![true; choices.len()];
    let width = TIME * choices.len() as f32;
    let pick = move |s: &mut State, i: usize| {
        if let Some(pick) = choices.get(i) {
            s.crew_ui.pause_for = *pick;
        }
    };
    let row_of_times = Segmented::new(LABEL, &names, at).page(&[]).options(&can).build(t, "crew-pause-for", false, pick);
    out.child(row().w(width).child(row_of_times))
}

fn choice(t: &Tokens, pick: PauseFor, picked: bool) -> El {
    let c = &t.colors;
    let out = row()
        .key(pick.key())
        .role("radio")
        .label(pick.label())
        .checked(picked)
        .focusable(true)
        .focus_ring(2.0, -2.0, c.focus_ring)
        .w_full()
        .h(44.0)
        .px(12.0)
        .items_center()
        .radius(8.0)
        .hover(c.row_hover)
        .child(text(pick.label()).font(sans(15.0, 400.0, 20.0)).color(c.foreground).single_line())
        .on_press(move |s: &mut State| s.crew_ui.pause_for = pick);
    if picked { out.fill(c.foreground.alpha(0.10)) } else { out }
}

/// What a pause means for one kind of work.
fn line(t: &Tokens, what: &str, means: &str, phone: bool) -> El {
    let (size, height) = if phone { (15.0, 20.0) } else { (12.0, 16.0) };
    let word = |words: &str, weight: f32, ink: rune::Color| text(words.to_owned()).font(sans(size, weight, height)).color(ink).wrap();
    col()
        .w_full()
        .min_h(52.0)
        .px(14.0)
        .py(8.0)
        .gap(2.0)
        .justify_center()
        .child(word(what, 500.0, t.colors.foreground))
        .child(word(means, 400.0, t.colors.muted_foreground))
}

#[cfg(test)]
#[path = "pause_tests.rs"]
mod tests;
