//! Message box scenes for the snapshot runner: what the line under the words says in each case.

use serde_json::{json, Value};
use ui::composer::Attachment;

use super::room_scenes::{group_chat_scene, group_waiting_scene};
use super::rooms::RoomCall;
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

/// `--scene crew-group-only-words`: "+" was pressed, and the computer takes no files yet.
pub fn group_only_words_scene(s: &mut State) {
    group_chat_scene(s);
    write(s, "This is the new label");
    s.crew_ui.rooms.group_mut(GROUP).note = Some(model::crew_box_words::ONLY_WORDS);
}

/// `--scene crew-group-send-failed`: the message did not go, and is still here.
pub fn group_send_failed_scene(s: &mut State) {
    group_chat_scene(s);
    write(s, "Close the promo at 80 bags.");
    s.crew_ui.rooms.group_mut(GROUP).error =
        Some("The connection dropped before this finished. Try again.".into());
}

/// The last message of the group: these words, and a turn in `state` for each member it is for.
fn last(s: &mut State, words: &str, asked: &[(&str, &str, &str)]) {
    let at = 1_797_675_300_000_i64;
    let mentions: Vec<&str> = asked.iter().map(|(id, ..)| *id).collect();
    let mut entries = vec![
        json!({"kind": "message", "id": "m9", "seq": 40, "rev": 40, "groupId": GROUP, "at": at,
               "text": words, "mentions": mentions}),
    ];
    for (seq, (id, name, state)) in (41..).zip(asked) {
        let started = (*state == "running").then_some(at);
        entries.push(json!({
            "kind": "turn", "id": format!("t9-{id}"), "seq": seq, "rev": seq, "groupId": GROUP, "requestId": "m9",
            "memberId": id, "memberName": name, "cause": "message", "hop": 0, "hopCap": 3, "state": state,
            "chatId": format!("crew-{id}"), "createdAt": at, "startedAt": started,
        }));
    }
    let delta: Value = json!({"groupId": GROUP, "entries": entries});
    s.crew_room_watched("group:shop-team", &delta, true);
}

/// `--scene crew-group-take-back`: the last message waits, and nobody has read it.
pub fn group_take_back_scene(s: &mut State) {
    group_chat_scene(s);
    last(
        s,
        "@Bima order 20 kg of green beans for Tuesday.",
        &[("bima", "Bima", "queued")],
    );
}

/// `--scene crew-group-read-already`: "Take it back" came too late for Mia.
pub fn group_read_already_scene(s: &mut State) {
    group_chat_scene(s);
    last(
        s,
        "@Mia @Bima we close at 15:00 on Friday, tell the regulars and move the roasting.",
        &[("mia", "Mia", "running"), ("bima", "Bima", "queued")],
    );
    let call = RoomCall::TakeBack {
        group: GROUP.into(),
        message: "m9".into(),
    };
    let read = json!({"takenBack": false, "readBy": [{"memberId": "mia", "memberName": "Mia"}]});
    s.crew_room_reply(call, 0, Ok(Some(read)));
}

/// `--scene crew-group-words-back`: a message is back, and something else is being written.
pub fn group_words_back_scene(s: &mut State) {
    group_chat_scene(s);
    write(s, "Can somebody count the bags on the shelf?");
    s.crew_ui.rooms.group_mut(GROUP).back =
        Some("@Bima order 20 kg of green beans for Tuesday.".into());
}

/// `--scene crew-group-files-back`: the same with a message that had two files.
pub fn group_files_back_scene(s: &mut State) {
    group_words_back_scene(s);
    let sheet = |name: &str| Attachment::FileEmbed {
        id: name.to_owned(),
        name: name.to_owned(),
        mime_type: "text/csv".into(),
        text: "customer,bags".into(),
        size: 13,
    };
    s.crew_ui.rooms.group_mut(GROUP).back_files = vec![sheet("orders.csv"), sheet("stock.csv")];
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

/// `--scene crew-stopped-details`: the same, with what the computer said under Details.
pub fn stopped_details_scene(s: &mut State) {
    stopped_failed_scene(s);
    let mia = s.session.chat.acp.sessions.get_mut("crew-mia");
    mia.expect("the scene's chat").last_error_code = Some(Some(-32002.0));
    let open = &mut s.session.chat.reader.error_details;
    open.insert("crew-mia".to_owned());
}

/// `--scene crew-stopped-signed-out`: the AI Mia thinks with is not signed in.
pub fn stopped_signed_out_scene(s: &mut State) {
    closed(
        s,
        Some("Resume failed: Authentication required. Please run /login"),
    );
    let mia = s.crew.members.iter_mut().find(|m| m.id == "mia");
    let brain = json!({"agentId": "claude-acp"});
    mia.expect("the scene's teammate")
        .rest
        .insert("brain".into(), brain);
}

/// `--scene crew-stopped-model-gone`: the model she thinks with is gone.
pub fn stopped_model_gone_scene(s: &mut State) {
    closed(
        s,
        Some("Resume failed: the selected model does not exist or you do not have access to it"),
    );
}
