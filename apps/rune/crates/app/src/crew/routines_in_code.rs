//! The crew's routines in Code's Automations tab, over the project's own automations. A row says who
//! does it and when, how it went and when it runs again, and opens the crew's own panel. Without one
//! the tab is as it is without a crew.

use model::crew_routines::{CrewRoutine, RunStatus, Status};
use model::workspace::Tab;
use rune::{Color, El, col, row, text};
use theme::Tokens;
use ui::type_::sans;
use ui::{ButtonVariant, Switch, SwitchSize};

use crate::State;
use crate::crew::routine_app::{stands_now, watch};
use crate::crew::routine_parts::{read_failed, row_words};
use crate::crew::local_time;
use crate::crew::routines::whose::{self, Owner};
use crate::crew::schedule::{dot, pressable, small, who};
use crate::ids::now_ms;

/// Which of the two lists the tab shows. It has this choice only while it has both.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Show {
    #[default]
    All,
    Crew,
    Mine,
}

impl Show {
    const ALL: [Show; 3] = [Show::All, Show::Crew, Show::Mine];
}

impl State {
    /// The Automations tab is on screen, on a computer with a crew.
    pub(crate) fn code_automations_on(&self) -> bool {
        let crew = self.crew.code_rail_visible() && !self.crew.members.is_empty();
        crew && self.code_tabs_on_screen().into_iter().any(|tab| matches!(tab, Tab::Automations { .. }))
    }
}

/// The crew's routines, those to check first. One whose teammate or group is gone is on its way out.
fn routines(s: &State) -> Vec<(Owner<'_>, &CrewRoutine)> {
    if s.crew_ui.routines.list.status != Status::Ready {
        return Vec::new();
    }
    let mut out: Vec<_> = s.crew_ui.routines.list.all().iter().filter_map(|r| Some((Owner::of(s, &r.whose)?, r))).collect();
    out.sort_by_key(|(_, routine)| !routine.proposed);
    out
}

/// The tab has something of the crew: their routines, or that they could not be read.
pub(crate) fn listed(s: &State) -> bool {
    s.code_automations_on()
        && (matches!(s.crew_ui.routines.list.status, Status::Error(_)) || !routines(s).is_empty())
}

/// One of the two lists is still on its way. Both come at once, or the second would move the first.
pub(crate) fn waits(s: &State) -> bool {
    let live = s.session.status == client::link::Status::Live;
    let crew = live && s.code_automations_on() && s.crew_ui.routines.list.status == Status::Loading;
    let own = &s.session.automations.list;
    crew || own.data.is_none() && own.error.is_none() && listed(s)
}

/// What picks between the two lists, and what it picked. `own` is the project's own list, none where
/// the page says beside this one that there is nothing in it.
pub(crate) fn lists(s: &State, t: &'static Tokens, phone: bool, own: Option<El>) -> (Option<El>, El) {
    if !listed(s) {
        return (None, col().w_full().children(own));
    }
    let routines = routines(s);
    let mine = s.session.automations.list.data.as_ref().map(Vec::len);
    let both = !routines.is_empty() && mine.is_some_and(|n| n > 0);
    let show = if both { s.crew_ui.routines.in_code } else { Show::All };
    let bar = both.then(|| filter(t, show, routines.len(), mine.unwrap_or_default(), phone));
    let crews = (show != Show::Mine).then(|| {
        let rows = col().w_full().px(8.0).pb(8.0).gap(4.0).role("list").label("Crew routines");
        let rows = match &s.crew_ui.routines.list.status {
            Status::Error(_) => rows.child(row().w_full().px(12.0).child(not_read(t, phone).grow(1.0).min_w(0.0))),
            _ => rows.children(routines.into_iter().map(|(owner, routine)| routine_row(s, t, owner, routine, phone))),
        };
        col().key("code-routines").w_full().child(heading(t, "Crew routines", phone)).child(rows)
    });
    let own = own.filter(|_| show != Show::Crew).map(|own| {
        // An empty list says so itself.
        let title = (mine != Some(0)).then(|| heading(t, "Yours", phone));
        col().key("code-automations-own").w_full().children(title).child(own)
    });
    let out = col().key("code-automations-lists").w_full().children(crews).children(own);
    let another = ui::workspace::swapped("code-automations-lists", format!("{show:?}"));
    (bar, if another { out.instant_changes() } else { out })
}

fn not_read(t: &'static Tokens, phone: bool) -> El {
    read_failed(t, "code-routines-failed", "Could not read the crew's routines.", phone, State::retry_routines)
}

/// The space at the left of the rows' words.
const EDGE: f32 = 20.0;

fn heading(t: &Tokens, words: &str, phone: bool) -> El {
    let (size, height) = if phone { (15.0, 20.0) } else { (12.0, 16.0) };
    let title = text(words.to_owned()).font(sans(size, 500.0, height)).color(t.colors.muted_foreground).role("heading");
    row().w_full().px(EDGE).pt(12.0).pb(4.0).child(title)
}

fn filter(t: &'static Tokens, show: Show, crew: usize, mine: usize, phone: bool) -> El {
    let counts = [None, Some(crew.to_string()), Some(mine.to_string())];
    let picked = Show::ALL.iter().position(|one| *one == show).unwrap_or_default();
    let out = ui::Segmented::new("Show", &["All", "Crew", "Mine"], picked).page(&counts);
    let out = if phone { out.touch(sans(15.0, 500.0, 20.0)) } else { out };
    let out = out.build(t, "code-automations-show", false, |s: &mut State, n| {
        s.crew_ui.routines.in_code = Show::ALL.get(n).copied().unwrap_or_default();
    });
    row().key("code-automations-filter").w_full().shrink_by(0.0).px(if phone { 16.0 } else { 12.0 }).pt(8.0).child(out)
}

fn routine_row(s: &State, t: &'static Tokens, owner: Owner, routine: &CrewRoutine, phone: bool) -> El {
    let c = &t.colors;
    let who = who(owner, routine, false, true);
    let (words, ink) = stands(s, t, routine);
    let label = format!("{}, {who}. {words}", routine.name);
    let line = row_words(words, phone).key(format!("code-routine-line-{}", routine.id)).wrap().shrink().min_w(0.0);
    let line = line.color(if routine.proposed { c.warning } else { c.muted_foreground });
    let mark = ink.map(|ink| row().h(if phone { 20.0 } else { 16.0 }).items_center().child(dot(ink)));
    let name = text(routine.name.clone()).font(sans(if phone { 15.0 } else { 14.0 }, 500.0, 20.0)).color(c.foreground);
    let pick = whose::pick_button(s, t, routine, format!("code-routine-pick-{}", routine.id), phone);
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(name.wrap().max_lines(2))
        .child(row_words(who, phone).color(c.muted_foreground).wrap().max_lines(3))
        .child(row().w_full().gap(6.0).items_start().children(mark).child(line))
        .children(pick.map(|pick| row().w_full().pt(4.0).child(pick)));

    let id = routine.id.clone();
    let out = row()
        .w_full()
        .min_h(44.0)
        .px(12.0)
        .py(10.0)
        .gap(10.0)
        .items_center()
        .radius(8.0)
        .child(owner.face(s, 24.0, c.background))
        .child(words)
        .child(match routine {
            routine if routine.proposed => check(t, routine, phone),
            routine if routine.is_over() => watch::again_button(s, t, routine, &format!("code-routine-{}", routine.id), phone),
            routine => toggle(s, t, routine, phone),
        });
    pressable(out, t)
        .key(format!("code-routine-{}", routine.id))
        .label(label)
        .on_press(move |s: &mut State| s.open_routine(&id))
}

fn check(t: &'static Tokens, routine: &CrewRoutine, phone: bool) -> El {
    let id = routine.id.clone();
    small(t, "Check it", ButtonVariant::Secondary, phone)
        .label(format!("Check it: {}", routine.name))
        .key(format!("code-routine-check-{id}"))
        .shrink_by(0.0)
        .on_press(move |s: &mut State| s.open_routine(&id))
}

fn toggle(s: &State, t: &'static Tokens, routine: &CrewRoutine, phone: bool) -> El {
    let ui = &s.crew_ui.routines;
    let id = routine.id.clone();
    let on = ui.switch_on(routine);
    let locked = s.routines_locked() || ui.switching(&id);
    let out = Switch::new(on)
        .size(if phone { SwitchSize::Default } else { SwitchSize::Sm })
        .label(routine.name.clone())
        .disabled(locked)
        .build(t)
        .key(format!("code-routine-switch-{id}"));
    if locked { out } else { out.on_press(move |s: &mut State| s.set_routine_enabled(&id, !on)) }
}

/// How it went last and when it runs again, "Ran 08:05 · next tomorrow 08:00", with the colour of the
/// dot before it.
fn stands(s: &State, t: &Tokens, routine: &CrewRoutine) -> (String, Option<Color>) {
    let now = now_ms() as i64;
    if routine.proposed {
        return ("Check before it's on".to_owned(), None);
    }
    if let Some(over) = watch::over_words(routine) {
        return (over, None);
    }
    let over = routine.spent(now);
    if !over && !s.crew_ui.routines.switch_on(routine) {
        return ("Paused".to_owned(), None);
    }
    let (went, ink) = went(s, t, routine, now);
    if over {
        return (went.unwrap_or_else(|| "Over".to_owned()), ink);
    }
    let went = went.unwrap_or_else(|| "New".to_owned());
    let next = routine.slots(now).into_iter().find(|at| !whose::held(s, routine, *at));
    let next = next.map(|at| format!("next {}", local_time::slot(at, now).replace("Today ", "").replace("Tomorrow", "tomorrow")));
    let next = next.or_else(|| whose::still(s, routine, now).map(|why| why.words()));
    (next.map_or_else(|| went.clone(), |next| format!("{went} · {next}")), ink)
}

/// How often an app started it today, how its page is, or how its last run went. None for one that never ran.
fn went(s: &State, t: &Tokens, routine: &CrewRoutine, now: i64) -> (Option<String>, Option<Color>) {
    let c = &t.colors;
    if routine.is_failing() {
        let what = if routine.is_page() { "Couldn't look at its page" } else { "Couldn't check its app" };
        return (Some(what.to_owned()), Some(c.warning));
    }
    if let Some(stands) = stands_now(s, routine) {
        return (Some(stands), None);
    }
    let Some(last) = &routine.last_run else { return (None, None) };
    let (how, ink) = match last.status {
        RunStatus::Succeeded => ("Ran", c.success),
        RunStatus::Failed => ("Failed", c.destructive),
        RunStatus::Cancelled => ("Stopped", c.muted_foreground),
        RunStatus::Skipped => ("Skipped", c.muted_foreground),
        RunStatus::Running | RunStatus::Unknown => ("Ended", c.muted_foreground),
    };
    let at = last.finished_at.map(|at| local_time::ended(at, now).replace("Yesterday", "yesterday"));
    (Some(at.map_or_else(|| how.to_owned(), |at| format!("{how} {at}"))), Some(ink))
}
