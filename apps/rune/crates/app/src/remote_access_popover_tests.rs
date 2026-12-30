//! The Remote button and popover (React `RemoteAccessPopover.test.tsx`, build contract
//! 2026-12-18 slice A): one status-table row per state in the button and the popover, devices
//! asking to join, your computers with Rename, Archive and Remove, Add a computer, and the
//! keyboard.

use client::link::Status;
use client::ws::Output;
use model::remote_access::Lamp;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::{AuthHost, Route, RouteKind, RouteSource, WsEvent, WsEventType, WsRequestType};

use crate::State;
use crate::device_trust_tests::{calls_of, last_call_of, reply_ok};
use crate::remote_access_popover::{ADD_COMPUTER, BUTTON};
use crate::settings_remote_access::PAGE;
use crate::settings_troupe_connect::ConnectFetch;
use crate::settings_troupe_connect_tests::{sample_host_status, sample_session};
use crate::tests::{loaded, present, runtime_with, tap};

const NOW_MS: u64 = 1_700_000_000_000;

fn redraw(rt: &mut Runtime<State>) {
    rt.update_if(|_, _| true);
    rt.frame(0.016);
    rt.frame(1.0);
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

fn shows(rt: &Runtime<State>, words: &str) -> bool {
    texts(rt).iter().any(|t| t.contains(words))
}

fn text_of(rt: &Runtime<State>, key: &str) -> String {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).and_then(|e| e.text).unwrap_or_default()
}

/// The words drawn inside `key`, in order.
fn words_in(rt: &Runtime<State>, key: &str) -> Vec<String> {
    let elements = rt.elements();
    let Some(root) = elements.iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting) else {
        return Vec::new();
    };
    elements.iter().filter(|e| e.path.starts_with(&root.path) && !e.exiting).filter_map(|e| e.text.clone()).collect()
}

fn label_of(rt: &Runtime<State>, key: &str) -> String {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).and_then(|e| e.label).unwrap_or_default()
}

fn button_label(rt: &Runtime<State>) -> String {
    label_of(rt, BUTTON)
}

/// The active host is this desktop's own supervised server.
fn desktop(s: &mut State) {
    s.host_switcher.is_desktop = true;
    s.host_switcher.is_local_supervised = true;
    s.host_switcher.active_host_id = model::remote_cache::LOCAL_HOST_ID.into();
    s.first_run.config = Some(crate::device_trust_tests::host_config());
}

/// A browser on the page's own host.
fn web(s: &mut State) {
    s.host_switcher.is_desktop = false;
    s.host_switcher.is_local_supervised = false;
    s.host_switcher.active_host_id = model::remote_cache::LOCAL_HOST_ID.into();
    s.first_run.writes = model::setup::Writes::Admitted;
}

fn named(s: &mut State) {
    let mut status = sample_host_status("https://connect.usetroupe.dev");
    status.display_name = "contabo".into();
    s.troupe_connect.model.host_status = Some(status);
}

fn linked(s: &mut State, relay: bool) {
    named(s);
    let status = s.troupe_connect.model.host_status.as_mut().unwrap();
    status.linked = true;
    status.relay_connected = relay;
}

fn signed_in(s: &mut State) {
    s.troupe_connect.model.session = Some(sample_session());
    s.troupe_connect.model.entitlement =
        Some(model::connect::ConnectEntitlement { plan: "free".into(), max_hosts: 3, active_hosts: 2 });
}

fn shared(s: &mut State) {
    signed_in(s);
    linked(s, true);
}

/// HOME, saved on this device and on the account, `online` or not.
fn home(s: &mut State, online: bool) {
    let host = AuthHost { id: "host-home".into(), display_name: "HOME".into(), public_spki: "spki-home".into(), generation: 1 };
    let route = Route { url: "https://home.example.com".into(), kind: RouteKind::Tunnel, source: RouteSource::Advertised };
    s.remote_hosts.upsert_host(&host, &[route], NOW_MS).unwrap();
    s.troupe_connect.model.fleet_hosts = vec![
        serde_json::from_value(json!({ "hostId": "host-home", "displayName": "HOME", "publicSpki": "spki-home", "online": online }))
            .unwrap(),
    ];
}

/// The strip with `setup` applied, before the popover opens.
fn strip(setup: impl FnOnce(&mut State)) -> Runtime<State> {
    let mut s = loaded();
    desktop(&mut s);
    s.first_run.remote_policy = Some("unrestricted".into());
    s.host_switcher.now_override = Some(NOW_MS);
    named(&mut s);
    setup(&mut s);
    let mut rt = runtime_with(s, (1280.0, 800.0));
    redraw(&mut rt);
    rt
}

/// The strip with `setup` applied and the popover opened by its button, its reads settled.
fn popover(setup: impl FnOnce(&mut State)) -> Runtime<State> {
    let mut rt = strip(setup);
    tap(&mut rt, BUTTON);
    rt.update_if(|s, _| {
        s.troupe_connect.model.loading = false;
        s.troupe_connect.model.linking_host = false;
        true
    });
    redraw(&mut rt);
    rt
}

fn phone(id: &str, name: &str) -> Value {
    json!({ "id": id, "name": name, "platform": "iOS", "firstSeen": NOW_MS, "lastSeen": NOW_MS,
            "access": "view-only", "approval": "pending", "revoked": false })
}

/// Devices pair while the strip shows: each code's event reads the list at once (no poll), and
/// the host answers the last read.
fn devices_ask(rt: &mut Runtime<State>, devices: &[(&str, &str, &str)]) {
    for (id, name, code) in devices {
        let event = WsEvent {
            sid: None,
            seq: 0,
            kind: WsEventType::DevicePaired,
            payload: json!({ "device": phone(id, name), "approvalCode": code }),
        };
        rt.update_if(move |s, _| {
            s.apply(Output::Event(event.clone()));
            true
        });
    }
    let (list, _) = last_call_of(rt, WsRequestType::DevicesList).expect("the event reads the device list");
    let rows: Vec<Value> = devices.iter().map(|(id, name, _)| phone(id, name)).collect();
    reply_ok(rt, list, Value::Array(rows));
    redraw(rt);
}

#[test]
fn not_set_up_a_grey_remote_button_and_set_up_starts_the_flow() {
    let mut rt = strip(|_| {});
    assert_eq!(button_label(&rt), "Remote");
    assert!(words_in(&rt, BUTTON).is_empty(), "an icon button, as its neighbours are");
    assert_eq!(rt.state.remote_button_state().0, Lamp::Muted);
    assert!(!present(&rt, "remote-button-status"), "nothing marks it at rest");

    tap(&mut rt, BUTTON);
    redraw(&mut rt);
    assert!(present(&rt, "remote-popover"));
    assert_eq!(text_of(&rt, "remote-popover-title"), "Remote");
    assert_eq!(text_of(&rt, "remote-share-status"), "Remote access is off");
    assert_eq!(text_of(&rt, "remote-share-body"), "Open contabo from your phone or another computer. Two steps, about a minute.");
    assert_eq!(text_of(&rt, "remote-open-signed-out"), "Sign in during setup and your other computers appear here.");
    assert!(!present(&rt, "remote-add-computer"));

    tap(&mut rt, "remote-share-action");
    redraw(&mut rt);
    assert!(rt.state.remote_access_setup.open, "Set up starts the guided flow");
    assert!(!rt.state.remote_popover.open, "the popover closes behind it");
}

#[test]
fn connecting_the_line_waits_with_no_action() {
    let rt = popover(|s| {
        signed_in(s);
        linked(s, false);
    });
    assert_eq!(rt.state.remote_button_state().0, Lamp::Spinner);
    assert_eq!(text_of(&rt, "remote-share-status"), "Connecting contabo…");
    assert_eq!(text_of(&rt, "remote-share-body"), "This takes a few seconds.");
    assert!(!present(&rt, "remote-share-action"));
    assert!(!present(&rt, "remote-connect-device"));
}

#[test]
fn online_shared_with_the_share_switch_on_and_connect_a_device_opens_add_a_device() {
    let mut rt = popover(shared);
    assert_eq!(rt.state.remote_button_state().0, Lamp::Connection);
    assert_eq!(text_of(&rt, "remote-popover-account"), "@gnoviawan");
    assert_eq!(text_of(&rt, "remote-share-status"), "contabo is shared");
    assert!(present(&rt, "remote-share-switch"));

    tap(&mut rt, "remote-connect-device");
    redraw(&mut rt);
    assert_eq!(rt.state.settings_page().id, PAGE);
    assert!(rt.state.remote_access.sheet_open, "the existing Add a device sheet");
    assert!(!rt.state.remote_popover.open);
}

#[test]
fn turning_the_share_switch_off_unlinks_this_computer() {
    let mut rt = popover(shared);
    rt.state.troupe_connect.sent.clear();
    tap(&mut rt, "remote-share-switch");
    let sent: Vec<_> = rt.state.troupe_connect.sent.iter().map(|(tag, req)| (tag.clone(), req.path.clone())).collect();
    assert_eq!(sent, vec![(ConnectFetch::UnlinkHost, "/connect/unlink".to_owned())]);
}

#[test]
fn open_another_computer_lists_this_window_and_why_home_is_offline_then_adds_one() {
    let mut rt = popover(|s| {
        shared(s);
        home(s, false);
    });
    assert_eq!(words_in(&rt, "remote-open-list"), ["contabo", "This window", "HOME", "Troupe isn't running there"]);

    tap(&mut rt, "remote-add-computer");
    redraw(&mut rt);
    assert!(present(&rt, &format!("{ADD_COMPUTER}-dialog")), "the sheet opens");
    assert!(rt.state.add_computer.showing, "and watches the account");
    assert!(shows(&rt, "Add a computer"));
    assert!(shows(&rt, "Open it from here like contabo."));
    assert_eq!(text_of(&rt, "add-computer-spots"), "Free plan: 1 of 3 spots left.");
    assert!(present(&rt, "add-computer-tab-screen"));

    tap(&mut rt, "add-computer-close");
    redraw(&mut rt);
    assert!(!present(&rt, &format!("{ADD_COMPUTER}-dialog")));
    assert!(!rt.state.add_computer.showing, "closing stops the watch");
}

#[test]
fn on_the_web_picking_another_computer_opens_it_in_this_window() {
    let mut rt = popover(|s| {
        web(s);
        shared(s);
        home(s, true);
    });
    tap(&mut rt, "remote-open-host-home");
    assert_eq!(rt.state.host_switcher.switched_hosts, ["host-home"]);
    assert!(!rt.state.remote_popover.open);
}

/// The saved computers a test writes, in a folder of its own that goes when the test ends.
struct SavedOnDisk(std::path::PathBuf);

impl SavedOnDisk {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("troupe-remote-popover-{name}-{}", std::process::id()));
        crate::remote_hosts::store::override_file(Some(root.join("remote").join("client.json")));
        Self(root)
    }
}

impl Drop for SavedOnDisk {
    fn drop(&mut self) {
        crate::remote_hosts::store::override_file(None);
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Picks `item` (0 Rename, 1 Archive or Unarchive, 2 Remove) from HOME's `…` menu.
fn home_menu(rt: &mut Runtime<State>, item: usize) {
    tap(rt, "remote-open-more-host-home");
    tap(rt, &format!("remote-open-menu-host-home-item{item}"));
    redraw(rt);
}

#[test]
fn a_saved_computer_its_menu_renames_it_in_place_escape_cancels_and_enter_saves() {
    let _disk = SavedOnDisk::new("rename");
    let mut rt = popover(|s| {
        shared(s);
        home(s, false);
    });
    assert_eq!(label_of(&rt, "remote-open-more-host-home"), "More for HOME");
    assert!(!present(&rt, &format!("remote-open-more-{}", model::remote_cache::LOCAL_HOST_ID)), "This window has none");

    tap(&mut rt, "remote-open-more-host-home");
    assert_eq!(words_in(&rt, "remote-open-menu-host-home-menu"), ["Rename", "Archive", "Remove"]);
    tap(&mut rt, "remote-open-menu-host-home-item0");
    redraw(&mut rt);
    assert_eq!(focused(&mut rt).as_deref(), Some("host-rename-input"), "the name becomes a field in its row");
    assert_eq!(rt.state.host_switcher.rename_input.text, "HOME");
    press(&mut rt, Key::Escape);
    assert!(!present(&rt, "host-rename-input"));
    assert!(rt.state.remote_popover.open, "Escape cancels the rename and keeps the popover");

    home_menu(&mut rt, 0);
    rt.state.host_switcher.rename_input = rune::TextEdit::new("Studio");
    redraw(&mut rt);
    tap(&mut rt, "host-rename-input");
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.remote_hosts.get("host-home", NOW_MS).unwrap().display_name, "Studio");
    assert_eq!(words_in(&rt, "remote-open-list"), ["contabo", "This window", "Studio", "Troupe isn't running there"]);
}

#[test]
fn archive_moves_a_saved_computer_under_archived_where_unarchive_brings_it_back() {
    let _disk = SavedOnDisk::new("archive");
    let mut rt = popover(|s| {
        shared(s);
        home(s, false);
    });
    home_menu(&mut rt, 1);
    assert!(rt.state.remote_hosts.get("host-home", NOW_MS).unwrap().archived);
    assert_eq!(text_of(&rt, "remote-open-archived-heading"), "Archived (local only)");
    assert_eq!(words_in(&rt, "remote-open-archived-list"), ["HOME", "Troupe isn't running there"]);
    assert_eq!(words_in(&rt, "remote-open-list"), ["contabo", "This window"]);

    tap(&mut rt, "remote-open-more-host-home");
    assert_eq!(words_in(&rt, "remote-open-menu-host-home-menu"), ["Rename", "Unarchive", "Remove"]);
    tap(&mut rt, "remote-open-menu-host-home-item1");
    redraw(&mut rt);
    assert!(!present(&rt, "remote-open-archived-list"));
    assert_eq!(words_in(&rt, "remote-open-list"), ["contabo", "This window", "HOME", "Troupe isn't running there"]);
}

#[test]
fn remove_asks_first_cancel_keeps_the_computer_and_remove_deletes_it_from_this_device() {
    let _disk = SavedOnDisk::new("remove");
    let mut rt = popover(|s| {
        shared(s);
        home(s, false);
    });
    home_menu(&mut rt, 2);
    assert!(!rt.state.remote_popover.open, "the popover gives way to the confirm");
    assert!(present(&rt, "host-remove-dialog"));
    assert!(shows(&rt, "Remove host"));
    assert!(shows(
        &rt,
        "Remove \"HOME\" from this device? This deletes its saved record, cached chats, and device credential on this device only. Other hosts are not affected."
    ));
    tap(&mut rt, "cancel");
    redraw(&mut rt);
    assert!(!present(&rt, "host-remove-dialog"));
    assert!(rt.state.remote_hosts.get("host-home", NOW_MS).is_some(), "Cancel keeps it");

    tap(&mut rt, BUTTON);
    redraw(&mut rt);
    home_menu(&mut rt, 2);
    tap(&mut rt, "confirm");
    redraw(&mut rt);
    assert!(!present(&rt, "host-remove-dialog"));
    assert!(rt.state.remote_hosts.get("host-home", NOW_MS).is_none());
    tap(&mut rt, BUTTON);
    redraw(&mut rt);
    assert_eq!(words_in(&rt, "remote-open-list"), ["contabo", "This window"]);
}

#[test]
fn a_device_asking_the_button_counts_it_and_allow_full_control_lets_it_in() {
    let mut rt = strip(shared);
    devices_ask(&mut rt, &[("dev-phone", "Safari on iPhone", "482913")]);
    assert_eq!(button_label(&rt), "Remote · 1 asking");
    assert_eq!(rt.state.remote_button_state().0, Lamp::Warning);
    assert_eq!(words_in(&rt, BUTTON), ["1"], "the count sits on the button");
    assert!(!present(&rt, "remote-button-status"), "the count takes the corner");

    tap(&mut rt, BUTTON);
    redraw(&mut rt);
    assert_eq!(
        words_in(&rt, "remote-request-dev-phone")[..5],
        ["Safari on iPhone", " wants to join. It should show ", "482 913", ".", "Allow, full control"]
    );
    tap(&mut rt, "remote-request-full-dev-phone");
    let (_, payload) = last_call_of(&rt, WsRequestType::DevicesApprove).expect("devices.approve");
    assert_eq!(payload, json!({ "deviceId": "dev-phone", "approvalCode": "482913", "access": "view-only" }));
}

#[test]
fn a_device_asking_view_only_lets_it_in_as_view_only_and_deny_turns_it_away() {
    let mut rt = strip(shared);
    devices_ask(&mut rt, &[("dev-phone", "Safari on iPhone", "482913"), ("dev-tablet", "Chrome on iPad", "111222")]);
    assert_eq!(button_label(&rt), "Remote · 2 asking");
    tap(&mut rt, BUTTON);
    redraw(&mut rt);
    tap(&mut rt, "remote-request-view-dev-phone");
    tap(&mut rt, "remote-request-deny-dev-tablet");
    let (_, approve) = last_call_of(&rt, WsRequestType::DevicesApprove).expect("devices.approve");
    assert_eq!(approve, json!({ "deviceId": "dev-phone", "approvalCode": "482913", "access": "view-only" }));
    let (_, reject) = last_call_of(&rt, WsRequestType::DevicesReject).expect("devices.reject");
    assert_eq!(reject, json!({ "deviceId": "dev-tablet" }));
    assert!(calls_of(&rt, WsRequestType::DevicesSetAccess).is_empty());
}

#[test]
fn offline_computer_this_window_lost_its_computer_and_the_line_says_why() {
    let rt = popover(|s| {
        web(s);
        shared(s);
        s.session.connection.note_control(&Status::HostOffline, s.now);
    });
    assert_eq!(rt.state.remote_button_state().0, Lamp::Muted);
    assert_eq!(text_of(&rt, "remote-share-status"), "contabo is offline");
    assert_eq!(text_of(&rt, "remote-share-body"), "Troupe isn't running on contabo. Start it there.");
    assert!(!present(&rt, "remote-share-action"));
}

#[test]
fn signed_out_sign_in_again_opens_the_flow() {
    let mut rt = popover(|s| linked(s, true));
    assert_eq!(rt.state.remote_button_state().0, Lamp::Warning);
    assert_eq!(text_of(&rt, "remote-share-status"), "You were signed out");
    assert!(shows(&rt, "Sign in again"));
    tap(&mut rt, "remote-share-action");
    redraw(&mut rt);
    assert!(rt.state.remote_access_setup.open);
}

#[test]
fn remote_access_settings_opens_the_page() {
    let mut rt = popover(|_| {});
    tap(&mut rt, "remote-popover-settings");
    redraw(&mut rt);
    assert_eq!(rt.state.settings_page().id, PAGE);
    assert!(!rt.state.remote_popover.open);
}

fn focused(rt: &mut Runtime<State>) -> Option<String> {
    let mut out = None;
    rt.update(|_, tx| out = tx.focused().map(str::to_owned));
    out
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    rt.frame(0.3);
    rt.frame(0.35);
}

#[test]
fn keyboard_tab_follows_the_visual_order_and_escape_closes_back_to_the_button() {
    let mut rt = popover(shared);
    // Opening focuses the first control that takes focus (the Share switch waits while the
    // account loads, as in React); from there Tab walks down the popover and wraps.
    let visual = ["remote-share-switch", "remote-connect-device", "remote-add-computer", "remote-popover-settings"];
    let start = focused(&mut rt).expect("the popover holds focus");
    let at = visual.iter().position(|key| *key == start).expect("focus starts on a popover control");
    for step in 1..=visual.len() {
        press(&mut rt, Key::Tab);
        assert_eq!(focused(&mut rt).as_deref(), Some(visual[(at + step) % visual.len()]), "Tab {step}");
    }
    press(&mut rt, Key::Escape);
    assert!(!rt.state.remote_popover.open, "Escape closes it");
    assert!(!present(&rt, "remote-popover"));
    assert_eq!(focused(&mut rt).as_deref(), Some(BUTTON), "focus goes back to the button");
}
