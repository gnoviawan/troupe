//! "Set up remote access" in two steps, then allow on join: each state React's
//! `SetupRemoteAccessDialog.test.tsx` covers, with the same keyboard, the first-run landing and
//! the pure helpers.

use std::collections::BTreeSet;

use client::http::HttpError;
use client::ws::Output;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::{DeviceAccess, DeviceApproval, DeviceOrigin, DevicePublic, WsEvent, WsEventType, WsRequestType};

use crate::State;
use crate::device_trust_tests::{calls_of, host_config, last_call_of, reply_err, reply_ok};
use crate::remote_access_setup::{KEY, PhoneState, PhoneWatch, SignInPhase, Step, landing_url, phone_state, take_setup_fragment};
use crate::settings_troupe_connect::ConnectFetch;
use crate::settings_troupe_connect_tests::{fleet_host, sample_host_status, sample_session};
use crate::tests::{loaded, present, runtime_with, tap};

const NOW_MS: u64 = 1_700_000_000_000;
const WAITING: &str = "Waiting for your phone. This updates by itself.";

fn redraw(rt: &mut Runtime<State>) {
    rt.update_if(|_, _| true);
    rt.frame(0.016);
    rt.frame(1.0);
}

fn shows(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).any(|t| t.contains(words))
}

fn tick(rt: &mut Runtime<State>, at: f64) {
    rt.update_if(move |s, _| {
        s.now = at;
        s.remote_access_setup_tick(at);
        true
    });
    redraw(rt);
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    rt.frame(0.016);
    rt.frame(0.032);
}

fn focused(rt: &mut Runtime<State>) -> Option<String> {
    let mut out = None;
    rt.update(|_, tx| out = tx.focused().map(str::to_owned));
    out
}

/// Tab from the focused control once round the dialog: the keys focused, in order. The shared
/// dialog's ✕ is not a Tab stop in Rune (React's is), so it is not in these lists.
fn tab_order(rt: &mut Runtime<State>) -> Vec<String> {
    let mut seen: Vec<String> = focused(rt).into_iter().collect();
    for _ in 0..12 {
        press(rt, Key::Tab);
        match focused(rt) {
            Some(key) if !seen.contains(&key) => seen.push(key),
            _ => break,
        }
    }
    seen
}

fn status(s: &mut State, linked: bool, relay: bool) {
    let mut status = sample_host_status("https://connect.usetroupe.dev");
    status.host_id = "host-home".into();
    status.linked = linked;
    status.relay_connected = relay;
    status.display_name = "HOME".into();
    s.troupe_connect.model.host_status = Some(status);
}

fn signed_in(s: &mut State) {
    let mut session = sample_session();
    if let Some(user) = session.user.as_mut() {
        user.github_login = "octo".into();
    }
    s.troupe_connect.model.session = Some(session);
}

/// The flow opened from the status card, with `setup` applied to the state first.
fn flow(setup: impl FnOnce(&mut State)) -> Runtime<State> {
    let mut s = loaded();
    s.first_run.remote_policy = Some("unrestricted".into());
    s.first_run.config = Some(host_config());
    s.device_trust.now_ms_override = Some(NOW_MS);
    setup(&mut s);
    let mut rt = runtime_with(s, (1280.0, 1400.0));
    rt.update_if(|s, _| {
        s.remote_access_setup_open(crate::remote_access_setup::Source::StatusCard, None);
        true
    });
    redraw(&mut rt);
    rt
}

/// Step 2 on a linked computer whose relay is up and whose devices may already make changes.
fn on_phone() -> Runtime<State> {
    let mut rt = flow(|s| {
        status(s, true, true);
        signed_in(s);
        s.troupe_connect.notice_host_writes = Some(true);
    });
    tick(&mut rt, 10.0);
    answer_list(&mut rt, json!([]));
    rt
}

/// A first setup: signed in on an unlinked computer, which the link setup sends links (relay up).
fn linked_here(rt: &mut Runtime<State>) {
    tick(rt, 1.0);
    assert_eq!(sent(rt, ConnectFetch::LinkHost), 1);
    let mut linked = sample_host_status("https://connect.usetroupe.dev");
    linked.host_id = "host-home".into();
    linked.linked = true;
    linked.relay_connected = true;
    linked.display_name = "HOME".into();
    let reply = serde_json::to_value(linked).unwrap();
    rt.update_if(move |s, _| {
        s.troupe_connect_fetched(ConnectFetch::LinkHost, Ok(reply));
        true
    });
    tick(rt, 2.0);
    assert_eq!(rt.state.remote_access_setup.step, Step::Open);
}

/// The `displayName` of each link setup sent.
fn linked_names(rt: &Runtime<State>) -> Vec<String> {
    rt.state
        .troupe_connect
        .sent
        .iter()
        .filter(|(tag, _)| *tag == ConnectFetch::LinkHost)
        .filter_map(|(_, req)| req.body.as_ref()?["displayName"].as_str().map(str::to_owned))
        .collect()
}

fn sent(rt: &Runtime<State>, tag: ConnectFetch) -> usize {
    rt.state.troupe_connect.sent.iter().filter(|(t, _)| *t == tag).count()
}

fn device(id: &str, first_seen: u64) -> DevicePublic {
    DevicePublic {
        id: id.into(),
        name: "Pixel".into(),
        platform: "Android".into(),
        first_seen,
        last_seen: first_seen,
        access: DeviceAccess::ViewOnly,
        approval: DeviceApproval::Approved,
        revoked: false,
        origin: DeviceOrigin::Paired,
        compat: false,
        requires_token_rotation: false,
        can_approve: false,
        changes_requested: false,
    }
}

fn phone_json(id: &str, name: &str, approval: &str, access: &str) -> Value {
    json!({
        "id": id, "name": name, "platform": "Android", "firstSeen": NOW_MS + 1_000, "lastSeen": NOW_MS + 1_000,
        "access": access, "approval": approval, "revoked": false, "origin": "connect"
    })
}

/// Answer the latest `devices.list` with `devices`.
fn answer_list(rt: &mut Runtime<State>, devices: Value) {
    let (list, _) = last_call_of(rt, WsRequestType::DevicesList).expect("devices.list");
    reply_ok(rt, list, devices);
    redraw(rt);
}

/// `device.paired` for `phone`, showing `code`.
fn paired(rt: &mut Runtime<State>, phone: &Value, code: &str) {
    let payload = json!({ "device": phone, "approvalCode": code });
    rt.update_if(move |s, _| {
        s.apply(Output::Event(WsEvent { sid: None, seq: 0, kind: WsEventType::DevicePaired, payload: payload.clone() }));
        true
    });
}

/// A phone signs in and asks to join, showing `code`; the next poll lists it.
fn asks(rt: &mut Runtime<State>, at: f64, phone: Value, code: &str) {
    paired(rt, &phone, code);
    tick(rt, at);
    answer_list(rt, json!([phone]));
}

/// Allow, and the host approves the phone as View only.
fn allowed_view_only(rt: &mut Runtime<State>, id: &str, name: &str) {
    tap(rt, "remote-access-setup-allow");
    let (approve, _) = last_call_of(rt, WsRequestType::DevicesApprove).expect("devices.approve");
    reply_ok(rt, approve, phone_json(id, name, "approved", "view-only"));
}

#[test]
fn the_setup_fragment_comes_off_the_launch_hash_and_onto_the_landing() {
    assert_eq!(take_setup_fragment("#setup=remote-access"), (true, String::new()));
    assert_eq!(take_setup_fragment("#token=abc&setup=remote-access"), (true, "#token=abc".to_owned()));
    assert_eq!(take_setup_fragment("#token=abc"), (false, "#token=abc".to_owned()));
    assert_eq!(take_setup_fragment(""), (false, String::new()));
    assert_eq!(landing_url("http://h:1/".into(), true), "http://h:1/#setup=remote-access");
    assert_eq!(landing_url("http://h:1/#token=t".into(), true), "http://h:1/#token=t&setup=remote-access");
    assert_eq!(landing_url("http://h:1/".into(), false), "http://h:1/");
}

/// React `setupPhoneState`: a device asking comes first, whenever it enrolled, never this one;
/// else the first one allowed here or joined since step 2 opened; denied ones drop out; Connect
/// another device moves past the one shown.
#[test]
fn the_phone_state_follows_the_device_list() {
    let watch = PhoneWatch { since_ms: NOW_MS, ..PhoneWatch::default() };
    let idle = BTreeSet::new();
    let fresh = device("fresh", NOW_MS + 1_000);
    let mut asking = device("asking", 100);
    asking.approval = DeviceApproval::Pending;
    let mut mine = device("mine", 50);
    mine.approval = DeviceApproval::Pending;
    let list = [fresh.clone(), asking.clone(), mine];
    assert_eq!(phone_state(&list, &watch, Some("mine"), &idle), PhoneState::Asking(&asking));

    let old = device("old", NOW_MS - 60_000);
    let mut rejected = device("no", NOW_MS + 100);
    rejected.approval = DeviceApproval::Rejected;
    let mut revoked = device("gone", NOW_MS + 100);
    revoked.revoked = true;
    let second = device("second", NOW_MS + 2_000);
    let all = [old.clone(), rejected.clone(), revoked.clone(), second, fresh.clone()];
    assert_eq!(phone_state(&all, &watch, None, &idle), PhoneState::Done(&fresh));
    let allowed = PhoneWatch { allowed: vec!["old".into()], ..watch.clone() };
    assert_eq!(phone_state(&all, &allowed, None, &idle), PhoneState::Done(&old));
    assert_eq!(phone_state(&[old, rejected, revoked], &watch, None, &idle), PhoneState::Waiting);
    // Within the clock skew still counts as new.
    let skewed = device("skew", NOW_MS - 4_000);
    assert_eq!(phone_state(std::slice::from_ref(&skewed), &watch, None, &idle), PhoneState::Done(&skewed));

    let settled = PhoneWatch { settled: vec!["fresh".into()], ..watch };
    assert_eq!(phone_state(&[fresh], &settled, None, &idle), PhoneState::Waiting);
}

#[test]
fn signed_out_it_opens_on_sign_in_with_the_name_to_edit() {
    let mut rt = flow(|s| status(s, false, false));
    assert!(present(&rt, "remote-access-setup-dialog"));
    assert_eq!(rt.state.remote_access_setup.step, Step::SignIn);
    for words in [
        "Step 1 of 2",
        "Open HOME from anywhere",
        "Sign in with GitHub so your phone and your other computers can find HOME. Connections are end-to-end encrypted, and GitHub is only used to know it's you.",
        "This computer's name",
        "Sign in with GitHub",
        "Not now",
        "I run my own server",
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    assert_eq!(rt.state.remote_access_setup.name.text, "HOME");
    assert_eq!(focused(&mut rt).as_deref(), Some("remote-access-setup-name"));
    assert_eq!(
        tab_order(&mut rt),
        [
            "remote-access-setup-name",
            "remote-access-setup-sign-in-action",
            "remote-access-setup-not-now",
            "remote-access-setup-own-server-toggle",
            "close",
        ]
    );

    tap(&mut rt, "remote-access-setup-own-server-toggle");
    assert!(present(&rt, "remote-access-setup-server-url"));
    assert!(shows(&rt, "Troupe Connect server"));
}

/// Return in the name field signs in, and once signed in the computer links under that name.
#[test]
fn return_in_the_name_field_signs_in_and_links_under_the_typed_name() {
    let mut rt = flow(|s| status(s, false, false));
    rt.update_if(|s, _| {
        s.remote_access_setup.name = rune::TextEdit::new("studio");
        true
    });
    redraw(&mut rt);
    tap(&mut rt, "remote-access-setup-name");
    let before = rt.state.troupe_connect.sent_control.len();
    press(&mut rt, Key::Enter);
    assert!(rt.state.remote_access_setup.sign_in_attempted);
    assert!(rt.state.troupe_connect.sent_control.len() > before, "the GitHub sign-in starts");
    assert_eq!(rt.state.remote_access_setup_sign_in_phase(), SignInPhase::SigningIn);
    redraw(&mut rt);
    assert!(shows(&rt, "Finish signing in in your browser…"));
    assert!(!present(&rt, "remote-access-setup-name"), "the name waits with the sign-in");

    rt.update_if(|s, _| {
        signed_in(s);
        s.troupe_connect.model.loading = false;
        s.troupe_connect.oauth_poll = None;
        true
    });
    tick(&mut rt, 1.0);
    let (tag, req) = rt.state.troupe_connect.sent.last().cloned().unwrap();
    assert_eq!(tag, ConnectFetch::LinkHost);
    assert_eq!(req.body.as_ref().and_then(|b| b["displayName"].as_str()), Some("studio"));
}

/// Signed in before the host status arrives (a web sign-in's return, a saved session landing on
/// `#setup=remote-access`): the field takes the host's name before the link goes out, so the
/// computer links under it, never under the "This computer" placeholder.
#[test]
fn signed_in_before_the_host_status_arrives_it_links_under_the_host_name() {
    let mut rt = flow(|s| {
        signed_in(s);
        s.troupe_connect.model.host_status = None;
    });
    tick(&mut rt, 1.0);
    assert!(linked_names(&rt).is_empty(), "no link without the host status");
    rt.update_if(|s, _| {
        status(s, false, false);
        true
    });
    tick(&mut rt, 2.0);
    assert_eq!(linked_names(&rt), ["HOME"]);
}

#[test]
fn sign_in_waits_for_the_browser_with_cancel() {
    let mut rt = flow(|s| status(s, false, false));
    tap(&mut rt, "remote-access-setup-sign-in-action");
    redraw(&mut rt);
    assert!(shows(&rt, "Finish signing in in your browser…"));
    tap(&mut rt, "remote-access-setup-cancel-sign-in");
    assert_eq!(rt.state.remote_access_setup_sign_in_phase(), SignInPhase::Idle);
}

/// A web poll sign-in whose GitHub tab the browser blocked: the flow stays open on "Finish
/// signing in", and Continue to GitHub opens the start URL from the tap.
#[test]
fn a_blocked_sign_in_tab_offers_continue_to_github_and_the_flow_stays_open() {
    let mut rt = flow(|s| status(s, false, false));
    tap(&mut rt, "remote-access-setup-sign-in-action");
    let url = "https://connect.usetroupe.dev/v1/auth/github/start?poll_ticket=t1";
    rt.update_if(|s, _| {
        s.troupe_connect.model.loading = false;
        s.troupe_connect.oauth_poll = Some(crate::settings_troupe_connect_api::OAuthPollState {
            connect_url: "https://connect.usetroupe.dev".into(),
            poll_id: "p1".into(),
            poll_secret: "ps".into(),
            started_at: 0.0,
            expires_at: 600.0,
            next_poll_at: 1.5,
            in_flight: false,
            generation: s.troupe_connect.model.sign_in_generation,
        });
        true
    });
    redraw(&mut rt);
    assert_eq!(rt.state.remote_access_setup_sign_in_phase(), SignInPhase::SigningIn);
    assert!(!present(&rt, "remote-access-setup-continue-to-github"), "no button while the tab opened");

    rt.update_if(move |s, _| {
        s.troupe_connect.oauth_continue_url = Some(url.to_owned());
        true
    });
    redraw(&mut rt);
    assert!(rt.state.remote_access_setup.open, "the flow stays open while the poll runs");
    assert!(shows(&rt, "Continue to GitHub"));
    let _ = rt.take_url_requests();
    tap(&mut rt, "remote-access-setup-continue-to-github");
    assert_eq!(rt.take_url_requests(), [url.to_owned()]);
    assert!(rt.state.troupe_connect.oauth_poll.is_some(), "the poll keeps running");
    redraw(&mut rt);
    assert!(
        !present(&rt, "remote-access-setup-continue-to-github"),
        "the opened tab spent the single-use start ticket, so Continue goes away"
    );

    tap(&mut rt, "remote-access-setup-cancel-sign-in");
    assert_eq!(rt.state.remote_access_setup_sign_in_phase(), SignInPhase::Idle);
    assert!(rt.state.troupe_connect.oauth_continue_url.is_none());
}

/// D14: once signed in, this computer links itself, then the flow moves to step 2.
#[test]
fn signed_in_it_links_this_computer_and_moves_on() {
    let mut rt = flow(|s| {
        status(s, false, false);
        signed_in(s);
    });
    tick(&mut rt, 1.0);
    assert_eq!(sent(&rt, ConnectFetch::LinkHost), 1, "linked without a switch to find");
    assert!(shows(&rt, "Linking HOME…"));
    tick(&mut rt, 2.0);
    assert_eq!(sent(&rt, ConnectFetch::LinkHost), 1, "once");

    let mut linked = sample_host_status("https://connect.usetroupe.dev");
    linked.linked = true;
    linked.relay_connected = true;
    linked.display_name = "HOME".into();
    let reply = serde_json::to_value(linked).unwrap();
    rt.update_if(move |s, _| {
        s.troupe_connect_fetched(ConnectFetch::LinkHost, Ok(reply));
        true
    });
    tick(&mut rt, 3.0);
    assert_eq!(rt.state.remote_access_setup.step, Step::Open);
    assert!(shows(&rt, "Step 2 of 2"));
    assert!(shows(&rt, "Connect your phone"));
}

#[test]
fn a_failed_link_says_so_and_try_again_links_again() {
    let mut rt = flow(|s| {
        status(s, false, false);
        signed_in(s);
    });
    tick(&mut rt, 1.0);
    rt.update_if(|s, _| {
        s.troupe_connect_fetched(ConnectFetch::LinkHost, Err(HttpError::Network("offline".into())));
        true
    });
    tick(&mut rt, 2.0);
    assert_eq!(rt.state.remote_access_setup_sign_in_phase(), SignInPhase::LinkError);
    assert!(shows(&rt, "Couldn't link HOME. Try again."));
    assert!(!present(&rt, "remote-access-setup-sign-in-action"));
    tap(&mut rt, "remote-access-setup-retry-link");
    tick(&mut rt, 3.0);
    assert_eq!(sent(&rt, ConnectFetch::LinkHost), 2);
}

#[test]
fn at_the_computer_limit_it_lists_the_other_computers_to_disconnect() {
    let mut rt = flow(|s| {
        status(s, false, false);
        signed_in(s);
        s.troupe_connect.model.quota_exceeded = Some(model::connect::QuotaExceededState { plan: "free".into(), max_hosts: 3, active_hosts: 3, message: String::new() });
        s.troupe_connect.model.fleet_hosts = vec![fleet_host("studio-mac"), fleet_host("host-home")];
    });
    tick(&mut rt, 1.0);
    assert_eq!(sent(&rt, ConnectFetch::LinkHost), 0, "no link at the limit");
    assert!(shows(&rt, "Disconnect one to link HOME, or upgrade to Pro."));
    assert!(present(&rt, "remote-access-setup-disconnect-studio-mac"));
    assert!(!present(&rt, "remote-access-setup-disconnect-host-home"), "not this computer");
    let before = rt.state.troupe_connect.sent_control.len();
    tap(&mut rt, "remote-access-setup-disconnect-studio-mac");
    assert!(rt.state.troupe_connect.sent_control.len() > before, "the removal goes out");
}

#[test]
fn not_now_and_escape_close_and_never_unlink() {
    let mut rt = flow(|s| status(s, false, false));
    tap(&mut rt, "remote-access-setup-not-now");
    assert!(!rt.state.overlays.is_open(KEY));
    assert!(!rt.state.remote_access_setup.open);
    assert!(!present(&rt, "remote-access-setup-dialog"));

    let mut rt = flow(|s| status(s, false, false));
    press(&mut rt, Key::Escape);
    tick(&mut rt, 1.0);
    assert!(!rt.state.remote_access_setup.open);
    assert_eq!(sent(&rt, ConnectFetch::UnlinkHost), 0);
}

#[test]
fn a_linked_computer_opens_on_step_two_the_qr_the_three_steps_and_it_waits() {
    let mut rt = on_phone();
    assert_eq!(rt.state.remote_access_setup.step, Step::Open);
    assert!(present(&rt, "remote-access-setup-qr"));
    for words in [
        "Step 2 of 2",
        "Connect your phone",
        "Point your phone's camera at the code, or open app.usetroupe.dev",
        "Sign in as @octo",
        "Tap HOME",
        WAITING,
        "Keep HOME awake with Troupe running so your phone can connect.",
        "Copy link",
        "I'll do this later",
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    assert!(!shows(&rt, "What can your devices do?"), "the access question left setup");
    assert_eq!(tab_order(&mut rt), ["remote-access-setup-copy-link", "remote-access-setup-later", "close"]);
    assert!(!calls_of(&rt, WsRequestType::DevicesList).is_empty(), "step 2 reads the device list");
    tap(&mut rt, "remote-access-setup-later");
    assert!(!rt.state.remote_access_setup.open);
}

#[test]
fn step_two_waits_for_the_relay_before_showing_the_code() {
    let mut rt = flow(|s| {
        status(s, true, false);
        signed_in(s);
        s.troupe_connect.notice_host_writes = Some(true);
    });
    tick(&mut rt, 10.0);
    assert!(shows(&rt, "Connecting HOME…"));
    assert!(shows(&rt, "This takes a few seconds."));
    assert!(!present(&rt, "remote-access-setup-qr"));
    assert!(!present(&rt, "remote-access-setup-copy-link"));
    assert!(shows(&rt, "I'll do this later"));
    let reads = sent(&rt, ConnectFetch::HostStatus);
    tick(&mut rt, 13.0);
    assert!(sent(&rt, ConnectFetch::HostStatus) > reads, "the link status is read again every 3 s");

    rt.update_if(|s, _| {
        if let Some(h) = s.troupe_connect.model.host_status.as_mut() {
            h.relay_connected = true;
        }
        true
    });
    tick(&mut rt, 16.0);
    assert!(present(&rt, "remote-access-setup-qr"));
    assert!(shows(&rt, WAITING));
}

/// A first setup lets devices make changes (each still asks and gets its own access); a refusal
/// shows with Try again, which asks again.
#[test]
fn a_first_setup_lets_devices_make_changes_and_try_again_asks_again() {
    let mut rt = flow(|s| {
        status(s, false, false);
        signed_in(s);
        s.troupe_connect.notice_host_writes = Some(false);
    });
    linked_here(&mut rt);
    let (tag, req) = rt.state.troupe_connect.sent.iter().rev().find(|(t, _)| *t == ConnectFetch::SetHostWrites).cloned().unwrap();
    assert_eq!(tag, ConnectFetch::SetHostWrites);
    assert_eq!(req.body, Some(json!({ "allowWrites": true })));

    rt.update_if(|s, _| {
        s.troupe_connect_fetched(ConnectFetch::SetHostWrites, Err(HttpError::Network("offline".into())));
        true
    });
    redraw(&mut rt);
    assert!(present(&rt, "remote-access-setup-prepare-error"));
    tap(&mut rt, "remote-access-setup-retry");
    assert_eq!(sent(&rt, ConnectFetch::SetHostWrites), 2);
    assert!(!present(&rt, "remote-access-setup-prepare-error"));
}

/// Reopened on a computer already linked, setup leaves "Let my devices make changes" as the user
/// left it: off stays off.
#[test]
fn reopened_on_a_linked_computer_it_leaves_let_my_devices_make_changes_off() {
    let mut rt = flow(|s| {
        status(s, true, true);
        signed_in(s);
        s.troupe_connect.notice_host_writes = Some(false);
    });
    tick(&mut rt, 10.0);
    answer_list(&mut rt, json!([]));
    assert_eq!(rt.state.remote_access_setup.step, Step::Open);
    assert!(shows(&rt, WAITING));
    assert_eq!(sent(&rt, ConnectFetch::SetHostWrites), 0);
}

/// Turning "Let my devices make changes" off is still out when a first setup reaches step 2: it
/// lands first, then setup reads the host's setting and lets devices make changes.
#[test]
fn a_first_setup_waits_for_a_writes_change_already_out() {
    let mut rt = flow(|s| {
        status(s, false, false);
        signed_in(s);
        s.troupe_connect.notice_host_writes = Some(true);
        s.troupe_connect_set_full_control(false);
    });
    linked_here(&mut rt);
    assert_eq!(sent(&rt, ConnectFetch::SetHostWrites), 1, "only the change already out");

    rt.update_if(|s, _| {
        s.troupe_connect_fetched(ConnectFetch::SetHostWrites, Ok(json!({ "remoteWrites": false })));
        true
    });
    tick(&mut rt, 3.0);
    assert_eq!(sent(&rt, ConnectFetch::SetHostWrites), 2);
    let (_, req) = rt.state.troupe_connect.sent.iter().rev().find(|(t, _)| *t == ConnectFetch::SetHostWrites).cloned().unwrap();
    assert_eq!(req.body, Some(json!({ "allowWrites": true })));
}

#[test]
fn step_two_leaves_the_host_alone_when_devices_already_make_changes_or_the_admin_says_view_only() {
    let rt = on_phone();
    assert_eq!(sent(&rt, ConnectFetch::SetHostWrites), 0);

    let rt = flow(|s| {
        status(s, true, true);
        signed_in(s);
        s.first_run.remote_policy = Some("view-only".into());
        s.troupe_connect.notice_host_writes = Some(false);
    });
    assert_eq!(sent(&rt, ConnectFetch::SetHostWrites), 0);
}

/// The device's event reads the list at once, as React does: no wait for the 3 s poll.
#[test]
fn a_device_that_asks_shows_at_once_without_waiting_for_the_poll() {
    let mut rt = on_phone();
    let lists = |rt: &Runtime<State>| calls_of(rt, WsRequestType::DevicesList).len();
    let before = lists(&rt);
    paired(&mut rt, &phone_json("pixel", "Pixel 8", "pending", "view-only"), "482913");
    assert_eq!(lists(&rt), before + 1, "the event itself reads the list");
    answer_list(&mut rt, json!([phone_json("pixel", "Pixel 8", "pending", "view-only")]));
    assert!(shows(&rt, "Pixel 8 wants to open HOME"));
    assert!(!shows(&rt, WAITING));
}

#[test]
fn a_device_that_asks_turns_the_dialog_into_its_approval() {
    let mut rt = on_phone();
    asks(&mut rt, 13.0, phone_json("pixel", "Pixel 8", "pending", "view-only"), "482913");
    for words in [
        "Pixel 8 wants to open HOME",
        "Step 2 of 2",
        "Check that it shows 482 913, then choose what it can do.",
        "Full control",
        "Prompt agents, run commands and edit files.",
        "View only",
        "Watch chats and terminals, browse files.",
        "Allow",
        "Deny",
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    assert!(!shows(&rt, WAITING));
    assert_eq!(rt.state.remote_access_setup_access("pixel"), DeviceAccess::FullControl);
    assert_eq!(focused(&mut rt).as_deref(), Some("remote-access-setup-full"));
    assert_eq!(
        tab_order(&mut rt),
        ["remote-access-setup-full", "remote-access-setup-view-only", "remote-access-setup-allow", "remote-access-setup-deny", "close"]
    );
}

/// Allow with View only: approved as View only, never raised, then Done, which Return closes.
#[test]
fn allow_with_view_only_leaves_the_device_view_only() {
    let mut rt = on_phone();
    asks(&mut rt, 13.0, phone_json("pixel", "Pixel 8", "pending", "view-only"), "482913");
    tap(&mut rt, "remote-access-setup-view-only");
    assert_eq!(rt.state.remote_access_setup_access("pixel"), DeviceAccess::ViewOnly);
    tap(&mut rt, "remote-access-setup-allow");

    let (approve, payload) = last_call_of(&rt, WsRequestType::DevicesApprove).expect("devices.approve");
    assert_eq!(payload, json!({ "deviceId": "pixel", "approvalCode": "482913", "access": "view-only" }));
    reply_ok(&mut rt, approve, phone_json("pixel", "Pixel 8", "approved", "view-only"));
    answer_list(&mut rt, json!([phone_json("pixel", "Pixel 8", "approved", "view-only")]));
    assert!(calls_of(&rt, WsRequestType::DevicesSetAccess).is_empty(), "never raised");

    for words in [
        "Pixel 8 is connected",
        "It can open HOME whenever Troupe runs here, view only. Closing the window keeps sharing on Mac; Quit Troupe stops sharing. Change that or remove it any time in Remote access settings.",
        "Done",
        "Connect another device",
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    assert_eq!(focused(&mut rt).as_deref(), Some("remote-access-setup-done"));
    assert_eq!(tab_order(&mut rt), ["remote-access-setup-done", "remote-access-setup-another", "close"]);
    // Round the dialog and back on Done: Return presses it.
    assert_eq!(focused(&mut rt).as_deref(), Some("remote-access-setup-done"));
    press(&mut rt, Key::Enter);
    assert!(!rt.state.remote_access_setup.open, "Return on Done closes");
}

#[test]
fn allow_with_full_control_approves_then_raises() {
    let mut rt = on_phone();
    asks(&mut rt, 13.0, phone_json("pixel", "Pixel 8", "pending", "view-only"), "482913");
    tap(&mut rt, "remote-access-setup-allow");
    let (approve, payload) = last_call_of(&rt, WsRequestType::DevicesApprove).expect("devices.approve");
    assert_eq!(payload["access"], json!("view-only"));
    reply_ok(&mut rt, approve, phone_json("pixel", "Pixel 8", "approved", "view-only"));
    let (raise, payload) = last_call_of(&rt, WsRequestType::DevicesSetAccess).expect("devices.set_access");
    assert_eq!(payload, json!({ "deviceId": "pixel", "access": "full-control" }));
    reply_ok(&mut rt, raise, phone_json("pixel", "Pixel 8", "approved", "full-control"));
    answer_list(&mut rt, json!([phone_json("pixel", "Pixel 8", "approved", "full-control")]));
    assert!(shows(&rt, "Pixel 8 is connected"));
    assert!(shows(&rt, "It can open HOME whenever Troupe runs here, with full control."));
}

#[test]
fn a_failed_raise_leaves_it_connected_view_only_and_says_why() {
    let mut rt = on_phone();
    asks(&mut rt, 13.0, phone_json("pixel", "Pixel 8", "pending", "view-only"), "482913");
    allowed_view_only(&mut rt, "pixel", "Pixel 8");
    let (raise, _) = last_call_of(&rt, WsRequestType::DevicesSetAccess).expect("devices.set_access");
    reply_err(&mut rt, raise, "INTERNAL", "set_access failed");
    answer_list(&mut rt, json!([phone_json("pixel", "Pixel 8", "approved", "view-only")]));
    assert!(shows(&rt, "Pixel 8 is connected"));
    assert!(shows(&rt, "It can open HOME whenever Troupe runs here, view only."));
    assert!(present(&rt, "remote-access-setup-done-error"));
}

/// A device that enrolled before setup, allowed here: a failed raise still shows it connected, View
/// only, with the reason (the approval counts on its own).
#[test]
fn a_failed_raise_still_shows_a_device_that_enrolled_before_setup_as_connected() {
    let mut old = phone_json("pixel", "Pixel 8", "pending", "view-only");
    old["firstSeen"] = json!(1);
    let mut rt = on_phone();
    asks(&mut rt, 13.0, old.clone(), "482913");
    allowed_view_only(&mut rt, "pixel", "Pixel 8");
    let (raise, _) = last_call_of(&rt, WsRequestType::DevicesSetAccess).expect("devices.set_access");
    reply_err(&mut rt, raise, "INTERNAL", "set_access failed");
    old["approval"] = json!("approved");
    answer_list(&mut rt, json!([old]));
    assert!(shows(&rt, "Pixel 8 is connected"));
    assert!(shows(&rt, "It can open HOME whenever Troupe runs here, view only."));
    assert!(present(&rt, "remote-access-setup-done-error"));
}

/// Allow with Full control: the dialog stays on the approval until the host has set it, so Done
/// never shows View only first or lets the dialog close before a refusal can show.
#[test]
fn done_waits_until_full_control_is_set() {
    let mut rt = on_phone();
    asks(&mut rt, 13.0, phone_json("pixel", "Pixel 8", "pending", "view-only"), "482913");
    allowed_view_only(&mut rt, "pixel", "Pixel 8");
    answer_list(&mut rt, json!([phone_json("pixel", "Pixel 8", "approved", "view-only")]));
    assert!(!shows(&rt, "Pixel 8 is connected"), "not while Full control is out");
    assert!(shows(&rt, "Pixel 8 wants to open HOME"));
    assert!(!present(&rt, "remote-access-setup-done"));

    let (raise, _) = last_call_of(&rt, WsRequestType::DevicesSetAccess).expect("devices.set_access");
    reply_ok(&mut rt, raise, phone_json("pixel", "Pixel 8", "approved", "full-control"));
    redraw(&mut rt);
    assert!(shows(&rt, "Pixel 8 is connected"));
    assert!(shows(&rt, "It can open HOME whenever Troupe runs here, with full control."));
}

/// An Allow that never went through (Return on a partial code, or a code the host refused) does
/// not count the device as allowed here: approved later from elsewhere, an old device is not
/// shown as this setup's phone.
#[test]
fn an_allow_that_did_not_go_through_does_not_count_the_device_as_allowed_here() {
    let old = |approval: &str| {
        json!({
            "id": "pixel", "name": "Pixel 8", "platform": "Android", "firstSeen": 1, "lastSeen": 1,
            "access": "view-only", "approval": approval, "revoked": false, "origin": "connect"
        })
    };
    let mut rt = on_phone();
    tick(&mut rt, 13.0);
    answer_list(&mut rt, json!([old("pending")]));
    assert!(shows(&rt, "Pixel 8 wants to open HOME"));
    tap(&mut rt, "remote-access-setup-manual-code");
    rt.key(KeyEvent { key: Key::Text("123".into()), mods: Mods::default() });
    rt.frame(0.016);
    press(&mut rt, Key::Enter);
    assert!(calls_of(&rt, WsRequestType::DevicesApprove).is_empty(), "three digits send nothing");
    rt.key(KeyEvent { key: Key::Text("456".into()), mods: Mods::default() });
    rt.frame(0.016);
    tap(&mut rt, "remote-access-setup-allow");
    let (approve, _) = last_call_of(&rt, WsRequestType::DevicesApprove).expect("devices.approve");
    reply_err(&mut rt, approve, "INVALID_CODE", "wrong code");
    redraw(&mut rt);
    assert!(present(&rt, "remote-access-setup-approve-error"));

    // Another window approves it with the right code.
    tick(&mut rt, 16.0);
    answer_list(&mut rt, json!([old("approved")]));
    assert!(!shows(&rt, "Pixel 8 is connected"));
    assert!(shows(&rt, WAITING));
}

#[test]
fn deny_rejects_the_device_and_the_dialog_waits_again() {
    let mut rt = on_phone();
    asks(&mut rt, 13.0, phone_json("pixel", "Pixel 8", "pending", "view-only"), "482913");
    tap(&mut rt, "remote-access-setup-deny");
    let (reject, payload) = last_call_of(&rt, WsRequestType::DevicesReject).expect("devices.reject");
    assert_eq!(payload["deviceId"], json!("pixel"));
    reply_ok(&mut rt, reject, json!({ "deviceId": "pixel", "rejected": true }));
    answer_list(&mut rt, json!([phone_json("pixel", "Pixel 8", "rejected", "view-only")]));
    assert!(calls_of(&rt, WsRequestType::DevicesApprove).is_empty());
    assert!(shows(&rt, "Connect your phone"));
    assert!(shows(&rt, WAITING));
}

/// No live code (the device paired before this window listened): the six digits are typed, and
/// Return in the field allows.
#[test]
fn without_a_live_code_return_in_the_code_field_allows() {
    let mut rt = on_phone();
    tick(&mut rt, 13.0);
    answer_list(&mut rt, json!([phone_json("pixel", "Pixel 8", "pending", "view-only")]));
    assert!(shows(&rt, "Check that it shows …, then choose what it can do."));
    assert_eq!(focused(&mut rt).as_deref(), Some("remote-access-setup-manual-code"));
    tap(&mut rt, "remote-access-setup-allow");
    assert!(calls_of(&rt, WsRequestType::DevicesApprove).is_empty(), "Allow waits for six digits");

    tap(&mut rt, "remote-access-setup-manual-code");
    rt.key(KeyEvent { key: Key::Text("482913".into()), mods: Mods::default() });
    rt.frame(0.016);
    press(&mut rt, Key::Enter);
    let (_, payload) = last_call_of(&rt, WsRequestType::DevicesApprove).expect("devices.approve");
    assert_eq!(payload, json!({ "deviceId": "pixel", "approvalCode": "482913", "access": "view-only" }));
}

#[test]
fn an_administrator_view_only_policy_locks_full_control_with_the_reason() {
    let mut rt = flow(|s| {
        status(s, true, true);
        signed_in(s);
        s.first_run.remote_policy = Some("view-only".into());
    });
    tick(&mut rt, 10.0);
    answer_list(&mut rt, json!([]));
    asks(&mut rt, 13.0, phone_json("pixel", "Pixel 8", "pending", "view-only"), "482913");
    assert!(shows(&rt, "Set to view only by your administrator."));
    assert_eq!(rt.state.remote_access_setup_access("pixel"), DeviceAccess::ViewOnly);
    tap(&mut rt, "remote-access-setup-full");
    assert_eq!(rt.state.remote_access_setup_access("pixel"), DeviceAccess::ViewOnly, "Full control can't be picked");
}

#[test]
fn connect_another_device_goes_back_to_the_code_and_the_next_one_starts_on_full_control() {
    let mut rt = on_phone();
    asks(&mut rt, 13.0, phone_json("pixel", "Pixel 8", "pending", "view-only"), "482913");
    tap(&mut rt, "remote-access-setup-view-only");
    allowed_view_only(&mut rt, "pixel", "Pixel 8");
    let approved = phone_json("pixel", "Pixel 8", "approved", "view-only");
    answer_list(&mut rt, json!([approved.clone()]));
    tap(&mut rt, "remote-access-setup-another");
    assert!(shows(&rt, "Connect your phone"));
    assert!(present(&rt, "remote-access-setup-qr"));

    let ipad = phone_json("ipad", "Safari on iPad", "pending", "view-only");
    paired(&mut rt, &ipad, "111222");
    tick(&mut rt, 16.0);
    answer_list(&mut rt, json!([approved, ipad]));
    assert!(shows(&rt, "Safari on iPad wants to open HOME"));
    assert_eq!(rt.state.remote_access_setup_access("ipad"), DeviceAccess::FullControl);
}

/// Two phones joined without asking: Connect another device, pressed a minute later, shows the
/// second rather than waiting for a third.
#[test]
fn connect_another_device_shows_a_second_phone_that_already_joined() {
    let mut rt = on_phone();
    tick(&mut rt, 13.0);
    let mut ipad = phone_json("ipad", "Safari on iPad", "approved", "view-only");
    ipad["firstSeen"] = json!(NOW_MS + 2_000);
    answer_list(&mut rt, json!([phone_json("pixel", "Pixel 8", "approved", "full-control"), ipad]));
    assert!(shows(&rt, "Pixel 8 is connected"));
    rt.update_if(|s, _| {
        s.device_trust.now_ms_override = Some(NOW_MS + 60_000);
        true
    });
    tap(&mut rt, "remote-access-setup-another");
    redraw(&mut rt);
    assert!(shows(&rt, "Safari on iPad is connected"));
}

#[test]
fn a_device_that_joins_without_asking_shows_as_connected_with_its_access() {
    let mut rt = on_phone();
    tick(&mut rt, 13.0);
    answer_list(&mut rt, json!([phone_json("pixel", "Pixel 8", "approved", "full-control")]));
    assert!(shows(&rt, "Pixel 8 is connected"));
    assert!(shows(&rt, "with full control"));
}

#[test]
fn the_first_run_landing_opens_the_flow_once_live() {
    let mut s = loaded();
    let cleaned = s.remote_access_setup_boot("#token=abc&setup=remote-access");
    assert_eq!(cleaned, "#token=abc", "the router still reads the token");
    assert!(s.remote_access_setup.boot_intent);
    let mut rt = runtime_with(s, (1280.0, 1400.0));
    tick(&mut rt, 1.0);
    assert!(rt.state.overlays.is_open(KEY));
    assert!(!rt.state.remote_access_setup.boot_intent);
    assert!(present(&rt, "remote-access-setup-dialog"));
}

/// A web sign-in that left from the flow comes back with the name typed before it left: the field
/// shows it and the computer links under it, not under the host's name.
#[test]
fn a_name_typed_before_a_web_sign_in_redirect_is_kept_on_return() {
    let mut s = loaded();
    signed_in(&mut s);
    status(&mut s, false, false);
    s.first_run.remote_policy = Some("unrestricted".into());
    s.first_run.config = Some(host_config());
    s.remote_access_setup.boot_intent = true;
    s.remote_access_setup.resume_name = Some("studio".into());
    let mut rt = runtime_with(s, (1280.0, 1400.0));
    tick(&mut rt, 1.0);
    assert!(rt.state.overlays.is_open(KEY));
    tick(&mut rt, 2.0);
    assert_eq!(rt.state.remote_access_setup.name.text, "studio");
    assert_eq!(linked_names(&rt), ["studio"]);
}

/// Not a check: renders each state of the dialog to `setup-*.png` in the temp dir, for the PR
/// and a look against the mockup.
/// `cargo test -p troupe-app remote_access_setup_states_png -- --ignored`
#[test]
#[ignore]
fn remote_access_setup_states_png() {
    fn save(rt: &mut Runtime<State>, name: &str) {
        rt.frame(2.0);
        let px = rt.capture_subtree_pixels("remote-access-setup-dialog").unwrap();
        let (w, h) = px.size();
        let path = std::env::temp_dir().join(format!("setup-{name}.png"));
        image::save_buffer(&path, &px.rgba(), w, h, image::ColorType::Rgba8).unwrap();
        println!("{}", path.display());
    }
    let mut rt = flow(|s| status(s, false, false));
    save(&mut rt, "1-sign-in");
    let mut rt = on_phone();
    save(&mut rt, "2-phone");
    asks(&mut rt, 13.0, phone_json("pixel", "Safari on iPhone", "pending", "view-only"), "482913");
    save(&mut rt, "3-asking");
    allowed_view_only(&mut rt, "pixel", "Safari on iPhone");
    let (raise, _) = last_call_of(&rt, WsRequestType::DevicesSetAccess).expect("devices.set_access");
    reply_ok(&mut rt, raise, phone_json("pixel", "Safari on iPhone", "approved", "full-control"));
    answer_list(&mut rt, json!([phone_json("pixel", "Safari on iPhone", "approved", "full-control")]));
    save(&mut rt, "4-done");
}
