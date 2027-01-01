//! Today's second column (mockup 11): what runs next, each routine once and the jobs that go on by
//! themselves, and what finished today by its name, hand-offs too. A host without routines keeps the
//! quiet lines.

use model::crew::{CrewMemberView, CrewPage};
use model::crew_activity::Filter;
use model::crew_handoffs::finished;
use model::crew_requests::Heard;
use model::crew_routines::{Status, done_since};
use model::crew_works::{self, count};
use model::crew_works_told::{Stand, began_in_run, has_turn, ms, result};
use rune::{El, col, row, text};
use theme::Tokens;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::handoffs::{HandOffsUi, Of};
use super::local_time;
use super::routine_parts::{NOT_READ, hand_offs_failed, read_failed, row_words, runs_failed, time};
use super::routines::whose::{self, Owner};
use super::routines::{Runs, RunsOf};
use crate::State;

const COMING_UP: usize = 3;
const DONE: usize = 4;

/// The room every time takes at the end of a row, so the rows of all blocks end alike.
const TIME: f32 = 48.0;

/// Beside the page's own column where there is room, under it where there is not.
pub(super) fn columns(s: &State, t: &'static Tokens, phone: bool) -> El {
    let skipped = super::today_skipped::block(s, t, phone);
    // "Nothing yet" under what the pause skipped says nothing.
    let done = skipped.is_none() || !done_known(s) || !done_rows(s, crate::ids::now_ms()).is_empty();
    col()
        .key("crew-today-routines")
        .gap(if phone { 24.0 } else { 22.0 })
        .child(coming_up(s, t, phone))
        .children(skipped)
        .children(done.then(|| done_today(s, t, phone)))
        .children(super::done_alone_view::section(s, t, phone))
        .children(super::projects::today(s, t, phone))
        // A phone shows this last on the page (`today`).
        .children((!phone).then(|| super::today_ideas::looking_around(s, t, false)).flatten())
}

fn member<'a>(s: &'a State, id: &str) -> Option<&'a CrewMemberView> {
    s.crew.members.iter().find(|m| m.id == id)
}

pub(super) fn section(t: &Tokens, key: &str, title: &str, count: usize, phone: bool) -> El {
    let mut head = row().w_full().gap(8.0).items_center().pb(6.0).child(
        text(title.to_owned())
            .font(sans(if phone { 15.0 } else { 14.0 }, 500.0, 20.0))
            .color(t.colors.foreground)
            .role("heading"),
    );
    if count > 0 {
        head = head.child(time(t, count.to_string(), phone));
    }
    col().key(key.to_owned()).w_full().child(head)
}

pub(super) fn quiet(t: &Tokens, words: &str, phone: bool) -> El {
    text(words.to_owned())
        .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 20.0))
        .color(t.colors.muted_foreground)
        .wrap()
}

/// A ghost button under a block, its words in line with the rows.
pub(super) fn button(t: &'static Tokens, key: &str, words: &str, phone: bool) -> El {
    let button = Button::new(words)
        .variant(ButtonVariant::Ghost)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
        .rest_ink(t.colors.muted_foreground)
        .build(t)
        .key(key.to_owned());
    if ui::pointer::coarse() { button.min_h(44.0) } else { button }
}

pub(super) fn under(button: El, phone: bool) -> El {
    row().w_full().pt(2.0).ml(if phone { -16.0 } else { -8.0 }).child(button)
}

/// What a row of the blocks says: a line of up to two rows, a muted word under it, and a time.
pub(super) struct Line {
    pub words: String,
    pub under: Option<String>,
    pub at: String,
}

pub(super) fn line<'a>(s: &State, t: &'static Tokens, key: String, whose: impl Into<Owner<'a>>, said: Line, phone: bool) -> El {
    let owner: Owner = whose.into();
    let c = &t.colors;
    let Line { words, under, at } = said;
    let more = under.as_ref().map(|under| format!(", {under}")).unwrap_or_default();
    let label = format!("{}: {words}{more}, {at}", owner.name());
    let words = row_words(words, phone).color(c.secondary_foreground).wrap().max_lines(2);
    let under = under.map(|under| row_words(under, phone).color(c.muted_foreground).single_line());
    row()
        .key(key)
        .role("button")
        .label(label)
        .w_full()
        .min_h(if phone { 44.0 } else { 36.0 })
        .py(4.0)
        .gap(10.0)
        .items_center()
        .radius(8.0)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .hover(c.row_hover)
        .child(owner.face(s, if phone { 24.0 } else { 20.0 }, c.background))
        .child(col().key("words").grow(1.0).min_w(0.0).child(words).children(under))
        .child(row().w(TIME).shrink_by(0.0).justify_end().child(time(t, at, phone)))
}

fn coming_up(s: &State, t: &'static Tokens, phone: bool) -> El {
    let ui = &s.crew_ui.routines;
    let out = section(t, "crew-today-coming-up", "Coming up", 0, phone).children(coming_up_rows(s, t, phone));
    if ui.list.status != Status::Ready {
        return out;
    }
    let some = !ui.list.all().is_empty();
    let to = model::crew_intro::today_target(&s.crew).map(|m| m.id.clone()).filter(|_| !s.routines_locked());
    let more = match to {
        _ if some => Some(button(t, "crew-today-all-routines", "All routines", phone).on_press(|s: &mut State| {
            s.crew_ui.feeds.all_routines = true;
            s.open_crew_page(CrewPage::Schedule);
        })),
        Some(to) => {
            Some(button(t, "crew-today-add-routine", "Add a routine", phone).on_press(move |s: &mut State| s.new_routine(&to)))
        }
        None => None,
    };
    out.children(more.map(|more| under(more, phone)))
}

/// The jobs that go on by themselves later, with when.
fn later(s: &State, t: &'static Tokens, now: i64, phone: bool) -> Vec<(i64, El)> {
    let row = |job: super::works_today::Job<'_>| {
        let Stand::Later(at) = job.stand else { return None };
        let id = job.work.id.clone();
        let under: Vec<String> = local_time::slot_day(at, now).into_iter().chain(count(job.work)).collect();
        let said = Line {
            words: job.work.goal.trim().to_owned(),
            under: (!under.is_empty()).then(|| under.join(" · ")),
            at: local_time::clock(at),
        };
        let row = line(s, t, format!("crew-today-later-{id}"), job.member, said, phone);
        Some((at, row.on_press(move |s: &mut State| s.open_job(&id))))
    };
    s.jobs().filter_map(row).collect()
}

/// What runs next, or one line on why there is nothing. Today and Crew's page in Code show these.
pub(super) fn coming_up_rows(s: &State, t: &'static Tokens, phone: bool) -> Vec<El> {
    let now = crate::ids::now_ms() as i64;
    let later = later(s, t, now, phone);
    let unread = match &s.crew_ui.routines.list.status {
        Status::Loading => Some(quiet(t, "Loading the routines…", phone).key("crew-today-routines-loading")),
        Status::Error(_) => {
            let words = "Could not read the routines.";
            Some(read_failed(t, "crew-today-routines-failed", words, phone, State::retry_routines))
        }
        // A computer too old for routines has none.
        Status::Ready | Status::Unsupported => None,
    };
    if let Some(unread) = unread {
        return later.into_iter().map(|(_, row)| row).chain([unread]).collect();
    }
    let mut rows: Vec<(i64, El)> = s
        .crew_ui
        .routines
        .list
        .coming_up(now, COMING_UP, |routine, at| whose::held(s, routine, at))
        .into_iter()
        .filter_map(|(at, routine)| {
            let owner = Owner::of(s, &routine.whose)?;
            let id = routine.id.clone();
            let key = format!("crew-today-slot-{id}-{at}");
            let said = Line {
                words: routine.name.clone(),
                under: local_time::slot_day(at, now),
                at: local_time::clock(at),
            };
            let row = line(s, t, key, owner, said, phone);
            Some((at, row.on_press(move |s: &mut State| s.open_routine(&id))))
        })
        .chain(later)
        .collect();
    rows.sort_by_key(|(at, _)| *at);
    if rows.is_empty() {
        let paused = !s.crew_ui.routines.list.coming_up(now, 1, |routine, _| Owner::of(s, &routine.whose).is_none()).is_empty();
        let crew = u64::try_from(now).is_ok_and(|now| s.crew.paused_at(now));
        let words = match (paused, crew) {
            (false, _) => "Nothing scheduled yet.",
            (true, true) => "Nothing runs while your crew is paused.",
            (true, false) if unanswered(s) => "Nobody answers for the routines coming up.",
            (true, false) => "Everyone with a routine coming up is paused.",
        };
        return vec![quiet(t, words, phone)];
    }
    rows.into_iter().take(COMING_UP).map(|(_, row)| row).collect()
}

/// Whether every routine that is on stops because nobody answers in its group.
fn unanswered(s: &State) -> bool {
    let mut on = s.crew_ui.routines.list.all().iter().filter(|r| r.enabled && !r.proposed).peekable();
    on.peek().is_some() && on.all(|routine| whose::nobody(s, routine))
}

/// A line of Done today: one thing, however often it was done.
struct Done<'a> {
    at: i64,
    id: &'a str,
    /// Who did it, or the group whose routine it was.
    owner: Owner<'a>,
    words: String,
    /// The group it was done in. Else a press opens the member's chat.
    group: Option<&'a str>,
    /// The run of a group's routine: a press opens its answer.
    run: Option<&'a str>,
    times: usize,
    /// The job it is, or the one its answer offers to go on with. A press opens that card.
    job: Option<&'a str>,
    /// How far that job came.
    far: Option<String>,
}

/// What was done since midnight, newest first. The same thing done again by the same teammate
/// adds to its line. A job is one line at its end. The run or the request it began in, and what its
/// rounds handed on, say nothing beside it, and nothing while it still goes on.
fn done_rows(s: &State, now: f64) -> Vec<Done<'_>> {
    let midnight = crate::ids::day_start(now) as i64;
    let runs = s.crew_ui.routines.runs(&RunsOf::Today).map_or(&[][..], |runs| runs.rows.as_slice());
    let jobs: Vec<_> = s.jobs().collect();
    // Work of a member who left has no row here, so it does not count or fill the list.
    let ran = done_since(runs, midnight).into_iter().filter_map(|run| {
        let job = jobs.iter().find(|job| began_in_run(job.work, &run.run_id));
        if job.is_some_and(|job| job.speaks_for_its_rounds()) {
            return None;
        }
        let offer = job.map(|job| job.work).filter(|work| !crew_works::is_over(work));
        let owner = Owner::of(s, &run.whose)?;
        let group = owner.group().map(|group| group.id.as_str());
        let words = match run.routine_name.trim() {
            "" => "A routine".to_owned(),
            name => name.to_owned(),
        };
        let far = offer.map(|work| count(work).map_or_else(|| "Not done yet".to_owned(), |count| format!("{count} so far")));
        Some(Done { at: run.at(), id: &run.run_id, owner, words, group, run: group.map(|_| run.run_id.as_str()), times: 1, job: offer.map(|work| work.id.as_str()), far })
    });
    // What a routine's run handed off is part of that run's own line.
    let ran_turn = |turn: &str| turn.strip_prefix("routine-").is_some_and(|id| runs.iter().any(|run| run.run_id == id));
    let of_job = |turn: &str| jobs.iter().any(|job| job.speaks_for_its_rounds() && has_turn(job.work, turn));
    let listed = |turn: &str| ran_turn(turn) || of_job(turn);
    let handed = finished(s.crew_ui.hand_offs.rows(&Of::Everyone), midnight, listed).into_iter().filter_map(|done| {
        let owner = Owner::Member(member(s, done.member())?);
        let group = done.group_id().filter(|id| s.group_named(id).is_some());
        Some(Done { at: done.at, id: done.id(), owner, words: done.title(), group, run: None, times: 1, job: None, far: None })
    });
    let ended = jobs.iter().filter(|job| job.stand == Stand::Done).filter_map(|job| {
        let at = job.work.ended_at.map(ms).filter(|at| *at >= midnight)?;
        let (words, far) = (job.work.goal.trim().to_owned(), result(job.work));
        let id = job.work.id.as_str();
        Some(Done { at, id, owner: Owner::Member(job.member), words, group: job.group.map(|group| group.id.as_str()), run: None, times: 1, job: Some(id), far })
    });
    let mut all: Vec<Done<'_>> = ran.chain(handed).chain(ended).collect();
    all.sort_by_key(|done| std::cmp::Reverse(done.at));
    let mut rows: Vec<Done<'_>> = Vec::new();
    for done in all {
        let same = |row: &Done<'_>| {
            let once = row.job.is_some() || done.job.is_some();
            !once && row.owner.is(done.owner) && row.words == done.words && row.group == done.group
        };
        match rows.iter().position(same) {
            Some(at) => rows[at].times += 1,
            None => rows.push(done),
        }
    }
    rows
}

/// Whether the runs, the hand-offs and the jobs of today are read, as `ran`, `handed` and `jobs` see
/// them.
fn done_read(s: &State, ran: impl Fn(&Runs) -> bool, handed: impl Fn(&HandOffsUi) -> bool, jobs: impl Fn(Heard) -> bool) -> bool {
    let routines = &s.crew_ui.routines;
    let ran = routines.list.status == Status::Unsupported
        || routines.list.status == Status::Ready && routines.runs(&RunsOf::Today).is_some_and(ran);
    // One teammate alone has nobody to hand work to, and is not asked about.
    ran && (!s.crew_hands_off() || handed(&s.crew_ui.hand_offs)) && jobs(s.crew_ui.works.heard)
}

/// How many things were done today. None until all lists are read: a part of them is no number.
/// After a lost link the rows stay, and their number with them.
pub(super) fn done_count(s: &State) -> Option<usize> {
    let read = done_read(s, Runs::counted, |list| list.counted(&Of::Everyone), |heard| heard >= Heard::Old);
    read.then(|| done_rows(s, crate::ids::now_ms()).iter().map(|done| done.times).sum())
}

/// Whether "nothing" can be said of today: all lists were read over the link that is live now.
fn done_known(s: &State) -> bool {
    super::today::link_live(s) && done_read(s, Runs::known, |list| list.known(&Of::Everyone), Heard::known)
}

fn done_today(s: &State, t: &'static Tokens, phone: bool) -> El {
    let done = done_rows(s, crate::ids::now_ms());
    let mut out = section(t, "crew-today-done", "Done today", done_count(s).unwrap_or(0), phone);
    let routines = &s.crew_ui.routines;
    let runs = routines.runs(&RunsOf::Today);
    let read = runs.is_some_and(|runs| runs.loaded);
    let refused = runs.is_some_and(|runs| runs.failed);
    // The runs are asked for once the routines are read.
    let never_asked = !read && matches!(routines.list.status, Status::Error(_));
    let runs_missing = refused || never_asked;
    let handed_missing = s.crew_ui.hand_offs.failed(&Of::Everyone);
    if never_asked {
        out = out.child(read_failed(t, "crew-today-done-failed", NOT_READ, phone, State::retry_routines));
    } else if refused {
        out = out.child(runs_failed(t, "crew-today-done-failed", RunsOf::Today, phone));
    }
    if handed_missing {
        out = out.child(hand_offs_failed(t, "crew-today-done-hand-offs-failed", phone));
    }
    if done.is_empty() && !runs_missing && !handed_missing {
        let runs_to_come = !read && routines.list.status != Status::Unsupported;
        if runs_to_come || s.crew_ui.hand_offs.waiting(&Of::Everyone) {
            return out.child(quiet(t, "Loading what your crew did…", phone).key("crew-today-done-loading"));
        }
        if !done_known(s) {
            return out.child(quiet(t, "Checking what your crew did…", phone).key("crew-today-done-checking"));
        }
        return out.child(quiet(t, "Nothing yet. What your crew finishes shows up here.", phone));
    }
    for row in done.iter().take(DONE) {
        let key = format!("crew-today-done-{}", row.id);
        // The same work in a group and in the member's own chat is two lines: one says which group.
        let twin = done.iter().any(|other| other.id != row.id && other.owner.is(row.owner) && other.words == row.words);
        let place = row.group.filter(|_| twin && row.run.is_none()).and_then(|id| s.group_named(id)).map(|group| group.name.clone());
        let times = (row.times > 1).then(|| format!("{} times", row.times));
        let under: Vec<String> = place.into_iter().chain(row.far.clone()).chain(times).collect();
        let said = Line {
            words: row.words.clone(),
            under: (!under.is_empty()).then(|| under.join(" · ")),
            at: local_time::clock(row.at),
        };
        let line = line(s, t, key, row.owner, said, phone);
        let run = row.run.map(str::to_owned);
        out = out.child(match (row.job.map(str::to_owned), row.group.map(str::to_owned), row.owner) {
            (Some(id), ..) => line.on_press(move |s: &mut State| s.open_job(&id)),
            (None, Some(id), _) => line.on_press(move |s: &mut State| match &run {
                Some(run) => s.open_group_at_run(&id, run),
                None => s.open_group_here(&id),
            }),
            (None, None, Owner::Member(member)) => {
                let id = member.id.clone();
                line.on_press(move |s: &mut State| s.open_crew_member(&id))
            }
            (None, None, Owner::Group(_)) => line,
        });
    }
    let more = (done.len() > DONE).then(|| {
        button(t, "crew-today-done-more", "Show all", phone).on_press(|s: &mut State| {
            s.crew_ui.feeds.filter = Filter::All;
            s.crew_ui.feeds.member = None;
            s.open_crew_page(CrewPage::Activity);
        })
    });
    out.children(more.map(|more| under(more, phone)))
}
