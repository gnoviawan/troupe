//! Snapshot scenes for the routine views. Times hang off the clock, so a relative word such as
//! "Tomorrow" stays the same whenever the runner draws them.

use model::crew::CrewPage;
use serde_json::{Value, json};
use troupe_protocol::ws::WsError;

use super::about_state::AboutTab;
use super::routine_draft::Draft;
use super::routines::{Act, RunsOf};
use super::scenes::{about_scene, members_scene, simple_scene};
use crate::State;

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

fn now() -> i64 {
    crate::ids::now_ms() as i64
}

/// Local midnight today plus `ms`.
fn today(ms: i64) -> i64 {
    crate::ids::day_start(crate::ids::now_ms()) as i64 + ms
}

fn routine(id: &str, member: &str, name: &str, cron: &str, next: i64) -> Value {
    json!({
        "id": id, "memberId": member, "name": name, "revision": 1, "enabled": true, "proposed": false,
        "message": "Sort the new emails. Put anything from a customer under Customers, and tell me what needs an answer.",
        "when": {"kind": "cron", "expr": cron, "timezone": crate::chat_strips::user_timezone()},
        "whenLabel": format!("cron \"{cron}\""),
        "missed": "run_once",
        "upcoming": [next],
        "lastRun": null,
        "createdBy": "user", "createdAt": 1, "updatedAt": 1,
    })
}

fn run(id: &str, routine: (&str, &str), member: &str, status: &str, at: i64, summary: Value) -> Value {
    json!({
        "runId": id, "routineId": routine.0, "routineName": routine.1, "memberId": member, "trigger": "schedule",
        "scheduledFor": at, "startedAt": at, "finishedAt": at + 5 * MINUTE, "status": status,
        "stopReason": null, "summary": summary, "chatId": format!("crew-{member}"),
    })
}

fn rows() -> Vec<Value> {
    let mut sweep = routine("sweep", "mia", "Morning inbox sweep", "0 8 * * *", today(DAY + 8 * HOUR));
    sweep["lastRun"] = json!({"runId": "r1", "status": "succeeded", "startedAt": today(0), "finishedAt": today(5 * MINUTE)});
    let mut emails = routine("emails", "mia", "When a customer emails", "0 8 * * *", 0);
    emails["when"] = json!({"kind": "app_items"});
    emails["whenLabel"] = json!("Within 10 minutes, 08:00 to 20:00");
    emails["upcoming"] = json!([]);
    let mut chase = routine("chase", "mia", "Chase unpaid invoices", "0 9 1,15 * *", 0);
    chase["enabled"] = json!(false);
    chase["upcoming"] = json!([]);
    vec![sweep, emails, chase]
}

fn show(s: &mut State, routines: Vec<Value>) {
    s.crew_routines_watched(&json!({ "routines": routines }));
}

fn member_runs() -> Vec<Value> {
    let mut failed = run("r3", ("emails", "When a customer emails"), "mia", "failed", today(-10 * HOUR), Value::Null);
    failed["stopReason"] = json!("app_unavailable: WhatsApp");
    vec![
        run("r1", ("sweep", "Morning inbox sweep"), "mia", "succeeded", today(0), json!("42 emails, 1 needs you")),
        run("r2", ("emails", "When a customer emails"), "mia", "succeeded", today(0), json!("replied to Bu Sari about beans stock")),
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
    friday["message"] = json!("Total sales Monday to Friday, the best 3 beans, and the unpaid invoices.");
    friday["enabled"] = json!(false);
    friday["proposed"] = json!(true);
    friday["createdBy"] = json!("member");
    friday["upcoming"] = json!([]);
    all.push(friday);
    all
}

pub fn routines_unsupported_scene(s: &mut State) {
    tab(s);
    s.crew_routine_reply(
        Act::List,
        0,
        Err(WsError {
            code: "not_implemented".into(),
            message: "unknown command".into(),
            details: None,
        }),
    );
}

/// "Set it up yourself", with the When row unfolded.
pub fn dialog_new_scene(s: &mut State) {
    routines_empty_scene(s);
    s.new_routine("mia");
    if let Some(draft) = &mut s.crew_ui.routines.dialog {
        draft.when_open = true;
    }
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
    let mut running = run("p0", sweep, "mia", "running", today(0), Value::Null);
    running["finishedAt"] = Value::Null;
    let mut late = run("p2", sweep, "mia", "succeeded", today(-2 * DAY), json!("38 emails"));
    late["startedAt"] = json!(today(-2 * DAY + 7 * HOUR + 12 * MINUTE));
    late["finishedAt"] = json!(today(-2 * DAY + 7 * HOUR + 15 * MINUTE));
    let mut failed = run("p3", sweep, "mia", "failed", today(-3 * DAY), Value::Null);
    failed["stopReason"] = json!("app_unavailable: Gmail");
    let done = run("p1", sweep, "mia", "succeeded", today(-DAY), json!("42 emails, 1 needs you"));
    s.crew_ui.routines.panel = Some("sweep".into());
    s.crew_ui.routines.fill(RunsOf::Routine("sweep".into()), &json!({ "runs": [running, done, late, failed] }));
}

/// The Job tab, which on a phone ends in the routines and their switches.
pub fn about_phone_scene(s: &mut State) {
    about_scene(s);
    show(s, rows());
}

pub fn today_columns_scene(s: &mut State) {
    members_scene(s);
    s.crew.open_page(CrewPage::Today);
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
        "id": "routine", "role": "user", "streaming": false, "timestamp": 0.0,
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
