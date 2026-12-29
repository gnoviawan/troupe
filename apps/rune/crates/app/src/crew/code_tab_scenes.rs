//! Snapshot scenes for Crew's pages as tabs in Code, and what the folded section still says.

use model::crew::{CrewPage, WorkspaceMode};
use model::workspace::{CrewTab, Direction, Event, Tab};
use serde_json::json;

use super::about_state::AboutTab;
use super::code_rail::FromCode;
use super::code_scenes::with_project;
use super::{approval_scenes, scenes, schedule_scenes};
use crate::State;

/// `crew` in Code, with the rail's section open.
pub(super) fn in_code(s: &mut State, crew: fn(&mut State)) {
    with_project(s);
    crew(s);
    s.crew.mode = WorkspaceMode::Code;
    s.crew.code_rail_collapsed = false;
    s.crew_ui.place_loaded = true;
}

/// `--scene code-crew-about`: what there is to know about Mia, beside her chat.
pub fn code_about_scene(s: &mut State) {
    in_code(s, scenes::simple_scene);
    s.show_home_chat_in_code("crew-mia");
    s.open_about_here("mia");
}

/// `--scene code-crew-about-initiative`: what Leo does on his own, with the way to everyone's
/// rules in the Crew workspace.
pub fn code_initiative_scene(s: &mut State) {
    in_code(s, super::own_rules_scene);
    s.open_about_here("leo");
    s.select_about_tab(AboutTab::Initiative);
}

/// `--scene code-crew-routine`: a routine over Crew's page in Code.
pub fn code_routine_scene(s: &mut State) {
    super::code_scenes::code_home_scene(s);
    s.open_routine("newsletter");
}

/// `--scene crew-apps-from-code`: an app is added for Leo from his page in Code.
pub fn apps_from_code_scene(s: &mut State) {
    code_initiative_scene(s);
    s.select_about_tab(AboutTab::Abilities);
    s.open_crew_apps(Some("leo"));
}

/// `--scene code-crew-activity`: what the crew did, in a tab beside Crew's page.
pub fn code_activity_scene(s: &mut State) {
    in_code(s, schedule_scenes::activity_scene);
    s.open_crew_home();
    s.open_code_page(CrewTab::Activity);
}

/// `--scene code-crew-activity-narrow`: the same in one of two panes.
pub fn code_activity_narrow_scene(s: &mut State) {
    in_code(s, schedule_scenes::activity_scene);
    s.show_home_chat_in_code("crew-raka");
    activity_beside(s);
}

/// Splits the pane in front, with Activity in the other half.
pub fn activity_beside(s: &mut State) {
    let pane = s.session.workspace.tree().active_pane_id.clone();
    let page = CrewTab::Activity;
    let beside = Tab::CrewPage { id: page.tab_id().to_owned(), page };
    s.session.workspace.step(Event::SplitPane(pane, Direction::Horizontal, beside, None, None));
}

/// `--scene code-crew-chat-apps`: Mia's chat in Code, whose card counts the apps she may use.
pub fn code_chat_apps_scene(s: &mut State) {
    in_code(s, scenes::simple_scene);
    for mia in s.crew.members.iter_mut().filter(|m| m.id == "mia") {
        mia.rest.insert("mcpServers".into(), serde_json::json!(["gmail", "sheets"]));
    }
    s.show_home_chat_in_code("crew-mia");
}

/// `--scene code-crew-approval`: Mia asks in her chat in Code, with the card Crew has.
pub fn code_approval_scene(s: &mut State) {
    in_code(s, approval_scenes::chat_scene);
    s.show_home_chat_in_code("crew-mia");
}

/// `--scene code-crew-folded`: the section is closed and says how many things need the user.
pub fn code_folded_scene(s: &mut State) {
    in_code(s, approval_scenes::today_waiting_scene);
    s.crew.code_rail_collapsed = true;
}

/// `--scene code-crew-working`: Mia at work in her chat, in Code.
pub fn code_working_scene(s: &mut State) {
    in_code(s, scenes::working_scene);
    let activity = json!({"sessions": {"crew-mia": {"busy": true}}});
    s.rail.live.activity.replace(activity).expect("scene activity");
    s.show_home_chat_in_code("crew-mia");
}

/// `--scene code-crew-unasked`: the same for a teammate who acts without asking first.
pub fn code_unasked_scene(s: &mut State) {
    code_working_scene(s);
    if let Some(mia) = s.crew.members.iter_mut().find(|m| m.id == "mia") {
        mia.rest.insert("approvals".into(), "allowAll".into());
    }
}

/// `--scene code-crew-palette`: the palette finds a teammate and a group over the commands.
pub fn code_palette_scene(s: &mut State) {
    super::code_scenes::code_home_scene(s);
    s.open_palette(false);
    s.palette.query = rune::TextEdit::new("o");
}

/// `--scene code-crew-settings`: Crew's settings opened from Code, with the way back to it.
pub fn code_settings_scene(s: &mut State) {
    scenes::approval_settings_scene(s);
    s.crew_ui.from_code = Some(FromCode {
        page: CrewPage::Settings,
    });
}
