//! Scenes of a job that stands still, waits, or had many rounds, for the snapshot runner.

use model::crew::WorkspaceMode;
use serde_json::{Value, json};

use super::room_scenes::{asked, message, show, turn};
use super::works_scenes::{CHAT, FOUND_TWO, MINUTE, at_work, done, five, talk, works};
use crate::State;

/// What Bima said at the end of each round.
const ROUNDS: [&str; 3] = [
    "**Aceh Highland Coffee** sells at Rp 101.000 per kg, 15 kg at least. It is in the sheet.",
    "Two shops have no prices on their page, so I left them out and looked at Bener Meriah instead.",
    "**Bener Meriah Farmers** sells at Rp 96.000 per kg, 30 kg at least. That makes four.",
];

const ROUND_TURNS: [&str; 3] = ["crew-r1", "crew-r2", "crew-r3"];

/// Four of the five.
fn four() -> Vec<Value> {
    let mut parts = five();
    parts[2] = done("Aceh Highland Coffee, with prices", "seen", "suppliers.xlsx");
    parts[3] = done("Bener Meriah Farmers, with prices", "seen", "suppliers.xlsx");
    parts
}

/// The host's words that begin round `n`.
fn opening(n: i64) -> (String, &'static str, String, i64) {
    let at = crate::ids::now_ms() as i64 - (8 - 2 * n) * MINUTE;
    (format!("turn:crew-r{n}"), "user", format!("Round {n} of 10: Five suppliers for Gayo beans"), at)
}

/// The host's words that began each round, and what Bima answered.
fn said(s: &mut State) {
    let rows = ROUNDS.iter().zip(1..).flat_map(|(words, n)| {
        let opening = opening(n);
        let at = opening.3 + MINUTE;
        [opening, (format!("b{n}"), "agent", (*words).to_owned(), at)]
    });
    writes(s, rows);
}

fn writes(s: &mut State, rows: impl Iterator<Item = (String, &'static str, String, i64)>) {
    let messages = rows.map(|(id, role, words, at)| {
        let row = json!({"id": id, "role": role, "blocks": [{"type": "text", "text": words}], "streaming": false, "timestamp": at});
        serde_json::from_value(row).expect("scene message")
    });
    let messages: Vec<_> = messages.collect();
    s.session.chat.acp.messages.get_mut(CHAT).expect("the chat").extend(messages);
}

/// The job after its third round, with four of five, but for `fields`.
pub(crate) fn still(fields: &Value) -> Value {
    let mut out = at_work(&json!({
        "rev": 9, "state": "halted", "phase": null, "workingSince": null, "workedMs": 6 * MINUTE, "parts": four(), "answers": ["go_on", "stop"],
        "roundTurns": ROUND_TURNS,
    }));
    out.as_object_mut().expect("a job").extend(fields.as_object().expect("fields").clone());
    out
}

/// Bima's chat with his three rounds, and the job as `fields` have it.
pub(super) fn stands(s: &mut State, fields: &Value) {
    talk(s, false);
    said(s);
    works(s, &[still(fields)]);
}

/// `--scene crew-until-limit`: all rounds are used.
pub fn until_limit_scene(s: &mut State) {
    stands(s, &json!({"why": "limit", "rounds": 10}));
}

/// `--scene crew-until-stuck`: three rounds brought nothing new, and he says why.
pub fn until_stuck_scene(s: &mut State) {
    stands(s, &json!({"why": "stuck", "rounds": 7, "said": "The shops that are left show no prices."}));
}

/// `--scene crew-until-cannot`
pub fn until_cannot_scene(s: &mut State) {
    stands(s, &json!({"why": "cannot", "said": "There are only four shops that sell Gayo beans by the sack."}));
}

/// `--scene crew-until-asks`: he asked something in words.
pub fn until_asks_scene(s: &mut State) {
    stands(s, &json!({"why": "asks", "answers": ["stop"]}));
}

/// `--scene crew-until-needs-yes`: the third round waits for a yes, on the usual card.
pub fn until_needs_yes_scene(s: &mut State) {
    talk(s, true);
    said(s);
    s.session.chat.acp.messages.get_mut(CHAT).expect("the chat").pop();
    super::approval_scenes::supported(s);
    let mail = "Halo, berapa harga Gayo per kg untuk 20 kg? Salam, Dina";
    let mut request = super::approval_scenes::request("perm-price", "bima", CHAT, 1, "Ask Bener Meriah for prices", "mcp__gmail__send_reply", "gmail", Some(mail), None);
    request["turnId"] = json!("crew-r3");
    s.crew_ui.approvals.apply(&json!({"requests": [request]})).expect("scene request");
    works(s, &[at_work(&json!({"phase": "needs_you", "roundTurns": ROUND_TURNS}))]);
}

/// `--scene crew-until-waits`: he waits for a reply and looks again by himself.
pub fn until_waits_scene(s: &mut State) {
    let at = crate::ids::now_ms() as i64 + 90 * MINUTE;
    let said = "Waiting for the reply from Burni Telong Roasters.";
    stands(s, &json!({"state": "waiting", "said": said, "nextAt": at, "answers": ["look_now", "stop"]}));
}

/// `--scene crew-until-ai-limit`: it goes on by itself once the limit is over.
pub fn until_ai_limit_scene(s: &mut State) {
    let at = crate::ids::now_ms() as i64 + 90 * MINUTE;
    stands(s, &json!({"state": "waiting", "why": "ai_limit", "nextAt": at, "answers": ["stop"]}));
}

/// `--scene crew-until-failed`
pub fn until_failed_scene(s: &mut State) {
    stands(s, &json!({"why": "failed"}));
}

/// `--scene crew-until-restarted`: something may have been sent before the computer started again.
pub fn until_restarted_scene(s: &mut State) {
    stands(s, &json!({"why": "restarted"}));
}

/// `--scene crew-until-paused`: Bima is paused, so the next round does not begin.
pub fn until_paused_scene(s: &mut State) {
    stands(s, &json!({"state": "working", "answers": ["stop"]}));
    s.crew.members.iter_mut().find(|m| m.id == "bima").expect("Bima").paused = true;
}

/// `--scene crew-until-stopped`: the person stopped it.
pub fn until_stopped_scene(s: &mut State) {
    stands(s, &json!({"state": "ended", "why": "stopped", "answers": ["go_on"]}));
}

/// The job while its fourth round runs, but for `fields`.
pub(crate) fn fourth(fields: &Value) -> Value {
    let mut out = at_work(&json!({"rev": 10, "rounds": 4, "parts": four(), "roundTurns": ["crew-r1", "crew-r2", "crew-r3", "crew-r4"]}));
    out.as_object_mut().expect("a job").extend(fields.as_object().expect("fields").clone());
    out
}

/// `--scene crew-until-by-words`: the person's own words began the job, and its first round runs.
pub fn until_by_words_scene(s: &mut State) {
    talk(s, true);
    let words = "Find five suppliers for Gayo beans, with their prices.";
    works(s, &[at_work(&json!({"rounds": 1, "roundTurns": ["crew-r1"], "words": words}))]);
}

/// `--scene crew-until-rounds`: three rounds are over and the fourth runs. The first two stand
/// behind their row.
pub fn until_rounds_scene(s: &mut State) {
    talk(s, true);
    said(s);
    writes(s, [opening(4)].into_iter());
    works(s, &[fourth(&json!({}))]);
}

/// `--scene crew-until-rounds-open`
pub fn until_rounds_open_scene(s: &mut State) {
    until_rounds_scene(s);
    s.session.chat.reader.toggle_tool("crew-work-earlier-beans");
}

/// `--scene code-crew-until-rounds`: the same talk as a Code tab.
pub fn code_until_rounds_scene(s: &mut State) {
    super::code_scenes::with_project(s);
    until_rounds_scene(s);
    s.crew.mode = WorkspaceMode::Code;
    s.crew_ui.place_loaded = true;
    s.show_home_chat_in_code(CHAT);
}

/// The three rounds in Shop team, where Raka helped in the first.
fn in_group() -> Vec<Value> {
    let mut entries = vec![message("@Bima find five suppliers for Gayo beans.", &json!(["bima"])), turn(2, "t-bima", "Bima", &json!({"text": FOUND_TWO}))];
    // The host gives each round the turn before it.
    entries.extend(ROUNDS.iter().zip(["t-bima", "r1", "r2"]).zip(1..).map(|((words, before), n)| {
        let from = json!({"cause": "replies", "fromTurnId": before, "fromMemberId": "bima", "fromMemberName": "Bima", "text": words});
        turn(2 + n, &format!("r{n}"), "Bima", &from)
    }));
    let helped = json!({
        "cause": "handoff", "hop": 1, "fromTurnId": "r1", "fromMemberId": "bima", "fromMemberName": "Bima",
        "title": "Raka asks the shops on Instagram", "text": "Two of them answered me with a price.",
    });
    entries.push(turn(6, "t-raka", "Raka", &helped));
    entries
}

/// `--scene crew-group-until-rounds`: the same rounds in Shop team, while the fourth runs.
pub fn group_until_rounds_scene(s: &mut State) {
    let mut entries = in_group();
    let runs = json!({
        "cause": "replies", "fromTurnId": "r3", "fromMemberId": "bima", "fromMemberName": "Bima", "state": "running", "finishedAt": null,
    });
    entries.push(turn(7, "r4", "Bima", &runs));
    show(s, &entries, 1);
    works(s, &[fourth(&json!({"groupId": "shop-team", "turnId": "crew-t-bima"}))]);
}

/// `--scene crew-group-until-asked-often`: Raka and Mia asked each other as often as the group lets
/// them, so the job stands still and Nina asks whether they may go on.
pub fn group_until_asked_often_scene(s: &mut State) {
    let mut entries = in_group();
    let mut hand = |id: &str, from: (&str, &str), name: &str, title: &str, hop: i64| {
        entries.push(asked(6 + hop, id, from, name, title, &json!({"hop": hop, "text": "I can't find it."})));
    };
    hand("t-mia", ("r3", "Bima"), "Mia", "Ask the last shop for its price", 1);
    hand("t-raka-2", ("t-mia", "Mia"), "Raka", "Look on their Instagram", 2);
    hand("t-mia-2", ("t-raka-2", "Raka"), "Mia", "Write to them there", 3);
    let limit = json!({"cause": "cap", "canContinue": true, "text": "Mia and Raka asked each other for the last price, and neither has it."});
    entries.push(turn(10, "t-cap", "Nina", &limit));
    show(s, &entries, 0);
    works(s, &[still(&json!({"why": "hand_offs", "answers": ["stop"], "groupId": "shop-team", "turnId": "crew-t-bima"}))]);
}

/// `--scene crew-group-until-asks`: Bima asked something in words, and Nina leads the group.
pub fn group_until_asks_scene(s: &mut State) {
    let mut entries = in_group();
    entries[4]["text"] = json!("The last shop sells only by the sack of 50 kg. Does it count?");
    show(s, &entries, 0);
    works(s, &[still(&json!({"why": "asks", "answers": ["stop"], "groupId": "shop-team", "turnId": "crew-t-bima"}))]);
}
