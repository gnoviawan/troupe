//! Scenes of what a teammate remembered for the snapshot runner: the line under an answer in each
//! kind of chat, what it says after Undo, and where the notes in About → Memory come from.

use serde_json::{Value, json};

use super::about_state::MemoryStatus;
use super::room_scenes::{message, show, turn};
use crate::State;

const DAY: i64 = 86_400_000;

/// One change of Raka's notes; `fields` say what is different.
pub(crate) fn change(id: &str, rev: u64, chat: &str, turn: &str, fields: &Value) -> Value {
    let from = json!({"by": "member", "at": crate::ids::now_ms() as i64, "chatId": chat, "turnId": turn, "place": {"kind": "personal"}});
    let mut out = json!({
        "id": id, "rev": rev, "memberId": "raka", "kind": "added", "text": "Invoices go out on Fridays", "secret": false,
        "from": from, "undone": false, "canUndo": true,
    });
    for (key, field) in fields.as_object().expect("fields") {
        out[key] = field.clone();
    }
    out
}

fn told(s: &mut State, changes: &[Value]) {
    s.crew_remembered_watched(&json!({"changes": changes}), false);
}

/// One note with the first message of Raka's chat, three with the second.
fn raka(s: &mut State) {
    let of = |id, rev, turn, fields: Value| change(id, rev, "crew-raka", turn, &fields);
    told(
        s,
        &[
            of("c1", 1, "u1", json!({})),
            of("c2", 2, "u2", json!({"text": "The shop's photos are on the shared drive"})),
            of("c3", 3, "u2", json!({"text": "Post at 10:00", "before": "Post at 09:00", "kind": "changed"})),
            of("c4", 4, "u2", json!({"text": "Ask Bima before every post", "kind": "removed"})),
        ],
    );
}

/// `--scene crew-chat-remembered`: Raka's own chat, where one answer also has "Knows about", and the
/// list of what the second one changed is open.
pub fn chat_remembered_scene(s: &mut State) {
    super::chat_knows_scene(s);
    raka(s);
    s.session.chat.reader.toggle_tool("crew-remembered-crew-raka-u2");
}

/// `--scene crew-chat-remembered-undone`: a note that was taken back, and one that may be a password.
pub fn chat_remembered_undone_scene(s: &mut State) {
    super::chat_knows_scene(s);
    let secret = json!({"text": null, "secret": true});
    told(s, &[change("c1", 5, "crew-raka", "u1", &json!({"undone": true})), change("c2", 2, "crew-raka", "u2", &secret)]);
}

/// `--scene code-crew-chat-remembered`: the same chat as a Code tab.
pub fn code_chat_remembered_scene(s: &mut State) {
    super::code_chat_knows_scene(s);
    raka(s);
}

/// `--scene crew-group-remembered`: two answers in Shop team that left something.
pub fn group_remembered_scene(s: &mut State) {
    let personal = json!({"kind": "personal"});
    let entries = [
        message("@Raka the roast day is Thursday from now on. @Bima invoices go out on Fridays.", &json!(["raka", "bima"])),
        turn(2, "t-raka", "Raka", &json!({"text": "Got it, the next post says Thursday.", "lookedIn": [personal]})),
        turn(3, "t-bima", "Bima", &json!({"text": "Noted. I send them on Fridays."})),
    ];
    show(s, &entries, 0);
    let roast = json!({"text": "We roast on Thursday", "before": "We roast on Tuesday", "kind": "changed"});
    told(
        s,
        &[
            change("c1", 1, "crew-raka", "crew-t-raka", &roast),
            change("c2", 2, "crew-bima", "crew-t-bima", &json!({"memberId": "bima"})),
        ],
    );
}

/// `--scene crew-group-remembered-kept`: the same two in a Shop team that keeps to itself. Bima left two
/// notes, and their list is open.
pub fn group_remembered_kept_scene(s: &mut State) {
    group_remembered_scene(s);
    keeps_to_itself(s);
    let only = |fields: Value| {
        let mut fields = fields;
        fields["onlyIn"] = json!(["shop-team"]);
        fields
    };
    let bima = |text: &str| only(json!({"memberId": "bima", "text": text}));
    told(
        s,
        &[
            change("c1", 1, "crew-raka", "crew-t-raka", &only(json!({"text": "We roast on Thursday"}))),
            change("c2", 2, "crew-bima", "crew-t-bima", &bima("Invoices go out on Fridays")),
            change("c3", 3, "crew-bima", "crew-t-bima", &bima("The rent is due on the 5th")),
        ],
    );
    s.session.chat.reader.toggle_tool("crew-remembered-crew-bima-crew-t-bima");
}

fn keeps_to_itself(s: &mut State) {
    let group = s.crew.groups.iter_mut().find(|group| group.id == "shop-team").expect("Shop team");
    group.rest.insert("keepsToItself".to_owned(), Value::Bool(true));
}

/// `--scene crew-work-remembered`: the whole chat behind Raka's turn in Shop team.
pub fn work_remembered_scene(s: &mut State) {
    super::work_scene(s);
    told(s, &[change("c1", 1, "shop-raka", "crew-t-raka", &json!({"text": "The promo is never more than 80 bags"}))]);
}

/// `--scene crew-about-memory-from`: Mia's notes, from a group, from the person, and one that two
/// chats could have written.
pub fn memory_from_scene(s: &mut State) {
    super::about_memory_scene(s);
    let mut members = json!(s.crew.members);
    let mia = members.as_array_mut().expect("members").iter_mut().find(|m| m["id"] == "mia").expect("Mia");
    mia["chats"] = json!([{"chatId": "shop-mia", "place": {"kind": "group", "id": "shop-team"}, "ended": false}]);
    let groups = super::group_scenes::groups();
    s.crew.apply_watch(json!({"members": members, "groups": groups})).expect("scene crew");
    let now = crate::ids::now_ms() as i64;
    let shop = json!({"kind": "group", "id": "shop-team"});
    let from = [
        json!({"by": "member", "at": now - DAY, "chatId": "shop-mia", "turnId": "crew-t-mia", "place": shop}),
        json!({"by": "user", "at": now - 3 * DAY}),
        json!({"by": "unclear", "at": now - 20 * DAY}),
    ];
    let MemoryStatus::Ready(view) = &mut s.crew_ui.memory.status else { return };
    for (note, from) in view.notes.iter_mut().zip(from) {
        note.from = serde_json::from_value(from).ok();
    }
}

/// `--scene crew-about-memory-kept`: a note that only Shop team is told, one of Mia's user, and one of a
/// group that kept to itself and is gone.
pub fn memory_kept_scene(s: &mut State) {
    memory_from_scene(s);
    keeps_to_itself(s);
    let at = crate::ids::now_ms() as i64 - 20 * DAY;
    let gone = json!({"by": "member", "at": at, "chatId": "board-mia", "place": {"kind": "group", "id": "board"}});
    let MemoryStatus::Ready(view) = &mut s.crew_ui.memory.status else { return };
    view.notes[0].only_in = vec!["shop-team".to_owned()];
    view.notes[2].only_in = vec!["board".to_owned()];
    view.notes[2].from = serde_json::from_value(gone).ok();
}

/// `--scene crew-about-memory-alike`: three notes from the same group and day.
pub fn memory_alike_scene(s: &mut State) {
    memory_from_scene(s);
    let MemoryStatus::Ready(view) = &mut s.crew_ui.memory.status else { return };
    let first = view.notes[0].from.clone();
    for note in &mut view.notes {
        note.from.clone_from(&first);
    }
}

/// Nina asked Raka, who did it without a word.
#[cfg(test)]
pub(crate) fn group_silent_scene(s: &mut State) {
    let asked = json!({"cause": "handoff", "hop": 1, "fromTurnId": "t-nina", "fromMemberId": "nina", "fromMemberName": "Nina", "title": "Plan the posts"});
    let entries = [
        message("@Nina plan the week.", &json!(["nina"])),
        turn(2, "t-nina", "Nina", &json!({"text": "Raka plans the posts."})),
        turn(3, "t-raka", "Raka", &asked),
    ];
    show(s, &entries, 0);
}
