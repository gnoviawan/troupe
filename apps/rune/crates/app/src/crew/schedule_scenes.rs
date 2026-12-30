//! Snapshot scenes for Schedule and Activity (mockups 33 and 36).

use model::crew::CrewPage;
use model::crew_activity::Filter;
use model::crew_requests::{Approvals, Heard};
use rune::TextEdit;
use serde_json::{Value, json};

use super::approval_scenes::{request, today_waiting_scene};
use super::routine_scenes::{GMAIL, looks_into, of_group, propose, routine, run, show, show_both, today};
use super::routines::RunsOf;
use crate::State;

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// Leo, Raka and Bima, with nothing waiting on the ledger.
fn crew(s: &mut State) {
    today_waiting_scene(s);
    s.crew_ui.approvals.apply(&json!({"requests": []})).expect("scene requests");
}

fn event(id: &str, member: &str, name: &str) -> Value {
    let mut out = routine(id, member, name, "0 8 * * *", 0);
    looks_into(&mut out, GMAIL);
    out
}

const PRICES: (&str, &str) = ("prices", "Check the supplier's price list for changes");

/// Raka's look at the price list, every half hour.
fn prices() -> Value {
    let next = today(DAY);
    let mut out = routine(PRICES.0, "raka", PRICES.1, "0 0 * * *", next);
    out["when"] = json!({"kind": "every", "every_ms": 30 * MINUTE, "anchor_ms": next});
    out["upcoming"] = json!((0..5).map(|n| next + n * 30 * MINUTE).collect::<Vec<_>>());
    out
}

/// One of everything a week shows. What still runs is on later days, so the hour the runner
/// draws at changes no row.
pub(super) fn week() -> Vec<Value> {
    let sweep = routine("sweep", "leo", "Morning inbox sweep", "0 8 * * *", today(DAY + 8 * HOUR));
    let stock = routine("stock", "raka", "Stock update to regulars", "0 10 * * *", today(DAY + 10 * HOUR));
    let sales = routine("sales", "bima", "December sales so far", "0 8 * * 1", today(4 * DAY + 8 * HOUR));
    let mut promo = routine("promo", "raka", "Post the weekend promo", "0 10 * * *", today(2 * DAY + 10 * HOUR));
    promo["when"] = json!({"kind": "at", "at": today(2 * DAY + 10 * HOUR)});
    let mut chase = routine("chase", "leo", "Chase unpaid invoices", "0 9 1,15 * *", 0);
    chase["enabled"] = json!(false);
    chase["armed"] = json!(false);
    chase["upcoming"] = json!([]);
    let mut friday = routine("friday", "bima", "Weekly sales summary", "0 17 * * 5", today(5 * DAY + 17 * HOUR));
    propose(&mut friday);
    vec![sweep, stock, prices(), sales, promo, event("emails", "leo", "When a customer emails"), chase, friday]
}

pub(super) fn runs() -> Vec<Value> {
    let emails = ("emails", "When a customer emails");
    let mut out: Vec<Value> = (1..=6)
        .map(|n| run(&format!("e{n}"), emails, "leo", "succeeded", today(n), json!("Answered Bu Sari about the beans")))
        .collect();
    out.extend((1..=3).map(|n| run(&format!("p{n}"), PRICES, "raka", "succeeded", today(n), json!("No price changed"))));
    out.push(run("r1", ("sweep", "Morning inbox sweep"), "leo", "succeeded", today(7), json!("42 emails, 1 needs you")));
    out.push(run("r2", ("stock", "Stock update to regulars"), "raka", "cancelled", today(8), Value::Null));
    let mut failed = run("r3", emails, "leo", "failed", today(-10 * HOUR), Value::Null);
    failed["stopReason"] = json!("app_sign_in_needed: Gmail");
    out.push(failed);
    let mut stuck = run("r4", ("sales", "December sales so far"), "bima", "failed", today(-3 * DAY), Value::Null);
    stuck["stopReason"] = json!("turn_failed");
    out.push(stuck);
    out
}

/// `--scene crew-schedule`: the week.
pub fn schedule_scene(s: &mut State) {
    crew(s);
    show(s, week());
    s.crew_ui.routines.fill(RunsOf::Week, &json!({ "runs": runs() }));
    s.crew.enter(CrewPage::Schedule);
}

pub fn schedule_light_scene(s: &mut State) {
    schedule_scene(s);
    s.dark = false;
}

pub fn schedule_all_scene(s: &mut State) {
    schedule_scene(s);
    s.crew_ui.feeds.all_routines = true;
}

pub fn schedule_empty_scene(s: &mut State) {
    crew(s);
    show(s, vec![]);
    s.crew_ui.routines.fill(RunsOf::Week, &json!({ "runs": [] }));
    s.crew.enter(CrewPage::Schedule);
}

/// Something went wrong today: Leo's daily routine lost its app, and Raka's failed once of four.
pub fn schedule_failed_scene(s: &mut State) {
    schedule_scene(s);
    let sweep = ("sweep", "Morning inbox sweep");
    let mut lost = run("r1", sweep, "leo", "failed", today(7), Value::Null);
    lost["stopReason"] = json!("app_sign_in_needed: Gmail");
    let mut slow = run("p4", PRICES, "raka", "failed", today(0), Value::Null);
    slow["stopReason"] = json!("turn_failed");
    let mut all: Vec<Value> = runs().into_iter().filter(|run| run["runId"] != "r1").collect();
    all.extend([lost, slow]);
    s.crew_ui.routines.fill(RunsOf::Week, &json!({ "runs": all }));
}

/// Shop team, whose leader is Raka, and Month-end, whose leader left.
pub(super) fn groups(s: &mut State) {
    let groups = json!([
        {"id": "shop-team", "name": "Shop team", "members": ["raka", "leo", "bima"], "lead": "raka", "archived": false},
        {"id": "month-end", "name": "Month-end", "members": ["bima", "leo"], "lead": null, "archived": false},
    ]);
    s.crew.groups = serde_json::from_value(groups).expect("scene groups");
}

const PLAN: (&str, &str) = ("plan", "Plan for the week");
const CLOSE: (&str, &str) = ("close", "Close the books");

/// Shop team plans on Mondays and counts the beans every day, for which Bima answers. Nobody
/// answers in Month-end.
pub(super) fn of_groups() -> Vec<Value> {
    let done = |mut routine: Value, id: &str, status: &str, at: i64| {
        routine["lastRun"] = json!({"runId": id, "status": status, "finishedAt": today(at)});
        routine
    };
    let plan = routine(PLAN.0, "", PLAN.1, "0 9 * * 1", today(3 * DAY + 9 * HOUR));
    let mut beans = routine("beans", "", "Count what is left of the beans", "0 17 * * *", today(DAY + 17 * HOUR));
    beans["answers"] = json!("bima");
    let close = routine(CLOSE.0, "", CLOSE.1, "0 9 1 * *", today(2 * DAY + 9 * HOUR));
    vec![
        of_group(done(plan, "g1", "succeeded", 9 * MINUTE), "shop-team"),
        of_group(beans, "shop-team"),
        of_group(done(close, "g2", "failed", -6 * HOUR), "month-end"),
    ]
}

/// What the groups' routines did: a plan that Shop team wrote, one of a group that keeps to itself,
/// and one that nobody answered.
fn runs_of_groups() -> Vec<Value> {
    let plan = run("g1", PLAN, "", "succeeded", today(9 * MINUTE), json!("Three posts, and the market on Saturday"));
    let quiet = run("g3", CLOSE, "", "succeeded", today(-30 * HOUR), Value::Null);
    let mut nobody = run("g2", CLOSE, "", "failed", today(-6 * HOUR), Value::Null);
    nobody["stopReason"] = json!("nobody_answers");
    nobody["chatId"] = Value::Null;
    vec![of_group(plan, "shop-team"), of_group(nobody, "month-end"), of_group(quiet, "month-end")]
}

/// `--scene crew-schedule-group`: the week with what two groups do.
pub fn schedule_group_scene(s: &mut State) {
    schedule_scene(s);
    groups(s);
    show_both(s, week(), of_groups());
    let all: Vec<Value> = runs().into_iter().chain(runs_of_groups()).collect();
    s.crew_ui.routines.fill(RunsOf::Week, &json!({ "runs": all }));
}

/// `--scene crew-schedule-group-light`: the same in the light theme.
pub fn schedule_group_light_scene(s: &mut State) {
    schedule_group_scene(s);
    s.dark = false;
}

/// `--scene crew-schedule-group-all`: every routine, those of the groups last.
pub fn schedule_group_all_scene(s: &mut State) {
    schedule_group_scene(s);
    s.crew_ui.feeds.all_routines = true;
}

/// `--scene crew-activity-group`: what the groups' routines did, among the rest.
pub fn activity_group_scene(s: &mut State) {
    activity_scene(s);
    groups(s);
    show_both(s, week(), of_groups());
    let all: Vec<Value> = runs().into_iter().chain(runs_of_groups()).collect();
    s.crew_ui.routines.fill(RunsOf::Week, &json!({ "runs": all }));
}

/// `--scene crew-activity`: something of every kind.
pub fn activity_scene(s: &mut State) {
    today_waiting_scene(s);
    let mut auto = request("auto-leo", "leo", "crew-leo", 0, "Send 2 replies to customers", "mcp__gmail__send_reply", "gmail", None, None);
    auto["state"] = json!("auto_allowed");
    auto["resolvedAt"] = json!(today(9));
    let mut allowed = request("yes-bima", "bima", "crew-bima", 0, "Update the November sheet", "mcp__sheets__append_row", "sheets", None, None);
    allowed["state"] = json!("answered");
    allowed["resolvedAt"] = json!(today(-2 * DAY));
    allowed["answer"] = json!({"optionId": "allow", "at": today(-2 * DAY), "deviceName": "Dina's phone"});
    let promo = request("ask-raka", "raka", "crew-raka", 20, "wants to post the weekend promo on Instagram", "mcp__instagram__publish_post", "instagram", None, None);
    s.crew_ui.approvals.apply(&json!({"requests": [promo, auto, allowed]})).expect("scene requests");
    s.crew_ui.approvals.note_rules(&json!({"rules": [{
        "id": "replies", "memberId": "leo", "label": "Replies to customers", "enabled": true,
        "createdAt": 1, "match": {"toolName": "mcp__gmail__send_reply", "kind": "other"},
    }]}));
    show(s, week());
    let mut slept = run("r5", ("sweep", "Morning inbox sweep"), "leo", "skipped", today(-16 * HOUR), Value::Null);
    slept["stopReason"] = json!("missed");
    slept["chatId"] = Value::Null;
    let mut all = runs();
    all.push(slept);
    s.crew_ui.routines.fill(RunsOf::Week, &json!({ "runs": all }));
    s.crew.enter(CrewPage::Activity);
}

pub fn activity_light_scene(s: &mut State) {
    activity_scene(s);
    s.dark = false;
}

pub fn activity_needs_you_scene(s: &mut State) {
    activity_scene(s);
    s.crew_ui.feeds.filter = Filter::NeedsYou;
}

pub fn activity_failed_scene(s: &mut State) {
    activity_scene(s);
    s.crew_ui.feeds.filter = Filter::Failed;
}

/// The host would not list the runs: whether anything failed is not known.
pub fn activity_unread_scene(s: &mut State) {
    activity_failed_scene(s);
    s.crew_ui.routines.fail(RunsOf::Week);
}

/// The host would not list the requests, so nobody knows who needs the user.
pub fn activity_requests_refused_scene(s: &mut State) {
    activity_needs_you_scene(s);
    s.crew_ui.approvals = Approvals::default();
    s.crew_ui.approvals.heard = Heard::Refused;
}

/// The line of six equal runs, open.
pub fn activity_times_scene(s: &mut State) {
    activity_scene(s);
    s.crew_ui.feeds.activity.open.insert("e1".to_owned());
}

pub fn activity_search_scene(s: &mut State) {
    activity_scene(s);
    s.crew_ui.feeds.activity.search = TextEdit::new("customer");
}

pub fn activity_no_match_scene(s: &mut State) {
    activity_scene(s);
    // Nobody can say that nothing matches before the notes and the skills are here.
    s.crew_remembered_watched(&json!({"changes": []}), false);
    s.crew_skills_watched(&super::learned_scenes::known(&[], &[], &json!({})));
    s.crew_ui.feeds.activity.search = TextEdit::new("invoice from Pak Budi");
}
