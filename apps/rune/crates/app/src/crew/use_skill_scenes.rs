//! Snapshot scenes of "Use a skill" in each message box. On a desktop the "+" has its menu open, and
//! on a phone the Add sheet is.

use serde_json::{Value, json};

use super::learned_scenes::{self as learned, known};
use super::skill_scenes::{invoices, skill};
use crate::State;
use crate::composer::Host;
use crate::composer_sheet::ADD_SKILLS;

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

/// `--scene crew-box-skills-add`: the "+" before a skill is looked for.
pub fn box_add_scene(s: &mut State) {
    learned::learned_scene(s);
    know(s);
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

/// `--scene code-crew-group-box-skills`: the same in a group's tab in Code.
pub fn code_group_box_scene(s: &mut State) {
    super::code_scenes::group_tab(s, super::room_scenes::group_chat_scene);
    opened(s, &Host::Group(GROUP.to_owned()));
}
