//! Snapshot scenes for the crew inside Code: the rail's menu, the page over the panes, a hire
//! from a profile and the first chat as a tab.

use model::crew::WorkspaceMode;
use model::crew_groups::CrewGroupView;
use model::settings::accounts::Provider;
use serde_json::json;

use super::code_hire::{Profiles, Start};
use super::code_home::ADD_MENU;
use super::intro_scenes::first_chat;
use super::scenes::{code_expanded_scene, hire_scene};
use super::routines::RunsOf;
use super::{approval_scenes, routine_scenes};
use crate::State;

/// A project with nothing open in it, so a chat opens as a tab.
pub(super) fn with_project(s: &mut State) {
    let project = json!({"id": "shop", "name": "kopi-arunika-web", "color": "blue", "isArchived": false});
    let projects = &mut s.session.projects.store;
    projects.projects = vec![serde_json::from_value(project).expect("scene project")];
    projects.active_project_id = "shop".into();
    projects.is_loaded = true;
    s.session.workspace.activate("shop", None);
}

pub(super) fn profiles(s: &mut State) {
    let list = json!({"profiles": [
        {"id": "reviewer", "agentId": "assistant", "agentName": "Assistant", "model": "large", "mode": "auto", "approvals": "ask",
         "description": "Review changes for bugs before they merge. Say what breaks and how to see it."},
        {"id": "docs-writer", "agentId": "assistant", "agentName": "Assistant", "approvals": "ask",
         "description": "Keep the docs in step with the code."},
        {"id": "triage", "agentId": "acp-registry:other-agent", "agentName": null, "approvals": "ask", "description": ""}
    ]});
    s.crew_ui.profiles = Profiles::Ready(model::crew_profile::profiles(&list, None));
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

/// `--scene code-crew-home`: requests waiting, the crew, a group, what runs next and what they did.
pub fn code_home_scene(s: &mut State) {
    with_project(s);
    approval_scenes::today_waiting_scene(s);
    let mia = json!({"id": "mia", "name": "Mia", "avatar": "mia", "title": "Newsletter", "chatId": "crew-mia",
                     "brain": {"agentId": "acp-registry:claude-acp"}});
    s.crew.members.push(serde_json::from_value(mia).expect("scene member"));
    for (id, agent) in [("leo", "claude-acp"), ("raka", "codex-acp"), ("bima", "gemini")] {
        let member = s.crew.members.iter_mut().find(|m| m.id == id).expect("a scene member");
        let model = if id == "leo" { json!("Sonnet 5.5") } else { json!(null) };
        member.rest.insert("brain".into(), json!({"agentId": format!("acp-registry:{agent}"), "model": model}));
    }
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
    let team = ["raka", "bima", "leo"].map(str::to_owned).to_vec();
    let mut shop = CrewGroupView::new("shop-team".into(), "Shop team".into(), team);
    shop.lead = Some("raka".into());
    let mut old = CrewGroupView::new("old-shop".into(), "Old shop".into(), vec!["raka".into(), "leo".into()]);
    old.archived = true;
    s.crew.groups = vec![shop, old];
    let now = crate::ids::now_ms() as i64;
    let run = |n: usize, member: &str| {
        json!({"runId": format!("run-{n}"), "routineId": "newsletter", "memberId": member, "status": "succeeded",
               "startedAt": now, "finishedAt": now})
    };
    let runs: Vec<_> = ["leo", "leo", "leo", "mia", "mia", "raka"].into_iter().enumerate().map(|(n, m)| run(n, m)).collect();
    s.crew_ui.routines.fill(RunsOf::Today, &json!({ "runs": runs }));
    let did = |id: &str, member: &str, name: &str, hours: i64| {
        let at = now - hours * hour;
        json!({"runId": id, "routineId": id, "memberId": member, "routineName": name, "status": "succeeded",
               "startedAt": at, "finishedAt": at})
    };
    let week = [did("w1", "leo", "Draft the newsletter", 2), did("w2", "mia", "Answer the inbox", 5), did("w3", "leo", "Tidy the drive", 26)];
    s.crew_ui.routines.fill(RunsOf::Week, &json!({ "runs": week }));
    s.crew.mode = WorkspaceMode::Code;
    s.crew_ui.place_loaded = true;
    s.rail
        .live
        .activity
        .replace(json!({"sessions": {"crew-raka": {"busy": true}}}))
        .expect("scene activity");
    s.open_crew_home();
    plans(s);
}

/// One plan near its limit and one with room.
fn plans(s: &mut State) {
    for (provider, name, percent) in [(Provider::Claude, "Work", 96), (Provider::Codex, "Default", 38)] {
        let group = s.account_group_mut(provider);
        group.snapshot = Some(json!({"defaultAccountId": "a1", "accounts": [{"id": "a1", "name": name, "signedIn": true}]}));
        let windows = json!([{"kind": "session", "group": "session", "scope": null, "percent": percent, "resetsAt": null}]);
        group.usage.insert("a1".into(), json!({"status": "ok", "windows": windows}));
    }
}

/// `--scene code-crew-home-light`: the same in light mode.
pub fn code_home_light_scene(s: &mut State) {
    code_home_scene(s);
    s.dark = false;
}

/// `--scene code-crew-groups`: the crew and its groups in Code's rail, with one group at work.
pub fn code_groups_scene(s: &mut State) {
    with_project(s);
    super::group_scenes::crew(s, super::group_scenes::groups());
    s.crew.mode = WorkspaceMode::Code;
    s.crew.code_rail_collapsed = false;
    s.crew_ui.place_loaded = true;
    s.crew_rooms_activity(&json!({"groups": [{"groupId": "shop-team", "running": 1, "lastAt": routine_scenes::today(9 * 3_600_000)}], "handoffsRev": 1}));
}

/// `--scene code-crew-group`: a group's conversation as a tab in Code, with one at work and one
/// request that waits.
pub fn code_group_scene(s: &mut State) {
    group_tab(s, super::room_scenes::group_approval_scene);
}

/// `--scene code-crew-group-settings`: the settings of a group in its tab in Code.
pub fn code_group_settings_scene(s: &mut State) {
    group_tab(s, super::room_scenes::group_chat_scene);
    s.open_group_about("shop-team");
}

/// `--scene code-crew-new-group`: the new group form over a group's tab in Code.
pub fn code_new_group_scene(s: &mut State) {
    group_tab(s, super::room_scenes::group_chat_scene);
    s.new_group();
    let draft = s.crew_ui.groups.draft.as_mut().expect("the form opened");
    draft.name = rune::TextEdit::new("Front shop");
    for id in ["raka", "mia"] {
        draft.toggle(id);
    }
}

/// Two groups open in Code's panes, Shop team in front.
pub(super) fn group_tab(s: &mut State, conversation: fn(&mut State)) {
    with_project(s);
    conversation(s);
    s.crew.mode = WorkspaceMode::Code;
    s.crew.code_rail_collapsed = false;
    s.crew_ui.place_loaded = true;
    s.open_group_here("month-end");
    s.open_group_here("shop-team");
}

/// `--scene code-crew-hire-profile`: a hire that copies a profile, but not its lax mode.
pub fn code_hire_profile_scene(s: &mut State) {
    with_project(s);
    hire_scene(s);
    super::editor::close_editor(s);
    s.crew.mode = WorkspaceMode::Code;
    s.crew_ui.place_loaded = true;
    profiles(s);
    let levels: Vec<_> = [("low", "Quick"), ("medium", "Balanced"), ("high", "Deep")]
        .into_iter()
        .map(|(value, name)| json!({"value": value, "name": name}))
        .collect();
    let effort = json!({"id": "effort", "name": "Effort", "category": "thought_level", "type": "select", "currentValue": "medium", "options": levels});
    s.session.chat.acp.agent_options_cache.insert("assistant".into(), json!({ "configOptions": [effort] }));
    s.open_code_hire(Start::Job);
    if let Some(e) = &mut s.crew_ui.editor {
        e.start = Start::Profile;
        e.name = rune::TextEdit::new("Rani");
        e.face = model::crew_face::Face::new(2, 6, 0, 0, 3);
        e.can_ask = vec!["mia".into()];
    }
    s.pick_hire_profile("reviewer");
}

/// `--scene code-crew-chat-group`: Nina's own chat as a Code tab. What was said in Shop team is one
/// line, and what the person asked here stands in full.
pub fn code_chat_group_scene(s: &mut State) {
    with_project(s);
    super::room_scenes::chat_hand_offs_scene(s);
    let nina = json!({"id": "crew-nina", "agentId": "assistant", "status": "active", "title": null, "activeTurn": false});
    s.session.chat.acp.sessions.insert("crew-nina".into(), serde_json::from_value(nina).expect("scene session"));
    s.crew.mode = WorkspaceMode::Code;
    s.crew_ui.place_loaded = true;
    s.show_home_chat_in_code("crew-nina");
}

/// `--scene code-crew-first-chat`: Sari's first chat as a Code tab.
pub fn code_first_chat_scene(s: &mut State) {
    with_project(s);
    first_chat(s);
    s.crew.mode = WorkspaceMode::Code;
    s.crew_ui.place_loaded = true;
    s.show_home_chat_in_code("crew-sari");
}
