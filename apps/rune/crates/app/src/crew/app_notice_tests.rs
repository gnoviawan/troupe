use rune::Runtime;
use serde_json::json;

use super::{Looks, step_tile};
use crate::State;
use crate::crew::talk::Look;
use crate::crew::{member_app_sign_in_scene, member_detailed_apps_scene};
use crate::crew_rooms_tests::update;
use crate::tests::{present, runtime_with, tap};

const SIZES: [(f32, f32); 2] = [(1440.0, 900.0), (390.0, 844.0)];
const CHAT: &str = "crew-mia";
const ROW: &str = "crew-app-notice-gmail";

fn scene() -> State {
    let mut s = State::default();
    member_app_sign_in_scene(&mut s);
    s.session.host = Some(crate::host::Host::quiet());
    s.mcp_ui.posted.clear();
    s
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn posted(s: &State, path: &str) -> usize {
    s.mcp_ui.posted.iter().filter(|(p, _)| p == path).count()
}

fn state(s: &mut State, app: &str, state: &str) {
    s.session.chat.acp.mcp_probe_status.insert(app.into(), json!(state));
}

#[test]
fn an_app_that_signed_out_stands_under_the_last_answer_until_it_works() {
    for size in SIZES {
        let mut rt = runtime_with(scene(), size);
        assert!(says(&rt, "Gmail needs you to sign in again"));
        assert!(!present(&rt, "crew-app-notice-sheets"), "that one works");
        let top = |key: &str| rt.presented(key).expect("on screen").0[1];
        assert!(top(ROW) > top("crew-message-a2"));

        tap(&mut rt, "sign-in");
        assert_eq!(posted(&rt.state, "/mcp-servers/oauth/start"), 1);
        assert!(rt.state.mcp_flag(&rt.state.session.chat.acp.mcp_oauth_connecting, "gmail"));
        assert!(present(&rt, ROW) && says(&rt, "Finish signing in to Gmail in your browser") && !present(&rt, "sign-in"));

        // The page in the browser was closed again.
        tap(&mut rt, "sign-in-cancel");
        assert!(says(&rt, "Gmail needs you to sign in again") && present(&rt, "sign-in"));

        // It was finished, and the host looks at the app once more.
        update(&mut rt, |s| {
            s.session.chat.acp.mcp_oauth_connecting.clear();
            s.session.chat.acp.mcp_probing.insert("gmail".into(), json!(true));
        });
        assert!(present(&rt, ROW) && says(&rt, "Checking if Gmail works now…") && !present(&rt, "sign-in"));
        update(&mut rt, |s| {
            s.session.chat.acp.mcp_probing.clear();
            state(s, "gmail", "connected");
        });
        assert!(!present(&rt, ROW));
    }
}

/// The picture of the scene is the row, and not a second question about the app.
#[test]
fn the_scene_asks_nothing_more() {
    let mut s = scene();
    for now in 1..4 {
        s.crew_talk_tick(f64::from(now));
    }
    assert_eq!(posted(&s, "/mcp-servers/probe"), 0);
}

/// An app whose state nobody knows yet needs nothing of the person.
#[test]
fn a_first_check_draws_no_row() {
    let mut s = scene();
    s.session.chat.acp.mcp_probe_status.clear();
    s.session.chat.acp.mcp_probing.insert("gmail".into(), json!(true));
    assert!(!present(&runtime_with(s, SIZES[0]), ROW));
}

#[test]
fn an_app_that_never_worked_here_does_not_say_again() {
    let mut s = scene();
    s.session.chat.acp.tool_calls.remove(CHAT);
    assert!(says(&runtime_with(s, SIZES[0]), "Gmail needs you to sign in"));
}

#[test]
fn only_an_app_of_this_teammate_in_their_own_chat_is_told() {
    let mut s = scene();
    let mia = s.crew.members.iter_mut().find(|m| m.id == "mia").expect("Mia");
    mia.rest.insert("mcpServers".into(), json!(["sheets"]));
    assert!(!present(&runtime_with(s, SIZES[0]), ROW));
}

#[test]
fn a_step_has_the_picture_of_an_app_the_teammate_has() {
    let mut s = State::default();
    member_detailed_apps_scene(&mut s);
    let look = Look { t: theme::tokens("termul", true), phone: false };
    let pictured = |s: &State| -> Vec<bool> {
        let mia = s.crew.members.iter().find(|m| m.id == "mia").expect("Mia");
        s.session.chat.acp.tool_calls[CHAT].iter().map(|tool| step_tile(s, look, mia, tool).is_some()).collect()
    };
    assert_eq!(pictured(&s), [true, true, false, true], "Gmail, Sheets, a file, Gmail");
    let mia = s.crew.members.iter_mut().find(|m| m.id == "mia").expect("Mia");
    mia.rest.insert("mcpServers".into(), json!(["sheets"]));
    assert_eq!(pictured(&s), [false, true, false, false]);
}

/// The states Abilities shows are used as they are. What nobody knows is asked once.
#[test]
fn the_host_is_asked_once_and_again_after_the_app_failed() {
    const PROBE: &str = "/mcp-servers/probe";
    let mut s = scene();
    s.crew_ui.talk.apps = Looks::default();
    s.session.chat.acp.mcp_probe_status.clear();
    let tools = s.session.chat.acp.tool_calls.get_mut(CHAT).expect("her steps");
    let failed = tools.pop().expect("the failed step");
    for now in 1..4 {
        s.crew_talk_tick(f64::from(now));
    }
    assert_eq!(posted(&s, PROBE), 2, "one for each app");

    s.session.chat.acp.mcp_probing.clear();
    state(&mut s, "gmail", "connected");
    state(&mut s, "sheets", "connected");
    s.session.chat.acp.tool_calls.get_mut(CHAT).expect("her steps").push(failed);
    for now in 4..7 {
        s.crew_talk_tick(f64::from(now));
    }
    assert_eq!(posted(&s, PROBE), 3, "Gmail failed since");
    let last = s.mcp_ui.posted.last().map(|(_, body)| body["name"].clone());
    assert_eq!(last, Some(json!("Gmail")));
}
