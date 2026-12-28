//! Deferred workspace launches: their deadline and the parked-workspace re-entry.

use std::sync::Arc;

use client::device::{DeviceCredentialStore, MemoryDeviceStore, generate_device_key};
use model::remote_cache::LOCAL_HOST_ID;
use model::settings::accounts::Provider;
use serde_json::{Value, json};
use troupe_protocol::ws::{AuthHost, Route, RouteKind, RouteSource, WsRequestType};

use crate::State;
use crate::composer::Host;
use crate::launch_claim_tests::{calls, ready};
use crate::settings_troupe_connect::{CROSS_HOST_INTENT_TTL_S, WaitingWorkspaceLaunch};
use crate::settings_troupe_connect_tests::{launcher_text, toast_titles, with_remote_fleet_target, without_folder};
use crate::tests::read_reply;

fn waiting_launch_into(s: &mut State, project: &str, path: &str, deadline: f64) {
    s.session.composer.launch_seq += 1;
    let seq = s.session.composer.launch_seq;
    s.session.composer.launching = Some(crate::launch::Launch {
        project_id: project.into(),
        config_id: "cfg-a".into(),
        cwd: path.into(),
        send: ui::composer::Send::Text { text: "fix the build".into() },
        pane: None,
        spawn: json!({ "config": {}, "projectId": project }),
        worktree_progress: None,
        worktree: None,
        handoff: None,
        replaces: None,
        saved: None,
    });
    s.troupe_connect.waiting_workspace_launch = Some(WaitingWorkspaceLaunch {
        seq,
        project_id: project.into(),
        project_path: path.into(),
        make_worktree: false,
        worktree_base: None,
        deadline,
    });
}

#[test]
fn a_project_that_never_becomes_ready_ends_the_launch_at_its_deadline() {
    let mut s = ready();
    waiting_launch_into(&mut s, "p-never", "/w/never", 100.0);
    s.now = 50.0;
    s.troupe_connect_check_waiting_launch();
    assert!(s.session.composer.launching.is_some(), "still within its wait");
    s.now = 100.0;
    s.troupe_connect_check_waiting_launch();
    assert!(s.session.composer.launching.is_none(), "the launch no longer blocks later sends");
    assert!(s.troupe_connect.waiting_workspace_launch.is_none());
    assert_ne!(s.session.sync.select_when_listed.as_deref(), Some("p-never"));
    assert!(calls(&s, WsRequestType::SpawnAgent).is_empty());
}

#[test]
fn a_launch_into_a_parked_project_starts_one_agent() {
    let mut s = ready();
    // Visit beta so its tree is parked, then come back to alpha.
    s.select_project("p-b");
    for _ in 0..2 {
        if let Some((call, _)) = calls(&s, WsRequestType::StoreRead).last().cloned() {
            s.apply(read_reply(call, Value::Null));
        }
    }
    assert_eq!(s.session.workspace.project(), Some("p-b"));
    s.select_project("p-a");
    assert_eq!(s.session.workspace.project(), Some("p-a"));

    waiting_launch_into(&mut s, "p-b", "/w/beta", 1.0e9);
    s.troupe_connect_check_waiting_launch();
    assert_eq!(calls(&s, WsRequestType::SpawnAgent).len(), 1, "exactly one agent starts");
}

#[test]
fn switching_computers_drops_the_last_computers_settings_drafts() {
    let mut s = ready();
    s.troupe_connect.name_edit = rune::TextEdit::new("Studio Mac");
    s.troupe_connect.workspace_edit = rune::TextEdit::new("/Users/dev/Troupe");
    s.reset_for_host_switch();
    assert!(s.troupe_connect.name_edit.text.is_empty());
    assert!(s.troupe_connect.workspace_edit.text.is_empty());
}

#[test]
fn the_next_computers_accounts_replace_the_last_ones() {
    let mut s = ready();
    s.session.host = Some(crate::host::Host::quiet());
    s.account_group_mut(Provider::Codex).snapshot = Some(json!({ "accounts": [{ "id": "work", "name": "Work" }] }));
    s.reset_for_host_switch();
    assert!(s.account_group(Provider::Codex).snapshot.is_none(), "that login is on the last computer");

    s.connect(crate::host::Host::quiet_for("host-b", "https://b.example"));
    assert_eq!(calls(&s, WsRequestType::ListCodexAccounts).len(), 1);
    assert!(calls(&s, WsRequestType::ListClaudeAccounts).is_empty(), "nobody looked at these");
}

/// The computer `host_id`, connected in the background.
fn connected(host_id: &str) -> State {
    let mut there = ready();
    there.waker = Some(Arc::new(|| {}));
    there.host_switcher.active_host_id = host_id.into();
    there.session.status = client::link::Status::Live;
    there
}

/// This computer with `host-remote-3` picked in the composer, and that computer connected in the
/// background with a credential for this device.
fn aimed_at_a_ready_computer() -> State {
    let mut there = connected("host-remote-3");
    let mut s = ready();
    s.waker = Some(Arc::new(|| {}));
    with_remote_fleet_target(&mut s);
    let target = &mut s.troupe_connect.model.fleet_hosts[0];
    // The discard port: a link started by mistake is refused at once.
    let route = Route { kind: RouteKind::Tunnel, url: "http://127.0.0.1:9".into(), source: RouteSource::Advertised };
    target.routes = vec![route.clone()];
    let host = AuthHost {
        id: target.host_id.clone(),
        display_name: target.display_name.clone(),
        public_spki: target.public_spki.clone(),
        generation: 1,
    };
    there.session.remote_host = there.remote_hosts.upsert_host(&host, &[route], crate::ids::now_ms() as u64).ok();

    let store = Arc::new(MemoryDeviceStore::new());
    let mut key = generate_device_key().expect("a key");
    key.credential = Some("credential".into());
    store.save("host-remote-3", &key);
    s.troupe_connect.remote_device_auth = Some(client::DeviceAuth::new(store));
    s.fleet.parked.insert("host-remote-3".into(), Box::new(there));
    s
}

fn aimed_at_an_offline_computer() -> State {
    let mut s = aimed_at_a_ready_computer();
    s.fleet.parked.get_mut("host-remote-3").unwrap().session.status = client::link::Status::HostOffline;
    s
}

/// Sends "ship it" from this computer's launcher of `project` and runs the next tick.
fn send_and_tick(s: &mut State, project: &str) {
    let host = Host::Launcher(project.into());
    s.draft_mut(&host).edit.insert("ship it");
    s.composer_send(&host);
    assert_eq!(s.host_switcher.active_host_id, LOCAL_HOST_ID, "the Send ends on the computer it was pressed on");
    s.tick_parked(1.0);
    assert_eq!(s.host_switcher.active_host_id, "host-remote-3");
}

#[test]
fn a_send_to_another_computer_starts_there_and_leaves_this_one_as_it_was() {
    let mut s = aimed_at_a_ready_computer();

    send_and_tick(&mut s, "p-a");
    s.troupe_connect_cross_host_tick(1.0);

    assert_eq!(calls(&s, WsRequestType::SpawnAgent).len(), 1, "the agent starts on that computer");
    let here = &s.fleet.parked[LOCAL_HOST_ID];
    assert!(calls(here, WsRequestType::SpawnAgent).is_empty());
    assert_eq!(here.active_project().map(|p| p.id.as_str()), Some("p-a"));
}

#[test]
fn a_send_from_another_computer_leaves_the_launcher_there_as_it_was() {
    let mut s = aimed_at_a_ready_computer();
    let launcher = Host::Launcher("p-a".into());
    let picks = ("cfg-a".to_owned(), json!({ "modelId": "opus" }));
    let there = s.fleet.parked.get_mut("host-remote-3").unwrap();
    there.draft_mut(&launcher).edit.insert("not sent yet");
    there.session.composer.selector.launcher_picks.insert(launcher.clone(), picks.clone());

    send_and_tick(&mut s, "p-a");
    s.troupe_connect_cross_host_tick(1.0);
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-1" }))));
    s.launch_created("agent-1".into(), Vec::new(), Ok(Some(json!({ "sessionId": "chat-new" }))));
    s.flush_chat();

    assert_eq!(launcher_text(&s, "p-a"), "not sent yet");
    assert_eq!(s.session.composer.selector.launcher_picks.get(&launcher), Some(&picks));
    let (_, prompt) = calls(&s, WsRequestType::SendPrompt).pop().expect("the new chat's first prompt");
    assert!(prompt.to_string().contains("ship it"), "{prompt}");
}

/// A quick chat and the SSH workspace cover the project's tabs, where the chat of a Send opens.
#[test]
fn a_send_leaves_the_view_that_was_open_on_its_computer() {
    let mut s = aimed_at_a_ready_computer();
    let there = s.fleet.parked.get_mut("host-remote-3").unwrap();
    there.open_new_quick_chat("test");
    there.ssh.model.workspace_open = true;

    send_and_tick(&mut s, "p-a");
    s.troupe_connect_cross_host_tick(1.0);

    assert!(s.session.composer.launching.is_some(), "the launch started");
    assert_eq!(s.new_chat.quick, None);
    assert!(!s.ssh.model.workspace_open);
}

/// The chat starts in a project whose workspace is still being read when the user goes back.
#[test]
fn a_send_goes_on_after_the_user_leaves_its_computer() {
    let mut s = aimed_at_a_ready_computer();
    without_folder(s.fleet.parked.get_mut("host-remote-3").unwrap(), &["p-a"]);
    send_and_tick(&mut s, "p-a");
    s.troupe_connect_cross_host_tick(1.0);
    assert!(calls(&s, WsRequestType::SpawnAgent).is_empty(), "the launch waits for its workspace");

    s.switch_host(LOCAL_HOST_ID);
    let there = s.fleet.parked.get_mut("host-remote-3").unwrap();
    for _ in 0..2 {
        let (read, _) = calls(there, WsRequestType::StoreRead).pop().expect("a workspace read");
        there.apply(read_reply(read, Value::Null));
    }

    assert_eq!(calls(there, WsRequestType::SpawnAgent).len(), 1);
}

/// It never lands on a third computer, where nobody typed it.
#[test]
fn a_send_that_waits_on_a_computer_you_remove_comes_back() {
    let mut s = aimed_at_a_ready_computer();
    s.fleet.parked.insert("host-remote-4".into(), Box::new(connected("host-remote-4")));
    without_folder(s.fleet.parked.get_mut("host-remote-3").unwrap(), &["p-a"]);
    send_and_tick(&mut s, "p-a");
    s.troupe_connect_cross_host_tick(1.0);
    s.switch_host("host-remote-4");

    s.finish_host_removal("host-remote-3");

    assert_eq!(launcher_text(&s.fleet.parked[LOCAL_HOST_ID], "p-a"), "ship it");
    assert_eq!(launcher_text(&s, crate::new_chat::QUICK), "");
}

#[test]
fn a_send_to_a_computer_that_never_comes_up_returns_to_the_composer_it_left() {
    let mut s = aimed_at_an_offline_computer();

    send_and_tick(&mut s, "p-a");
    s.troupe_connect_cross_host_tick(CROSS_HOST_INTENT_TTL_S + 1.0);

    assert_eq!(launcher_text(&s.fleet.parked[LOCAL_HOST_ID], "p-a"), "ship it");
    assert_eq!(toast_titles(&s), vec!["The chat launch timed out and was not started. Your prompt was kept."]);
}

#[test]
fn a_send_that_times_out_after_going_back_returns_to_the_composer_it_left() {
    let mut s = aimed_at_an_offline_computer();

    send_and_tick(&mut s, "p-b");
    s.switch_host(LOCAL_HOST_ID);
    s.troupe_connect_cross_host_tick(CROSS_HOST_INTENT_TTL_S + 1.0);

    assert_eq!(s.active_project().map(|p| p.id.as_str()), Some("p-a"));
    assert_eq!((launcher_text(&s, "p-b"), launcher_text(&s, "p-a")), ("ship it".to_owned(), String::new()));
}

#[test]
fn a_send_from_a_computer_removed_since_lands_in_a_launcher_here() {
    let mut s = aimed_at_an_offline_computer();

    send_and_tick(&mut s, "p-b");
    s.drop_parked(LOCAL_HOST_ID);
    s.troupe_connect_cross_host_tick(CROSS_HOST_INTENT_TTL_S + 1.0);

    assert_eq!((launcher_text(&s, "p-b"), launcher_text(&s, "p-a")), (String::new(), "ship it".to_owned()));
}

#[test]
fn a_send_whose_chat_or_project_is_gone_lands_in_a_launcher_here() {
    for left in [Host::Chat("deleted".into()), Host::Launcher("p-removed".into())] {
        let mut s = aimed_at_an_offline_computer();
        send_and_tick(&mut s, "p-b");
        s.switch_host(LOCAL_HOST_ID);
        let intent = s.troupe_connect.cross_host_intent.as_mut().unwrap();
        intent.source.as_mut().unwrap().host = left;

        s.troupe_connect_cross_host_tick(CROSS_HOST_INTENT_TTL_S + 1.0);

        assert_eq!(launcher_text(&s, "p-a"), "ship it");
    }
}

/// A Send that mentions a chat waits until that chat is read, and the user can leave meanwhile.
#[test]
fn a_send_that_goes_on_after_its_computer_left_the_screen_opens_its_target() {
    let mut s = aimed_at_a_ready_computer();
    s.fleet.parked.insert("host-remote-4".into(), Box::new(connected("host-remote-4")));
    s.switch_host("host-remote-4");
    let mut here = s.fleet.parked.remove(LOCAL_HOST_ID).unwrap();
    let host = Host::Launcher("p-a".into());
    here.draft_mut(&host).edit.insert("ship it");

    s.trade_window(&mut here);
    here.composer_send(&host);
    s.trade_window(&mut here);
    s.fleet.parked.insert(LOCAL_HOST_ID.into(), here);
    s.tick_parked(1.0);

    assert_eq!(s.host_switcher.active_host_id, "host-remote-3");
}

#[test]
fn signing_out_before_a_send_starts_returns_it_to_the_composer_it_left() {
    let mut s = aimed_at_a_ready_computer();

    send_and_tick(&mut s, "p-a");
    s.troupe_connect_sign_out();

    assert_eq!(launcher_text(&s.fleet.parked[LOCAL_HOST_ID], "p-a"), "ship it");
    assert_eq!(launcher_text(&s, "p-a"), "");
}

#[test]
fn cancelling_the_approval_of_a_send_goes_back_to_the_composer_it_left() {
    let mut s = aimed_at_a_ready_computer();
    s.fleet.parked.insert("host-remote-4".into(), Box::new(connected("host-remote-4")));
    s.switch_host("host-remote-4");
    s.troupe_connect.model.composer_target_host_id = Some("host-remote-3".into());
    let host = Host::Launcher("p-b".into());
    s.draft_mut(&host).edit.insert("ship it");
    s.composer_send(&host);
    s.tick_parked(1.0);
    assert_eq!(s.host_switcher.active_host_id, "host-remote-3");
    s.apply(client::ws::Output::DeviceWaiting { approval_code: None });

    s.cancel_pending_device();

    assert_eq!(s.host_switcher.active_host_id, "host-remote-4");
    assert_eq!(launcher_text(&s, "p-b"), "ship it");
}

#[test]
fn cancelling_another_computers_approval_keeps_a_send_waiting() {
    let mut s = aimed_at_an_offline_computer();
    s.fleet.parked.insert("host-remote-4".into(), Box::new(connected("host-remote-4")));
    send_and_tick(&mut s, "p-a");
    s.switch_host("host-remote-4");
    s.session.status = client::link::Status::Connecting;

    s.cancel_pending_device();

    assert_eq!(s.host_switcher.active_host_id, "host-remote-3");
    assert!(s.troupe_connect.cross_host_intent.is_some());
}
