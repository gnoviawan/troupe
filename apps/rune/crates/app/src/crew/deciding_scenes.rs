//! Snapshot scenes of a group in which everybody reads a message and answers by their role.

use model::crew_groups::Answers;
use serde_json::{Value, json};

use super::{at, message, show, turn, with, writing};
use crate::State;

const GROUP: &str = "shop-team";
const ASK: &str = "Gayo Wine is 20% off on Saturday. What do we still need before Friday?";
const POST: &str = "The post for Friday 10:00 is ready. I still need a photo of the new bag by Thursday.";
const REGULARS: &str = "46 regulars get it on Friday morning. The words are ready, so you only need to say yes.";

/// What `name` does with the message that everybody heard.
fn heard(seq: i64, name: &str, fields: &Value) -> Value {
    let all = json!({"mayPass": true, "createdAt": at(0), "startedAt": at(0), "finishedAt": at(0) + 12_000 + seq * 1_000});
    turn(seq, &format!("t-{}", name.to_lowercase()), name, &with(all, fields))
}

fn decides(seq: i64, name: &str) -> Value {
    heard(seq, name, &json!({"state": "running", "finishedAt": null}))
}

fn passed(seq: i64, name: &str) -> Value {
    heard(seq, name, &json!({"quiet": true}))
}

/// `--scene crew-group-deciding`: three read the message, and Bima was at work and is left out.
pub fn three(s: &mut State) {
    let entries = [message(ASK, &json!([])), passed(5, "Bima"), decides(2, "Nina"), decides(3, "Raka"), decides(4, "Mia")];
    show(s, &entries, 3);
}

/// `--scene crew-group-deciding-light`.
pub fn three_light(s: &mut State) {
    three(s);
    s.dark = false;
}

/// `--scene crew-group-deciding-pair`: two read it, and Raka had nothing to add.
pub fn two(s: &mut State) {
    let entries = [message(ASK, &json!([])), decides(2, "Nina"), passed(3, "Raka"), decides(4, "Mia"), passed(5, "Bima")];
    show(s, &entries, 2);
}

/// `--scene crew-group-deciding-many-light`.
pub fn many_light(s: &mut State) {
    many(s);
    s.dark = false;
}

/// `--scene crew-group-deciding-many`: eight read it, of whom two wait for a place.
pub fn many(s: &mut State) {
    show(s, &[], 8);
    let more = [("sari", "Sari", "Roasting"), ("dimas", "Dimas", "Delivery"), ("wulan", "Wulan", "Wholesale")];
    for (id, name, job) in more {
        let mut member = s.crew.members[0].clone();
        (member.id, member.name, member.job) = (id.to_owned(), name.to_owned(), job.to_owned());
        s.crew.members.push(member);
    }
    let names = ["Nina", "Raka", "Mia", "Bima", "Leo", "Sari", "Dimas", "Wulan"];
    for group in s.crew.groups.iter_mut().filter(|group| group.id == GROUP) {
        group.members = names.iter().map(|name| name.to_lowercase()).collect();
    }
    let mut entries = vec![message(ASK, &json!([]))];
    entries.extend((2..).zip(names).map(|(seq, name)| {
        let waits = json!({"state": "queued", "waiting": "busy", "waitsFor": "host", "working": 6, "startedAt": null, "finishedAt": null});
        if seq > 7 { heard(seq, name, &waits) } else { decides(seq, name) }
    }));
    s.crew_room_watched("group:shop-team", &json!({"groupId": GROUP, "entries": entries}), true);
}

/// `--scene crew-group-deciding-answered`: Raka answered, and the others had nothing to add.
pub fn one_answered(s: &mut State) {
    let entries = [message(ASK, &json!([])), passed(2, "Nina"), heard(3, "Raka", &json!({"text": POST})), passed(4, "Mia"), passed(5, "Bima")];
    show(s, &entries, 0);
}

/// `--scene crew-group-deciding-two`: Raka and Mia answer at once, and Nina still reads it.
pub fn two_answer(s: &mut State) {
    let entries = [message(ASK, &json!([])), decides(2, "Nina"), decides(3, "Raka"), decides(4, "Mia"), passed(5, "Bima")];
    show(s, &entries, 3);
    writing(s, &[("t-raka", POST), ("t-mia", &REGULARS[..60])]);
}

/// `--scene crew-group-deciding-nobody`: nobody had an answer, so Nina gives one.
pub fn lead_steps_in(s: &mut State) {
    let mut entries = vec![message("Does anybody know when the shop next door opens again?", &json!([]))];
    entries.extend((2..).zip(["Nina", "Raka", "Mia", "Bima"]).map(|(seq, name)| passed(seq, name)));
    entries.push(turn(6, "t-steps-in", "Nina", &json!({
        "text": "Nobody here knows it yet. I'll ask them tomorrow and tell you.", "createdAt": at(0) + 20_000, "startedAt": at(0) + 20_000,
    })));
    show(s, &entries, 0);
}

/// `--scene crew-group-deciding-stopped`: the person stopped all three.
pub fn stopped(s: &mut State) {
    let stop = json!({"state": "stopped"});
    let names = [(2, "Nina"), (3, "Raka"), (4, "Mia")];
    let entries: Vec<Value> = [message(ASK, &json!([]))].into_iter().chain(names.map(|(seq, name)| heard(seq, name, &stop))).collect();
    show(s, &entries, 0);
}

/// `--scene code-crew-group-deciding`.
pub fn three_code(s: &mut State) {
    crate::crew::code_scenes::group_tab(s, three);
}

/// `--scene code-crew-group-deciding-light`.
pub fn three_code_light(s: &mut State) {
    three_code(s);
    s.dark = false;
}

/// `--scene code-crew-group-deciding-many`.
pub fn many_code(s: &mut State) {
    crate::crew::code_scenes::group_tab(s, many);
}

/// `--scene code-crew-group-deciding-answered`.
pub fn one_answered_code(s: &mut State) {
    crate::crew::code_scenes::group_tab(s, one_answered);
}

/// `--scene code-crew-group-deciding-two`.
pub fn two_answer_code(s: &mut State) {
    crate::crew::code_scenes::group_tab(s, two_answer);
}

/// `--scene code-crew-group-deciding-nobody`.
pub fn lead_steps_in_code(s: &mut State) {
    crate::crew::code_scenes::group_tab(s, lead_steps_in);
}

/// About Shop team, with the setting as `answers`.
fn about(s: &mut State, answers: Answers) {
    crate::crew::group_about_scene(s);
    for group in s.crew.groups.iter_mut().filter(|group| group.id == GROUP) {
        group.apply(&model::crew_groups::Change::Answers(answers));
    }
}

/// `--scene crew-group-answers-menu`: what "Who answers" offers.
pub fn answers_menu(s: &mut State) {
    about(s, Answers::Everyone);
    s.overlays.open(crate::crew::groups::ANSWERS);
}

/// `--scene crew-group-answers-lead`: Nina alone answers.
pub fn answers_lead(s: &mut State) {
    about(s, Answers::Lead);
}

/// `--scene crew-group-answers-older`: the menu from a computer where nobody but the lead answers by
/// themselves.
pub fn answers_older(s: &mut State) {
    crate::crew::group_about_scene(s);
    for group in &mut s.crew.groups {
        group.answers = None;
    }
    s.overlays.open(crate::crew::groups::ANSWERS);
}
