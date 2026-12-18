use client::link::Status;
use model::device_trust::ThisDeviceGate;
use model::remote_cache::OfflineCachedChat;
use model::setup::AuthGate;
use rune::{Env, Runtime};
use serde_json::json;

use crate::first_run::Gate;
use crate::opening::{OpeningPhase, opening_phase};
use crate::settings_troupe_connect_api::ConnectControlAsk;
use crate::settings_troupe_connect_tests::with_remote_fleet_target;
use crate::tests::{present, tap};
use crate::{State, view};

const NOW: u64 = 1_800_000_000_000;

/// Your computers opened Remote Box; the account granted this device and the link is connecting.
fn opened() -> State {
    let mut s = State::default();
    s.first_run.gate = Gate::Ok;
    s.first_run.auth = AuthGate::Unauthorized;
    with_remote_fleet_target(&mut s);
    s.troupe_connect.fleet_read_generation = Some(s.troupe_connect.model.sign_in_generation);
    s.host_switcher.now_override = Some(NOW);
    s.home_open("host-remote-3");
    let (seq, generation) = (s.troupe_connect.switch_seq, s.troupe_connect.model.sign_in_generation);
    s.troupe_connect_control_replied(
        ConnectControlAsk::MintHostGrant { seq, host_id: "host-remote-3".into(), generation },
        Ok(json!({ "grant": "connect_grant_jwt" })),
    );
    s.session.status = Status::Connecting;
    s
}

fn runtime(s: State, size: (f32, f32)) -> Runtime<State> {
    let mut rt = Runtime::new(s, view, size, Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

fn redraw(rt: &mut Runtime<State>) {
    rt.update_if(|_, _| true);
    rt.frame(1.0);
    rt.frame(1.016);
}

fn has_text(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| e.text.as_deref() == Some(words) && !e.exiting)
}

fn chat(id: &str, title: &str, ago_ms: u64) -> OfflineCachedChat {
    OfflineCachedChat {
        chat_id: id.into(),
        title: title.into(),
        updated_at: Some(NOW - ago_ms),
        preview: String::new(),
        messages: Vec::new(),
    }
}

#[test]
fn the_phase_follows_the_link_and_the_devices_approval() {
    let waiting = ThisDeviceGate::Waiting { approval_code: Some("482193".into()), cancelling: false };
    assert_eq!(opening_phase(&Status::Connecting, &ThisDeviceGate::None), OpeningPhase::Reaching);
    assert_eq!(
        opening_phase(&Status::Reconnecting { tries: 1, delay_s: 1.0 }, &ThisDeviceGate::None),
        OpeningPhase::Reaching
    );
    assert_eq!(opening_phase(&Status::Live, &ThisDeviceGate::None), OpeningPhase::Loading);
    assert_eq!(
        opening_phase(&Status::Connecting, &waiting),
        OpeningPhase::Waiting { code: Some("482193".into()) }
    );
}

#[test]
fn open_shows_opening_with_its_name_while_the_computer_is_reached() {
    let rt = runtime(opened(), (1280.0, 800.0));
    assert!(present(&rt, "opening-screen"));
    assert!(has_text(&rt, "Opening Remote Box"));
    assert!(has_text(&rt, "Reached Remote Box through your Troupe account"));
    assert!(present(&rt, "opening-step-1-active"));
    assert!(present(&rt, "opening-step-2-todo"));
    assert!(present(&rt, "opening-step-3-todo"));
    assert!(has_text(&rt, "Back to your computers"));
    assert!(!present(&rt, "token-fleet"), "Your computers gave way");
}

#[test]
fn once_the_computer_lets_this_device_in_its_projects_and_chats_load() {
    let mut rt = runtime(opened(), (1280.0, 800.0));
    rt.state.session.status = Status::Live;
    redraw(&mut rt);
    assert!(present(&rt, "opening-step-1-done"));
    assert!(present(&rt, "opening-step-2-done"));
    assert!(present(&rt, "opening-step-3-active"));
    assert!(has_text(&rt, "This device is allowed"));
    assert!(has_text(&rt, "Loading projects and chats"));

    rt.state.session.projects.store.is_loaded = true;
    redraw(&mut rt);
    assert!(!present(&rt, "opening-screen"), "the loaded computer's workspace shows");
}

#[test]
fn a_device_the_computer_has_not_allowed_yet_sees_the_code_to_check_there() {
    let mut rt = runtime(opened(), (390.0, 844.0));
    rt.state.device_trust.gate = ThisDeviceGate::Waiting { approval_code: Some("482193".into()), cancelling: false };
    redraw(&mut rt);
    assert!(has_text(&rt, "Remote Box needs to allow this device"));
    // The name this client enrolls with, so it matches the computer's approval box.
    let os = match std::env::consts::OS {
        "windows" => "Windows",
        "macos" => "Mac",
        _ => "Linux",
    };
    let body = format!("On Remote Box, a box asks to allow Rune on {os}. Check it shows this code, then choose Allow.");
    assert!(has_text(&rt, &body), "{body}");
    assert!(has_text(&rt, "482193"));
    assert!(has_text(&rt, "Waiting for Remote Box…"));
    assert!(!present(&rt, "device-pending-code-card"), "the generic approval gate does not show");
    assert!(!has_text(&rt, "Reached Remote Box through your Troupe account"));
}

#[test]
fn the_chats_this_client_already_has_show_at_once_newest_first() {
    let mut s = opened();
    s.offline_chats.upsert("host-remote-3", chat("a", "Sync dev and deploy", 3 * 3_600_000));
    s.offline_chats.upsert("host-remote-3", chat("b", "Relay connection test", 5 * 60_000));
    let rt = runtime(s, (1280.0, 800.0));
    let titles: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("opening-chat-")))
        .filter_map(|e| e.key)
        .collect();
    assert_eq!(titles, vec!["opening-chat-b".to_owned(), "opening-chat-a".to_owned()]);
    assert!(has_text(&rt, "Relay connection test"));
    assert!(has_text(&rt, "3h"));
}

#[test]
fn back_to_your_computers_leaves_the_computer() {
    let mut rt = runtime(opened(), (1280.0, 800.0));
    tap(&mut rt, "opening-back");
    assert_eq!(rt.state.home.opening, None);
    assert!(!present(&rt, "opening-screen"));
}

#[test]
fn an_offline_computer_shows_its_offline_screen_instead() {
    let mut s = opened();
    s.host_switcher.active_host_id = "host-remote-3".into();
    s.host_switcher.blocked_route_reason = Some("no route".into());
    let rt = runtime(s, (1280.0, 800.0));
    assert!(!present(&rt, "opening-screen"));
    assert!(present(&rt, "offline-host-screen"));
}

#[test]
fn a_computer_not_opened_from_your_computers_shows_no_opening_screen() {
    let mut s = opened();
    s.home.opening = None;
    let rt = runtime(s, (1280.0, 800.0));
    assert!(!present(&rt, "opening-screen"));
}
