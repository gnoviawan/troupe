//! Snapshot scenes of a teammate's skills: the list in About → Abilities in each state it can be in,
//! and the sheet of one skill, as it is read, taught, suggested, changed elsewhere and refused.

use model::crew::CrewPage;
use model::crew_groups::CrewGroupView;
use model::crew_skills::Status;
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::{CrewSkillDetail, DeviceAccess};

use super::about_state::AboutTab;
use super::skill_form::Fault;
use crate::State;

const DAY: i64 = 86_400_000;

fn ago(days: i64) -> i64 {
    crate::ids::now_ms() as i64 - days * DAY
}

/// Bima's Abilities, without an app to stand over the skills.
fn bima(s: &mut State) {
    super::apps_scene(s);
    s.session.chat.acp.mcp_servers.clear();
    let mut board = CrewGroupView::new("board-team".into(), "Board team".into(), vec!["bima".into(), "raka".into()]);
    board.rest.insert("keepsToItself".to_owned(), Value::Bool(true));
    s.crew.groups = vec![board];
    s.crew.enter(CrewPage::Member { id: "bima".into() });
    s.open_crew_about("bima");
    s.select_about_tab(AboutTab::Abilities);
}

/// A skill of Bima's list; `fields` say what is different.
pub(crate) fn skill(id: &str, name: &str, when: &str, fields: &Value) -> Value {
    let from = json!({"by": "member", "at": ago(22), "chatId": "crew-bima", "turnId": "u1", "place": {"kind": "personal"}});
    let mut out = json!({
        "id": id, "rev": 3, "name": name, "when": when, "on": true, "from": from, "uses": 4, "lastUsedAt": ago(2),
        "fileChanged": false, "path": format!("skills/{}", name.to_lowercase().replace(' ', "-")),
    });
    for (key, field) in fields.as_object().expect("fields") {
        out[key] = field.clone();
    }
    out
}

pub(crate) fn invoices(fields: &Value) -> Value {
    skill("invoices", "Monthly invoices", "The month ends and the invoices go out", fields)
}

fn line(text: &str, by: &str) -> Value {
    json!({"text": text, "by": by})
}

/// The words of "Monthly invoices", where `total` is the person's line.
pub(crate) fn words(total: &str) -> Value {
    json!({
        "name": "Monthly invoices", "when": "The month ends and the invoices go out",
        "steps": [
            line("Take the list from the sheet Orders, this month only.", "member"),
            line(total, "user"),
            line("Save each one as a PDF and show me the first before you send the rest.", "member"),
        ],
        "lookOut": [line("Send nothing on a Sunday.", "member")],
    })
}

/// All of a skill, as the host answers when its sheet opens.
pub(crate) fn detail(skill: &Value, words: &Value) -> Value {
    let mut before = words.clone();
    before["steps"][1] = line("Put the total at the end.", "member");
    json!({
        "skill": skill, "text": words, "because": "the total has to be on top",
        "earlier": [{"until": ago(12), "text": before}],
    })
}

/// A suggestion of Bima's; `fields` say what is different.
pub(crate) fn offer(id: &str, fields: &Value) -> Value {
    let from = json!({"by": "member", "at": ago(1), "chatId": "crew-bima", "turnId": "u2", "place": {"kind": "personal"}});
    let mut out = json!({
        "id": id, "skillId": "invoices", "text": words("Put the total on page 2."), "added": ["Put the total on page 2."],
        "removed": ["Put the total on top."], "because": "put it on page 2", "why": "yourLine", "from": from, "state": "open",
    });
    for (key, field) in fields.as_object().expect("fields") {
        out[key] = field.clone();
    }
    out
}

/// The list as the host tells it.
pub(crate) fn frame(skills: &[Value], offers: &[Value]) -> Value {
    json!({"members": [{"memberId": "bima", "learns": true, "skills": skills, "offers": offers, "lastUses": []}], "changes": []})
}

fn told(s: &mut State, skills: &[Value], offers: &[Value]) {
    s.crew_skills_watched(&frame(skills, offers));
}

/// Mia's skills, for the picture of the whole tab.
pub(super) fn of_mia(s: &mut State, skills: &[Value]) {
    let mut list = frame(skills, &[]);
    list["members"][0]["memberId"] = json!("mia");
    s.crew_skills_watched(&list);
}

/// Three that Mia follows, one of them a copy of Bima's and one switched off.
pub(super) fn three_of_mia(s: &mut State) {
    of_mia(
        s,
        &[
            skill("complaints", "Answer a complaint", "A customer is unhappy with an order", &json!({})),
            skill("packing", "Packing list for wholesale orders", "A cafe orders more than ten bags", &json!({"givenBy": "bima", "uses": 1})),
            skill("late", "Late payers", "An invoice is a week late", &json!({"on": false})),
        ],
    );
}

/// `--scene crew-about-skills`: one of each: used, from Mia, for one group, forgotten, changed on the
/// computer, with a change that waits, and a new one that Bima suggests.
pub fn list_scene(s: &mut State) {
    bima(s);
    let person = json!({"by": "user", "at": ago(17)});
    let group = json!({"by": "member", "at": ago(9), "chatId": "board-bima", "turnId": "crew-t1", "place": {"kind": "group", "id": "board-team"}});
    told(
        s,
        &[
            invoices(&json!({})),
            skill("packing", "Packing list for wholesale orders", "A cafe orders more than ten bags", &json!({"givenBy": "mia", "from": person, "uses": 1})),
            skill("numbers", "Numbers for the board", "The board meets", &json!({"onlyIn": "board-team", "from": group, "uses": 2})),
            skill("prices", "New price list", "The price of green beans changes", &json!({"from": {"by": "user", "at": ago(140)}, "uses": 3, "lastUsedAt": ago(120)})),
            skill("stock", "Weekly stock count", "It is Friday afternoon", &json!({"fileChanged": true})),
            skill("late", "Late payers", "An invoice is a week late", &json!({"on": false, "uses": 0, "lastUsedAt": null})),
            skill("tax", "Tax folder", "The quarter ends", &json!({})),
        ],
        &[offer("offer-1", &json!({"skillId": "tax"})), new_offer()],
    );
}

fn new_offer() -> Value {
    let words = json!({
        "name": "Thank a new cafe", "when": "A cafe orders for the first time",
        "steps": [line("Write a short mail in their own language.", "member"), line("Put sales@kopi-arunika.example in copy.", "member")],
        "lookOut": [],
    });
    let copy = "Put sales@kopi-arunika.example in copy.";
    let added = json!(["Write a short mail in their own language.", copy]);
    let because = "thank them when they are new";
    let why = json!({"skillId": null, "text": words, "added": added, "removed": [], "because": because, "why": "newAddress", "strange": [copy]});
    offer("offer-2", &why)
}

/// `--scene crew-about-skills-detailed`: the same with where each comes from, and its folder.
pub fn detailed_scene(s: &mut State) {
    list_scene(s);
    s.crew.detailed = true;
}

/// `--scene crew-about-skills-light`: the same in the light theme.
pub fn light_scene(s: &mut State) {
    list_scene(s);
    s.dark = false;
}

/// `--scene code-crew-about-skills`: the same as a tab in Code.
pub fn code_scene(s: &mut State) {
    super::code_tab_scenes::in_code(s, list_scene);
    s.open_about_here("bima");
    s.select_about_tab(AboutTab::Abilities);
}

/// `--scene crew-about-skills-empty`: nothing learned yet.
pub fn empty_scene(s: &mut State) {
    bima(s);
    told(s, &[], &[]);
}

/// `--scene crew-about-skills-loading`: the computer has not said yet.
pub fn loading_scene(s: &mut State) {
    bima(s);
}

/// `--scene crew-about-skills-failed`: it could not say.
pub fn failed_scene(s: &mut State) {
    bima(s);
    s.crew_ui.skills.list.status = Status::Failed;
}

/// `--scene crew-about-skills-older`: a computer whose Troupe knows no skills.
pub fn older_scene(s: &mut State) {
    bima(s);
    s.crew_ui.skills.list.status = Status::Unsupported;
}

/// `--scene crew-about-skills-unreadable`: Bima has skills that this computer cannot read.
pub fn unreadable_scene(s: &mut State) {
    bima(s);
    let mut list = frame(&[], &[]);
    list["members"][0]["readOnly"] = json!(true);
    s.crew_skills_watched(&list);
}

/// As many that Bima follows as is possible.
fn twenty() -> Vec<Value> {
    (1..=20).map(|n| skill(&format!("shelf-{n}"), &format!("Count shelf {n}"), "It is Friday afternoon", &json!({}))).collect()
}

/// `--scene crew-about-skills-full`: no room for another one, with the words of one that waits for it.
pub fn full_scene(s: &mut State) {
    bima(s);
    told(s, &[], &[]);
    s.teach_skill("bima");
    let sheet = s.crew_ui.skill_work.sheets.last_mut().expect("an open sheet");
    sheet.fill(&serde_json::from_value(words("Put the total on top.")).expect("scene words"));
    told(s, &twenty(), &[]);
    super::skill_calls::leave(s);
}

/// `--scene crew-about-skills-long`: names as long as they can be, which begin with the same words,
/// beside a switch, beside a button and on a suggestion.
pub fn long_scene(s: &mut State) {
    bima(s);
    let mut hotels = words("Put the total on top.");
    hotels["name"] = json!("Monthly invoices for the hotels in Bandung and Jakarta Barat");
    told(
        s,
        &[
            skill("cafes", "Monthly invoices for the cafes in Bandung and Jakarta Barat", "The month ends and the invoices go out", &json!({})),
            skill("shops", "Monthly invoices for the shops in Bandung and Jakarta Barat", "The month ends and the invoices go out", &json!({"fileChanged": true})),
        ],
        &[offer("offer-3", &json!({"skillId": null, "text": hotels, "removed": [], "because": null, "why": "ownIdea"}))],
    );
}

/// `--scene crew-about-skills-view-only`: a device that may only look.
pub fn view_only_scene(s: &mut State) {
    list_scene(s);
    s.device_trust.list.current_device_access = Some(DeviceAccess::ViewOnly);
}

fn heard(s: &mut State, detail: Value) {
    let detail: CrewSkillDetail = serde_json::from_value(detail).expect("scene skill");
    s.crew_ui.skill_work.sheets.last_mut().expect("an open sheet").heard(detail);
}

/// `--scene crew-skill-sheet`: a skill with a line of the person's.
pub fn sheet_scene(s: &mut State) {
    list_scene(s);
    s.open_skill("bima", "invoices");
    heard_invoices(s);
}

/// The words of "Monthly invoices" come to its open sheet.
pub(crate) fn heard_invoices(s: &mut State) {
    heard(s, detail(&invoices(&json!({})), &words("Put the total on top.")));
}

/// "Late payers", which is switched off, with all its words.
pub(crate) fn late(fields: &Value) -> Value {
    let mut late = skill("late", "Late payers", "An invoice is a week late", &json!({"on": false, "uses": 0, "lastUsedAt": null}));
    for (key, field) in fields.as_object().expect("fields") {
        late[key] = field.clone();
    }
    let words = json!({
        "name": "Late payers", "when": "An invoice is a week late",
        "steps": [line("Write a friendly mail with the invoice in it.", "member"), line("Tell me before you write a second time.", "user")],
        "lookOut": [],
    });
    let mut all = detail(&late, &words);
    all["because"] = Value::Null;
    all
}

/// `--scene crew-skill-sheet-off`: a skill that is switched off says so first.
pub fn sheet_off_scene(s: &mut State) {
    list_scene(s);
    s.open_skill("bima", "late");
    heard(s, late(&json!({})));
}

/// `--scene crew-skill-sheet-long`: as many lines as a skill can have, two of them long.
pub fn sheet_long_scene(s: &mut State) {
    list_scene(s);
    s.open_skill("bima", "invoices");
    let long = "Look in the sheet Orders for everybody who bought something this month, also when they paid at once, and leave out those whose order was sent back or never left the roastery.";
    let steps: Vec<Value> = (1..=12).map(|n| line(&if n == 1 { long.to_owned() } else { format!("Do part {n} of the invoice.") }, if n % 3 == 0 { "user" } else { "member" })).collect();
    let look_out: Vec<Value> = (1..=6).map(|n| line(&if n == 6 { long.to_owned() } else { format!("Send nothing on holiday {n}.") }, "member")).collect();
    let mut all = words("Put the total on top.");
    (all["steps"], all["lookOut"]) = (json!(steps), json!(look_out));
    heard(s, detail(&invoices(&json!({})), &all));
}

/// `--scene crew-skill-sheet-light`: the same in the light theme.
pub fn sheet_light_scene(s: &mut State) {
    sheet_scene(s);
    s.dark = false;
}

/// `--scene crew-skill-sheet-view-only`: the same words on a device that may only look.
pub fn sheet_view_only_scene(s: &mut State) {
    sheet_scene(s);
    s.device_trust.list.current_device_access = Some(DeviceAccess::ViewOnly);
}

/// `--scene crew-skill-sheet-new`: nothing written yet.
pub fn sheet_new_scene(s: &mut State) {
    list_scene(s);
    s.teach_skill("bima");
}

/// `--scene crew-skill-sheet-failed`: a new one that did not get to the computer.
pub fn sheet_failed_scene(s: &mut State) {
    sheet_new_scene(s);
    let sheet = s.crew_ui.skill_work.sheets.last_mut().expect("an open sheet");
    sheet.fill(&serde_json::from_value(words("Put the total on top.")).expect("scene words"));
    sheet.fault = Some(Fault::new("Could not save it. Your computer did not answer."));
}

/// `--scene crew-skill-sheet-conflict`: Bima changed the skill while a line of it was rewritten.
pub fn sheet_conflict_scene(s: &mut State) {
    sheet_scene(s);
    let sheet = s.crew_ui.skill_work.sheets.last_mut().expect("an open sheet");
    sheet.steps[1] = TextEdit::new("Put the total on top, in bold.");
    let mut now = words("Put the total on top.");
    now["steps"][2] = line("Save each one as a PDF in the folder Invoices.", "member");
    heard(s, detail(&invoices(&json!({"rev": 4})), &now));
}

/// `--scene crew-skill-sheet-versions`: how it was before.
pub fn sheet_versions_scene(s: &mut State) {
    sheet_scene(s);
    s.crew_ui.skill_work.sheets.last_mut().expect("an open sheet").versions = true;
}

/// `--scene crew-skill-sheet-offer`: a new skill with an address that the person never wrote.
pub fn sheet_offer_scene(s: &mut State) {
    list_scene(s);
    s.open_skill_offer("bima", "offer-2");
}

/// `--scene crew-skill-sheet-change-private`: words of a group that keeps to itself, for a skill that
/// counts everywhere, and they change a line of the person's.
pub fn sheet_change_private_scene(s: &mut State) {
    bima(s);
    let group = json!({"by": "member", "at": ago(1), "chatId": "board-bima", "turnId": "crew-t2", "place": {"kind": "group", "id": "board-team"}});
    told(s, &[invoices(&json!({}))], &[offer("offer-1", &json!({"from": group}))]);
    s.open_skill_offer("bima", "offer-1");
}

/// `--scene crew-skill-sheet-offer-full`: a skill that Bima thought of, while Bima follows as many as
/// is possible.
pub fn sheet_offer_full_scene(s: &mut State) {
    bima(s);
    let words = json!({
        "name": "Thank a new cafe", "when": "A cafe orders for the first time",
        "steps": [line("Write a short mail in their own language.", "member")], "lookOut": [],
    });
    let own = json!({"skillId": null, "text": words, "added": [], "removed": [], "because": null, "why": "tooManyOn"});
    told(s, &twenty(), &[offer("offer-3", &own)]);
    s.open_skill_offer("bima", "offer-3");
}

/// `--scene crew-skill-sheet-change`: a change of a line that is the person's.
pub fn sheet_change_scene(s: &mut State) {
    list_scene(s);
    s.open_skill_offer("bima", "offer-1");
}

/// `--scene crew-skill-sheet-offer-closed`: the suggestion closed while a line of it was rewritten, so
/// what was written stands over the skill as it is now.
pub fn sheet_offer_closed_scene(s: &mut State) {
    bima(s);
    told(s, &[invoices(&json!({}))], &[offer("offer-1", &json!({}))]);
    s.open_skill_offer("bima", "offer-1");
    s.crew_ui.skill_work.sheets.last_mut().expect("an open sheet").steps[1] = TextEdit::new("Put the total on page 2, in bold.");
    told(s, &[invoices(&json!({}))], &[offer("offer-1", &json!({"state": "gone", "added": [], "removed": []}))]);
    s.skill_sheets_tick();
    heard_invoices(s);
}

/// `--scene crew-skill-sheet-offer-closed-private`: a new skill of a group that keeps to itself closed
/// while its name was changed, and Save would use it in every chat.
pub fn sheet_offer_closed_private_scene(s: &mut State) {
    bima(s);
    let from = json!({"by": "member", "at": ago(1), "chatId": "board-bima", "turnId": "crew-t2", "place": {"kind": "group", "id": "board-team"}});
    let new = json!({"skillId": null, "from": from, "why": "ownIdea", "because": null, "removed": []});
    told(s, &[], &[offer("offer-1", &new)]);
    s.open_skill_offer("bima", "offer-1");
    s.crew_ui.skill_work.sheets.last_mut().expect("an open sheet").name = TextEdit::new("Invoices for the board");
    let mut closed = offer("offer-1", &new);
    (closed["state"], closed["added"]) = (json!("gone"), json!([]));
    told(s, &[], &[closed]);
    s.skill_sheets_tick();
}

/// `--scene crew-skill-sheet-file`: the file says something else than the skill, which is only for one
/// group.
pub fn sheet_file_scene(s: &mut State) {
    bima(s);
    let stock = invoices(&json!({"fileChanged": true, "onlyIn": "board-team"}));
    told(s, std::slice::from_ref(&stock), &[]);
    s.open_skill("bima", "invoices");
    let mut all = detail(&stock, &words("Put the total on top."));
    all["fileText"] = json!("# Monthly invoices\n\nUse when: The month ends and the invoices go out\n\n## Steps\n1. Take the list from the sheet Orders.\n2. Put the total on top.\n3. Send them all at once.\n");
    all["fileHash"] = json!("file-1");
    heard(s, all);
}
