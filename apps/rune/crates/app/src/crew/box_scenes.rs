//! Message box scenes for the snapshot runner: what the line under the words says in each case.

use serde_json::{json, Value};

use super::room_scenes::{group_chat_scene, group_waiting_scene};
use super::scenes::{simple_scene, working_scene};
use crate::State;

const GROUP: &str = "shop-team";

fn write(s: &mut State, words: &str) {
    s.crew_ui.rooms.group_mut(GROUP).draft.insert(words);
    s.group_draft_changed(GROUP);
}

fn name(s: &mut State, member: &str) {
    s.crew_ui.rooms.group_mut(GROUP).draft.insert("@");
    s.pick_group_mention(GROUP, member);
}

/// `--scene crew-group-draft`: two people are named, and one of them is at work.
pub fn group_draft_scene(s: &mut State) {
    group_waiting_scene(s);
    name(s, "nina");
    name(s, "mia");
    write(
        s,
        "the Gayo Wine from Tuesday goes to Pak Budi first, then to whoever ordered before Friday",
    );
}

/// `--scene crew-group-nobody`: words that nobody would get.
pub fn group_nobody_scene(s: &mut State) {
    group_chat_scene(s);
    s.crew.groups[0].lead = None;
    write(s, "Can somebody count the bags on the shelf?");
}

/// `--scene crew-group-only-words`: "+" was pressed.
pub fn group_only_words_scene(s: &mut State) {
    group_chat_scene(s);
    write(s, "This is the new label");
    s.crew_ui.rooms.group_mut(GROUP).only_words = true;
}

/// `--scene crew-group-send-failed`: the message did not go, and is still here.
pub fn group_send_failed_scene(s: &mut State) {
    group_chat_scene(s);
    write(s, "Close the promo at 80 bags.");
    s.crew_ui.rooms.group_mut(GROUP).error =
        Some("The connection dropped before this finished. Try again.".into());
}

/// `--scene crew-group-take-back`: the last message waits, and nobody has read it.
pub fn group_take_back_scene(s: &mut State) {
    group_chat_scene(s);
    let at = 1_797_675_300_000_i64;
    let entries: Vec<Value> = vec![
        json!({"kind": "message", "id": "m9", "seq": 40, "rev": 40, "groupId": GROUP, "at": at,
               "text": "@Bima order 20 kg of green beans for Tuesday.", "mentions": ["bima"]}),
        json!({"kind": "turn", "id": "t-order", "seq": 41, "rev": 41, "groupId": GROUP, "requestId": "m9", "memberId": "bima",
               "memberName": "Bima", "cause": "message", "hop": 0, "hopCap": 3, "state": "queued", "waiting": "busy",
               "chatId": "crew-bima", "createdAt": at}),
    ];
    s.crew_room_watched(
        "group:shop-team",
        &json!({"groupId": GROUP, "entries": entries}),
        true,
    );
}

/// `--scene crew-member-queued`: two messages wait until Mia is done.
pub fn member_queued_scene(s: &mut State) {
    working_scene(s);
    let waiting =
        |id: &str, words: &str| json!({"id": id, "blocks": [{"type": "text", "text": words}]});
    let queue = vec![
        waiting(
            "q1",
            "And ask Pak Budi whether the grinder arrived in one piece.",
        ),
        waiting("q2", "Send me the list of open orders when you are done."),
    ];
    s.session
        .chat
        .acp
        .prompt_queues
        .insert("crew-mia".into(), queue);
}

fn closed(s: &mut State, error: Option<&str>) {
    simple_scene(s);
    let session = json!({"id": "crew-mia", "agentId": "assistant", "status": "closed", "title": null, "activeTurn": false, "openTurnId": null});
    let mut session =
        serde_json::from_value::<model::acp::types::Session>(session).expect("scene session");
    session.last_error = error.map(|error| Some(error.to_owned()));
    s.session
        .chat
        .acp
        .sessions
        .insert("crew-mia".into(), session);
}

/// `--scene crew-stopped`: Mia's chat was closed, which is nothing to worry about.
pub fn stopped_scene(s: &mut State) {
    closed(s, None);
}

/// `--scene crew-stopped-failed`: her chat did not open again.
pub fn stopped_failed_scene(s: &mut State) {
    closed(
        s,
        Some("Resume failed: AcpTransportError: Resource not found"),
    );
}
