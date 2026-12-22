//! The Activity feed (mockup 36): what the crew asked, sent, finished and failed at in the last
//! seven days, from the approval ledger and the routine runs.

use model::crew::CrewMemberView;
use model::crew_activity::{self as activity, Filter, Row, What};
use model::crew_requests::ApprovalRequest;
use model::crew_routines::{RoutineRun, Status, runs_cut};
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::settings::empty_state;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::about_state::AboutTab;
use super::local_time;
use super::routine_parts::{choices, picker, runs_failed, time, try_again};
use super::routines::RunsOf;
use super::schedule::{frame, last_runs, quiet};
use crate::State;

/// Overlay key of the member menu.
const WHOSE: &str = "crew-activity-whose";
const EVERYONE: &str = "Everyone";

pub(super) fn page(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> El {
    let routines = &s.crew_ui.routines;
    let approvals = &s.crew_ui.approvals;
    let read = routines.runs(&RunsOf::Week);
    let runs: &[RoutineRun] = read.map_or(&[][..], |runs| runs.rows.as_slice());
    let no_routines = routines.list.status == Status::Unsupported;
    if no_routines && approvals.unsupported {
        let empty = empty_state(
            t,
            "crew-activity-unsupported",
            "History",
            "Activity needs a newer Troupe server",
            "Update the server this client connects to, then try again.",
            Some(try_again(t)),
        );
        return frame(t, "crew-activity", "Activity", None, vec![empty], phone, 16.0);
    }
    // A member who left since takes their filter with them.
    let whose = s.crew_ui.feeds.member.as_deref().filter(|id| s.crew.members.iter().any(|m| m.id == *id));
    let requests: &[ApprovalRequest] = if approvals.unsupported { &[][..] } else { approvals.requests.as_slice() };
    let owner = |r: &ApprovalRequest| s.crew_approval_member(r).map(|m| m.id.as_str());
    let now = crate::ids::now_ms() as i64;
    let rows = activity::feed(requests, runs, now, whose, owner);
    let cut = runs_cut(runs, now - activity::KEEP_MS);
    let asked_cut = activity::requests_cut(requests, now);
    // Without the ledger nothing can wait or be sent, so those segments would always be empty.
    let filters: Vec<Filter> = Filter::ALL
        .into_iter()
        .filter(|f| !approvals.unsupported || matches!(f, Filter::All | Filter::Failed))
        .collect();
    let filter = Some(s.crew_ui.feeds.filter).filter(|f| filters.contains(f)).unwrap_or_default();
    let shown = activity::shown(&rows, filter);
    let mut body = vec![filter_row(s, t, &rows, &filters, filter, cut, whose, phone, layer)];
    if read.is_some_and(|runs| runs.failed) {
        body.push(runs_failed(t, "crew-activity-runs-failed", RunsOf::Week, phone));
    } else if let Status::Error(_) = routines.list.status {
        body.push(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(quiet(t, "crew-activity-error", "Could not read the routines.", phone))
                .child(try_again(t)),
        );
    }
    let waiting_for_runs = matches!(routines.list.status, Status::Loading)
        || (routines.list.status == Status::Ready && read.is_none_or(|runs| !runs.loaded && !runs.failed));
    let waiting = waiting_for_runs || (!approvals.loaded && !approvals.unsupported);
    if shown.is_empty() {
        let words = match filter {
            _ if waiting => "Loading what your crew did…",
            Filter::All if cut || asked_cut => "Nothing to show from the latest runs and requests.",
            Filter::All => "Nothing in the last 7 days. What your crew does shows up here.",
            Filter::NeedsYou => "Nothing needs you right now.",
            Filter::Sent if asked_cut => "Nothing went out under a rule in the latest requests.",
            Filter::Sent => "Nothing went out under a rule in the last 7 days.",
            Filter::Failed if cut => "Nothing failed in the latest routine runs.",
            Filter::Failed => "Nothing failed in the last 7 days.",
        };
        body.push(quiet(t, "crew-activity-empty", words, phone));
    } else {
        let list = shown.iter().enumerate().map(|(n, entry)| feed_row(s, t, entry, n > 0, phone));
        body.push(col().key("crew-activity-list").role("list").w_full().children(list));
    }
    // The host lists only so many of each, so a busy crew's week is cut.
    if cut && matches!(filter, Filter::All | Filter::Failed) {
        body.push(quiet(t, "crew-activity-cut", &last_runs(), phone));
    }
    if asked_cut && matches!(filter, Filter::All | Filter::Sent) {
        let words = format!("Shows the last {} requests, counting those from Code chats.", activity::RESOLVED_LISTED);
        body.push(quiet(t, "crew-activity-requests-cut", &words, phone));
    }
    frame(t, "crew-activity", "Activity", None, body, phone, 16.0)
}

#[allow(clippy::too_many_arguments)]
fn filter_row(
    s: &State,
    t: &'static Tokens,
    rows: &[Row],
    filters: &[Filter],
    filter: Filter,
    cut: bool,
    whose: Option<&str>,
    phone: bool,
    layer: &mut Vec<El>,
) -> El {
    let labels: Vec<String> = filters
        .iter()
        .map(|f| match activity::count(rows, *f) {
            // Failures may be missing from a cut list.
            n if n > 0 && cut && *f == Filter::Failed => format!("{} {n}+", f.label()),
            n if n > 0 && matches!(f, Filter::NeedsYou | Filter::Failed) => format!("{} {n}", f.label()),
            _ => f.label().to_owned(),
        })
        .collect();
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    let active = filters.iter().position(|f| *f == filter).unwrap_or(0);
    let picks = filters.to_vec();
    let segments = ui::Segmented::new("Show", &labels, active).build(
        t,
        "crew-activity-filter",
        false,
        move |s: &mut State, n| s.crew_ui.feeds.filter = picks[n],
    );
    let out = row().key("crew-activity-filters").w_full().gap(8.0).items_center().flex_wrap().child(segments);
    if s.crew.members.len() < 2 {
        return out;
    }
    let key = "crew-activity-member";
    let ids: Vec<String> = s.crew.members.iter().map(|m| m.id.clone()).collect();
    let mut names = vec![EVERYONE];
    names.extend(s.crew.members.iter().map(|m| m.name.as_str()));
    let picked = whose.and_then(|id| ids.iter().position(|x| x == id)).map_or(0, |n| n + 1);
    let value = names[picked];
    choices(s, t, WHOSE, key, "Whose activity", &names, Some(picked), layer, move |s, n| {
        s.crew_ui.feeds.member = n.checked_sub(1).map(|n| ids[n].clone());
    });
    let select = picker(t, key, "Whose activity", value, s.overlays.is_open(WHOSE), false, phone)
        .on_press(|s: &mut State| s.overlays.open(WHOSE));
    if phone { out.child(select) } else { out.child(el().grow(1.0).h(1.0).a11y_hidden()).child(select) }
}

/// What a row's button does.
enum Go {
    /// The chat of a member, or one with no member behind it.
    Member(String),
    Chat(String),
    /// The apps a member can use, to sign in again.
    Apps(String),
    Routine(String),
}

impl Go {
    fn run(&self, s: &mut State) {
        match self {
            Go::Member(id) => s.open_crew_member(id),
            Go::Chat(id) => s.open_crew_chat(id),
            Go::Apps(id) => {
                s.open_crew_member(id);
                s.open_crew_about(id);
                s.select_about_tab(AboutTab::Abilities);
            }
            Go::Routine(id) => s.open_routine(id),
        }
    }
}

fn feed_row(s: &State, t: &'static Tokens, entry: &Row, line: bool, phone: bool) -> El {
    let c = &t.colors;
    let now = crate::ids::now_ms() as i64;
    let when = local_time::ended(entry.at, now);
    let (id, glyph, ink) = match entry.what {
        What::Waiting(r) => (&r.request_id, &i::HAND, c.warning),
        What::Auto(r) => (&r.request_id, &i::SEND, c.muted_foreground),
        What::Answered(r) if r.allowed() => (&r.request_id, &i::CIRCLE_CHECK, c.muted_foreground),
        What::Answered(r) => (&r.request_id, &i::CIRCLE_MINUS, c.muted_foreground),
        What::Expired(r) => (&r.request_id, &i::CLOCK, c.muted_foreground),
        What::Failed(run) => (&run.run_id, &i::XCIRCLE, c.destructive),
        What::Done(run) => (&run.run_id, &i::CIRCLE_CHECK, c.muted_foreground),
    };
    let name = name(s, entry);
    let (detail, bad) = detail(s, entry, &name, &when);
    let title = entry.what.title(&name);
    let small = if phone { 13.0 } else { 12.0 };
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .child(
            text(title.clone())
                .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0))
                .color(c.foreground)
                .wrap()
                .max_lines(2),
        )
        .children((!detail.is_empty()).then(|| {
            text(detail)
                .key(format!("crew-activity-detail-{id}"))
                .font(sans(small, 400.0, 16.0))
                .color(if bad { c.destructive } else { c.muted_foreground })
                .wrap()
                .max_lines(2)
        }));
    row()
        .key(format!("crew-activity-{id}"))
        .role("listitem")
        .label(title.clone())
        .w_full()
        .py(10.0)
        .gap(12.0)
        .items_start()
        .border_sides([if line { 0.5 } else { 0.0 }, 0.0, 0.0, 0.0], c.border)
        .child(row().w(20.0).pt(3.0).child(icon(glyph, 14.0).color(ink).a11y_hidden()))
        .child(words)
        .child(match action(s, entry) {
            Some((label, go)) => Button::new(label)
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .build(t)
                .label(format!("{label}: {title}"))
                .key(format!("crew-activity-open-{id}"))
                .min_h(if phone { 44.0 } else { 28.0 })
                .on_press(move |s: &mut State| go.run(s)),
            None => time(t, when, phone),
        })
}

fn member<'a>(s: &'a State, run: &RoutineRun) -> Option<&'a CrewMemberView> {
    s.crew.members.iter().find(|m| m.id == run.member_id)
}

fn name(s: &State, entry: &Row) -> String {
    match entry.what {
        // Requests and runs outlive the member who had them.
        What::Waiting(r) | What::Auto(r) | What::Answered(r) | What::Expired(r) => {
            s.crew_approval_member(r).map_or_else(|| activity::PAST.to_owned(), |m| m.name.clone())
        }
        What::Failed(run) | What::Done(run) => {
            member(s, run).map_or_else(|| activity::PAST.to_owned(), |m| m.name.clone())
        }
    }
}

/// The row's second line, and whether it tells of something that went wrong. A row with a button
/// has no time on its right, so its line has it.
fn detail(s: &State, entry: &Row, name: &str, when: &str) -> (String, bool) {
    let approvals = &s.crew_ui.approvals;
    match entry.what {
        What::Waiting(r) => (super::approval_card::muted_line(s, r), false),
        What::Auto(r) => {
            let rule = approvals.saved_rules.iter().find(|rule| rule.let_through(r) && !rule.label.is_empty());
            (rule.map_or_else(|| "Without asking".to_owned(), |rule| format!("Under your rule {}", rule.label)), false)
        }
        What::Answered(r) => {
            if let Some(why) = approvals.failure(r, name) {
                return (why, true);
            }
            let device = r.answer.as_ref().and_then(|a| a.device_name.as_deref()).filter(|d| !d.is_empty());
            let from = device.map(|device| format!("from {device}"));
            (r.source().into_iter().chain(from).collect::<Vec<_>>().join(" · "), false)
        }
        What::Expired(r) => (r.source().unwrap_or_default(), false),
        What::Failed(run) => {
            let why = run.line(name, local_time::clock);
            (if action(s, entry).is_some() { format!("{why} · {when}") } else { why }, false)
        }
        What::Done(run) => (run.result(name, local_time::clock), false),
    }
}

/// The button of a row that has something left to do.
fn action(s: &State, entry: &Row) -> Option<(&'static str, Go)> {
    match entry.what {
        What::Waiting(r) => {
            let go = match s.crew_approval_member(r) {
                Some(m) => Go::Member(m.id.clone()),
                None if !r.session_id.is_empty() => Go::Chat(r.session_id.clone()),
                None => return None,
            };
            Some(("Look", go))
        }
        What::Failed(run) => {
            let m = member(s, run)?;
            if run.signed_out_app().is_some() {
                Some(("Fix", Go::Apps(m.id.clone())))
            } else if run.chat_id.is_some() {
                Some(("Open", Go::Member(m.id.clone())))
            } else {
                // It never reached the chat; its routine says how its other runs went.
                s.crew_ui.routines.list.get(&run.routine_id).map(|r| ("Open", Go::Routine(r.id.clone())))
            }
        }
        What::Auto(_) | What::Answered(_) | What::Expired(_) | What::Done(_) => None,
    }
}
