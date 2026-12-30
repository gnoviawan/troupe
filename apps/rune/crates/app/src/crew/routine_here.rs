//! "Routines here": what a group does by itself, beside its conversation and on its settings page.
//! Nothing of it shows while the computer has no routines for groups.

use model::crew_groups::CrewGroupView;
use model::crew_routine_when::{Repeat, When};
use model::crew_routines::{CrewRoutine, RunStatus, Whose};
use rune::{Color, El, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::settings::card;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::whose::{self, Still};
use crate::State;
use crate::crew::about::part;
use crate::crew::routine_app::watch;
use crate::crew::routine_parts::{FADE, device_zone, when_words};
use crate::ids::now_ms;

pub(in crate::crew) const TITLE: &str = "Routines here";
const NOTE: &str = "The group starts these without being asked, also when Troupe is closed on your phone.";
const NEW: &str = "New routine";

/// The group's own, those to check first. None on a computer that has none for groups.
fn routines<'a>(s: &'a State, group: &CrewGroupView) -> Option<Vec<&'a CrewRoutine>> {
    let list = &s.crew_ui.routines.list;
    list.for_groups().then(|| list.of_group(&group.id))
}

/// Whether one can be made here. An archived group takes no message.
fn can_add(s: &State, group: &CrewGroupView) -> bool {
    !s.routines_locked() && !group.archived && !s.group_deleting(&group.id)
}

/// When it runs, as short as the row is: "Mon 09:00".
fn when(routine: &CrewRoutine) -> String {
    let when = When::parse(&routine.when);
    let timed = matches!(when.repeat, Repeat::Day | Repeat::Weekdays | Repeat::Week | Repeat::Month);
    if timed && when.other_zone(&device_zone()).is_none() {
        return format!("{} {:02}:{:02}", when.brief(), when.hour, when.minute);
    }
    when_words(routine)
}

/// When it runs and who answers, or why nobody does: "Mon 09:00 · Nina".
fn line(s: &State, t: &Tokens, routine: &CrewRoutine) -> (String, Color) {
    let c = &t.colors;
    if routine.proposed {
        return ("Check before it's on".to_owned(), c.warning);
    }
    // It asks something or cannot look, which is no failed run. Alone it has room beside the talk.
    if routine.is_page() && routine.is_failing() && !whose::nobody(s, routine) {
        return (watch::cannot(routine).to_owned(), c.warning);
    }
    let now = now_ms() as i64;
    let quiet = c.muted_foreground;
    let (how, ink) = if routine.spent(now) {
        match routine.last_run.as_ref().map(|run| run.status) {
            Some(RunStatus::Succeeded) => ("Done".to_owned(), quiet),
            Some(RunStatus::Failed) => ("Failed".to_owned(), c.destructive),
            _ => ("Over".to_owned(), quiet),
        }
    } else if !s.crew_ui.routines.switch_on(routine) {
        ("Paused".to_owned(), quiet)
    } else {
        match whose::still(s, routine, now) {
            Some(why) => (why.short().to_owned(), if why == Still::Nobody { c.warning } else { quiet }),
            None if routine.unseen_failures > 0 => ("Failed last time".to_owned(), c.destructive),
            None => (whose::answers(s, routine).map(|m| m.name.clone()).unwrap_or_default(), quiet),
        }
    };
    (format!("{} · {how}", when(routine)), ink)
}

/// How the rows are drawn: beside the conversation, and in the card of the settings page.
#[derive(Clone, Copy, PartialEq, Eq)]
enum On {
    Side,
    Page { phone: bool },
}

fn routine_row(s: &State, t: &'static Tokens, routine: &CrewRoutine, on: On) -> El {
    let c = &t.colors;
    let phone = on == On::Page { phone: true };
    let font = |weight: f32| if phone { sans(15.0, weight, 20.0) } else { sans(12.0, weight, 16.0) };
    let (words, ink) = line(s, t, routine);
    let name = text(routine.name.clone()).font(font(if on == On::Side { 400.0 } else { 500.0 })).color(c.foreground);
    let line = text(words).key(format!("crew-routine-here-line-{}", routine.id)).font(font(400.0)).color(ink);
    let whole = |words: El| if phone { words.wrap().max_lines(2) } else { words.single_line().truncate_fade_width(FADE) };
    let id = routine.id.clone();
    let out = row()
        .key(format!("crew-routine-here-{}", routine.id))
        .role("button")
        .label(format!("Open {}", routine.name))
        .w_full()
        .items_center()
        .focusable(true)
        .hover(c.row_hover)
        .child(icon(&i::CALENDAR_CLOCK, if on == On::Side { 14.0 } else { 16.0 }).color(c.muted_foreground).a11y_hidden())
        .child(col().key("words").grow(1.0).min_w(0.0).child(whole(name)).child(whole(line)))
        .on_press(move |s: &mut State| s.open_routine(&id));
    match on {
        On::Side => out.min_h(44.0).px(8.0).gap(10.0).radius(8.0).focus_ring(2.0, 0.0, c.focus_ring),
        On::Page { phone } => {
            out.min_h(if phone { 58.0 } else { 48.0 }).px(14.0).py(8.0).gap(12.0).focus_ring(2.0, -2.0, c.focus_ring)
        }
    }
}

/// The "+" of the section beside the conversation, and what stands under its title. None while there
/// is nothing to show and nothing to make.
pub(in crate::crew) fn side(s: &State, t: &'static Tokens, group: &CrewGroupView) -> Option<(Option<El>, El)> {
    let mine = routines(s, group)?;
    let add = can_add(s, group).then(|| {
        let id = group.id.clone();
        Button::icon_only(&i::PLUS, NEW, ButtonSize::IconXs)
            .variant(ButtonVariant::Ghost)
            .rest_ink(t.colors.muted_foreground)
            .build(t)
            .min_w(28.0)
            .min_h(28.0)
            .key("crew-group-side-routine-add")
            .on_press(move |s: &mut State| s.new_routine_for(Whose::Group(id.clone())))
    });
    if mine.is_empty() {
        add.as_ref()?;
        let none = text("No routines yet.").font(sans(12.0, 400.0, 16.0)).color(t.colors.muted_foreground);
        return Some((add, row().key("none").w_full().px(16.0).child(none)));
    }
    let rows = mine.into_iter().map(|routine| routine_row(s, t, routine, On::Side));
    Some((add, col().key("routines").w_full().px(8.0).gap(2.0).children(rows)))
}

/// The same on the group's settings page, where a phone has it.
pub(in crate::crew) fn on_page(s: &State, t: &'static Tokens, group: &CrewGroupView, phone: bool) -> Option<El> {
    let c = &t.colors;
    let mine = routines(s, group)?;
    let count = if mine.is_empty() { String::new() } else { mine.len().to_string() };
    let mut rows: Vec<El> = mine.into_iter().map(|routine| routine_row(s, t, routine, On::Page { phone })).collect();
    if can_add(s, group) {
        let id = group.id.clone();
        let words = text(NEW).font(if phone { sans(15.0, 400.0, 20.0) } else { sans(12.0, 400.0, 16.0) }).color(c.secondary_foreground);
        let add = row()
            .key("crew-group-routine-add")
            .role("button")
            .label(NEW)
            .w_full()
            .min_h(52.0)
            .px(14.0)
            .gap(12.0)
            .items_center()
            .focusable(true)
            .focus_ring(2.0, -2.0, c.focus_ring)
            .hover(c.row_hover)
            .child(icon(&i::PLUS, 14.0).color(c.muted_foreground).a11y_hidden())
            .child(words)
            .on_press(move |s: &mut State| s.new_routine_for(Whose::Group(id.clone())));
        rows.push(add);
    }
    if rows.is_empty() {
        return None;
    }
    Some(part(t, phone, "crew-group-routines", TITLE, &count, NOTE, vec![card(t, "crew-group-routines-card", rows)]))
}

impl State {
    /// What the question before a group is deleted says of its routines: "its routine", "its 3
    /// routines". None without any.
    pub(in crate::crew) fn routines_that_go(&self, group: &str) -> Option<String> {
        match self.crew_ui.routines.list.of_group(group).len() {
            0 => None,
            1 => Some("its routine".to_owned()),
            n => Some(format!("its {n} routines")),
        }
    }

    /// How many routines of the group stop until it is brought back.
    pub(in crate::crew) fn routines_that_wait(&self, group: &str) -> usize {
        let now = now_ms() as i64;
        let on = |routine: &&CrewRoutine| routine.enabled && !routine.proposed && !routine.spent(now);
        self.crew_ui.routines.list.of_group(group).into_iter().filter(on).count()
    }

    /// The routine that is open, or the new one that is being made, belongs to a group on screen.
    pub(in crate::crew) fn routine_over_its_group(&self) -> bool {
        let ui = &self.crew_ui.routines;
        let open = ui.panel.as_deref().and_then(|id| ui.list.get(id)).map(|routine| &routine.whose);
        let mut open = open.into_iter().chain(ui.dialog.as_ref().map(|draft| &draft.whose)).filter_map(Whose::group).peekable();
        open.peek().is_some() && {
            let shown = self.groups_on_screen();
            open.any(|group| shown.iter().any(|id| id == group))
        }
    }
}
