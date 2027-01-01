//! Snapshot scenes of Today as a whole: a busy day, a quiet one, a paused crew, and what it says
//! before the computer has answered.

use model::crew::CrewPage;
use model::crew_requests::Heard;
use model::crew_routines::Status;
use serde_json::{Value, json};

use super::routine_scenes::{of_group, routine, run, show, show_both, today};
use super::routines::RunsOf;
use crate::State;
use crate::ids::now_ms;

const MIN: i64 = 60_000;
const HOUR: i64 = 60 * MIN;
const DAY: i64 = 24 * HOUR;

/// Six teammates who have worked here for a while, and Shop team.
pub(super) fn crew(s: &mut State) {
    super::shell_scene(s);
    s.layout.record.rail_width = 248.0;
    let member = |id: &str, name: &str, face: &str, job: &str| {
        json!({"id": id, "name": name, "avatar": face, "title": job, "brain": {"agentId": "assistant"},
            "chatId": format!("crew-{id}"), "createdAt": (now_ms() as i64 - 40 * DAY)})
    };
    let mut raka = member("raka", "Raka", "face2:2.1.0.1.3", "Instagram");
    raka["chats"] = json!([
        {"chatId": "crew-raka", "place": {"kind": "personal"}, "ended": false},
        {"chatId": "shop-raka", "place": {"kind": "group", "id": "shop-team"}, "ended": false},
    ]);
    s.crew
        .apply_watch(json!({
            "members": [
                member("nina", "Nina", "face2:0.0.1.1.1", "Chief of staff"),
                member("mia", "Mia", "face2:1.3.0.0.4", "Customer chat"),
                raka,
                member("bima", "Bima", "face2:3.2.1.0.2", "Bookkeeping"),
                member("sari", "Sari", "face2:2.6.0.0.3", "Writer"),
                member("leo", "Leo", "leo", "Inbox"),
            ],
            "groups": super::group_scenes::groups(),
        }))
        .expect("scene crew");
    s.crew.enter(CrewPage::Today);
}

fn routines() -> Vec<Value> {
    vec![
        routine("sweep", "leo", "Morning inbox sweep", "0 8 * * *", today(DAY + 8 * HOUR)),
        routine("unpaid", "bima", "Chase the invoices nobody paid since last month", "0 9 * * *", today(DAY + 9 * HOUR)),
        routine("sales", "bima", "Weekly sales", "0 9 * * 1", today(4 * DAY + 9 * HOUR)),
        routine("promo", "raka", "Weekend promo", "0 10 * * 6", today(5 * DAY + 10 * HOUR)),
    ]
}

fn done(more: Vec<Value>) -> Value {
    let ran = |id: &str, routine: (&str, &str), member: &str, at: i64| run(id, routine, member, "succeeded", at, json!("42 emails"));
    let mut runs = more;
    runs.extend((0..4).map(|n| ran(&format!("d{n}"), ("replies", "Answer new questions"), "mia", today(n * 10 * MIN))));
    runs.push(ran("sweep", ("sweep", "Morning inbox sweep"), "leo", today(0)));
    runs.push(ran("match", ("match", "Match payments to invoices"), "bima", today(0)));
    json!({ "runs": runs })
}

/// A day's routines and runs for the members that a scene has.
pub(super) fn a_day(s: &mut State) {
    let of_the_crew = |s: &State, row: &Value| s.crew.members.iter().any(|m| row["memberId"] == m.id);
    let planned: Vec<Value> = routines().into_iter().filter(|row| of_the_crew(s, row)).collect();
    show(s, planned);
    let mut ran = done(Vec::new());
    ran["runs"].as_array_mut().expect("scene runs").retain(|row| of_the_crew(s, row));
    s.crew_ui.routines.fill(RunsOf::Today, &ran);
}

/// Two routines of Mia's on each of the next days.
pub(super) fn a_week(s: &mut State) {
    let daily = |id: &str, name: &str, cron: &str, hour: i64| {
        let mut out = routine(id, "mia", name, cron, 0);
        out["upcoming"] = json!((1..=6).map(|day| today(day * DAY + hour * HOUR)).collect::<Vec<i64>>());
        out
    };
    show(s, vec![daily("sweep", "Morning inbox sweep", "0 7 * * *", 7), daily("orders", "Check the new orders", "0 16 * * *", 16)]);
}

/// Nothing planned and nothing done yet.
pub(super) fn an_empty_day(s: &mut State) {
    show(s, Vec::new());
    s.crew_ui.routines.fill(RunsOf::Today, &json!({ "runs": [] }));
}

/// `--scene crew-today-waiting`: three to approve on a day like any other.
pub fn today_waiting_day_scene(s: &mut State) {
    super::today_waiting_scene(s);
    a_day(s);
}

/// `--scene crew-today-busy`: a question, one in a group, two at work, and a chat of a project
/// that is nobody's here.
pub fn today_busy_scene(s: &mut State) {
    crew(s);
    show(s, routines());
    let now = now_ms() as i64;
    let sweep = run("now", ("stock", "Count what is left of the Gayo beans"), "bima", "running", now - 6 * MIN, Value::Null);
    s.crew_ui.routines.fill(RunsOf::Today, &done(vec![sweep]));
    let question = json!({
        "questionId": "q-sari", "agentId": "assistant", "sessionId": "crew-sari",
        "question": "Should the newsletter go out before or after the weekend promo?",
        "options": [{"value": "before", "label": "Before"}, {"value": "after", "label": "After"}],
    });
    let question = serde_json::from_value(question).expect("scene question");
    s.session.chat.acp.pending_questions.insert("q-sari".into(), question);
    s.rail
        .live
        .activity
        .replace(json!({"sessions": {
            "crew-sari": {"busy": true, "needsYou": true},
            "shop-raka": {"busy": true, "needsYou": true},
            "crew-bima": {"busy": true},
            "crew-leo": {"busy": true},
            "a-project-chat": {"busy": true, "needsYou": true},
        }}))
        .expect("scene activity");
}

pub fn today_busy_light_scene(s: &mut State) {
    today_busy_scene(s);
    s.dark = false;
}

/// `--scene crew-today-menu`: the phone's menu beside the headline. A desktop window has its
/// button in the bar.
pub fn today_menu_scene(s: &mut State) {
    today_busy_scene(s);
    s.overlays.open(super::today::MENU);
}

/// `--scene crew-today-quiet`: nobody needs you, nothing runs and nothing is planned.
pub fn today_quiet_scene(s: &mut State) {
    crew(s);
    an_empty_day(s);
}

/// `--scene crew-today-group-routine`: Shop team's plan is next, and what it wrote this morning is done.
pub fn today_group_routine_scene(s: &mut State) {
    const PLAN: (&str, &str) = ("plan", "Plan for the week");
    crew(s);
    let plan = routine(PLAN.0, "", PLAN.1, "0 7 * * 1", today(DAY + 7 * HOUR));
    show_both(s, routines(), vec![of_group(plan, "shop-team")]);
    let ran = run("g1", PLAN, "", "succeeded", today(9 * MIN), json!("Three posts, and the market on Saturday"));
    s.crew_ui.routines.fill(RunsOf::Today, &done(vec![of_group(ran, "shop-team")]));
}

/// A crew that was paused two days ago, with `more` runs of before.
fn paused(s: &mut State, more: Vec<Value>) {
    crew(s);
    show(s, routines());
    let skipped = |routine: (&str, &str), member: &str, day: i64, hour: i64| {
        let mut out = run(&format!("s{}-{day}", routine.0), routine, member, "skipped", today(day * DAY + hour * HOUR), Value::Null);
        out["stopReason"] = json!("paused");
        out
    };
    let sweep = |day| skipped(("sweep", "Morning inbox sweep"), "leo", day, 8);
    let unpaid = |day| skipped(("unpaid", "Chase the invoices nobody paid since last month"), "bima", day, 9);
    let promo = skipped(("promo", "Weekend promo"), "raka", -2, 10);
    let sales = skipped(("sales", "Weekly sales"), "bima", -2, 7);
    let mut runs = vec![sweep(-1), sweep(-2), unpaid(-1), unpaid(-2), promo, sales];
    runs.extend(more);
    s.crew_ui.routines.fill(RunsOf::Today, &json!({ "runs": runs }));
    s.crew.paused_until = Some(now_ms() as u64 + 86_400_000);
}

/// `--scene crew-today-paused`: a full page whose crew starts nothing, with what the pause skipped.
pub fn today_paused_scene(s: &mut State) {
    let before = run("before", ("sweep", "Morning inbox sweep"), "leo", "succeeded", today(-3 * DAY + 8 * HOUR), json!("42 emails"));
    paused(s, vec![before]);
}

/// `--scene crew-today-paused-light`: the same in light mode, on a day with something done.
pub fn today_paused_light_scene(s: &mut State) {
    let mut by_hand = run("by-hand", ("sales", "Weekly sales"), "bima", "succeeded", today(0), json!("Up 4%"));
    by_hand["trigger"] = json!("manual");
    paused(s, vec![by_hand]);
    s.dark = false;
}

/// `--scene crew-today-checking`: the crew and its routines are read, who needs the user is not.
pub fn today_checking_scene(s: &mut State) {
    crew(s);
    show(s, routines());
    s.crew_ui.routines.fill(RunsOf::Today, &done(Vec::new()));
    s.crew_ui.approvals.heard = Heard::Nothing;
}

/// `--scene crew-today-link-back`: the busy day after a link came back. The rows are of before it, and
/// the headline and the numbers over them stay as they were.
pub fn today_link_back_scene(s: &mut State) {
    today_busy_scene(s);
    s.crew_link_back();
}

/// `--scene crew-today-routines-loading`: the routines are on their way.
pub fn today_routines_loading_scene(s: &mut State) {
    crew(s);
    s.crew_ui.routines.list.status = Status::Loading;
}

/// `--scene crew-today-routines-failed`: they could not be read, so nothing is known of today's
/// runs either.
pub fn today_routines_failed_scene(s: &mut State) {
    crew(s);
    s.crew_ui.routines.list.status = Status::Error("The computer did not answer.".to_owned());
}
