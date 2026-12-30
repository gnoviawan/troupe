//! Snapshot scenes for a routine of a group: its form, its panel, the question before a delete, and
//! the sentence for one on Schedule.

use model::crew_routines::Whose;
use rune::TextEdit;
use serde_json::{Value, json};

use super::who::{ANSWERS, WHO};
use super::RunsOf;
use crate::State;
use crate::crew::code_tab_scenes::{code_automations_groups_scene, code_routine_scene};
use crate::crew::routine_draft::{Draft, Field};
use crate::crew::routine_scenes::{of_group, propose, routine, run, show_both, today};
use crate::crew::schedule_scenes::{groups, of_groups, schedule_group_scene};

const HOUR: i64 = 60 * 60_000;
const DAY: i64 = 24 * HOUR;
const PLAN: (&str, &str) = ("plan", "Plan for the week");
const WORDS: &str = "Plan the posts for this week. Say which days, and what each post is about.";

fn draft(s: &mut State) -> &mut Draft {
    s.crew_ui.routines.dialog.as_mut().expect("the form")
}

/// A new one for `group`, picked in the form after Leo, with its words typed.
fn written(s: &mut State, group: &str) {
    s.new_routine("leo");
    let form = draft(s);
    form.set_whose(Whose::Group(group.into()));
    form.message = TextEdit::new(WORDS);
    form.message_changed();
}

/// `--scene crew-routine-group-new`: a new routine for Shop team, where Raka decides who answers.
pub fn new_scene(s: &mut State) {
    schedule_group_scene(s);
    written(s, "shop-team");
}

/// `--scene crew-routine-group-new-light`: the same in the light theme.
pub fn new_light_scene(s: &mut State) {
    new_scene(s);
    s.dark = false;
}

/// `--scene code-crew-routine-group-new`: the same over Crew's page in Code.
pub fn code_new_scene(s: &mut State) {
    code_routine_scene(s);
    s.crew_ui.routines.panel = None;
    groups(s);
    show_both(s, Vec::new(), of_groups());
    written(s, "shop-team");
}

/// `--scene crew-routine-group-who`: the teammates and then the groups that it can be for.
pub fn who_scene(s: &mut State) {
    new_scene(s);
    s.overlays.open(WHO);
}

/// `--scene crew-routine-group-answers`: who can answer in Shop team.
pub fn answers_scene(s: &mut State) {
    new_scene(s);
    s.overlays.open(ANSWERS);
}

/// `--scene crew-routine-group-nobody`: nobody leads Month-end, and it was not saved without somebody
/// who answers.
pub fn nobody_scene(s: &mut State) {
    schedule_group_scene(s);
    written(s, "month-end");
    draft(s).refuse(Field::Who, String::new());
}

/// `--scene crew-routine-group-suggested`: what Raka suggests for Shop team.
pub fn suggested_scene(s: &mut State) {
    schedule_group_scene(s);
    let mut plan = of_group(routine(PLAN.0, "", PLAN.1, "0 9 * * 1", today(3 * DAY + 9 * HOUR)), "shop-team");
    plan["message"] = json!(WORDS);
    propose(&mut plan);
    plan["proposedBy"] = json!("Raka");
    show_both(s, Vec::new(), vec![plan]);
    s.edit_routine(PLAN.0);
}

fn panel(s: &mut State) {
    let at = |id: &str, status: &str, at: i64, summary: Value| of_group(run(id, PLAN, "", status, at, summary), "shop-team");
    let mut away = at("p3", "skipped", today(-14 * DAY + 9 * HOUR), Value::Null);
    away["stopReason"] = json!("archived");
    away["chatId"] = Value::Null;
    let runs = [
        at("p0", "running", today(0), Value::Null),
        at("p1", "succeeded", today(-DAY), json!("Three posts, and the market on Saturday")),
        at("p2", "cancelled", today(-7 * DAY + 9 * HOUR), Value::Null),
        away,
    ];
    s.crew_ui.routines.fill(RunsOf::Routine(PLAN.0.into()), &json!({ "runs": runs }));
    s.crew_ui.routines.panel = Some(PLAN.0.into());
}

/// `--scene crew-routine-group-panel`: Shop team's plan for the week, with what came of it.
pub fn panel_scene(s: &mut State) {
    schedule_group_scene(s);
    panel(s);
}

/// `--scene crew-routine-group-panel-light`: the same in the light theme.
pub fn panel_light_scene(s: &mut State) {
    panel_scene(s);
    s.dark = false;
}

/// `--scene code-crew-routine-group-panel`: the same from Code's Automations tab.
pub fn code_panel_scene(s: &mut State) {
    code_automations_groups_scene(s);
    panel(s);
}

/// `--scene crew-routine-group-delete`: "Delete routine…" pressed in the panel.
pub fn delete_scene(s: &mut State) {
    panel_scene(s);
    s.crew_ui.routines.delete = Some(PLAN.0.into());
}

/// `--scene crew-schedule-group-ask`: a sentence for Shop team, which Raka gets.
pub fn ask_scene(s: &mut State) {
    schedule_group_scene(s);
    s.ask_someone_else(Whose::Group("shop-team".into()));
    s.crew_ui.routines.ask = TextEdit::new("Every Monday, plan the posts for the week");
}

/// `--scene crew-schedule-group-asked`: the same once it was sent.
pub fn asked_scene(s: &mut State) {
    ask_scene(s);
    s.crew_ui.routines.ask.clear();
    s.crew_ui.routines.ask_note = Some(crate::crew::routine_ask::AskNote::Sent);
}

pub fn asked_light_scene(s: &mut State) {
    asked_scene(s);
    s.dark = false;
}
