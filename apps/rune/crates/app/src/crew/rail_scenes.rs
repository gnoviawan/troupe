//! Scenes of the rail for the snapshot runner: every mark a row can have, open and folded, on a
//! computer and in a phone's list, in both workspaces.

use model::crew::{CrewPage, WorkspaceMode};
use serde_json::{json, Value};

use super::routine_scenes::today;
use crate::State;

const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;

/// Shop team has Raka's request, Month-end works, only Leo is left in the third group, and in the
/// last one somebody answered while you were away. The first two are unread too, and say what
/// matters more.
fn groups(s: &mut State) {
    super::group_approval_scene(s);
    let mut groups = super::group_scenes::groups();
    let list = groups.as_array_mut().expect("scene groups");
    list.insert(
        2,
        json!({"id": "suppliers", "name": "Suppliers and deliveries in December", "members": ["leo"], "lead": "leo",
               "brief": "", "hopCap": 3, "approvals": "ask", "archived": false}),
    );
    list.insert(
        3,
        json!({"id": "market", "name": "Market stall", "members": ["nina", "mia"], "lead": "nina",
               "brief": "", "hopCap": 3, "approvals": "ask", "archived": false}),
    );
    s.crew.groups = serde_json::from_value(groups).expect("scene groups");
    s.crew_rooms_activity(&json!({"groups": [
        {"groupId": "shop-team", "running": 2, "lastAt": today(9 * HOUR), "unread": true, "readRev": 1, "saidRev": 3},
        {"groupId": "month-end", "running": 1, "lastAt": today(8 * HOUR), "unread": true, "readRev": 7, "saidRev": 9},
        {"groupId": "suppliers", "running": 0, "lastAt": today(14 * HOUR) - 3 * DAY, "unread": false, "readRev": 5, "saidRev": 5},
        {"groupId": "market", "running": 0, "lastAt": today(7 * HOUR), "unread": true, "readRev": 11, "saidRev": 14},
    ], "handoffsRev": 1}));
}

/// Nina answered while you were away, Raka needs you, Mia works, Bima wrote this morning, Leo is
/// paused, and Sari was just hired.
fn crew(s: &mut State) {
    groups(s);
    let sari = json!({"id": "sari", "name": "Sari", "title": "Product photos", "avatar": "face2:5.5.0.0.5",
        "brain": {"agentId": "assistant"}, "chatId": "crew-sari", "createdAt": crate::ids::now_ms() as u64 - 60_000});
    s.crew
        .members
        .push(serde_json::from_value(sari).expect("scene member"));
    s.crew
        .members
        .iter_mut()
        .filter(|m| m.id == "leo")
        .for_each(|m| m.paused = true);
    let turn_end = json!({"seq": 9, "logEpoch": "a"});
    s.rail
        .live
        .activity
        .replace(json!({"sessions": {
            "crew-nina": {"unread": true, "turnEnd": turn_end},
            "crew-raka": {"busy": true, "needsYou": true},
            "crew-mia": {"busy": true},
        }}))
        .expect("scene activity");
    let hired = today(0) - 40 * DAY;
    let chat = |id: &str, at: i64| -> Value {
        json!({"sessionId": format!("crew-{id}"), "title": id, "kind": "crew", "createdAt": hired, "lastActivityAt": at})
    };
    let chats = json!([
        chat("nina", today(9 * HOUR + HOUR / 2)),
        chat("raka", today(9 * HOUR)),
        chat("mia", today(9 * HOUR)),
        chat("bima", today(10 * HOUR + HOUR / 6)),
        chat("leo", today(16 * HOUR) - 4 * DAY),
    ]);
    s.session
        .chats
        .replace(serde_json::from_value(chats).expect("scene chats"));
    s.crew.enter(CrewPage::Today);
}

/// `--scene crew-rail`: the open rail.
pub fn rail_scene(s: &mut State) {
    crew(s);
}

/// `--scene crew-rail-light`: the same in light mode.
pub fn rail_light_scene(s: &mut State) {
    rail_scene(s);
    s.dark = false;
}

/// `--scene crew-rail-folded`: the same rail as a column of icons and faces.
pub fn rail_folded_scene(s: &mut State) {
    crew(s);
    s.layout.record.rail_expanded = false;
}

/// `--scene crew-rail-phone`: the same people and groups as a phone's Crew page.
pub fn rail_phone_scene(s: &mut State) {
    crew(s);
    s.open_phone_people();
}

/// `--scene code-crew-rail`: the same people and groups in Code's rail.
pub fn code_rail_scene(s: &mut State) {
    super::code_groups_scene(s);
    crew(s);
    s.crew.mode = WorkspaceMode::Code;
}

/// `--scene code-crew-rail-folded`: Code's rail as a column.
pub fn code_rail_folded_scene(s: &mut State) {
    code_rail_scene(s);
    s.layout.record.rail_expanded = false;
}
