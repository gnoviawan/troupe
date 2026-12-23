//! Snapshot scenes for the crew inside Code: the rail's menu, the page over the panes, a hire
//! from a profile and the first chat as a tab.

use model::crew::WorkspaceMode;
use serde_json::json;

use super::code_hire::{Profiles, Start};
use super::code_home::ADD_MENU;
use super::intro_scenes::first_chat_scene;
use super::scenes::{code_expanded_scene, hire_scene};
use super::{approval_scenes, routine_scenes};
use crate::State;

/// A project with nothing open in it, so a chat opens as a tab.
fn with_project(s: &mut State) {
    let project = json!({"id": "shop", "name": "kopi-arunika-web", "color": "blue", "isArchived": false});
    let projects = &mut s.session.projects.store;
    projects.projects = vec![serde_json::from_value(project).expect("scene project")];
    projects.active_project_id = "shop".into();
    projects.is_loaded = true;
    s.session.workspace.activate("shop", None);
}

fn profiles(s: &mut State) {
    let list = json!({"profiles": [
        {"id": "reviewer", "agentId": "assistant", "agentName": "Assistant", "model": "large", "approvals": "allowAll",
         "description": "Review changes for bugs before they merge. Say what breaks and how to see it."},
        {"id": "docs-writer", "agentId": "assistant", "agentName": "Assistant", "approvals": "ask",
         "description": "Keep the docs in step with the code."},
        {"id": "triage", "agentId": "acp-registry:other-agent", "agentName": null, "approvals": "ask", "description": ""}
    ]});
    s.crew_ui.profiles = Profiles::Ready(model::crew_profile::profiles(&list));
}

/// `--scene code-crew-menu`: the + menu over the Code rail.
pub fn code_menu_scene(s: &mut State) {
    with_project(s);
    code_expanded_scene(s);
    s.overlays.open(ADD_MENU);
}

/// `--scene code-crew-home-empty`: nobody hired yet.
pub fn code_home_empty_scene(s: &mut State) {
    with_project(s);
    code_expanded_scene(s);
    s.crew.members.clear();
    s.rail.live.activity.sessions.clear();
    profiles(s);
    s.open_crew_home();
}

/// `--scene code-crew-home`: requests waiting, the members and what runs next.
pub fn code_home_scene(s: &mut State) {
    with_project(s);
    approval_scenes::today_waiting_scene(s);
    let hour = 3_600_000;
    let next = |id: &str, member: &str, name: &str, at: i64| {
        routine_scenes::routine(id, member, name, "0 8 * * *", routine_scenes::today(at * hour))
    };
    let rows = vec![
        next("newsletter", "leo", "Draft the newsletter", 32),
        next("promo", "raka", "Weekend promo post", 34),
        next("sales", "bima", "December sales", 56),
    ];
    routine_scenes::show(s, rows);
    s.crew.mode = WorkspaceMode::Code;
    s.crew_ui.place_loaded = true;
    s.rail
        .live
        .activity
        .replace(json!({"sessions": {"crew-raka": {"busy": true}}}))
        .expect("scene activity");
    s.open_crew_home();
}

/// `--scene code-crew-hire-profile`: a hire that copies a profile which acts without asking.
pub fn code_hire_profile_scene(s: &mut State) {
    with_project(s);
    hire_scene(s);
    super::editor::close_editor(s);
    s.crew.mode = WorkspaceMode::Code;
    s.crew_ui.place_loaded = true;
    profiles(s);
    s.open_code_hire(Start::Job);
    if let Some(e) = &mut s.crew_ui.editor {
        e.start = Start::Profile;
        e.name = rune::TextEdit::new("Rani");
        e.face = model::crew_face::Face::new(2, 6, 0, 0, 3);
    }
    s.pick_hire_profile("reviewer");
}

/// `--scene code-crew-first-chat`: Sari's first chat as a Code tab.
pub fn code_first_chat_scene(s: &mut State) {
    with_project(s);
    first_chat_scene(s);
    s.crew.mode = WorkspaceMode::Code;
    s.crew_ui.place_loaded = true;
    s.show_home_chat_in_code("crew-sari");
}
