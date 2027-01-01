//! Snapshot scenes of a group with routines of its own: "Routines here", what a routine posted in the
//! conversation, one that a teammate suggests there, and what deleting and archiving say.

use model::crew_routines::Whose;
use rune::TextEdit;
use serde_json::{Value, json};

use crate::State;
use crate::crew::room_scenes::{asked, message, show, turn};
use crate::crew::routine_scenes::{of_group, propose, routine, show_both, today};
use crate::crew::{code_scenes, suggested_scenes};

const HOUR: i64 = 60 * 60_000;
const DAY: i64 = 24 * HOUR;
const SHOP: &str = "shop-team";
const SENTENCE: &str = "Plan the posts for this week. Say which days, and what each post is about.";
const PLAN: &str = "Three posts this week:\n\n- **Tuesday**, the roast. Bima has 14 kg of Gayo Wine by then.\n- **Thursday**, how the beans are dried.\n- **Saturday**, the market on the square.\n\nRaka makes the pictures for the first two.";
const PICTURES: &str = "Both are ready. The one for Tuesday shows the new label.";

/// What Shop team does by itself: Nina, who leads, plans on Mondays, and Bima counts every day.
fn mine() -> Vec<Value> {
    let plan = of_group(routine("plan", "", "Plan for the week", "0 9 * * 1", today(3 * DAY + 9 * HOUR)), SHOP);
    let mut beans = of_group(routine("beans", "", "Count what is left of the beans", "0 17 * * *", today(DAY + 17 * HOUR)), SHOP);
    beans["answers"] = json!("bima");
    vec![plan, beans]
}

fn posted() -> Value {
    let mut out = message(SENTENCE, &json!([]));
    out["routine"] = json!({"id": "plan", "name": "Plan for the week", "runId": "g1"});
    out
}

fn talk(s: &mut State) {
    let entries = [
        posted(),
        turn(2, "t-nina", "Nina", &json!({"text": PLAN})),
        asked(3, "t-raka", ("t-nina", "Nina"), "Raka", "Raka makes the pictures for Tuesday and Thursday", &json!({"text": PICTURES})),
    ];
    show(s, &entries, 0);
    show_both(s, Vec::new(), mine());
}

/// `--scene crew-group-routines`: the plan of the week as Shop team's routine asked for it, and both
/// routines beside the conversation.
pub fn talk_scene(s: &mut State) {
    talk(s);
}

/// `--scene crew-group-routines-detailed`: the same in Detailed, with the instructions open.
pub fn detailed_scene(s: &mut State) {
    talk(s);
    s.crew.detailed = true;
    s.session.chat.reader.toggle_tool("crew-routine-marker-body-m1");
}

/// `--scene crew-group-routines-light`: the same in the light theme, with routines that wait for the
/// person: one to check, one that nobody answers, one that failed and one that is off.
pub fn light_scene(s: &mut State) {
    talk(s);
    let daily = |id: &str, name: &str| of_group(routine(id, "", name, "0 8 * * *", today(DAY + 8 * HOUR)), SHOP);
    let mut check = daily("market", "Tell the regulars about the market");
    propose(&mut check);
    let mut nobody = daily("inbox", "Sort what came in overnight");
    nobody["answers"] = json!("leo");
    let mut failed = daily("prices", "Prices of the other roasters");
    failed["unseenFailures"] = json!(1);
    let mut off = daily("stock", "Order bags and labels");
    off["enabled"] = json!(false);
    let all = mine().into_iter().chain([check, nobody, failed, off]).collect();
    show_both(s, Vec::new(), all);
    s.dark = false;
}

/// `--scene crew-group-routines-none`: a group that has none yet.
pub fn none_scene(s: &mut State) {
    crate::crew::group_chat_scene(s);
    show_both(s, Vec::new(), Vec::new());
}

/// `--scene crew-group-about-routines`: About Shop team, with what it does by itself.
pub fn about_scene(s: &mut State) {
    talk(s);
    s.open_group_about(SHOP);
}

/// `--scene crew-group-routine-offer`: Nina suggests a routine for the group she was asked in.
pub fn offer_scene(s: &mut State) {
    let nina = "Yes. Every Monday at 09:00 I plan the week here, and Raka makes the pictures. It waits for your yes.";
    let entries = [message("Can you plan the posts for us every week?", &json!([])), turn(2, "t-nina", "Nina", &json!({"text": nina}))];
    show(s, &entries, 0);
    let plan = suggested_scenes::suggested("plan", "Plan for the week", "0 9 * * 1", "nina", "crew-nina", "crew-t-nina");
    let mut plan = of_group(plan, SHOP);
    plan["message"] = json!(SENTENCE);
    plan["proposedBy"] = json!("Nina");
    show_both(s, Vec::new(), vec![plan]);
}

/// `--scene crew-group-delete-routines`: the question before Shop team is deleted with its routines.
pub fn delete_scene(s: &mut State) {
    about_scene(s);
    s.crew_ui.groups.delete = Some(SHOP.into());
}

/// `--scene crew-group-archive-routines`: Shop team was archived a moment ago, and its routines wait.
pub fn archive_scene(s: &mut State) {
    about_scene(s);
    s.archive_group(SHOP, true);
    s.crew.groups.iter_mut().filter(|group| group.id == SHOP).for_each(|group| group.archived = true);
    crate::crew::group_scenes::keep_notice(s);
}

/// `--scene code-crew-group-routines`: the same conversation as a tab in Code.
pub fn code_scene(s: &mut State) {
    code_scenes::group_tab(s, talk);
}

/// `--scene code-crew-group-routine-new`: a new routine for the group, over its settings in Code.
pub fn code_new_scene(s: &mut State) {
    code_scene(s);
    s.open_group_about(SHOP);
    s.new_routine_for(Whose::Group(SHOP.into()));
    let form = s.crew_ui.routines.dialog.as_mut().expect("the form");
    form.message = TextEdit::new(SENTENCE);
    form.message_changed();
}
