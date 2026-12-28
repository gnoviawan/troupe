//! Scenes of the frame around Crew's pages: a phone's Crew page and its menu, the Settings list,
//! the way back to Code, and a chat that is not here yet.

use model::crew::{CrewPage, MemberChat, WorkspaceMode};
use serde_json::json;

use super::chat_wait::Wait;
use super::routine_scenes::{run, some_routines, today};
use super::routines::RunsOf;
use super::scenes::{members_scene, simple_scene};
use crate::State;

const MINUTE: u64 = 60_000;
/// The chat a routine opened for its own run.
const RUN_CHAT: &str = "run-sweep";

/// `--scene crew-people-menu`: the ⋯ of a phone's Crew page.
pub fn people_menu_scene(s: &mut State) {
    super::rail_phone_scene(s);
    s.overlays.open(super::phone_lists::MENU);
}

/// `--scene crew-people-empty`: the same page before anyone is hired.
pub fn people_empty_scene(s: &mut State) {
    super::shell_scene(s);
    s.crew.apply_watch(json!({"members": []})).expect("scene crew");
    s.open_phone_people();
}

/// `--scene crew-settings-list`: the Settings pages on a phone.
pub fn settings_list_scene(s: &mut State) {
    members_scene(s);
    s.open_phone_settings();
}

/// `--scene crew-member-menu`: the ⋯ of a teammate's chat on a phone.
pub fn steps_menu_scene(s: &mut State) {
    simple_scene(s);
    s.overlays.open(super::member_view::MENU);
}

/// `--scene crew-from-code`: a page of Crew that a press in Code opened.
pub fn from_code_scene(s: &mut State) {
    members_scene(s);
    some_routines(s);
    s.crew.mode = WorkspaceMode::Code;
    s.leave_code_for(CrewPage::Schedule);
}

/// `--scene crew-chat-paused`: a conversation while the whole crew is paused.
pub fn chat_paused_scene(s: &mut State) {
    simple_scene(s);
    s.crew.paused_until = Some(crate::ids::now_ms() as u64 + 24 * 60 * MINUTE);
}

/// `--scene crew-chat-routine`: the chat a routine works in.
pub fn routine_chat_scene(s: &mut State) {
    simple_scene(s);
    let mut row = run("r1", ("sweep", "Morning inbox sweep"), "mia", "succeeded", today(0), json!("Sorted 42 emails"));
    row["chatId"] = json!(RUN_CHAT);
    s.crew_ui.routines.fill(RunsOf::Today, &json!({ "runs": [row] }));
    let chat = &mut s.session.chat;
    let said = chat.acp.messages.get("crew-mia").cloned().unwrap_or_default();
    chat.acp.messages.insert(RUN_CHAT.into(), said);
    chat.loaded.insert(RUN_CHAT.into());
    s.crew.enter(CrewPage::Chat { session_id: RUN_CHAT.into() });
}

/// `--scene crew-chat-routine-closed`: the same chat, which nobody has open any more.
pub fn routine_chat_closed_scene(s: &mut State) {
    routine_chat_scene(s);
    let session = json!({"id": RUN_CHAT, "agentId": "assistant", "status": "closed", "title": null, "activeTurn": false});
    s.session.chat.acp.sessions.insert(RUN_CHAT.into(), serde_json::from_value(session).expect("scene session"));
}

fn opening(s: &mut State, id: &str) {
    s.crew.enter(CrewPage::Member { id: id.into() });
    s.crew.member_chat = MemberChat::Opening { member_id: id.into(), attempt: s.crew.open_attempt };
}

/// `--scene crew-chat-opening`: a chat that takes longer than a moment.
pub fn chat_opening_scene(s: &mut State) {
    members_scene(s);
    opening(s, "mia");
    s.crew_ui.wait = Wait { of: Some("mia".into()), since: 0.0, long: true };
}

/// `--scene crew-chat-hired`: the first chat of a teammate who was just hired.
pub fn new_hire_opening_scene(s: &mut State) {
    super::first_chat_scene(s);
    opening(s, "leo");
}

/// `--scene crew-chat-failed`: the computer did not open the chat.
pub fn chat_failed_scene(s: &mut State) {
    members_scene(s);
    s.crew.enter(CrewPage::Member { id: "leo".into() });
    s.crew.member_chat = MemberChat::Error { member_id: "leo".into(), message: "offline".into() };
}
