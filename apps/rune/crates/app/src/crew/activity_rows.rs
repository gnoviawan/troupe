//! The rows of the Activity feed, by day: who it was, what happened, and the way to the place in a
//! chat or a group that a row is about.

use model::crew::CrewMemberView;
use model::crew_activity::{self as activity, Line, PAST, Row, What};
use model::crew_handoffs::placed;
use model::crew_offers::plain_label;
use model::crew_request_words::answered_on;
use model::crew_requests::ApprovalRequest;
use model::crew_room_words;
use model::crew_rooms::Turn;
use model::crew_works_told::Stand;
use rune::{Color, El, Icon, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use troupe_protocol::ws::{CrewNoteFrom, CrewPlace};
use ui::ButtonVariant;
use ui::type_::sans;

use super::about_tab::AboutTab;
use super::activity_state::turn_of_run;
use super::local_time;
use super::remembered::{Way, way};
use super::routine_app::Fix;
use super::routine_parts::time;
use super::routines::whose::{self, Owner};
use super::schedule::small;
use crate::State;

const FACE: f32 = 24.0;

/// The feed's rows under "Today", "Yesterday" and "Thu 24 Dec".
pub(super) fn list(s: &State, t: &'static Tokens, rows: &[Row], phone: bool) -> El {
    let now = crate::ids::now_ms() as i64;
    let days = activity::days(rows, |at| crate::ids::day_start(at as f64) as i64);
    let days = days.iter().map(|day| {
        let name = match local_time::days_from(day.start, now) {
            0 => "Today".to_owned(),
            -1 => "Yesterday".to_owned(),
            _ => local_time::weekday_date(day.start),
        };
        let heading = text(name.clone())
            .font(sans(if phone { 15.0 } else { 14.0 }, 500.0, 20.0))
            .color(t.colors.foreground)
            .role("heading")
            .pb(4.0);
        let lines = day.lines.iter().enumerate().map(|(n, line)| self::line(s, t, line, n > 0, phone));
        col().key(format!("crew-activity-day-{}", day.start)).role("group").label(name).w_full().child(heading).children(lines)
    });
    col().key("crew-activity-list").role("list").w_full().gap(20.0).children(days)
}

/// Whether a search for `query` finds this row: in what it says, or in a job it is about.
pub(super) fn matches(s: &State, entry: &Row, query: &str) -> bool {
    let name = name(s, entry);
    let (title, (detail, _)) = (entry.what.title(&name), detail(s, entry, &name));
    // One line can stand for several jobs, notes or skills, and it names the first of them.
    let jobs: Vec<String> = match entry.what {
        What::Handed(handed) => handed.turns.iter().map(|turn| crew_room_words::title(turn)).collect(),
        What::Noted(noted) => noted.notes(),
        What::Learned(learned) => learned.names(),
        _ => Vec::new(),
    };
    let texts = [name.as_str(), title.as_str(), detail.as_str()].into_iter().chain(jobs.iter().map(String::as_str));
    activity::matches(query, &texts.collect::<Vec<_>>())
}

/// Where a row leads.
enum Go {
    /// The chat of a teammate, at one of its turns.
    Member(String, Option<String>),
    /// A chat with no teammate behind it.
    Chat(String),
    /// What a teammate does for a group or apart from the user: the group while it exists, else the
    /// chat alone.
    Work(String),
    Routine(String),
    /// A group, at one of its turns.
    Group(String, String),
    /// The card of a job.
    Job(String),
    /// The answer a note or a skill comes from.
    Answer(Way),
    /// What stands now, in a tab of About.
    About(String, AboutTab),
}

impl Go {
    fn of(s: &State, entry: &Row) -> Option<Go> {
        match entry.what {
            What::Waiting(r) | What::Auto(r) | What::Answered(r) | What::Expired(r) if s.crew.only_to_read(&r.session_id) => {
                Some(Go::Work(r.session_id.clone()))
            }
            What::Waiting(r) | What::Auto(r) | What::Answered(r) | What::Expired(r) => match s.crew_approval_member(r) {
                Some(m) => Some(Go::Member(m.id.clone(), r.turn_id.clone())),
                None if r.is_pending() && !r.session_id.is_empty() => Some(Go::Chat(r.session_id.clone())),
                None => None,
            },
            What::Failed(run) | What::Done(run) | What::Stopped(run) | What::Skipped(run) => {
                let owner = Owner::of(s, &run.whose)?;
                if run.chat_id.is_some() {
                    let at = turn_of_run(&run.run_id);
                    return Some(match owner {
                        Owner::Member(m) => Go::Member(m.id.clone(), Some(at)),
                        Owner::Group(group) => Go::Group(group.id.clone(), at),
                    });
                }
                // It never reached the chat; its routine says how its other runs went.
                s.crew_ui.routines.list.get(&run.routine_id).map(|r| Go::Routine(r.id.clone()))
            }
            What::Handed(handed) => Go::hand_off(s, handed.first()),
            What::Capped(capped) => Go::hand_off(s, capped.turn),
            What::NotDone(turn) => Go::hand_off(s, turn),
            What::Job(work, _) => s.way_to_chat(&work.chat_id).map(|_| Go::Job(work.id.clone())),
            What::Noted(noted) => {
                let note = noted.first();
                Some(Go::answer(s, &note.from, &note.member_id, AboutTab::Memory))
            }
            What::Learned(learned) => {
                let change = learned.first();
                Some(Go::answer(s, &change.from, &change.member_id, AboutTab::Abilities))
            }
            What::Moved(moved) => Some(Go::About(moved.member.clone(), AboutTab::Brain)),
            // The chat opens at its end, where the notice of the limit stands.
            What::Limited(limited) => Some(Go::Member(limited.member.clone(), None)),
        }
    }

    /// The answer something came with, while its page exists, else what About says of it.
    fn answer(s: &State, from: &CrewNoteFrom, member: &str, tab: AboutTab) -> Go {
        way(s, from).map_or_else(|| Go::About(member.to_owned(), tab), Go::Answer)
    }

    /// Where a hand-off was made: its group, or the chat of who asked where they asked it.
    fn hand_off(s: &State, turn: &Turn) -> Option<Go> {
        if let Some(id) = &turn.group_id {
            return s.group_named(id).map(|group| Go::Group(group.id.clone(), turn.id.clone()));
        }
        // Neither of the two talked with the user there, so their own chat has nothing of it.
        let apart = match &turn.from_member_id {
            Some(_) => s.asked_apart(turn),
            None => turn.chat_id.as_deref().and_then(|chat| s.apart(chat)),
        };
        if let Some(seat) = apart {
            return Some(Go::Work(seat.chat.to_owned()));
        }
        // A limit was told to the user by the one it names, in a turn of their own.
        let (asker, at) = match &turn.from_member_id {
            Some(asker) => (asker, turn.from_chat_turn_id.as_ref()),
            None => (&turn.member_id, turn.chat_turn_id.as_ref()),
        };
        s.crew.members.iter().find(|m| m.id == *asker).map(|m| Go::Member(m.id.clone(), at.cloned()))
    }

    fn run(&self, s: &mut State) {
        s.leave_activity_by_row();
        match self {
            Go::Member(id, turn) => {
                s.open_member_here(id);
                s.jump_to_turn(turn.clone());
            }
            Go::Chat(id) => s.open_chat_here(id),
            Go::Work(id) => {
                s.open_chat_in_place(id);
            }
            Go::Routine(id) => s.open_routine(id),
            Go::Group(id, turn) => {
                s.open_group_here(id);
                s.jump_to_turn(Some(turn.clone()));
            }
            Go::Job(id) => s.open_job(id),
            Go::Answer(way) => way.go(s),
            Go::About(member, tab) => {
                s.open_about_here(member);
                s.select_about_tab(*tab);
            }
        }
    }
}

/// A row, or equal rows of one hour in one that opens.
fn line(s: &State, t: &'static Tokens, line: &Line, border: bool, phone: bool) -> El {
    let sides = [if border { 0.5 } else { 0.0 }, 0.0, 0.0, 0.0];
    if let [entry] = line.rows() {
        return single(s, t, entry, phone).border_sides(sides, t.colors.border);
    }
    let id = line.id().to_owned();
    let open = s.crew_ui.feeds.activity.open.contains(&id);
    let entry = line.newest();
    let times = format!("{} times", line.rows().len());
    let title = entry.what.title(&name(s, entry));
    let chevron = if open { &i::CHEVRON_DOWN } else { &i::CHEVRON_RIGHT };
    let count = row()
        .gap(4.0)
        .items_center()
        .child(time(t, times.clone(), phone))
        .child(icon(chevron, 14.0).color(t.colors.muted_foreground).a11y_hidden());
    let out = shape(s, t, entry, Some(count), phone)
        .key(format!("crew-activity-times-{id}"))
        .label(format!("{title}, {times}"))
        .expanded(open);
    let out = pressable(out, t).on_press(move |s: &mut State| {
        let lines = &mut s.crew_ui.feeds.activity.open;
        if !lines.remove(&id) {
            lines.insert(id.clone());
        }
    });
    let each = open.then(|| {
        col().w_full().pl(FACE + 12.0).pb(6.0).children(line.rows().iter().map(|entry| part(s, t, entry, phone)))
    });
    col()
        .key(format!("crew-activity-line-{}", line.id()))
        .role("listitem")
        .w_full()
        .border_sides(sides, t.colors.border)
        .child(out)
        .children(each)
}

fn single(s: &State, t: &'static Tokens, entry: &Row, phone: bool) -> El {
    opens(s, t, entry, shape(s, t, entry, None, phone))
}

/// `entry` in one line, where there are no days to say when.
pub(super) fn brief(s: &State, t: &'static Tokens, entry: &Row, phone: bool) -> El {
    let ended = local_time::ended(entry.at, crate::ids::now_ms() as i64);
    let line = row()
        .w_full()
        .min_h(if phone { 52.0 } else { 40.0 })
        .py(6.0)
        .gap(12.0)
        .items_center()
        .child(face(s, t, entry))
        .child(second(entry.what.title(&name(s, entry)), t.colors.foreground, phone).grow(1.0).min_w(0.0))
        .child(time(t, ended, phone).shrink_by(0.0));
    opens(s, t, entry, line)
}

/// One of the rows an opened line stands for: they read the same, so it says what each one did.
fn part(s: &State, t: &'static Tokens, entry: &Row, phone: bool) -> El {
    let name = name(s, entry);
    let (detail, bad) = detail(s, entry, &name);
    let words = if detail.is_empty() { entry.what.title(&name) } else { detail };
    let c = &t.colors;
    let line = row()
        .w_full()
        .min_h(if phone { 44.0 } else { 28.0 })
        .py(4.0)
        .gap(8.0)
        .items_center()
        .child(second(words, if bad { c.destructive } else { c.muted_foreground }, phone).grow(1.0).min_w(0.0))
        .child(clock(t, entry, phone));
    opens(s, t, entry, line)
}

/// What the keys of a row end with. A job that failed has a row for that beside the one for being
/// handed out, and both are about the same turn.
fn key(entry: &Row) -> String {
    match entry.what {
        What::NotDone(turn) => format!("{}-failed", turn.id),
        // The chat that began with another AI can be the one that stands at its limit.
        What::Limited(limited) => format!("{}-limit", limited.chat),
        _ => entry.id().to_owned(),
    }
}

/// `line` as the list item of `entry`. All of it opens the place it is about, if there is one.
fn opens(s: &State, t: &'static Tokens, entry: &Row, line: El) -> El {
    let title = entry.what.title(&name(s, entry));
    let out = col().key(format!("crew-activity-{}", key(entry))).role("listitem").w_full();
    let Some(go) = Go::of(s, entry) else { return out.label(title).child(line) };
    let line = line.key(format!("crew-activity-open-{}", key(entry))).label(format!("Open: {title}"));
    out.child(pressable(line, t).on_press(move |s: &mut State| go.run(s)))
}

fn pressable(line: El, t: &Tokens) -> El {
    line.role("button").focusable(true).focus_ring(2.0, -2.0, t.colors.focus_ring).hover(t.colors.row_hover)
}

/// The face, what happened, and the time at the right with the row's button left of it. A phone
/// and a narrow pane have the button under the words, as the Schedule has. `count` is how many rows this one stands for.
fn shape(s: &State, t: &'static Tokens, entry: &Row, count: Option<El>, phone: bool) -> El {
    let c = &t.colors;
    let name = name(s, entry);
    let title = entry.what.title(&name);
    let (detail, bad) = detail(s, entry, &name);
    let button = button(s, t, entry, &title, phone);
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(
            text(title)
                .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0))
                .color(c.foreground)
                .wrap()
                .max_lines(2),
        )
        .children((!detail.is_empty()).then(|| {
            let ink = if bad { c.destructive } else { c.muted_foreground };
            second(detail, ink, phone).key(format!("crew-activity-detail-{}", key(entry)))
        }));
    let out = row().w_full().py(10.0).gap(12.0).items_start().child(face(s, t, entry));
    if super::page::is_tight(s, phone) {
        let button = button.map(|button| row().w_full().pt(4.0).child(button));
        return out.child(words.children(count).children(button)).child(clock(t, entry, phone).pt(2.0));
    }
    let end = row().gap(8.0).items_center().self_center().children(count).children(button).child(clock(t, entry, false));
    out.child(words).child(end)
}

fn second(words: String, ink: Color, phone: bool) -> El {
    let (size, height) = if phone { (15.0, 20.0) } else { (12.0, 16.0) };
    text(words).font(sans(size, 400.0, height)).color(ink).wrap().max_lines(2)
}

/// The time of day, in a column of its own at the right edge.
fn clock(t: &Tokens, entry: &Row, phone: bool) -> El {
    col().w(48.0).min_w(48.0).items_end().child(time(t, local_time::clock(entry.at), phone))
}

/// What a row can put right or answer, beside the place it opens.
fn button(s: &State, t: &'static Tokens, entry: &Row, title: &str, phone: bool) -> Option<El> {
    let build = |label: &str| {
        small(t, label, ButtonVariant::Secondary, phone)
            .label(format!("{label}: {title}"))
            .key(format!("crew-activity-do-{}", key(entry)))
    };
    match entry.what {
        What::Waiting(_) | What::Job(_, Stand::NeedsYou) => {
            let go = Go::of(s, entry)?;
            Some(build("Look").on_press(move |s: &mut State| go.run(s)))
        }
        What::Failed(run) => {
            Owner::of(s, &run.whose)?;
            let fix = Fix::of(s, run)?;
            Some(build(&fix.words(s)).on_press(move |s: &mut State| {
                s.leave_activity_by_row();
                fix.run(s);
            }))
        }
        _ => None,
    }
}

/// Who it was, with what it was at the corner. Someone who left has no face any more.
fn face(s: &State, t: &'static Tokens, entry: &Row) -> El {
    let c = &t.colors;
    let (glyph, ink) = glyph(t, entry);
    let Some(owner) = owner(s, entry) else {
        return row()
            .size(FACE, FACE)
            .min_w(FACE)
            .center()
            .radius(FACE / 2.0)
            .fill(c.muted)
            .child(icon(glyph, 12.0).color(ink).a11y_hidden());
    };
    let kind = row()
        .size(16.0, 16.0)
        .center()
        .radius(8.0)
        .fill(c.background)
        .a11y_hidden()
        .child(icon(glyph, 12.0).color(ink));
    // A group's second face stands in that corner, and the one over it is free.
    let kind = match owner {
        Owner::Member(_) => kind.pin(None, None, Some(-5.0), Some(-4.0)),
        Owner::Group(_) => kind.pin(None, Some(-6.0), Some(-6.0), None),
    };
    row()
        .size(FACE, FACE)
        .min_w(FACE)
        .child(owner.face(s, FACE, c.background))
        .child(kind)
}

fn glyph(t: &Tokens, entry: &Row) -> (&'static Icon, Color) {
    let c = &t.colors;
    match entry.what {
        What::Waiting(_) | What::Job(_, Stand::NeedsYou) => (&i::HAND, c.warning),
        What::Auto(_) => (&i::SEND, c.muted_foreground),
        What::Answered(r) if r.allowed() => (&i::CIRCLE_CHECK, c.muted_foreground),
        What::Answered(_) => (&i::CIRCLE_MINUS, c.muted_foreground),
        What::Expired(_) | What::Skipped(_) => (&i::CLOCK, c.muted_foreground),
        What::Stopped(_) | What::Job(_, Stand::Left) => (&i::CIRCLE_MINUS, c.muted_foreground),
        What::Failed(_) | What::NotDone(_) | What::Limited(_) => (&i::XCIRCLE, c.destructive),
        What::Done(_) | What::Job(_, Stand::Done) => (&i::CIRCLE_CHECK, c.muted_foreground),
        What::Job(..) => (&i::LIST_CHECKS, c.muted_foreground),
        What::Handed(_) | What::Capped(_) => (&i::ARROW_RIGHT_LEFT, c.muted_foreground),
        What::Noted(_) => (&i::BRAIN, c.muted_foreground),
        What::Learned(_) => (&i::SPARKLES, c.muted_foreground),
        What::Moved(_) => (&i::REFRESH_CW, c.muted_foreground),
    }
}

/// The teammate a row is about, or the group whose routine ran, while they are there.
fn owner<'a>(s: &'a State, entry: &Row) -> Option<Owner<'a>> {
    match entry.what {
        What::Failed(run) | What::Done(run) | What::Stopped(run) | What::Skipped(run) => Owner::of(s, &run.whose),
        _ => who(s, entry).map(Owner::Member),
    }
}

/// The teammate of a row that is no routine's run.
fn who<'a>(s: &'a State, entry: &Row) -> Option<&'a CrewMemberView> {
    let named = |id: &str| s.crew.members.iter().find(|m| m.id == id);
    match entry.what {
        What::Waiting(r) | What::Auto(r) | What::Answered(r) | What::Expired(r) => s.crew_approval_member(r),
        What::Failed(run) | What::Done(run) | What::Stopped(run) | What::Skipped(run) => run.whose.member().and_then(named),
        What::Handed(handed) => handed.first().from_member_id.as_deref().and_then(named),
        What::Capped(capped) => named(&capped.turn.member_id),
        What::NotDone(turn) => named(&turn.member_id),
        What::Job(work, _) => named(&work.member_id),
        What::Noted(noted) => named(&noted.first().member_id),
        What::Learned(learned) => named(&learned.first().member_id),
        What::Moved(moved) => named(&moved.member),
        What::Limited(limited) => named(&limited.member),
    }
}

fn name(s: &State, entry: &Row) -> String {
    match entry.what {
        // A turn has the names of its own time, and its title says them.
        What::Handed(handed) => handed.first().from_member_name.clone().unwrap_or_default(),
        What::Capped(capped) => capped.turn.member_name.clone(),
        What::NotDone(turn) => turn.member_name.clone(),
        // Requests and runs outlive the member who had them, and a group's its group.
        What::Failed(run) | What::Done(run) | What::Stopped(run) | What::Skipped(run)
            if run.whose.group().is_some() && owner(s, entry).is_none() =>
        {
            "A past group".to_owned()
        }
        _ => owner(s, entry).map_or_else(|| PAST.to_owned(), |owner| owner.name().to_owned()),
    }
}

/// The row's second line, and whether it tells of something that went wrong.
fn detail(s: &State, entry: &Row, name: &str) -> (String, bool) {
    let approvals = &s.crew_ui.approvals;
    match entry.what {
        What::Waiting(r) => (r.source().or_else(|| job(s, r)).unwrap_or_default(), false),
        What::Auto(r) => {
            let rule = approvals.rule_behind(r).filter(|rule| !rule.label.is_empty());
            (rule.map_or_else(|| "Without asking".to_owned(), |rule| format!("Under your rule “{}”", plain_label(&rule.label))), false)
        }
        What::Answered(r) => {
            if let Some(why) = approvals.failure(r, name) {
                return (why, true);
            }
            let own = Some(s.crew_own_device());
            let device = r.answer.as_ref().and_then(|a| answered_on(a.device_id.as_deref(), a.device_name.as_deref(), own));
            let from = device.map(|device| format!("from {device}"));
            (r.source().into_iter().chain(from).collect::<Vec<_>>().join(" · "), false)
        }
        What::Expired(r) => (r.source().unwrap_or_default(), false),
        What::Failed(run) | What::Stopped(run) | What::Skipped(run) => {
            let name = owner(s, entry).map_or(name, |owner| whose::named_in(s, owner, run));
            (run.line(name, local_time::clock), false)
        }
        // A group that keeps to itself does not say here what came of it. That it went well is said above.
        What::Done(run) if run.whose.group().is_some() && run.summary.is_none() && !run.late() => (String::new(), false),
        What::Done(run) => (run.with_items(run.result(name, local_time::clock)), false),
        What::Handed(handed) => (handed.about(), false),
        What::Capped(_) => (String::new(), false),
        What::NotDone(turn) => {
            let group = turn.group_id.as_deref().and_then(|id| s.group_named(id));
            let why = s.failure_words(turn);
            (placed(group.map(|group| group.name.as_str()), why.trim_end_matches('.')), false)
        }
        What::Job(work, _) => {
            (s.job_now(work).map(|job| placed(job.group.map(|group| group.name.as_str()), &job.line(s))).unwrap_or_default(), false)
        }
        What::Noted(noted) => (there(s, &noted.first().from, noted.about()), false),
        What::Learned(learned) => (there(s, &learned.first().from, learned.about()), false),
        What::Moved(moved) => (moved.about(name), false),
        What::Limited(limited) => (limited.on.clone(), false),
    }
}

/// "Shop team · Taken back": the group something was learned in, in front of the rest.
fn there(s: &State, from: &CrewNoteFrom, about: Vec<String>) -> String {
    let group = from.place.as_ref().and_then(CrewPlace::group).and_then(|id| s.group_named(id));
    group.map(|group| group.name.clone()).into_iter().chain(about).collect::<Vec<_>>().join(" · ")
}

fn job(s: &State, r: &ApprovalRequest) -> Option<String> {
    s.crew_approval_member(r).map(|m| m.job.clone()).filter(|job| !job.is_empty())
}
