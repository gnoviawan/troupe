//! Snapshot scenes for Crew's pages as tabs in Code, and what the folded section still says.

use model::crew::{CrewPage, WorkspaceMode};
use model::workspace::{CrewTab, Direction, Event, Tab};
use serde_json::{Value, json};

use super::about_state::AboutTab;
use super::code_rail::FromCode;
use super::code_scenes::with_project;
use super::room_scenes::{message, show, turn};
use super::{approval_scenes, group_tab, scenes, schedule_scenes};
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
    let page = CrewTab::Activity;
    beside(s, Tab::CrewPage { id: page.tab_id().to_owned(), page });
}

fn beside(s: &mut State, tab: Tab) {
    let pane = s.session.workspace.tree().active_pane_id.clone();
    s.session.workspace.step(Event::SplitPane(pane, Direction::Horizontal, tab, None, None));
}

/// `--scene code-crew-group-beside`: the same talk with Mia alone and in a group, in two panes. Each
/// has an answer, a card that waits and an empty box.
pub fn code_group_beside_scene(s: &mut State) {
    in_code(s, same_talk_twice);
    s.show_home_chat_in_code("crew-mia");
    beside(s, group_tab::tab("shop-team"));
}

fn same_talk_twice(s: &mut State) {
    const ASKS: &str = "Which photo goes with the Saturday post? The market is in the square this week and not in the hall.";
    const SAYS: &str = "The one with the Gayo Wine bags on the counter. It shows the new label, and the light is better than in the other two.";
    const GO: &str = "Good. Post it.";
    let mut later = message(GO, &json!(["raka"]));
    let at = later["at"].as_i64().expect("scene time");
    for (field, value) in [("id", json!("m2")), ("seq", json!(3)), ("rev", json!(3)), ("at", json!(at + 120_000))] {
        later[field] = value;
    }
    let posts = json!({"requestId": "m2", "state": "running", "finishedAt": null});
    show(s, &[message(ASKS, &json!(["raka"])), turn(2, "t-photo", "Raka", &json!({"text": SAYS})), later, turn(4, "t-post", "Raka", &posts)], 1);

    let said = [("u1", "user", ASKS), ("a1", "agent", SAYS), ("u2", "user", GO)].into_iter().zip(0..).map(|((id, role, words), n)| {
        let row = json!({"id": id, "role": role, "blocks": [{"type": "text", "text": words}], "streaming": false, "timestamp": at + n * 60_000});
        serde_json::from_value(row).expect("scene message")
    });
    let chat = &mut s.session.chat;
    chat.acp.messages.insert("crew-mia".into(), said.collect());
    chat.loaded.insert("crew-mia".into());

    approval_scenes::supported(s);
    let asks = |member: &str| -> Value {
        let post = "Sabtu ini aja: Gayo Wine diskon 20%.";
        let (id, chat) = (format!("perm-{member}"), format!("crew-{member}"));
        let title = "wants to post the weekend promo on Instagram";
        approval_scenes::request(&id, member, &chat, 3, title, "mcp__instagram__publish_post", "instagram", Some(post), Some("public_posting"))
    };
    let (mia, mut raka) = (asks("mia"), asks("raka"));
    raka["turnId"] = json!("crew-t-post");
    approval_scenes::pending(s, &mia, None);
    s.crew_ui.approvals.apply(&json!({"requests": [mia, raka]})).expect("scene requests");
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
