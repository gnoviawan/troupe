//! The Activity feed (mockup 36): what the crew asked, sent, finished and failed at in the last
//! seven days, from the approval ledger, the routine runs and the hand-offs, and what `activity_told`
//! adds.

use model::crew_activity::{self as activity, Filter, Row};
use model::crew_handoffs;
use model::crew_remembered;
use model::crew_requests::{ApprovalRequest, Heard};
use model::crew_routines::{RoutineRun, Status, runs_cut};
use rune::{El, TextEdit, col, el, row};
use theme::Tokens;
use ui::overlay::FieldMenu;
use ui::type_::sans;
use ui::ButtonVariant;

use super::activity_rows;
use super::handoffs::Of;
use super::page::{self, Page};
use super::rail_marks::member_waiting;
use super::routine_parts::{choices, hand_offs_failed, picker, read_failed, runs_failed};
use super::routines::RunsOf;
use super::schedule::{check_again, frame, last_runs, nothing, older, quiet, small};
use super::today;
use crate::State;

/// Overlay key of the member menu.
const WHOSE: &str = "crew-activity-whose";
const EVERYONE: &str = "Everyone";
/// Between the parts of the page.
const GAP: f32 = 16.0;

pub(super) fn page(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> Page {
    let routines = &s.crew_ui.routines;
    let approvals = &s.crew_ui.approvals;
    let read = routines.runs(&RunsOf::Week);
    let runs: &[RoutineRun] = read.map_or(&[][..], |runs| runs.rows.as_slice());
    let no_routines = routines.list.status == Status::Unsupported;
    if no_routines && approvals.unsupported {
        let empty = older(t, "crew-activity-unsupported", "Update it to see what your crew did.", phone);
        return frame(s, "crew-activity", "Activity", None, vec![empty], phone, GAP);
    }
    // A member who left since takes their filter with them.
    let whose = s.crew_ui.feeds.member.as_deref().filter(|id| s.crew.members.iter().any(|m| m.id == *id));
    let requests: &[ApprovalRequest] = if approvals.unsupported { &[][..] } else { approvals.requests.as_slice() };
    let now = crate::ids::now_ms() as i64;
    let (hand_offs, told) = (s.crew_hand_offs(), s.crew_told());
    let mut rows = s.activity_feed(requests, runs, &hand_offs, &told, now, whose);
    let query = s.crew_ui.feeds.activity.search.text.trim();
    if !query.is_empty() {
        rows.retain(|entry| activity_rows::matches(s, entry, query));
    }
    let cut = runs_cut(runs, now - activity::KEEP_MS);
    let listed = &s.crew_ui.hand_offs;
    let handed_cut = crew_handoffs::cut(listed.rows(&Of::Everyone), now - activity::KEEP_MS);
    let asked_cut = activity::requests_cut(requests, now);
    // Without the ledger nothing can wait or be sent, so those segments would always be empty.
    let filters: Vec<Filter> = Filter::ALL
        .into_iter()
        .filter(|f| !approvals.unsupported || matches!(f, Filter::All | Filter::Failed))
        .collect();
    let filter = Some(s.crew_ui.feeds.filter).filter(|f| filters.contains(f)).unwrap_or_default();
    let shown = activity::shown(&rows, filter);
    let show = segments(t, &rows, &filters, filter, cut || handed_cut, phone);
    let bar = filters_bar(s, t, show, whose, phone, layer);
    let mut body = Vec::new();
    if read.is_some_and(|runs| runs.failed) {
        body.push(runs_failed(t, "crew-activity-runs-failed", RunsOf::Week, phone));
    } else if let Status::Error(_) = routines.list.status {
        body.push(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(quiet(t, "crew-activity-error", "Could not read the routines.", phone))
                .child(check_again(t, "Try again", phone)),
        );
    }
    if listed.failed(&Of::Everyone) {
        body.push(hand_offs_failed(t, "crew-activity-hand-offs-failed", phone));
    }
    // The requests say nothing of what failed. Refused, they can stay away for long: the link asks
    // again by itself, and so can the person.
    let asks = filter != Filter::Failed && !approvals.unsupported;
    let refused = asks && approvals.heard == Heard::Refused;
    if refused {
        body.push(read_failed(t, "crew-activity-requests-failed", today::COULD_NOT_CHECK, phone, State::crew_requests_again));
    }
    let waiting_for_runs = matches!(routines.list.status, Status::Loading)
        || (routines.list.status == Status::Ready && read.is_none_or(|runs| !runs.loaded && !runs.failed));
    let waiting_for_told = filter == Filter::All && s.told_waits();
    let waiting = waiting_for_runs || waiting_for_told || listed.waiting(&Of::Everyone) || (asks && !refused && !approvals.loaded);
    // What a list that could not be read leaves out is not known: only the error speaks then.
    let failed = refused
        || read.is_some_and(|runs| runs.failed)
        || matches!(routines.list.status, Status::Error(_))
        || listed.failed(&Of::Everyone);
    if !shown.is_empty() {
        body.push(activity_rows::list(s, t, &shown, phone));
    } else if !failed {
        // The runs and hand-offs this page may still be reading say nothing of who needs the user.
        let needs = filter == Filter::NeedsYou && query.is_empty();
        let words = match filter {
            _ if waiting && !needs => "Loading what your crew did…".to_owned(),
            _ if !query.is_empty() => format!("Nothing matches “{query}” in the last 7 days."),
            Filter::All if cut || asked_cut || handed_cut => "Nothing to show from the latest runs and requests.".to_owned(),
            Filter::All => "Nothing in the last 7 days. What your crew does shows up here.".to_owned(),
            Filter::NeedsYou => no_request(s, whose),
            Filter::Sent if asked_cut => "Nothing was done without asking in the latest requests.".to_owned(),
            Filter::Sent => "Nothing was done without asking in the last 7 days.".to_owned(),
            Filter::Failed if handed_cut => "Nothing failed in the latest runs and jobs.".to_owned(),
            Filter::Failed if cut => "Nothing failed in the latest routine runs.".to_owned(),
            Filter::Failed => "Nothing failed in the last 7 days.".to_owned(),
        };
        let narrowed = filter != Filter::All || whose.is_some() || !query.is_empty();
        let all = (narrowed && !waiting).then(|| {
            small(t, "Show everything", ButtonVariant::Secondary, phone)
                .key("crew-activity-show-all")
                .on_press(State::show_all_activity)
        });
        body.push(nothing(t, "crew-activity-empty", "", &words, all.into_iter().collect(), phone));
    }
    // The host lists only so many of each, so a busy crew's week is cut.
    if cut && matches!(filter, Filter::All | Filter::Failed) {
        body.push(quiet(t, "crew-activity-cut", &last_runs(), phone));
    }
    if handed_cut && matches!(filter, Filter::All | Filter::Failed) {
        let words = format!("Shows the last {} jobs they gave each other.", crew_handoffs::LISTED);
        body.push(quiet(t, "crew-activity-hand-offs-cut", &words, phone));
    }
    if filter == Filter::All && s.crew_ui.remembered.list.cut(now - activity::KEEP_MS) {
        let words = format!("Shows the last {} changes in what they remember.", crew_remembered::LISTED);
        body.push(quiet(t, "crew-activity-notes-cut", &words, phone));
    }
    if asked_cut && matches!(filter, Filter::All | Filter::Sent) {
        let words = format!("Shows the last {} requests, counting those from Code chats.", activity::RESOLVED_LISTED);
        body.push(quiet(t, "crew-activity-requests-cut", &words, phone));
    }
    // Another choice swaps what is listed whole, or a tap could land on a row still on its way.
    let found = col().key("crew-activity-found").w_full().gap(GAP).children(body);
    let another = ui::workspace::swapped("crew-activity-found", format!("{filter:?} {whose:?} {query}"));
    let found = if another { found.instant_changes() } else { found };
    frame(s, "crew-activity", "Activity", None, vec![bar, found], phone, GAP)
}

/// "Needs you" without a request. A chat can wait for the user with something that is no request,
/// a question say, and after a lost link nobody knows yet.
fn no_request(s: &State, whose: Option<&str>) -> String {
    if let Some(words) = today::checking(s) {
        return words.to_owned();
    }
    let member = s.crew.members.iter().find(|m| Some(m.id.as_str()) == whose);
    let waits = member.map_or_else(|| today::things_waiting(s), |m| member_waiting(s, m));
    match member.map(|m| &m.name) {
        Some(name) if waits == 0 => format!("Nothing from {name} needs you right now."),
        Some(name) => format!("No request waits here. {name} needs you in their chat."),
        None if waits == 0 => "Nothing needs you right now.".to_owned(),
        None => "No request waits here. A teammate needs you in their chat.".to_owned(),
    }
}

/// What to show of `rows`, with how many need something.
fn segments(t: &'static Tokens, rows: &[Row], filters: &[Filter], filter: Filter, cut: bool, phone: bool) -> El {
    let labels: Vec<&str> = filters.iter().map(|f| f.label()).collect();
    let counts: Vec<Option<String>> = filters
        .iter()
        .map(|f| match activity::count(rows, *f) {
            // Failures may be missing from a cut list.
            n if n > 0 && cut && *f == Filter::Failed => Some(format!("{n}+")),
            n if n > 0 && matches!(f, Filter::NeedsYou | Filter::Failed) => Some(n.to_string()),
            _ => None,
        })
        .collect();
    let active = filters.iter().position(|f| *f == filter).unwrap_or(0);
    let picks = filters.to_vec();
    let out = ui::Segmented::new("Show", &labels, active).page(&counts);
    let out = if phone { out.touch(sans(15.0, 500.0, 20.0)) } else { out };
    out.build(t, "crew-activity-filter", false, move |s: &mut State, n| s.crew_ui.feeds.filter = picks[n])
}

/// The search, what to show, and whose it is: one line, or on a phone and in a narrow pane the segments
/// under the other two on a line of their own that scrolls sideways.
fn filters_bar(s: &State, t: &'static Tokens, show: El, whose: Option<&str>, phone: bool, layer: &mut Vec<El>) -> El {
    let search = ui::settings::filter_tall(
        t,
        "crew-activity-search",
        &s.crew_ui.feeds.activity.search,
        "Search activity",
        "Search",
        phone,
        28.0,
        |e| e.on_edit_menu(|s: &mut State| &mut s.crew_ui.feeds.activity.search),
        |e| e.on_press(|s: &mut State| s.crew_ui.feeds.activity.search = TextEdit::default()),
    );
    let select = member_picker(s, t, whose, phone, layer);
    if phone || page::is_narrow(s.crew_ui.pane_width.get()) {
        let first = row().w_full().gap(8.0).items_center().child(search.grow(1.0)).children(select.map(|e| e.max_w(132.0)));
        let show = row().key("crew-activity-filters-scroll").w_full().scroll_x().scroll_edge_fade(16.0).child(show);
        return col().key("crew-activity-filters").w_full().gap(8.0).child(first).child(show);
    }
    row()
        .key("crew-activity-filters")
        .w_full()
        .gap(8.0)
        .items_center()
        .flex_wrap()
        .child(search.w(220.0))
        .child(show)
        .child(el().grow(1.0).h(1.0).a11y_hidden())
        .children(select)
}

/// None for a crew of one.
fn member_picker(s: &State, t: &'static Tokens, whose: Option<&str>, phone: bool, layer: &mut Vec<El>) -> Option<El> {
    if s.crew.members.len() < 2 {
        return None;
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
    Some(picker(t, key, "Whose activity", value, s.overlays.is_open(WHOSE), false, phone, |s| s.overlays.open(WHOSE)))
}
