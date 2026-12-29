//! Scenes of what a teammate learned to do, for the snapshot runner: the line under an answer in each
//! kind of chat, new, changed, open and taken back, what they suggest, and a skill they followed.

use model::crew::{CrewPage, MemberChat, WorkspaceMode};
use serde_json::{Value, json};

use super::room_scenes::{message, show, turn};
use super::skill_scenes::{invoices, offer, words};
use crate::State;

/// Bima's own chat.
const CHAT: &str = "crew-bima";
const MINUTE: i64 = 60_000;
const BECAUSE: &str = "the total has to be on top";
const DONE: &str = "All eleven are in the folder Invoices, with the total on top. Shall I send them?";

fn lines() -> Value {
    let words = words("Put the total on top.");
    let texts = [&words["steps"], &words["lookOut"]].into_iter().flat_map(|part| part.as_array().expect("lines"));
    texts.map(|line| line["text"].clone()).collect()
}

/// "Monthly invoices" as Bima learned it in the turn `turn` of `chat`; `fields` say what is different.
pub(crate) fn change(id: &str, chat: &str, turn: &str, fields: &Value) -> Value {
    let from = json!({"by": "member", "at": 1, "chatId": chat, "turnId": turn});
    let mut out = json!({
        "id": id, "rev": 1, "memberId": "bima", "skillId": "invoices", "name": "Monthly invoices", "kind": "learned",
        "added": lines(), "removed": [], "because": BECAUSE, "from": from, "undone": false, "canUndo": true,
    });
    out.as_object_mut().expect("a change").extend(fields.as_object().expect("fields").clone());
    out
}

/// What the computer tells of Bima's skills; `fields` are his other ones.
pub(crate) fn known(skills: &[Value], changes: &[Value], fields: &Value) -> Value {
    let mut bima = json!({"memberId": "bima", "learns": true, "skills": skills, "offers": [], "lastUses": []});
    bima.as_object_mut().expect("a member").extend(fields.as_object().expect("fields").clone());
    json!({"members": [bima], "changes": changes})
}

/// Bima's own chat with these words, each with its id, who says it and how many minutes ago.
fn talk(s: &mut State, rows: &[(&str, &str, &str, i64)]) {
    super::group_scenes::crew(s, super::group_scenes::groups());
    s.session.status = client::link::Status::Live;
    s.crew.enter(CrewPage::Member { id: "bima".into() });
    s.crew.member_chat = MemberChat::Open { member_id: "bima".into(), chat_id: CHAT.into() };
    s.session.chat.loaded.insert(CHAT.into());
    let now = crate::ids::now_ms() as i64;
    let messages = rows.iter().map(|(id, role, words, ago)| {
        let blocks = json!([{"type": "text", "text": words}]);
        let row = json!({"id": id, "role": role, "blocks": blocks, "streaming": false, "timestamp": now - ago * MINUTE});
        serde_json::from_value(row).expect("scene message")
    });
    s.session.chat.acp.messages.insert(CHAT.into(), messages.collect());
    let session = json!({"id": CHAT, "agentId": "assistant", "status": "active", "title": null, "activeTurn": false});
    s.session.chat.acp.sessions.insert(CHAT.into(), serde_json::from_value(session).expect("scene session"));
}

fn asked_twice(s: &mut State) {
    talk(
        s,
        &[
            ("turn:u1", "user", "Make the invoices for November. The total has to be on top.", 40),
            ("a1", "agent", DONE, 32),
            ("turn:u2", "user", "Yes. And number them from now on, so that I can find one again.", 20),
            ("a2", "agent", "They are on their way. Each one has its number in the first line.", 18),
        ],
    );
}

/// `--scene crew-chat-learned`: a new skill under Bima's first answer.
pub fn learned_scene(s: &mut State) {
    asked_twice(s);
    s.crew_skills_watched(&known(&[invoices(&json!({}))], &[change("s1", CHAT, "u1", &json!({}))], &json!({})));
}

/// `--scene crew-chat-learned-open`: the same line with the steps, and why.
pub fn open_scene(s: &mut State) {
    learned_scene(s);
    s.session.chat.reader.toggle_tool("crew-learned-one-s1");
}

/// `--scene crew-chat-learned-changed`: one line of a skill is another one, and three of it are, both
/// open.
pub fn changed_scene(s: &mut State) {
    asked_twice(s);
    let one = json!({"kind": "changed", "added": ["Put the total on top."], "removed": ["Put the total at the end."]});
    let added = json!(["Give each one a number.", "Write the number in the first line.", "Keep the numbers in the sheet Orders."]);
    let three = json!({"kind": "changed", "added": added, "because": "number them from now on"});
    let changes = [change("s1", CHAT, "u1", &one), change("s2", CHAT, "u2", &three)];
    s.crew_skills_watched(&known(&[invoices(&json!({}))], &changes, &json!({})));
    for id in ["s1", "s2"] {
        s.session.chat.reader.toggle_tool(&format!("crew-learned-one-{id}"));
    }
}

/// `--scene crew-chat-learned-since`: a skill that was changed after it was learned, so the older
/// answer has the way to it in the place of Undo.
pub fn since_scene(s: &mut State) {
    asked_twice(s);
    let one = json!({"kind": "changed", "rev": 2, "added": ["Put the total on page 2."], "removed": ["Put the total on top."]});
    let changes = [change("s1", CHAT, "u1", &json!({"canUndo": false})), change("s2", CHAT, "u2", &one)];
    s.crew_skills_watched(&known(&[invoices(&json!({}))], &changes, &json!({})));
}

/// `--scene crew-chat-learned-undone`: a change that was taken back, and a new skill that was.
pub fn undone_scene(s: &mut State) {
    asked_twice(s);
    let back = json!({"kind": "changed", "undone": true, "rev": 2});
    let gone = json!({"skillId": "numbers", "name": "Number each invoice", "undone": true, "rev": 2});
    let changes = [change("s1", CHAT, "u1", &back), change("s2", CHAT, "u2", &gone)];
    s.crew_skills_watched(&known(&[invoices(&json!({}))], &changes, &json!({})));
}

/// `--scene crew-chat-teach`: the sheet a long press opens on Bima's last answer, with the press that
/// asks him to do it like this from now on.
pub fn teach_scene(s: &mut State) {
    asked_twice(s);
    s.crew_skills_watched(&known(&[], &[], &json!({})));
    s.open_message_sheet(ui::chat::MessageSheet {
        session: CHAT.to_owned(),
        message_id: "a2".to_owned(),
        reply: true,
        text: "They are on their way. Each one has its number in the first line.".to_owned(),
        excerpt: ui::markdown::Rendered::default(),
        edit: None,
        retry: false,
    });
}

/// `--scene code-crew-chat-learned`: the open line in a Code tab.
pub fn code_scene(s: &mut State) {
    super::code_scenes::with_project(s);
    open_scene(s);
    s.crew.mode = WorkspaceMode::Code;
    s.crew_ui.place_loaded = true;
    s.show_home_chat_in_code(CHAT);
}

/// `--scene crew-group-learned`: Bima learned it in Shop team, which keeps to itself.
pub fn group_scene(s: &mut State) {
    let entries = [
        message("@Bima make the invoices for November. The total has to be on top.", &json!(["bima"])),
        turn(2, "t-bima", "Bima", &json!({"text": DONE})),
    ];
    show(s, &entries, 0);
    let group = s.crew.groups.iter_mut().find(|group| group.id == "shop-team").expect("Shop team");
    group.rest.insert("keepsToItself".to_owned(), Value::Bool(true));
    let there = invoices(&json!({"onlyIn": "shop-team"}));
    s.crew_skills_watched(&known(&[there], &[change("s1", CHAT, "crew-t-bima", &json!({}))], &json!({})));
}

/// A new skill that Bima suggests in the turn `turn` of his chat, and that waits.
pub(crate) fn new_offer(id: &str, turn: &str, fields: &Value) -> Value {
    let from = json!({"by": "member", "at": 1, "chatId": CHAT, "turnId": turn});
    let mut out = offer(id, &json!({"skillId": null, "text": words("Put the total on top."), "added": lines(), "removed": [], "why": "ownIdea", "from": from}));
    out.as_object_mut().expect("a suggestion").extend(fields.as_object().expect("fields").clone());
    out
}

/// `--scene crew-chat-skill-offer`: a new skill under the first answer, and another line for one that
/// is there under the second.
pub fn offer_scene(s: &mut State) {
    asked_twice(s);
    let offers = [new_offer("offer-2", "u1", &json!({})), offer("offer-1", &json!({}))];
    s.crew_skills_watched(&known(&[invoices(&json!({}))], &[], &json!({"offers": offers})));
}

/// `--scene crew-chat-skill-offer-light`: the same in the light theme.
pub fn offer_light_scene(s: &mut State) {
    offer_scene(s);
    s.dark = false;
}

/// `--scene crew-chat-skill-kept`: the next time: what was kept is one line, and what was refused none.
pub fn kept_scene(s: &mut State) {
    asked_twice(s);
    let kept = new_offer("offer-2", "u1", &json!({"skillId": "invoices", "state": "kept", "added": []}));
    let refused = offer("offer-1", &json!({"state": "refused", "added": [], "removed": []}));
    s.crew_skills_watched(&known(&[invoices(&json!({}))], &[], &json!({"offers": [kept, refused]})));
}

/// `--scene crew-group-skill-answered`: three suggestions of one answer in Shop team, kept, refused and
/// not open any more, while the page stays open.
pub fn answered_scene(s: &mut State) {
    let entries = [
        message("@Bima make the invoices for November. The total has to be on top.", &json!(["bima"])),
        turn(2, "t-bima", "Bima", &json!({"text": DONE})),
    ];
    show(s, &entries, 0);
    let text = |name: &str| {
        let mut text = words("Put the total on top.");
        text["name"] = json!(name);
        text
    };
    let three = |states: [&str; 3]| {
        let of = |n: usize, name: &str, skill: Value| {
            new_offer(&format!("offer-{n}"), "crew-t-bima", &json!({"text": text(name), "skillId": skill, "state": states[n]}))
        };
        [of(0, "Monthly invoices", json!("invoices")), of(1, "Number each invoice", Value::Null), of(2, "Late payers", Value::Null)]
    };
    s.crew_skills_watched(&known(&[], &[], &json!({"offers": three(["open"; 3])})));
    s.crew_skill_offers_tick();
    s.crew_skills_watched(&known(&[invoices(&json!({}))], &[], &json!({"offers": three(["kept", "refused", "gone"])})));
}

/// `--scene crew-today-skill-offer`: both kinds wait on Today, under what the crew could do without
/// asking.
pub fn today_scene(s: &mut State) {
    super::offers_scene(s);
    let offers = [new_offer("offer-2", "u1", &json!({"text": thank_you()})), offer("offer-1", &json!({}))];
    s.crew_skills_watched(&known(&[invoices(&json!({}))], &[], &json!({"offers": offers})));
}

fn thank_you() -> Value {
    json!({
        "name": "Thank a new cafe", "when": "A cafe orders for the first time",
        "steps": [{"text": "Write a short mail in their own language.", "by": "member"}], "lookOut": [],
    })
}

/// A call of Bima's in his chat, `ago` ms ago.
fn call(id: &str, title: &str, kind: &str, status: &str, ago: i64) -> Value {
    json!({"toolCallId": id, "title": title, "kind": kind, "status": status, "timestamp": crate::ids::now_ms() as i64 - ago})
}

fn calls(s: &mut State, calls: &[Value]) {
    s.session.chat.acp.tool_calls.insert(CHAT.into(), serde_json::from_value(json!(calls)).expect("scene calls"));
}

/// That Bima opened "Monthly invoices" in the turn `turn`, `ago` ms ago.
pub(crate) fn followed(turn: &str, ago: i64) -> Value {
    let from = json!({"by": "member", "at": crate::ids::now_ms() as i64 - ago, "chatId": CHAT, "turnId": turn});
    json!({"skillId": "invoices", "name": "Monthly invoices", "from": from})
}

/// `--scene crew-chat-followed`: what Bima did for his second answer, open, with the skill he followed.
pub fn followed_scene(s: &mut State) {
    asked_twice(s);
    let steps = [
        call("c1", "mcp__troupe__crew_skill_read", "other", "completed", 19 * MINUTE + 30_000),
        call("c2", "Sheets · read Orders!A1:F40", "read", "completed", 19 * MINUTE),
        call("c3", "Gmail · send 11 mails", "other", "completed", 18 * MINUTE + 30_000),
    ];
    calls(s, &steps);
    s.crew_skills_watched(&known(&[invoices(&json!({}))], &[], &json!({"lastUses": [followed("u2", 19 * MINUTE + 30_000)]})));
    s.session.chat.reader.toggle_tool("crew-steps-crew-bima-c1");
}

/// `--scene crew-chat-learning`: Bima looked up how to do it, and writes something down now.
pub fn learning_scene(s: &mut State) {
    talk(s, &[("turn:u1", "user", "Make the invoices for November. The total has to be on top.", 3)]);
    let steps = [
        call("c1", "mcp__troupe__crew_skill_read", "other", "completed", 2 * MINUTE),
        call("c2", "mcp__troupe__crew_skill_save", "other", "in_progress", 10_000),
    ];
    calls(s, &steps);
    let session = json!({"id": CHAT, "agentId": "assistant", "status": "active", "title": null, "activeTurn": true, "openTurnId": "turn-u1"});
    s.session.chat.acp.sessions.insert(CHAT.into(), serde_json::from_value(session).expect("scene session"));
    s.crew_skills_watched(&known(&[invoices(&json!({}))], &[], &json!({"lastUses": [followed("u1", 2 * MINUTE)]})));
}
