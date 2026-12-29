//! Snapshot scenes of giving a skill: who gets it, and what came of it for each.

use model::crew::CrewMemberView;
use serde_json::{Value, json};
use troupe_protocol::ws::{CrewSkillOnSame, WsError};

use super::skill_calls::MENU;
use super::skill_give::Came;
use super::skill_scenes::{frame, invoices, sheet_scene, skill};
use crate::State;

/// "Monthly invoices" of Bima's, for whom the others are picked.
fn giving(s: &mut State, picked: &[&str]) {
    sheet_scene(s);
    s.open_skill_giving();
    let giving = s.crew_ui.skill_work.giving.as_mut().expect("the page");
    giving.picked = picked.iter().map(ToString::to_string).collect();
}

/// `--scene crew-skill-give`: two of them get it.
pub fn give_scene(s: &mut State) {
    giving(s, &["mia", "raka"]);
}

/// `--scene crew-skill-give-light`: the same in the light theme.
pub fn give_light_scene(s: &mut State) {
    give_scene(s);
    s.dark = false;
}

/// `--scene crew-skill-give-has-one`: Raka has another skill with this name, and nobody pressed Give yet.
pub fn give_has_one_scene(s: &mut State) {
    let theirs = skill("invoices-2", "Monthly Invoices", "The shop closes the month", &json!({}));
    give_scene(s);
    s.crew_ui.skills.list.put_skill("raka", serde_json::from_value(theirs).expect("a skill"));
}

/// `--scene crew-skill-give-waits`: the computer has not said yet.
pub fn give_waits_scene(s: &mut State) {
    give_scene(s);
    s.give_skill(None);
}

/// `--scene crew-skill-give-same-name`: Raka has one with this name, Mia has it now, and Leo has no
/// room.
pub fn give_same_name_scene(s: &mut State) {
    giving(s, &["leo"]);
    let full = "Leo has no room for another skill. Delete one first.";
    let came = [("leo", Came::Not(full.to_owned())), ("mia", Came::Has { on: true, told: false }), ("raka", Came::Same)];
    s.show_given(came.map(|(id, came)| (id.to_owned(), came)).into());
}

/// `--scene crew-skill-give-off`: Raka had it before and has it switched off, and Leo is next.
pub fn give_off_scene(s: &mut State) {
    giving(s, &["leo"]);
    let came = [("mia", Came::Has { on: true, told: false }), ("raka", Came::Has { on: false, told: false })];
    s.show_given(came.map(|(id, came)| (id.to_owned(), came)).into());
}

/// `--scene crew-skill-give-replaced`: Raka's own one gave way, which can be taken back.
pub fn give_replaced_scene(s: &mut State) {
    give_same_name_scene(s);
    s.give_skill(Some(("raka".to_owned(), CrewSkillOnSame::Replace)));
    let gift = json!({"memberId": "raka", "state": "given", "skillId": "skill-8", "on": true, "changeId": "change-8"});
    let call = s.session.sync.last_call();
    s.apply(client::ws::Output::Reply { call, result: Ok(Some(json!({"gifts": [gift]}))) });
}

/// `--scene crew-skill-give-failed`: nobody knows whether they got it.
pub fn give_failed_scene(s: &mut State) {
    refused(s, crate::sync::CLOSED);
}

/// `--scene crew-skill-give-older`: a computer whose Troupe cannot give.
pub fn give_older_scene(s: &mut State) {
    refused(s, "not_implemented");
}

fn refused(s: &mut State, code: &str) {
    give_scene(s);
    s.give_skill(None);
    let call = s.session.sync.last_call();
    let error = WsError { code: code.into(), message: String::new(), details: None };
    s.apply(client::ws::Output::Reply { call, result: Err(error) });
}

/// `--scene crew-skill-give-only-in-group`: the menu of a skill that is only for one group.
pub fn give_only_in_group_scene(s: &mut State) {
    sheet_scene(s);
    only_in_group(s);
    s.overlays.open(MENU);
}

/// The group's skill comes to count there alone.
pub(crate) fn only_in_group(s: &mut State) {
    let only: Value = invoices(&json!({"onlyIn": "board-team"}));
    s.crew_skills_watched(&frame(&[only], &[]));
}

/// `--scene crew-skill-give-nobody`: Bima works alone.
pub fn give_nobody_scene(s: &mut State) {
    let alone = |m: &CrewMemberView| m.id == "bima";
    give_scene(s);
    s.crew.members.retain(alone);
}

/// `--scene code-crew-skill-give`: the same page over a tab in Code.
pub fn code_give_scene(s: &mut State) {
    super::skill_scenes::code_scene(s);
    s.open_skill("bima", "invoices");
    super::skill_scenes::heard_invoices(s);
    s.open_skill_giving();
}
