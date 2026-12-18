//! "Set up remote access" (#2840 spec section 3, N2): each step in each state React's
//! `SetupRemoteAccessDialog.test.tsx` covers, the first-run landing and the pure helpers.

use client::http::HttpError;
use rune::Runtime;
use serde_json::json;
use troupe_protocol::ws::{DeviceAccess, DeviceApproval, DeviceOrigin, DevicePublic, WsRequestType};

use crate::State;
use crate::device_trust_tests::{calls_of, host_config, last_call_of};
use crate::remote_access_setup::{Choice, KEY, SignInPhase, Step, landing_url, newest_joined_device, take_setup_fragment};
use crate::settings_troupe_connect::ConnectFetch;
use crate::settings_troupe_connect_tests::{fleet_host, sample_host_status, sample_session};
use crate::tests::{loaded, present, runtime_with, tap};

const NOW_MS: u64 = 1_700_000_000_000;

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
        changes_requested: false,
    }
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

#[test]
fn the_joined_device_prefers_one_asking_for_approval_else_the_first_new_one() {
    let since = NOW_MS;
    let old = device("old", since - 60_000);
    let mut current = device("me", since + 1_000);
    let new_a = device("a", since + 2_000);
    let new_b = device("b", since + 3_000);
    let mut revoked = device("gone", since + 500);
    revoked.revoked = true;
    let devices = vec![old.clone(), current.clone(), new_b.clone(), new_a.clone(), revoked];
    assert_eq!(newest_joined_device(&devices, since, Some("me")).map(|d| d.id.as_str()), Some("a"));
    // Within the clock skew still counts as new.
    let skewed = device("skew", since - 4_000);
    assert_eq!(newest_joined_device(&[skewed], since, None).map(|d| d.id.as_str()), Some("skew"));
    // An earlier device asking to make changes wins over newer ones.
    let mut asking = old;
    asking.changes_requested = true;
    assert_eq!(newest_joined_device(&[new_a, asking], since, None).map(|d| d.id.as_str()), Some("old"));
    // The device in use never shows.
    current.changes_requested = true;
    assert!(newest_joined_device(&[current], since, Some("me")).is_none());
}

#[test]
fn signed_out_it_opens_on_sign_in_with_the_step_line_and_own_server_link() {
    let mut rt = flow(|s| status(s, false, false));
    assert!(present(&rt, "remote-access-setup-dialog"));
    assert_eq!(rt.state.remote_access_setup.step, Step::SignIn);
    for words in [
        "Step 1 of 3",
        "Open HOME from anywhere",
        "Sign in with GitHub so your phone and your other computers can find HOME. Connections are end-to-end encrypted, and GitHub is only used to know it's you.",
        "Sign in with GitHub",
        "I run my own server",
        "Not now",
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    tap(&mut rt, "remote-access-setup-own-server-toggle");
    assert!(present(&rt, "remote-access-setup-server-url"));
    assert!(shows(&rt, "Troupe Connect server"));

    let before = rt.state.troupe_connect.sent_control.len();
    tap(&mut rt, "remote-access-setup-sign-in-action");
    assert!(rt.state.remote_access_setup.sign_in_attempted);
    assert!(rt.state.troupe_connect.sent_control.len() > before, "the GitHub sign-in starts");
    assert_eq!(rt.state.remote_access_setup_sign_in_phase(), SignInPhase::SigningIn);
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
    linked.display_name = "HOME".into();
    let reply = serde_json::to_value(linked).unwrap();
    rt.update_if(move |s, _| {
        s.troupe_connect_fetched(ConnectFetch::LinkHost, Ok(reply));
        true
    });
    tick(&mut rt, 3.0);
    assert_eq!(rt.state.remote_access_setup.step, Step::Access);
    assert!(shows(&rt, "Step 2 of 3"));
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
fn signed_in_and_linked_it_opens_on_name_and_access_with_make_changes_chosen() {
    let rt = flow(|s| {
        status(s, true, true);
        signed_in(s);
    });
    assert_eq!(rt.state.remote_access_setup.step, Step::Access);
    assert_eq!(rt.state.remote_access_setup.name.text, "HOME");
    assert_eq!(rt.state.remote_access_setup.choice, Choice::Changes);
    for words in [
        "What can your devices do?",
        "Computer name",
        "Make changes",
        "Prompt agents, run commands and edit files. You approve each new device once.",
        "View only",
        "Watch chats and terminals, and browse files.",
        "Continue",
    ] {
        assert!(shows(&rt, words), "{words}");
    }
}

#[test]
fn an_administrator_view_only_policy_picks_view_only_and_locks_make_changes() {
    let mut rt = flow(|s| {
        status(s, true, true);
        signed_in(s);
        s.first_run.remote_policy = Some("view-only".into());
    });
    assert_eq!(rt.state.remote_access_setup.choice, Choice::View);
    assert!(shows(&rt, "Set to view only by your administrator."));
    tap(&mut rt, "remote-access-setup-changes");
    assert_eq!(rt.state.remote_access_setup.choice, Choice::View, "Make changes can't be picked");
}

/// Continue renames when the name changed, then sets Let my devices make changes when the host's
/// value differs, then shows step 3.
#[test]
fn continue_renames_sets_writes_and_opens_step_three() {
    let mut rt = flow(|s| {
        status(s, true, true);
        signed_in(s);
        s.troupe_connect.notice_host_writes = Some(false);
    });
    rt.update_if(|s, _| {
        s.remote_access_setup.name = rune::TextEdit::new("Studio");
        true
    });
    redraw(&mut rt);
    tap(&mut rt, "remote-access-setup-continue");
    let (tag, req) = rt.state.troupe_connect.sent.last().cloned().unwrap();
    assert_eq!(tag, ConnectFetch::SaveHostSettings);
    assert_eq!(req.body, Some(json!({ "displayName": "Studio" })));
    let mut renamed = sample_host_status("https://connect.usetroupe.dev");
    renamed.linked = true;
    renamed.relay_connected = true;
    renamed.display_name = "Studio".into();
    let reply = serde_json::to_value(renamed).unwrap();
    rt.update_if(move |s, _| {
        s.troupe_connect_fetched(ConnectFetch::SaveHostSettings, Ok(reply));
        true
    });
    let (tag, req) = rt.state.troupe_connect.sent.last().cloned().unwrap();
    assert_eq!(tag, ConnectFetch::SetHostWrites);
    assert_eq!(req.body, Some(json!({ "allowWrites": true })));
    assert_eq!(rt.state.remote_access_setup.step, Step::Access, "waits for the host");

    // A refusal keeps step 2 with the error under the cards.
    rt.update_if(|s, _| {
        s.troupe_connect_fetched(ConnectFetch::SetHostWrites, Err(HttpError::Network("offline".into())));
        true
    });
    redraw(&mut rt);
    assert_eq!(rt.state.remote_access_setup.step, Step::Access);
    assert!(present(&rt, "remote-access-setup-error"));

    tap(&mut rt, "remote-access-setup-continue");
    rt.update_if(|s, _| {
        s.troupe_connect_fetched(ConnectFetch::SetHostWrites, Ok(json!({ "remoteWrites": true })));
        true
    });
    redraw(&mut rt);
    assert_eq!(rt.state.remote_access_setup.step, Step::Open);
    assert!(shows(&rt, "Step 3 of 3"));
}

#[test]
fn continue_skips_the_writes_change_when_the_host_already_matches() {
    let mut rt = flow(|s| {
        status(s, true, true);
        signed_in(s);
        s.troupe_connect.notice_host_writes = Some(true);
    });
    tap(&mut rt, "remote-access-setup-continue");
    assert_eq!(sent(&rt, ConnectFetch::SetHostWrites), 0);
    assert_eq!(sent(&rt, ConnectFetch::SaveHostSettings), 0, "the name did not change");
    assert_eq!(rt.state.remote_access_setup.step, Step::Open);
}

#[test]
fn step_three_waits_for_the_relay_before_showing_the_code() {
    let mut rt = flow(|s| {
        status(s, true, false);
        signed_in(s);
        s.troupe_connect.notice_host_writes = Some(true);
    });
    tap(&mut rt, "remote-access-setup-continue");
    tick(&mut rt, 10.0);
    assert!(shows(&rt, "Connecting HOME…"));
    assert!(shows(&rt, "The code shows once Troupe Connect reaches this computer."));
    assert!(!present(&rt, "remote-access-setup-qr"));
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
    for words in ["Open HOME on your phone", "Scan the code, or go to app.usetroupe.dev.", "Sign in as @octo.", "Tap HOME.", "app.usetroupe.dev/c/host-home", "Waiting for a device…"] {
        assert!(shows(&rt, words), "{words}");
    }
}

#[test]
fn a_device_that_joins_shows_with_its_approval_row_and_done() {
    let mut rt = flow(|s| {
        status(s, true, true);
        signed_in(s);
        s.troupe_connect.notice_host_writes = Some(true);
    });
    tap(&mut rt, "remote-access-setup-continue");
    tick(&mut rt, 10.0);
    assert!(!calls_of(&rt, WsRequestType::DevicesList).is_empty(), "step 3 reads the device list");

    let mut phone = device("pixel", NOW_MS + 1_000);
    phone.changes_requested = true;
    rt.update_if(move |s, _| {
        s.device_trust.list.devices = vec![phone.clone()];
        s.device_trust.list.pending_approval_codes.insert("pixel".into(), "482913".into());
        true
    });
    tick(&mut rt, 11.0);
    for words in ["Pixel connected", "View only", "482 913", "Done"] {
        assert!(shows(&rt, words), "{words}");
    }
    assert!(present(&rt, "remote-access-setup-approval"));
    tap(&mut rt, "remote-access-setup-approve");
    let (_, payload) = last_call_of(&rt, WsRequestType::DevicesApprove).expect("devices.approve sent");
    assert_eq!(payload["deviceId"], json!("pixel"));
    assert_eq!(payload["access"], json!("full-control"), "a change request is approved to make changes");

    // The host answered; Not now hides the row.
    rt.update_if(|s, _| {
        s.device_trust.list.busy_device_ids.clear();
        true
    });
    redraw(&mut rt);
    tap(&mut rt, "remote-access-setup-approval-not-now");
    assert!(!present(&rt, "remote-access-setup-approval"));
    tap(&mut rt, "remote-access-setup-done");
    assert!(!rt.state.overlays.is_open(KEY));
}

#[test]
fn not_now_closes_at_any_step_and_never_unlinks() {
    let mut rt = flow(|s| {
        status(s, true, true);
        signed_in(s);
    });
    tap(&mut rt, "remote-access-setup-not-now");
    assert!(!rt.state.overlays.is_open(KEY));
    assert!(!rt.state.remote_access_setup.open);
    assert_eq!(sent(&rt, ConnectFetch::UnlinkHost), 0);
    assert!(!present(&rt, "remote-access-setup-dialog"));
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
