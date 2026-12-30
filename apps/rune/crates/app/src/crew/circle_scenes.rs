//! Snapshot scenes of a teammate whom the host stopped, because the same step gave the same answer
//! again and again: in their chat, in a group, at a job and at a routine.

use model::crew::CrewPage;
use serde_json::{Value, json};

use crate::State;
use crate::crew::room_scenes::{message, show, turn};
use crate::crew::routine_scenes::{of_group, run, show_both, today};
use crate::crew::routines::RunsOf;
use crate::crew::schedule_scenes::{of_groups, runs, schedule_group_scene, week};
use crate::crew::{apart_scenes, code_tab_scenes, talk_scenes, works_halt_scenes};

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
const CIRCLES: &str = "went_in_circles";

/// The chat `chat` as the host leaves it.
fn stop(s: &mut State, chat: &str) {
    let session = json!({"id": chat, "agentId": "assistant", "status": "active", "title": null, "activeTurn": false, "openTurnId": null});
    let mut session = serde_json::from_value::<model::acp::types::Session>(session).expect("scene session");
    session.last_error = Some(Some("The same step gave the same answer 5 times.".into()));
    session.last_error_data = Some(Some(json!({"providerCode": CIRCLES, "times": 5})));
    s.session.chat.acp.sessions.insert(chat.into(), session);
}

/// `--scene crew-chat-circles`: Mia looked for an order in Gmail five times, and Gmail failed each time.
pub fn chat_scene(s: &mut State) {
    talk_scenes::doing_scene(s);
    let asked = crate::ids::now_ms() as i64 - 95_000;
    let looks = (0..5).map(|n| {
        json!({"toolCallId": format!("find-{n}"), "title": "mcp__gmail__search_messages", "kind": "other", "status": "failed", "timestamp": asked + 4_000 + n * 6_000})
    });
    let looks = Value::Array(looks.collect());
    s.session.chat.acp.tool_calls.insert("crew-mia".into(), serde_json::from_value(looks).expect("scene tools"));
    stop(s, "crew-mia");
}

/// `--scene crew-chat-circles-light`: the same in the light theme.
pub fn chat_light_scene(s: &mut State) {
    chat_scene(s);
    s.dark = false;
}

/// `--scene crew-chat-circles-reads`: the same on a device that only looks.
pub fn chat_reads_scene(s: &mut State) {
    chat_scene(s);
    s.crew.read_only = true;
}

/// `--scene code-crew-chat-circles`: the same in Code.
pub fn code_chat_scene(s: &mut State) {
    code_tab_scenes::in_code(s, chat_scene);
    s.show_home_chat_in_code("crew-mia");
}

/// `--scene crew-apart-circles`: Bima did it at work for a teammate, in a chat that is only to read.
pub fn apart_scene(s: &mut State) {
    apart_scenes::apart_scene(s);
    s.open_chat_in_place(apart_scenes::ASKED);
    stop(s, apart_scenes::ASKED);
}

/// `--scene crew-group-circles`: Mia in a group, beside a turn that failed for something else.
pub fn group_scene(s: &mut State) {
    let entries = [
        message("@Raka draft one post. @Mia answer the open chats.", &json!(["raka", "mia"])),
        turn(2, "t-raka", "Raka", &json!({"state": "failed", "reason": "turn_failed"})),
        turn(3, "t-mia", "Mia", &json!({"state": "failed", "reason": CIRCLES, "times": 10, "text": "I look for the chats that are still open."})),
    ];
    show(s, &entries, 0);
}

/// `--scene crew-until-circles`: a round of Bima's job did it twice.
pub fn until_scene(s: &mut State) {
    works_halt_scenes::stands(s, &json!({"why": "stuck", "rounds": 4, "inCircles": true}));
}

/// `routine` with the run `id`, which failed at `at`, as its last.
fn ended(mut routine: Value, id: &str, at: i64) -> Value {
    routine["lastRun"] = json!({"runId": id, "status": "failed", "finishedAt": at + 5 * MINUTE});
    routine
}

fn in_circles(mut run: Value) -> Value {
    run["stopReason"] = json!(CIRCLES);
    run
}

/// Leo's daily routine and the plan of Shop team, for which Raka answered.
fn routines(s: &mut State) {
    failed_for(s, CIRCLES);
}

fn failed_for(s: &mut State, reason: &str) {
    schedule_group_scene(s);
    let (sweep, plan) = (today(6), today(9 * MINUTE));
    let with = |id: &str, run: &str, at: i64, all: Vec<Value>| -> Vec<Value> {
        all.into_iter().map(|routine| if routine["id"] == id { ended(routine, run, at) } else { routine }).collect()
    };
    show_both(s, with("sweep", "c1", sweep, week()), with("plan", "c2", plan, of_groups()));
    let mut all: Vec<Value> = runs().into_iter().filter(|run| run["runId"] != "r1").collect();
    all.push(in_circles(run("c1", ("sweep", "Morning inbox sweep"), "leo", "failed", sweep, Value::Null)));
    all.push(of_plan("c2", "failed", plan, Value::Null));
    for run in all.iter_mut().filter(|run| run["stopReason"] == CIRCLES) {
        run["stopReason"] = json!(reason);
    }
    s.crew_ui.routines.fill(RunsOf::Week, &json!({ "runs": all }));
}

fn of_plan(id: &str, status: &str, at: i64, summary: Value) -> Value {
    let out = of_group(run(id, ("plan", "Plan for the week"), "raka", status, at, summary), "shop-team");
    if status == "failed" { in_circles(out) } else { out }
}

/// `--scene crew-schedule-circles`: both in the week.
pub fn schedule_scene(s: &mut State) {
    routines(s);
}

/// `--scene crew-schedule-circles-all`: both in "All routines".
pub fn schedule_all_scene(s: &mut State) {
    routines(s);
    s.crew_ui.feeds.all_routines = true;
}

/// `--scene crew-schedule-long-all`: the same with the longest reason there is.
pub fn schedule_long_scene(s: &mut State) {
    failed_for(s, "account_move_failed");
    s.crew_ui.feeds.all_routines = true;
}

/// `--scene crew-activity-circles`: both in Activity.
pub fn activity_scene(s: &mut State) {
    routines(s);
    s.crew.enter(CrewPage::Activity);
}

/// `--scene crew-routine-circles`: the panel of the group's.
pub fn panel_scene(s: &mut State) {
    routines(s);
    let runs = [of_plan("c2", "failed", today(9 * MINUTE), Value::Null), of_plan("c0", "succeeded", today(9 * HOUR - 7 * DAY), json!("Three posts"))];
    s.crew_ui.routines.fill(RunsOf::Routine("plan".into()), &json!({ "runs": runs }));
    s.crew_ui.routines.panel = Some("plan".into());
}
