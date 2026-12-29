//! Snapshot scenes of "+" in each message box: "Use a skill" and "Ask a teammate". On a desktop its
//! menu is open, and on a phone the Add sheet is.

use model::crew_skills::MAX_ON;
use serde_json::{Value, json};

use super::learned_scenes::{self as learned, known};
use super::skill_scenes::{invoices, skill};
use crate::State;
use crate::composer::Host;
use crate::composer_sheet::{ADD_PEOPLE, ADD_SKILLS};

const CHAT: &str = "crew-bima";
const GROUP: &str = "shop-team";

/// What Bima knows: two that count everywhere, one that Shop team has for itself, and one that is off.
pub(crate) fn know(s: &mut State) {
    let skills = [
        invoices(&json!({})),
        skill("packing", "Packing list for wholesale orders", "A cafe orders more than ten bags", &json!({"givenBy": "mia"})),
        skill("till", "Count the till", "The shop closes", &json!({"onlyIn": GROUP})),
        skill("late", "Late payers", "An invoice is a week late", &json!({"on": false})),
    ];
    let mut all = known(&skills, &[], &json!({}));
    let replies = skill("replies", "Answer a complaint", "A customer is not happy", &json!({}));
    let mia: Value = json!({"memberId": "mia", "learns": true, "skills": [replies], "offers": [], "lastUses": []});
    all["members"].as_array_mut().expect("members").push(mia);
    s.crew_skills_watched(&all);
}

fn opened(s: &mut State, host: &Host) {
    know(s);
    open(s, host);
}

fn open(s: &mut State, host: &Host) {
    let draft = s.draft_mut(host);
    (draft.add_open, draft.skills_open) = (true, true);
    s.open_add_sheet(host);
    s.overlays.open(ADD_SKILLS);
}

/// `--scene crew-box-skills`: what Bima can be asked to do his way.
pub fn box_scene(s: &mut State) {
    learned::learned_scene(s);
    opened(s, &Host::Chat(CHAT.to_owned()));
}

/// `--scene crew-box-skills-light`: the same in the light theme.
pub fn box_light_scene(s: &mut State) {
    box_scene(s);
    s.dark = false;
}

/// Bima may hand work to Raka and Mia.
fn may_ask(s: &mut State) {
    let bima = s.crew.members.iter_mut().find(|m| m.id == "bima").expect("Bima");
    bima.rest.insert("canAsk".into(), json!(["raka", "mia"]));
}

fn asking(s: &mut State, host: &Host) {
    s.draft_mut(host).add_open = true;
    s.composer_skill(host, ui::composer::skills::ASK_HOVER, &mut rune::Tx::default());
    s.open_add_sheet(host);
    s.overlays.open(ADD_PEOPLE);
}

/// `--scene crew-box-ask`: who Bima can be told to ask.
pub fn box_ask_scene(s: &mut State) {
    learned::learned_scene(s);
    know(s);
    may_ask(s);
    asking(s, &Host::Chat(CHAT.to_owned()));
}

/// `--scene crew-group-box-ask`: everybody in the group.
pub fn group_box_ask_scene(s: &mut State) {
    super::room_scenes::group_chat_scene(s);
    know(s);
    asking(s, &Host::Group(GROUP.to_owned()));
}

/// `--scene crew-box-skills-add`: the "+" before anything is picked.
pub fn box_add_scene(s: &mut State) {
    learned::learned_scene(s);
    know(s);
    may_ask(s);
    let host = Host::Chat(CHAT.to_owned());
    s.draft_mut(&host).add_open = true;
    s.open_add_sheet(&host);
}

/// `--scene crew-box-skills-written`: the words that a pick wrote after what was there.
pub fn box_written_scene(s: &mut State) {
    learned::learned_scene(s);
    know(s);
    let host = Host::Chat(CHAT.to_owned());
    s.draft_mut(&host).edit.insert("November is complete now.");
    s.composer_skill(&host, "skill:bima/invoices", &mut rune::Tx::default());
}

/// `--scene crew-box-skills-long`: a name and a line of when as long as they can be.
pub fn box_long_scene(s: &mut State) {
    learned::learned_scene(s);
    let name = "Monthly invoices for all the cafes and shops in the old town";
    let when = "The month ends and the invoices go out to the cafes that have more than one branch and to the two shops beside the river";
    s.crew_skills_watched(&known(&[skill("long", name, when, &json!({})), invoices(&json!({}))], &[], &json!({})));
    open(s, &Host::Chat(CHAT.to_owned()));
}

/// `--scene code-crew-box-skills`: Bima's chat as a tab in Code, whose menu has more.
pub fn code_box_scene(s: &mut State) {
    learned::code_scene(s);
    opened(s, &Host::Chat(CHAT.to_owned()));
}

/// `--scene crew-group-box-skills`: whose skill it is stands over it.
pub fn group_box_scene(s: &mut State) {
    super::room_scenes::group_chat_scene(s);
    opened(s, &Host::Group(GROUP.to_owned()));
}

/// `--scene crew-group-box-skills-many`: two with as many as they can follow, more than a window is high.
pub fn group_box_many_scene(s: &mut State) {
    super::room_scenes::group_chat_scene(s);
    let twenty = |whose: &str| {
        let one = |n: usize| skill(&format!("{whose}-{n}"), &format!("Price list {n}"), "A price changes", &json!({}));
        (1..=MAX_ON).map(one).collect::<Vec<_>>()
    };
    let mut all = known(&twenty("bima"), &[], &json!({}));
    let mia = json!({"memberId": "mia", "learns": true, "skills": twenty("mia"), "offers": [], "lastUses": []});
    all["members"].as_array_mut().expect("members").push(mia);
    s.crew_skills_watched(&all);
    open(s, &Host::Group(GROUP.to_owned()));
}

/// `--scene code-crew-group-box-skills`: the same in a group's tab in Code.
pub fn code_group_box_scene(s: &mut State) {
    super::code_scenes::group_tab(s, super::room_scenes::group_chat_scene);
    opened(s, &Host::Group(GROUP.to_owned()));
}
