//! Scenes of a job that a teammate goes on with until it is done, for the snapshot runner: the card
//! under the answer it began with, as an offer, at work and done. `works_halt_scenes` has the rest.

use model::crew::{CrewPage, MemberChat, WorkspaceMode};
use serde_json::{Value, json};

use super::room_scenes::{message, show, turn};
use crate::State;

pub(super) const MINUTE: i64 = 60_000;
/// Bima's own chat, and the turn in which the job began.
pub(super) const CHAT: &str = "crew-bima";
pub(super) const FOUND_TWO: &str = "I have two of the five so far:\n\n- **Koperasi Gayo Mandiri**, Rp 98.000 per kg, 20 kg at least\n- **Takengon Beans**, Rp 104.000 per kg, 10 kg at least\n\nThree more write their prices only when somebody asks.";

fn part(text: &str) -> Value {
    json!({"text": text, "done": false})
}

/// A part that is done, with what proves it and what the computer found of that.
pub(super) fn done(text: &str, found: &str, proof: &str) -> Value {
    json!({"text": text, "done": true, "found": found, "proof": proof, "doneAt": 1})
}

pub(super) fn five() -> Vec<Value> {
    vec![
        done("Koperasi Gayo Mandiri, with prices", "seen", "suppliers.xlsx"),
        done("Takengon Beans, with prices", "seen", "https://takengon-beans.example/prices"),
        part("A third supplier"),
        part("A fourth supplier"),
        part("A fifth supplier"),
    ]
}

/// All five, the last of them on nothing but Bima's word.
fn all_five(last: &str) -> Vec<Value> {
    let mut parts = five();
    for (n, name) in [(2, "Aceh Highland Coffee, with prices"), (3, "Bener Meriah Farmers, with prices")] {
        parts[n] = done(name, "seen", "suppliers.xlsx");
    }
    parts[4] = done("Burni Telong Roasters, with prices", last, if last == "seen" { "suppliers.xlsx" } else { "They told me on the phone" });
    parts
}

/// The offer under Bima's first answer, but for `fields`.
pub(crate) fn job(fields: &Value) -> Value {
    let now = crate::ids::now_ms() as i64;
    let mut out = json!({
        "id": "beans", "rev": 1, "memberId": "bima", "chatId": CHAT, "turnId": "u1", "goal": "Five suppliers for Gayo beans",
        "total": 5, "parts": five(), "state": "offered", "rounds": 0, "roundsMax": 10, "roundTurns": [], "workedMs": 0,
        "answers": ["go_on", "no"], "createdAt": now - 9 * MINUTE,
    });
    out.as_object_mut().expect("a job").extend(fields.as_object().expect("fields").clone());
    out
}

/// The same job in its third round.
pub(crate) fn at_work(fields: &Value) -> Value {
    let since = crate::ids::now_ms() as i64 - 2 * MINUTE;
    let mut out = job(&json!({
        "rev": 6, "state": "working", "phase": "round", "rounds": 3, 
        "workedMs": 4 * MINUTE, "workingSince": since, "answers": ["stop"],
    }));
    out.as_object_mut().expect("a job").extend(fields.as_object().expect("fields").clone());
    out
}

/// The same job at its end.
pub(crate) fn at_end(parts: &[Value]) -> Value {
    let now = crate::ids::now_ms() as i64;
    job(&json!({
        "rev": 12, "state": "ended", "why": "done", "rounds": 7, "parts": parts, "workedMs": 24 * MINUTE, "answers": [], "endedAt": now - MINUTE,
    }))
}

/// What the computer tells of the jobs.
pub(super) fn works(s: &mut State, works: &[Value]) {
    s.session.status = client::link::Status::Live;
    s.crew_works_watched(&json!({"works": works}), false);
}

/// Bima's own chat. While he works, his chat says so.
pub(super) fn talk(s: &mut State, works_now: bool) {
    super::group_scenes::crew(s, super::group_scenes::groups());
    s.crew.enter(CrewPage::Member { id: "bima".into() });
    s.crew.member_chat = MemberChat::Open { member_id: "bima".into(), chat_id: CHAT.into() };
    s.session.chat.loaded.insert(CHAT.into());
    let now = crate::ids::now_ms() as i64;
    let rows = [
        ("turn:u1", "user", "Find five suppliers for Gayo beans, with their prices.", 12 * MINUTE),
        ("a1", "agent", FOUND_TWO, 9 * MINUTE),
    ];
    let messages = rows.into_iter().map(|(id, role, words, ago)| {
        let blocks = json!([{"type": "text", "text": words}]);
        let row = json!({"id": id, "role": role, "blocks": blocks, "streaming": false, "timestamp": now - ago});
        serde_json::from_value(row).expect("scene message")
    });
    s.session.chat.acp.messages.insert(CHAT.into(), messages.collect());
    let mut session = json!({"id": CHAT, "agentId": "assistant", "status": "active", "title": null, "activeTurn": works_now});
    if works_now {
        session["openTurnId"] = json!("turn-r3");
    }
    s.session.chat.acp.sessions.insert(CHAT.into(), serde_json::from_value(session).expect("scene session"));
}

/// The next thing the person wrote, which stands under the card.
pub(crate) fn until_next(s: &mut State) {
    let row = json!({"id": "turn:u2", "role": "user", "blocks": [{"type": "text", "text": "How much is a sack at the first one?"}],
        "streaming": false, "timestamp": crate::ids::now_ms() as i64 - MINUTE});
    let next = serde_json::from_value(row).expect("scene message");
    s.session.chat.acp.messages.get_mut(CHAT).expect("the chat").push(next);
}

/// `--scene crew-until-offer`: Bima found two of five and can go on.
pub fn until_offer_scene(s: &mut State) {
    talk(s, false);
    works(s, &[job(&json!({}))]);
}

/// `--scene crew-until-offer-light`
pub fn until_offer_light_scene(s: &mut State) {
    until_offer_scene(s);
    s.dark = false;
}

/// `--scene crew-until-offer-rounds`: the menu with how many rounds the offer allows.
pub fn until_offer_rounds_scene(s: &mut State) {
    until_offer_scene(s);
    s.open_work_rounds("beans");
}

/// `--scene crew-until-working`: his third round runs.
pub fn until_working_scene(s: &mut State) {
    talk(s, true);
    works(s, &[at_work(&json!({}))]);
}

/// `--scene crew-until-between`: one round is over and the next has not begun.
pub fn until_between_scene(s: &mut State) {
    talk(s, false);
    works(s, &[at_work(&json!({"phase": null, "workingSince": null, "workedMs": 6 * MINUTE}))]);
}

/// `--scene crew-until-working-many`: twenty suppliers, of which twelve are done and behind one row.
pub fn until_working_many_scene(s: &mut State) {
    talk(s, true);
    let parts: Vec<Value> = (1..=20)
        .map(|n| if n <= 12 { done(&format!("Supplier {n}"), "seen", "suppliers.xlsx") } else { part(&format!("Supplier {n}")) })
        .collect();
    works(s, &[at_work(&json!({"goal": "Twenty suppliers for Gayo beans", "total": 20, "parts": parts}))]);
}

/// `--scene crew-until-proof`: what proves each of three parts: a page, a file, and only his word.
pub fn until_proof_scene(s: &mut State) {
    talk(s, false);
    let chat = json!({"sessionId": CHAT, "projectId": "__unassigned__", "title": "Bima", "lastActivityAt": 0.0, "cwd": "/home/owner/.troupe/crew/bima"});
    s.session.chats.replace(vec![serde_json::from_value(chat).expect("scene chat")]);
    works(s, &[at_end(&all_five("unchecked"))]);
    for n in [0, 1, 4] {
        s.session.chat.reader.toggle_tool(&format!("crew-work-part-beans-{n}"));
    }
}

/// `--scene crew-until-last-look`: he calls it done and looks at it once more.
pub fn until_last_look_scene(s: &mut State) {
    talk(s, true);
    works(s, &[at_work(&json!({"phase": "last_look", "rounds": 7, "parts": all_five("seen")}))]);
}

/// `--scene crew-until-done`: all five, and the computer found the proof of each.
pub fn until_done_scene(s: &mut State) {
    talk(s, false);
    works(s, &[at_end(&all_five("seen"))]);
}

/// `--scene crew-until-done-unchecked`: all five, one of them only on his word.
pub fn until_done_unchecked_scene(s: &mut State) {
    talk(s, false);
    works(s, &[at_end(&all_five("unchecked"))]);
}

/// `--scene crew-until-left`: the person wrote on and left the offer, which is one line now.
pub fn until_left_scene(s: &mut State) {
    talk(s, false);
    until_next(s);
    works(s, &[job(&json!({"rev": 2, "state": "ended", "why": "declined", "answers": ["go_on"]}))]);
}

/// `--scene code-crew-until`: the offer in the same chat as a Code tab.
pub fn code_until_scene(s: &mut State) {
    super::code_scenes::with_project(s);
    until_offer_scene(s);
    s.crew.mode = WorkspaceMode::Code;
    s.crew_ui.place_loaded = true;
    s.show_home_chat_in_code(CHAT);
}

/// `--scene crew-group-until`: the offer under Bima's answer in Shop team.
pub fn group_until_scene(s: &mut State) {
    let entries = [message("@Bima find five suppliers for Gayo beans.", &json!(["bima"])), turn(2, "t-bima", "Bima", &json!({"text": FOUND_TWO}))];
    show(s, &entries, 0);
    works(s, &[job(&json!({"groupId": "shop-team", "turnId": "crew-t-bima"}))]);
}
