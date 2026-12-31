//! Snapshot scenes for the routine views. Times hang off the clock, so a relative word such as
//! "Tomorrow" stays the same whenever the runner draws them.

use model::crew::CrewPage;
use serde_json::{Value, json};
use troupe_protocol::ws::WsError;

use super::about_state::AboutTab;
use super::routine_draft::Draft;
use super::routines::{Act, RunsOf, Then};
use super::scenes::{about_scene, members_scene, simple_scene};
use crate::State;

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

fn now() -> i64 {
    crate::ids::now_ms() as i64
}

/// Local midnight today plus `ms`.
pub(super) fn today(ms: i64) -> i64 {
    crate::ids::day_start(crate::ids::now_ms()) as i64 + ms
}

/// `ms` ago, but never yesterday: just after midnight the scene would have a line for another day in it.
pub(super) fn earlier_today(ms: i64) -> i64 {
    (crate::ids::now_ms() as i64 - ms).max(today(0))
}

pub(super) fn routine(id: &str, member: &str, name: &str, cron: &str, next: i64) -> Value {
    json!({
        "id": id, "memberId": member, "name": name, "revision": 1, "enabled": true, "proposed": false,
        "message": "Sort the new emails. Put anything from a customer under Customers, and tell me what needs an answer.",
        "when": {"kind": "cron", "expr": cron, "timezone": crate::chat_strips::user_timezone()},
        "whenLabel": format!("cron \"{cron}\""),
        "missed": "run_once", "armed": true, "approvedRevision": 1,
        "upcoming": [next],
        "consecutiveErrors": 0, "unseenFailures": 0, "createdAt": 1, "updatedAt": 1,
    })
}

pub(super) fn run(id: &str, routine: (&str, &str), member: &str, status: &str, at: i64, summary: Value) -> Value {
    let mut out = json!({
        "runId": id, "routineId": routine.0, "routineName": routine.1, "memberId": member, "trigger": "scheduled",
        "scheduledFor": at, "startedAt": at, "status": status, "chatId": format!("crew-{member}"),
    });
    // The host leaves out what a run does not have.
    if status != "running" {
        out["finishedAt"] = json!(at + 5 * MINUTE);
    }
    if !summary.is_null() {
        out["summary"] = summary;
    }
    out
}

pub(super) const GMAIL: (&str, &str, &str) = ("gmail", "Gmail", "search_mail");

/// Makes `out` a routine that an app starts, checked every 10 minutes by day, with the label a host gives it.
pub(super) fn looks_into(out: &mut Value, (server, app, tool): (&str, &str, &str)) {
    let zone = crate::chat_strips::user_timezone();
    out["whenLabel"] = json!(format!("When {app} has something new ({tool}), checked every 10m, 08:00 to 20:00 ({zone})"));
    out["when"] = json!({
        "kind": "app_items", "server_id": server, "tool": tool, "arguments": [],
        "items": "{{result.messages}}", "key": "{{item.id}}", "every_ms": 10 * MINUTE,
        "active_hours": {"from": "08:00", "to": "20:00", "timezone": zone},
    });
    out["upcoming"] = json!([]);
}

fn rows() -> Vec<Value> {
    let mut sweep = routine("sweep", "mia", "Morning inbox sweep", "0 8 * * *", today(DAY + 8 * HOUR));
    sweep["lastRun"] = json!({"runId": "r1", "status": "succeeded", "finishedAt": today(5 * MINUTE)});
    let mut emails = routine("emails", "mia", "When a customer emails", "0 8 * * *", 0);
    looks_into(&mut emails, GMAIL);
    emails["eventsToday"] = json!(6);
    emails["failing"] = json!(false);
    emails["lastRun"] = json!({"runId": "r2", "status": "succeeded", "finishedAt": today(5 * MINUTE)});
    let mut chase = routine("chase", "mia", "Chase unpaid invoices", "0 9 1,15 * *", 0);
    chase["enabled"] = json!(false);
    chase["armed"] = json!(false);
    chase["upcoming"] = json!([]);
    vec![sweep, emails, chase]
}

pub(super) fn show(s: &mut State, routines: Vec<Value>) {
    s.crew_routines_watched(&json!({ "routines": routines }));
}

/// The same from a host that has routines for groups too.
pub(super) fn show_both(s: &mut State, routines: Vec<Value>, of_groups: Vec<Value>) {
    s.crew_routines_watched(&json!({ "routines": routines, "groupRoutines": of_groups }));
}

/// Makes a routine or a run the group's.
pub(super) fn of_group(mut out: Value, group: &str) -> Value {
    out.as_object_mut().expect("a scene routine").remove("memberId");
    out["groupId"] = json!(group);
    out
}

fn member_runs() -> Vec<Value> {
    let mut failed = run("r3", ("emails", "When a customer emails"), "mia", "failed", today(-10 * HOUR), Value::Null);
    failed["trigger"] = json!("event");
    failed["stopReason"] = json!("app_sign_in_needed: Gmail");
    let mut answered = run("r2", ("emails", "When a customer emails"), "mia", "succeeded", today(0), json!("replied to Bu Sari about beans stock"));
    answered["trigger"] = json!("event");
    answered["eventCount"] = json!(3);
    vec![
        run("r1", ("sweep", "Morning inbox sweep"), "mia", "succeeded", today(0), json!("42 emails, 1 needs you")),
        answered,
        failed,
    ]
}

fn tab(s: &mut State) {
    about_scene(s);
    s.select_about_tab(AboutTab::Routines);
}

/// `--scene crew-routines`: three routines and what ran lately.
pub fn routines_scene(s: &mut State) {
    tab(s);
    show(s, rows());
    s.crew_ui.routines.fill(RunsOf::Member("mia".into()), &json!({ "runs": member_runs() }));
}

/// `--scene crew-routines-light`: the same in the light theme.
pub fn routines_light_scene(s: &mut State) {
    routines_scene(s);
    s.dark = false;
}

/// An event routine whose app checks fail for `reason`, since just after midnight.
fn failing(id: &str, name: &str, app: (&str, &str, &str), reason: &str, times: u32) -> (Value, Value) {
    let mut out = rows().swap_remove(1);
    looks_into(&mut out, app);
    out["id"] = json!(id);
    out["name"] = json!(name);
    out["eventsToday"] = json!(times);
    out["failing"] = json!(true);
    out["unseenFailures"] = json!(1);
    out["lastRun"] = json!({"runId": format!("{id}-failed"), "status": "failed", "finishedAt": today(5 * MINUTE)});
    let mut stopped = run(&format!("{id}-failed"), (id, name), "mia", "failed", today(MINUTE), Value::Null);
    stopped["trigger"] = json!("event");
    stopped["stopReason"] = json!(reason);
    stopped.as_object_mut().expect("a run").remove("chatId");
    (out, stopped)
}

/// `--scene crew-routines-failing`: an app that wants a sign-in, one the routine reads wrong, and
/// one that did not answer.
pub fn routines_failing_scene(s: &mut State) {
    tab(s);
    let (routines, runs): (Vec<Value>, Vec<Value>) = [
        failing("emails", "When a customer emails", GMAIL, "app_sign_in_needed: Gmail", 6),
        failing("orders", "When an order comes in", ("shop", "Shop", "list_orders"), "app_items_invalid: Shop: orders", 0),
        failing("stock", "When beans run low", ("warehouse", "Warehouse", "low_stock"), "app_unavailable: Warehouse", 1),
    ]
    .into_iter()
    .unzip();
    show(s, routines);
    s.crew_ui.routines.fill(RunsOf::Member("mia".into()), &json!({ "runs": runs }));
}

/// The panel of the one that wants a sign-in, over the runs it had before.
pub fn panel_sign_in_scene(s: &mut State) {
    routines_failing_scene(s);
    let (_, stopped) = failing("emails", "When a customer emails", GMAIL, "app_sign_in_needed: Gmail", 6);
    let mut runs = vec![stopped];
    for (n, (count, words)) in [(3, "Replied to Bu Sari about beans stock"), (1, "Sorted one invoice")].into_iter().enumerate() {
        let mut done = run(&format!("e{n}"), ("emails", "When a customer emails"), "mia", "succeeded", today(0), json!(words));
        done["trigger"] = json!("event");
        done["eventCount"] = json!(count);
        runs.push(done);
    }
    s.crew_ui.routines.fill(RunsOf::Routine("emails".into()), &json!({ "runs": runs }));
    s.crew_ui.routines.panel = Some("emails".into());
}

pub fn routines_empty_scene(s: &mut State) {
    tab(s);
    show(s, vec![]);
}

/// A routine Mia set up, waiting to be checked.
pub fn routines_proposal_scene(s: &mut State) {
    tab(s);
    show(s, proposed());
}

fn proposed() -> Vec<Value> {
    let mut all = rows();
    let mut friday = routine("friday", "mia", "Weekly sales summary", "0 17 * * 5", 0);
    friday["upcoming"] = json!([next_friday()]);
    friday["message"] = json!("Total sales Monday to Friday, the best 3 beans, and the unpaid invoices.");
    propose(&mut friday);
    all.push(friday);
    all
}

/// The next Friday at 17:00 that is not today.
pub(super) fn next_friday() -> i64 {
    let day = (1..8).find(|day| super::local_time::weekday_date(today(day * DAY + 12 * HOUR)).starts_with("Fri"));
    today(day.unwrap_or(1) * DAY + 17 * HOUR)
}

pub(super) fn propose(routine: &mut Value) {
    routine["proposed"] = json!(true);
    routine["armed"] = json!(false);
    routine["proposedBy"] = json!("Mia");
    routine.as_object_mut().expect("a routine").remove("approvedRevision");
}

/// A one-time routine whose moment, yesterday at 09:00, has passed: the host turned it off.
fn once(id: &str, name: &str) -> Value {
    let mut out = routine(id, "mia", name, "0 9 * * *", 0);
    out["when"] = json!({"kind": "at", "at": today(-DAY + 9 * HOUR)});
    out["message"] = json!("Tell every regular that the shop closes early on Friday.");
    out["enabled"] = json!(false);
    out["armed"] = json!(false);
    out["upcoming"] = json!([]);
    out
}

/// A one-time routine that came due while Mia was busy, with its panel open.
pub fn once_failed_scene(s: &mut State) {
    tab(s);
    let mut notice = once("notice", "Early closing notice");
    let at = today(-DAY + 9 * HOUR);
    notice["lastRun"] = json!({"runId": "n1", "status": "failed", "finishedAt": at + 10 * MINUTE});
    notice["unseenFailures"] = json!(1);
    let mut all = rows();
    all.push(notice);
    show(s, all);
    let mut failed = run("n1", ("notice", "Early closing notice"), "mia", "failed", at, Value::Null);
    failed["stopReason"] = json!("member_busy");
    failed.as_object_mut().expect("a run").remove("chatId");
    let runs = json!({ "runs": [failed] });
    s.crew_ui.routines.fill(RunsOf::Member("mia".into()), &runs);
    s.crew_ui.routines.fill(RunsOf::Routine("notice".into()), &runs);
    s.crew_ui.routines.panel = Some("notice".into());
}

/// The same routine opened with Edit: Save leaves it off, and the dialog says so.
pub fn dialog_off_scene(s: &mut State) {
    once_failed_scene(s);
    s.crew_ui.routines.panel = None;
    s.edit_routine("notice");
}

/// A proposal approved after its only moment: the host refused, and the dialog asks for a new
/// time.
pub fn dialog_late_scene(s: &mut State) {
    tab(s);
    let mut late = once("late", "Early closing notice");
    propose(&mut late);
    show(s, vec![late]);
    s.edit_routine("late");
    if let Some(draft) = &mut s.crew_ui.routines.dialog {
        draft.saving = Some(Then::Close);
    }
    let refused = WsError {
        code: "VALIDATION_ERROR".into(),
        message: "the time of this routine has passed; pick a new time".into(),
        details: None,
    };
    s.crew_routine_reply(Act::Approve(Then::Close), 0, Err(refused));
}

/// A routine Mia suggests on her own, on a schedule the picker has no mode for.
pub fn dialog_custom_scene(s: &mut State) {
    tab(s);
    let name = "Check the shop inbox for wholesale orders and flag the urgent ones";
    let mut hourly = routine("hourly", "mia", name, "0 8-17 * * 1-5", 0);
    hourly["upcoming"] = json!([today(DAY + 8 * HOUR), today(DAY + 9 * HOUR), today(DAY + 10 * HOUR)]);
    propose(&mut hourly);
    show(s, vec![hourly]);
    s.edit_routine("hourly");
}

/// An edit whose routine changed on another device meanwhile.
pub fn dialog_changed_scene(s: &mut State) {
    routines_scene(s);
    s.edit_routine("sweep");
    if let Some(draft) = &mut s.crew_ui.routines.dialog {
        draft.message = rune::TextEdit::new("Sort the new emails. Leave the newsletters unread.");
    }
    let mut all = rows();
    all[0]["revision"] = json!(2);
    all[0]["name"] = json!("Inbox sweep");
    all[0]["message"] = json!("Sort the new emails and archive the newsletters.");
    show(s, all);
}

/// A paused member's routines, with the runs the host would not list.
pub fn routines_paused_scene(s: &mut State) {
    tab(s);
    show(s, rows());
    if let Some(mia) = s.crew.members.iter_mut().find(|m| m.id == "mia") {
        mia.paused = true;
    }
    s.crew_ui.routines.fail(RunsOf::Member("mia".into()));
}

pub fn routines_unsupported_scene(s: &mut State) {
    tab(s);
    s.crew_routine_reply(
        Act::List,
        0,
        Err(WsError {
            code: "not_implemented".into(),
            message: "`crew_routines` is not implemented by this server".into(),
            details: None,
        }),
    );
}

/// "Set it up yourself": the questions, with nothing filled in.
pub fn dialog_new_scene(s: &mut State) {
    routines_empty_scene(s);
    s.new_routine("mia");
}

/// Mia's month end, saved: its panel says which months have no run.
pub fn panel_late_date_scene(s: &mut State) {
    tab(s);
    let mut month = routine("month", "mia", "Month end", "0 8 31 * *", 0);
    month["upcoming"] = json!([]);
    show(s, vec![month]);
    s.crew_ui.routines.fill(RunsOf::Routine("month".into()), &json!({ "runs": [] }));
    s.crew_ui.routines.panel = Some("month".into());
}

/// The same one while it is written: when it runs next, and that short months are skipped.
pub fn dialog_late_date_scene(s: &mut State) {
    dialog_new_scene(s);
    if let Some(draft) = &mut s.crew_ui.routines.dialog {
        draft.when.repeat = model::crew_routine_when::Repeat::Month;
        draft.dates = rune::TextEdit::new("31");
        draft.message = rune::TextEdit::new("Total this month's sales and list the unpaid invoices.");
        draft.message_changed();
    }
}

/// Escape on a filled form: the question comes first.
pub fn dialog_throw_away_scene(s: &mut State) {
    dialog_late_date_scene(s);
    super::routine_dialog::leave(s);
}

/// The same over a changed routine that is saved already: that one stays.
pub fn dialog_throw_changes_scene(s: &mut State) {
    routines_scene(s);
    s.edit_routine("sweep");
    if let Some(draft) = &mut s.crew_ui.routines.dialog {
        draft.message = rune::TextEdit::new("Sort the new emails, and flag what can't wait.");
        draft.message_changed();
    }
    super::routine_dialog::leave(s);
}

/// An edit with its title turned into a field.
pub fn dialog_rename_scene(s: &mut State) {
    routines_scene(s);
    s.edit_routine("sweep");
    if let Some(draft) = &mut s.crew_ui.routines.dialog {
        draft.naming = true;
    }
}

/// "Delete routine…" pressed in the panel.
pub fn routine_delete_scene(s: &mut State) {
    panel_scene(s);
    s.crew_ui.routines.delete = Some("sweep".into());
}

pub fn dialog_proposal_scene(s: &mut State) {
    routines_proposal_scene(s);
    let ui = &mut s.crew_ui.routines;
    ui.dialog = ui.list.get("friday").map(|routine| {
        Draft::of(routine, Some("Every Friday at 17:00, send me the week's sales".into()), now())
    });
}

/// The side panel with a run of every kind.
pub fn panel_scene(s: &mut State) {
    routines_scene(s);
    let sweep = ("sweep", "Morning inbox sweep");
    let running = run("p0", sweep, "mia", "running", today(0), Value::Null);
    let mut late = run("p2", sweep, "mia", "succeeded", today(-2 * DAY), json!("38 emails"));
    late["startedAt"] = json!(today(-2 * DAY + 7 * HOUR + 12 * MINUTE));
    late["finishedAt"] = json!(today(-2 * DAY + 7 * HOUR + 15 * MINUTE));
    let mut failed = run("p3", sweep, "mia", "failed", today(-3 * DAY), Value::Null);
    failed["stopReason"] = json!("app_unavailable: Gmail");
    let done = run("p1", sweep, "mia", "succeeded", today(-DAY), json!("42 emails, 1 needs you"));
    s.crew_ui.routines.panel = Some("sweep".into());
    let stopped = run("p4", sweep, "mia", "cancelled", today(-4 * DAY), Value::Null);
    s.crew_ui.routines.fill(RunsOf::Routine("sweep".into()), &json!({ "runs": [running, done, late, failed, stopped] }));
}

/// The Job tab, which on a phone ends in the routines and their switches.
pub fn about_phone_scene(s: &mut State) {
    about_scene(s);
    show(s, rows());
}

/// "Done today" after thirty runs of a few routines.
pub fn today_all_scene(s: &mut State) {
    today_columns_scene(s);
    let names = ["Morning inbox sweep", "Match payments to invoices", "Answer new questions", "Order check", "Weekly sales"];
    let done: Vec<Value> = (0..30)
        .map(|n| {
            let name = names[n % names.len()];
            run(&format!("d{n}"), (name, name), "mia", "succeeded", today(0), json!("Mia sorted 42 emails"))
        })
        .collect();
    s.crew_ui.routines.fill(RunsOf::Today, &json!({ "runs": done }));
}

/// A few routines on the host, for a scene of another page.
pub(super) fn some_routines(s: &mut State) {
    show(s, rows());
}

/// Mia's routines and what they did today, for a scene of Today.
pub(super) fn mias_day(s: &mut State) {
    some_routines(s);
    s.crew_ui.routines.fill(RunsOf::Today, &json!({ "runs": member_runs() }));
}

pub fn today_columns_scene(s: &mut State) {
    members_scene(s);
    // A paused member has nothing coming up.
    s.crew.members.iter_mut().for_each(|m| m.paused = false);
    s.crew.enter(CrewPage::Today);
    let mut all = rows();
    all.push(routine("promo", "leo", "Weekend promo post", "0 10 * * *", today(DAY + 10 * HOUR)));
    all.push(routine("sales", "mia", "December sales so far", "0 12 * * *", today(DAY + 12 * HOUR)));
    show(s, all);
    let done: Vec<Value> = (0..6)
        .map(|n| {
            let (member, words) = if n % 2 == 0 { ("mia", "Mia sorted 42 emails") } else { ("leo", "Leo matched 18 payments to invoices") };
            run(&format!("d{n}"), ("sweep", "Morning inbox sweep"), member, "succeeded", today(0), json!(words))
        })
        .collect();
    s.crew_ui.routines.fill(RunsOf::Today, &json!({ "runs": done }));
}

/// The chat with a routine's run in it.
pub fn marker_simple_scene(s: &mut State) {
    simple_scene(s);
    let message = json!({
        "id": "turn:routine-r1", "role": "user", "streaming": false, "timestamp": 0.0,
        "blocks": [{"type": "text", "text": "Routine · Morning inbox sweep\nSort the new emails and tell me what needs an answer."}],
    });
    let message = serde_json::from_value(message).expect("scene message");
    if let Some(messages) = s.session.chat.acp.messages.get_mut("crew-mia") {
        messages.insert(0, message);
    }
}

pub fn marker_detailed_scene(s: &mut State) {
    marker_simple_scene(s);
    s.crew.detailed = true;
}
