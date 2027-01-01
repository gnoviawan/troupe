//! Scenes of the jobs that teammates go on with, as Today tells of them.

use serde_json::{Value, json};

use super::handoffs::Of;
use super::room_scenes::turn;
use super::routine_scenes::today;
use super::works_scenes::{at_end, at_work, job};
use crate::State;
use crate::ids::now_ms;

const MIN: i64 = 60_000;

/// A quiet day, with what the computer tells of `works` and of the chats in `sessions`. Mia has a
/// chat for Shop team too.
pub(crate) fn day_of(s: &mut State, works: &[Value], sessions: &Value) {
    super::today_scenes::crew(s);
    let mut members = json!(s.crew.members);
    let mia = members.as_array_mut().expect("members").iter_mut().find(|m| m["id"] == "mia").expect("Mia");
    mia["chats"] = json!([
        {"chatId": "crew-mia", "place": {"kind": "personal"}, "ended": false},
        {"chatId": "shop-mia", "place": {"kind": "group", "id": "shop-team"}, "ended": false},
    ]);
    s.crew.apply_watch(json!({"members": members, "groups": super::group_scenes::groups()})).expect("scene crew");
    super::today_scenes::an_empty_day(s);
    s.crew_works_watched(&json!({ "works": works }), false);
    s.rail.live.activity.replace(json!({ "sessions": sessions })).expect("scene activity");
}

/// Mia's job for Shop team, with `fields`. Raka looks up a part of it that she handed on in its
/// second round.
pub(crate) fn cafes(s: &mut State, fields: &Value) -> Value {
    let now = now_ms() as i64;
    let part = turn(4, "t-raka", "Raka", &json!({
        "cause": "handoff", "hop": 1, "fromTurnId": "t-mia-2", "fromMemberId": "mia", "fromMemberName": "Mia", "fromChatTurnId": "crew-t-mia-2",
        "title": "Prices from their Instagram", "state": "running", "chatId": "shop-raka", "createdAt": now - 4 * MIN, "startedAt": now - 4 * MIN,
        "finishedAt": null,
    }));
    s.crew_rooms_activity(&json!({"groups": [{"groupId": "shop-team", "running": 1, "lastAt": now - 4 * MIN}], "handoffsRev": 1}));
    s.crew_ui.hand_offs.fill(Of::Everyone, vec![serde_json::from_value(part).expect("scene turn")]);
    let done = |text: &str| json!({"text": text, "done": true, "found": "seen", "proof": "cafes.xlsx"});
    let mut out = at_work(&json!({
        "id": "cafes", "memberId": "mia", "chatId": "shop-mia", "groupId": "shop-team", "turnId": "crew-t-mia", "phase": null, "workingSince": null,
        "goal": "What six cafés nearby ask for a manual brew", "total": 6, "rounds": 2, "roundTurns": ["crew-t-mia-1", "crew-t-mia-2"],
        "parts": [done("Kopi Senja"), done("Ruang Seduh"), done("Teras Kopi"), {"text": "Three more", "done": false}],
    }));
    out.as_object_mut().expect("a job").extend(fields.as_object().expect("fields").clone());
    out
}

/// Bima at work, Nina who looks again in a while, and what Leo finished.
fn others() -> Vec<Value> {
    let now = now_ms() as i64;
    let mut sorted = at_end(&[json!({"text": "240 old emails", "done": true, "found": "unchecked"})]);
    let nina = job(&json!({
        "id": "rent", "memberId": "nina", "chatId": "crew-nina", "goal": "Pak Budi's answer about the rent", "total": null,
        "parts": [{"text": "The new price for a year", "done": false}],
        "state": "waiting", "nextAt": now + 90 * MIN, "rounds": 1, "answers": ["look_now", "stop"],
    }));
    sorted.as_object_mut().expect("a job").extend(
        json!({"id": "emails", "memberId": "leo", "chatId": "crew-leo", "goal": "Sort the old emails", "total": 1, "endedAt": today(0).max(now - 20 * MIN)})
            .as_object()
            .expect("fields")
            .clone(),
    );
    vec![nina, sorted]
}

/// `--scene crew-today-until`: Bima and Mia go on with a job each, Raka does a part of Mia's, and
/// Leo is at work on something else. Nina looks again later, and one job of his is done.
pub fn today_until_scene(s: &mut State) {
    day_of(s, &[], &json!({"crew-bima": {"busy": true}, "shop-raka": {"busy": true}, "crew-leo": {"busy": true}}));
    let mia = cafes(s, &json!({}));
    let works: Vec<Value> = [at_work(&json!({})), mia].into_iter().chain(others()).collect();
    s.crew_works_watched(&json!({ "works": works }), false);
}

/// `--scene crew-today-until-light`
pub fn today_until_light_scene(s: &mut State) {
    today_until_scene(s);
    s.dark = false;
}

/// `--scene crew-today-until-needs`: Bima's rounds are used up, and Mia asks something in Shop team.
pub fn today_until_needs_scene(s: &mut State) {
    day_of(s, &[], &json!({"crew-leo": {"busy": true}}));
    let mia = cafes(s, &json!({"state": "halted", "why": "asks", "said": "May I write to the three that have no menu online?", "answers": ["stop"]}));
    // Nobody does a part of it while she asks.
    s.crew_ui.hand_offs.fill(Of::Everyone, Vec::new());
    s.crew_rooms_activity(&json!({"groups": [], "handoffsRev": 1}));
    let bima = at_work(&json!({"state": "halted", "phase": null, "why": "limit", "rounds": 10, "workingSince": null, "answers": ["go_on", "stop"]}));
    let works: Vec<Value> = [bima, mia].into_iter().chain(others()).collect();
    s.crew_works_watched(&json!({ "works": works }), false);
}
