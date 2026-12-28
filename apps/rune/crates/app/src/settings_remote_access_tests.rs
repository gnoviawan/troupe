//! Settings → Remote access (build contract 2026-12-18): the section order, each hero row of the
//! status table with its one action, the Share switch, Account, the collapsed Advanced with the
//! rows it took in, search and the 30 s refresh. Devices and Your computers have their own
//! files (`settings_remote_access_devices_view_tests`, `settings_remote_access_computers_view_tests`).

use model::connect::{ConnectEntitlement, QuotaExceededState};
use model::remote_access::anchor;
use rune::Runtime;
use serde_json::json;

use crate::State;
use crate::settings_remote_access::{ADVANCED, AddChoice, PAGE, REFRESH_SECS};
use crate::settings_troupe_connect::ConnectFetch;
use crate::settings_troupe_connect_tests::{sample_host_status, sample_session};
use crate::tests::{loaded, present, runtime_with, tap};

pub(crate) fn redraw(rt: &mut Runtime<State>) {
    rt.update_if(|_, _| true);
    rt.frame(0.016);
    rt.frame(1.0);
}

pub(crate) fn shows(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).any(|t| t.contains(words))
}

/// The text of the element keyed `key`, if it is on screen.
pub(crate) fn text_of(rt: &Runtime<State>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).and_then(|e| e.text)
}

/// The accessible name of the element keyed `key` (a button's words).
pub(crate) fn label_of(rt: &Runtime<State>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).and_then(|e| e.label)
}

/// The top of the element keyed `key`.
pub(crate) fn top(rt: &Runtime<State>, key: &str) -> f32 {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).map(|e| e.rect[1]).unwrap_or_else(|| panic!("no {key}"))
}

/// Remote access open on this desktop with `setup` applied to the state first.
pub(crate) fn page(setup: impl FnOnce(&mut State)) -> Runtime<State> {
    let mut s = loaded();
    s.first_run.remote_policy = Some("unrestricted".into());
    // The active host is this desktop: it holds the host-local credential.
    s.first_run.config = Some(crate::device_trust_tests::host_config());
    setup(&mut s);
    let mut rt = runtime_with(s, (1280.0, 3200.0));
    rt.update_if(|s, _| {
        s.open_settings(Some(PAGE));
        true
    });
    redraw(&mut rt);
    rt
}

/// This computer named HOME, linked or not, its relay up or not.
pub(crate) fn named(s: &mut State, linked: bool, relay: bool) {
    let mut status = sample_host_status("https://connect.usetroupe.dev");
    status.linked = linked;
    status.relay_connected = relay;
    status.display_name = "HOME".into();
    s.troupe_connect.model.host_status = Some(status);
}

fn linked(s: &mut State, relay: bool) {
    named(s, true, relay);
}

pub(crate) fn signed_in(s: &mut State) {
    s.troupe_connect.model.session = Some(sample_session());
}

fn advanced_open(s: &mut State) {
    s.settings_ui.open.push(ADVANCED);
}

fn status_title(rt: &Runtime<State>) -> String {
    text_of(rt, "remote-access-status-title").unwrap_or_default()
}

fn status_body(rt: &Runtime<State>) -> Option<String> {
    text_of(rt, "remote-access-status-body")
}

/// The keys of the hero's actions, as drawn.
fn hero_actions(rt: &Runtime<State>) -> Vec<&'static str> {
    ["remote-access-set-up", anchor::ADD_DEVICE, "remote-access-reachable-switch", "remote-access-status-sign-in", "remote-access-status-link-again", "remote-access-status-computers-link"]
        .into_iter()
        .filter(|key| present(rt, key))
        .collect()
}

#[test]
fn the_old_troupe_connect_id_opens_remote_access_and_loads_every_source() {
    let mut rt = runtime_with(loaded(), (1280.0, 1400.0));
    rt.update_if(|s, _| {
        s.open_settings(Some("troupe-connect"));
        true
    });
    redraw(&mut rt);
    assert_eq!(rt.state.settings_page().id, PAGE);
    let connect: Vec<_> = rt.state.troupe_connect.sent.iter().map(|(tag, _)| tag.clone()).collect();
    assert!(connect.contains(&ConnectFetch::HostStatus) && connect.contains(&ConnectFetch::NoticeHostWrites));
    let about: Vec<_> = rt.state.about.sent.iter().map(|(tag, _)| tag.clone()).collect();
    assert!(about.contains(&crate::settings_server::AboutFetch::TunnelStatus), "the web address loads here");
}

#[test]
fn sections_come_hero_devices_your_computers_account_advanced() {
    let rt = page(|s| {
        signed_in(s);
        linked(s, true);
    });
    let order = [anchor::STATUS, anchor::DEVICES, anchor::COMPUTERS, anchor::ACCOUNT, "remote-access-advanced-head"];
    for pair in order.windows(2) {
        assert!(top(&rt, pair[0]) < top(&rt, pair[1]), "{} above {}", pair[0], pair[1]);
    }
    assert!(!present(&rt, anchor::THIS_COMPUTER), "the This computer group is gone");
    assert!(!present(&rt, anchor::CONNECTION), "the How devices connect group is gone");
    assert!(!shows(&rt, "How devices connect"));
}

#[test]
fn hero_not_set_up_offers_set_up_which_opens_the_guided_flow() {
    let mut rt = page(|s| named(s, false, false));
    assert_eq!(status_title(&rt), "Remote access is off");
    assert_eq!(status_body(&rt).as_deref(), Some("Open HOME from your phone or another computer. Two steps, about a minute."));
    assert_eq!(hero_actions(&rt), vec!["remote-access-set-up"]);
    assert_eq!(label_of(&rt, "remote-access-set-up").as_deref(), Some("Set up"));
    // Off while this computer's state loads; on once the host answers.
    let status = serde_json::to_value(rt.state.troupe_connect.model.host_status.clone().unwrap()).unwrap();
    rt.state.troupe_connect_fetched(ConnectFetch::HostStatus, Ok(status));
    redraw(&mut rt);
    tap(&mut rt, "remote-access-set-up");
    assert!(rt.state.overlays.is_open(crate::remote_access_setup::KEY));
    assert!(present(&rt, "remote-access-setup-dialog"));
    assert!(shows(&rt, "Step 1 of 2"));
}

#[test]
fn hero_connecting_shows_the_share_switch_and_no_other_action() {
    let rt = page(|s| {
        signed_in(s);
        linked(s, false);
    });
    assert_eq!(status_title(&rt), "Connecting HOME…");
    assert_eq!(status_body(&rt).as_deref(), Some("This takes a few seconds."));
    assert_eq!(hero_actions(&rt), vec!["remote-access-reachable-switch"]);
    assert!(shows(&rt, "Share this computer"));
}

#[test]
fn hero_shared_says_new_devices_ask_only_while_ask_is_on() {
    for (required, body) in [
        (Some(true), "Your devices open it at app.usetroupe.dev. New devices ask you first."),
        (Some(false), "Your devices open it at app.usetroupe.dev."),
        (None, "Your devices open it at app.usetroupe.dev."),
    ] {
        let rt = page(|s| {
            signed_in(s);
            linked(s, true);
            s.remote_access.approval.required = required;
        });
        assert_eq!(status_title(&rt), "HOME is shared");
        assert_eq!(status_body(&rt).as_deref(), Some(body), "Ask before a new device joins: {required:?}");
        assert_eq!(hero_actions(&rt), vec![anchor::ADD_DEVICE, "remote-access-reachable-switch"]);
    }
    // The address is the Connect server's web app, without its scheme.
    let rt = page(|s| {
        signed_in(s);
        linked(s, true);
        s.remote_access.approval.required = Some(true);
        s.troupe_connect.model.meta = Some(model::connect::ConnectMetaReply {
            connect_public_url: "https://connect.example.org".into(),
            app_public_url: "https://app.example.org/".into(),
            issuer_public_spki: String::new(),
            default_max_hosts: 3,
            pro_max_hosts: 10,
            dev_auth_enabled: false,
        });
    });
    assert_eq!(status_body(&rt).as_deref(), Some("Your devices open it at app.example.org. New devices ask you first."));
}

#[test]
fn hero_shared_is_one_row_whatever_devices_may_do_and_connect_a_device_opens_the_sheet() {
    for writes in [None, Some(false), Some(true)] {
        let mut rt = page(|s| {
            signed_in(s);
            linked(s, true);
            s.troupe_connect.notice_host_writes = writes;
        });
        assert_eq!(status_title(&rt), "HOME is shared", "writes {writes:?}");
        assert!(!present(&rt, "remote-access-status-writes-link"), "no Let devices make changes link");
        assert_eq!(label_of(&rt, anchor::ADD_DEVICE).as_deref(), Some("Connect a device"));
        tap(&mut rt, anchor::ADD_DEVICE);
        assert!(rt.state.remote_access.sheet_open);
    }
}

#[test]
fn the_share_switch_unlinks_a_shared_computer_and_links_one_reached_only_by_its_web_address() {
    let mut rt = page(|s| {
        signed_in(s);
        linked(s, true);
    });
    rt.state.troupe_connect.sent.clear();
    tap(&mut rt, "remote-access-reachable-switch");
    let sent: Vec<_> = rt.state.troupe_connect.sent.iter().map(|(tag, req)| (tag.clone(), req.path.clone())).collect();
    assert_eq!(sent, vec![(ConnectFetch::UnlinkHost, "/connect/unlink".to_owned())]);
    redraw(&mut rt);
    let before = rt.state.troupe_connect.sent.len();
    tap(&mut rt, "remote-access-reachable-switch");
    assert_eq!(rt.state.troupe_connect.sent.len(), before, "off while the unlink is out");

    let web = |s: &mut State| {
        named(s, false, false);
        s.about.tunnel.running = true;
        s.about.tunnel.status = Some(json!({ "tunnel": "https://box.example.com", "tunnelRunning": true }));
    };
    let rt = page(web);
    assert_eq!(status_title(&rt), "HOME is shared");
    assert_eq!(status_body(&rt).as_deref(), Some("Devices you pair can open it at https://box.example.com."));
    assert_eq!(hero_actions(&rt), vec![anchor::ADD_DEVICE], "signed out: no Share switch");

    let mut rt = page(|s| {
        web(s);
        signed_in(s);
    });
    assert_eq!(hero_actions(&rt), vec![anchor::ADD_DEVICE, "remote-access-reachable-switch"]);
    rt.state.troupe_connect.sent.clear();
    tap(&mut rt, "remote-access-reachable-switch");
    let sent: Vec<_> = rt.state.troupe_connect.sent.iter().map(|(tag, req)| (tag.clone(), req.path.clone())).collect();
    assert_eq!(sent, vec![(ConnectFetch::LinkHost, "/connect/link".to_owned())]);
}

#[test]
fn hero_signed_out_offers_sign_in_again() {
    let rt = page(|s| linked(s, true));
    assert_eq!(status_title(&rt), "You were signed out");
    assert_eq!(status_body(&rt), None);
    assert_eq!(hero_actions(&rt), vec!["remote-access-status-sign-in"]);
    assert_eq!(label_of(&rt, "remote-access-status-sign-in").as_deref(), Some("Sign in again"));
}

#[test]
fn hero_link_lost_offers_link_again_which_relinks() {
    let mut rt = page(|s| {
        signed_in(s);
        linked(s, false);
        let status = s.troupe_connect.model.host_status.as_mut().unwrap();
        status.link_lost = true;
        status.last_error = Some("Troupe Connect no longer has this computer linked. Link it again.".into());
    });
    assert_eq!(status_title(&rt), "Troupe Connect lost HOME's link");
    assert_eq!(status_body(&rt).as_deref(), Some("Your devices cannot reach it through Troupe Connect until you link it again."));
    assert_eq!(hero_actions(&rt), vec!["remote-access-status-link-again"]);
    assert_eq!(text_of(&rt, "remote-access-this-computer-status").as_deref(), Some("Link lost"), "Your computers names the lost link");

    rt.state.troupe_connect.sent.clear();
    tap(&mut rt, "remote-access-status-link-again");
    let sent: Vec<_> = rt.state.troupe_connect.sent.iter().map(|(tag, req)| (tag.clone(), req.path.clone())).collect();
    assert_eq!(sent, vec![(ConnectFetch::LinkHost, "/connect/link".to_owned())]);
    assert!(rt.state.troupe_connect.model.linking_host);
}

#[test]
fn hero_at_the_limit_points_at_your_computers() {
    let mut rt = page(|s| {
        signed_in(s);
        named(s, false, false);
        s.troupe_connect.model.quota_exceeded =
            Some(QuotaExceededState { plan: "free".into(), max_hosts: 3, active_hosts: 3, message: String::new() });
    });
    assert_eq!(status_title(&rt), "3 of 3 computers");
    assert_eq!(status_body(&rt), None);
    assert_eq!(hero_actions(&rt), vec!["remote-access-status-computers-link"]);
    assert_eq!(label_of(&rt, "remote-access-status-computers-link").as_deref(), Some("Remove one, or go Pro"));
    tap(&mut rt, "remote-access-status-computers-link");
    assert!(rt.state.remote_access_pulsing(anchor::COMPUTERS));
}

#[test]
fn a_signed_in_account_at_its_limit_shows_the_limit_before_any_link_request() {
    // React derives the limit from the loaded entitlement when there is no quota error yet.
    let rt = page(|s| {
        signed_in(s);
        s.troupe_connect.model.entitlement = Some(ConnectEntitlement { plan: "free".into(), max_hosts: 3, active_hosts: 3 });
    });
    assert_eq!(status_title(&rt), "3 of 3 computers");
}

#[test]
fn hero_admin_off_says_ask_your_admin_with_no_action() {
    let rt = page(|s| {
        s.first_run.remote_policy = Some("off".into());
        advanced_open(s);
    });
    assert_eq!(status_title(&rt), "Turned off by your admin");
    assert_eq!(status_body(&rt).as_deref(), Some("Ask your admin"));
    assert!(hero_actions(&rt).is_empty());
    assert!(present(&rt, "device-trust-policy-off"), "Devices is replaced by the notice");
    assert!(!present(&rt, anchor::COMPUTERS), "no Your computers");
    assert!(present(&rt, "remote-access-connection-admin-off"));
    assert!(!present(&rt, anchor::WEB_ADDRESS) && !present(&rt, anchor::E2EE_ONLY));
}

#[test]
fn the_account_error_shows_under_the_hero() {
    let rt = page(|s| {
        signed_in(s);
        linked(s, true);
        s.troupe_connect.model.error = Some("Troupe Connect is unreachable.".into());
    });
    assert!(top(&rt, anchor::STATUS) < top(&rt, "remote-access-error"));
    assert!(top(&rt, "remote-access-error") < top(&rt, anchor::DEVICES));
    assert!(shows(&rt, "Troupe Connect is unreachable."));
}

#[test]
fn account_signed_out_signing_in_signed_in() {
    let rt = page(|_| {});
    assert!(present(&rt, "remote-access-sign-in"));
    assert!(!shows(&rt, "Troupe Connect uses your GitHub account to find your computers."), "no description");
    assert!(!present(&rt, "troupe-connect-refresh"), "no Refresh button (D13)");

    let mut rt = page(|s| {
        s.troupe_connect.oauth_poll = Some(crate::settings_troupe_connect_api::OAuthPollState {
            poll_id: "t".into(),
            poll_secret: "p".into(),
            connect_url: "https://connect.usetroupe.dev".into(),
            started_at: 0.0,
            expires_at: 600.0,
            next_poll_at: 1.0,
            in_flight: false,
            generation: 0,
        });
    });
    assert!(shows(&rt, "Finish signing in in your browser…"));
    tap(&mut rt, "remote-access-cancel-sign-in");
    assert!(rt.state.troupe_connect.oauth_poll.is_none());

    let rt = page(|s| {
        signed_in(s);
        s.troupe_connect.model.entitlement = Some(ConnectEntitlement { plan: "free".into(), max_hosts: 3, active_hosts: 2 });
    });
    assert!(shows(&rt, "@gnoviawan"));
    assert!(shows(&rt, "Free · 2 of 3 computers"));
    assert!(present(&rt, "remote-access-sign-out"));
}

#[test]
fn advanced_starts_collapsed_with_its_summary() {
    let rt = page(|s| s.troupe_connect.model.host_status = Some(sample_host_status("https://connect.usetroupe.dev")));
    assert!(shows(&rt, "Your own Troupe Connect server, token sign-in, downloads folder"));
    for key in [anchor::SERVER_URL, anchor::WEB_ADDRESS, anchor::E2EE_ONLY, anchor::DEVICE_WRITES] {
        assert!(!present(&rt, key), "{key} waits in Advanced");
    }
}

#[test]
fn advanced_holds_the_moved_rows_in_order_then_the_note() {
    let mut rt = page(|s| {
        s.troupe_connect.model.host_status = Some(sample_host_status("https://connect.usetroupe.dev"));
        s.about.tunnel.lan.read_status(&json!({ "lan": null }));
    });
    tap(&mut rt, "remote-access-advanced-head");
    redraw(&mut rt);
    let order = [
        anchor::WEB_ADDRESS,
        anchor::LAN,
        anchor::E2EE_ONLY,
        anchor::SERVER_URL,
        anchor::TOKEN_SIGN_IN,
        anchor::WORKSPACE_FOLDER,
        anchor::DEVICE_WRITES,
        "remote-access-advanced-note",
    ];
    for pair in order.windows(2) {
        assert!(top(&rt, pair[0]) < top(&rt, pair[1]), "{} above {}", pair[0], pair[1]);
    }
    assert!(shows(&rt, "Troupe Connect works everywhere with no setup. Change these only for a direct address, a private network or your own server."));
}

#[test]
fn the_writes_switch_in_advanced_changes_the_host_live_and_shows_a_refusal() {
    let mut rt = page(|s| {
        s.troupe_connect.notice_host_writes = Some(false);
        advanced_open(s);
    });
    assert!(shows(&rt, "Let my devices make changes"));
    assert!(shows(&rt, "Prompt agents, run commands and edit files. When off, devices can only watch."));
    assert!(present(&rt, "remote-access-device-writes-caption"));
    tap(&mut rt, "remote-access-device-writes-switch");
    let (tag, req) = rt.state.troupe_connect.sent.last().unwrap();
    assert_eq!(*tag, ConnectFetch::SetHostWrites);
    assert_eq!(req.path, "/server/remote-writes");
    assert_eq!(req.body, Some(json!({ "allowWrites": true })));
    rt.state.troupe_connect_fetched(ConnectFetch::SetHostWrites, Err(client::http::HttpError::Network("offline".into())));
    redraw(&mut rt);
    assert!(present(&rt, "remote-access-writes-error"));

    rt.state.troupe_connect_fetched(ConnectFetch::SetHostWrites, Ok(json!({ "remoteWrites": true })));
    redraw(&mut rt);
    assert!(!present(&rt, "remote-access-device-writes-caption"));
    assert_eq!(rt.state.troupe_connect.notice_host_writes, Some(true));
}

#[test]
fn the_writes_switch_is_host_only_without_the_host_local_credential() {
    // Another computer, or a Rune web tab without host proof (React `writesUnavailable`).
    let mut rt = page(|s| {
        s.troupe_connect.notice_host_writes = Some(false);
        advanced_open(s);
        if let Some(config) = s.first_run.config.as_mut() {
            config.host_local = None;
        }
    });
    assert!(present(&rt, "remote-access-device-writes-host-only"));
    assert!(shows(&rt, "Change this from Troupe on the host computer. Only Troupe running there can change it."));
    let before = rt.state.troupe_connect.sent.len();
    tap(&mut rt, "remote-access-device-writes-switch");
    assert_eq!(rt.state.troupe_connect.sent.len(), before, "no /server/remote-writes from a non-host client");
}

#[test]
fn an_administrator_view_only_policy_locks_the_writes_switch() {
    let mut rt = page(|s| {
        s.first_run.remote_policy = Some("view-only".into());
        s.troupe_connect.notice_host_writes = Some(false);
        advanced_open(s);
    });
    assert!(shows(&rt, "Set to view only by your administrator."));
    let before = rt.state.troupe_connect.sent.len();
    tap(&mut rt, "remote-access-device-writes-switch");
    assert_eq!(rt.state.troupe_connect.sent.len(), before);
}

#[test]
fn end_to_end_encrypted_only_disables_the_web_address_with_a_change_link() {
    let mut rt = page(|s| {
        signed_in(s);
        let mut status = sample_host_status("https://connect.usetroupe.dev");
        status.e2ee_only = true;
        s.troupe_connect.model.host_status = Some(status);
        s.about.tunnel.relay_only = true;
        advanced_open(s);
    });
    assert!(shows(&rt, "Off while End-to-end encrypted only is on."));
    tap(&mut rt, "remote-access-web-address-change");
    assert!(rt.state.remote_access_pulsing(anchor::E2EE_ONLY));
    rt.update_if(|s, tx| {
        s.now += 2.0;
        let now = s.now;
        s.remote_access_tick(now, tx);
        true
    });
    assert!(!rt.state.remote_access_pulsing(anchor::E2EE_ONLY), "the ring lasts 1.5 s");

    // The switch sends the setting; signed out it is disabled with the reason.
    tap(&mut rt, "remote-access-e2ee-only-switch");
    let (_, req) = rt.state.troupe_connect.sent.last().unwrap();
    assert_eq!(req.body, Some(json!({ "e2eeOnly": false })));
    let rt = page(|s| {
        s.troupe_connect.model.host_status = Some(sample_host_status("https://connect.usetroupe.dev"));
        advanced_open(s);
    });
    assert!(present(&rt, "remote-access-e2ee-signed-out"));
}

#[test]
fn a_change_link_to_a_row_in_advanced_opens_advanced() {
    for key in [anchor::DEVICE_WRITES, anchor::E2EE_ONLY, anchor::WEB_ADDRESS, anchor::LAN, anchor::SERVER_URL] {
        let mut rt = page(|_| {});
        assert!(!rt.state.settings_ui.open.contains(&ADVANCED));
        rt.update_if(move |s, _| {
            s.remote_access_focus(key);
            true
        });
        assert!(rt.state.settings_ui.open.contains(&ADVANCED), "{key}");
    }
}

#[test]
fn the_page_refreshes_every_thirty_seconds_while_open() {
    let mut rt = page(|_| {});
    let statuses = |rt: &Runtime<State>| rt.state.troupe_connect.sent.iter().filter(|(t, _)| *t == ConnectFetch::HostStatus).count();
    let before = statuses(&rt);
    let due = rt.state.remote_access.next_refresh;
    rt.update_if(move |s, tx| {
        s.now = due - 1.0;
        s.remote_access_tick(due - 1.0, tx);
        true
    });
    assert_eq!(statuses(&rt), before, "not before 30 s");
    rt.update_if(move |s, tx| {
        s.now = due;
        s.remote_access_tick(due, tx);
        true
    });
    assert_eq!(statuses(&rt), before + 1);
    assert!((rt.state.remote_access.next_refresh - (due + REFRESH_SECS)).abs() < 1e-6);

    // Closed: no more refreshes.
    rt.update_if(|s, _| {
        s.close_settings();
        true
    });
    let after = statuses(&rt);
    rt.update_if(move |s, tx| {
        s.now = due + 100.0;
        s.remote_access_tick(due + 100.0, tx);
        true
    });
    assert_eq!(statuses(&rt), after);
}

#[test]
fn add_a_device_sign_in_with_github_shows_the_host_link() {
    let mut rt = page(|s| {
        signed_in(s);
        linked(s, true);
    });
    tap(&mut rt, anchor::ADD_DEVICE);
    assert!(shows(&rt, "Sign in with GitHub on the device"));
    assert!(shows(&rt, "Recommended"));
    assert!(shows(&rt, "Pair without GitHub"));
    rt.update_if(|s, _| {
        s.remote_access_choose(AddChoice::Github);
        true
    });
    redraw(&mut rt);
    let id = rt.state.troupe_connect.model.host_status.as_ref().unwrap().host_id.clone();
    assert!(shows(&rt, &format!("app.usetroupe.dev/c/{id}")));
    assert!(shows(&rt, "Sign in as @gnoviawan, then pick HOME."));
    assert!(shows(&rt, "Works on any network. No code to type."));
    assert!(shows(&rt, "Scan a single-use code. You approve the device on HOME."));
    // Done closes the sheet (React `addDevice.done`).
    tap(&mut rt, "remote-access-add-device-done");
    assert!(!rt.state.remote_access.sheet_open);

    // Signed in but not shared: the GitHub way points at the hero's Share switch.
    let mut rt = page(signed_in);
    rt.update_if(|s, _| {
        s.remote_access_open_sheet();
        s.remote_access_choose(AddChoice::Github);
        true
    });
    redraw(&mut rt);
    assert!(shows(&rt, "Turn on Share this computer first."));
    tap(&mut rt, "remote-access-github-blocked-change");
    assert!(!rt.state.remote_access.sheet_open);
    assert!(rt.state.remote_access_pulsing(anchor::REACHABLE));

    let mut rt = page(|_| {});
    rt.update_if(|s, _| {
        s.remote_access_open_sheet();
        s.remote_access_choose(AddChoice::Github);
        true
    });
    redraw(&mut rt);
    assert!(shows(&rt, "Sign in with GitHub on this computer first."));
    assert!(shows(&rt, "Sign in with GitHub first."));
}

#[test]
fn not_set_up_a_change_for_sharing_lands_on_set_up() {
    let mut rt = page(|s| {
        signed_in(s);
        named(s, false, false);
    });
    let status = serde_json::to_value(rt.state.troupe_connect.model.host_status.clone().unwrap()).unwrap();
    rt.state.troupe_connect_fetched(ConnectFetch::HostStatus, Ok(status));
    rt.update_if(|s, _| {
        s.remote_access_open_sheet();
        s.remote_access_choose(AddChoice::Github);
        true
    });
    redraw(&mut rt);
    assert_eq!(status_title(&rt), "Remote access is off");
    assert!(shows(&rt, "Turn on Share this computer first."));
    tap(&mut rt, "remote-access-github-blocked-change");
    rt.update_if(|s, tx| {
        let now = s.now;
        s.remote_access_tick(now, tx);
        true
    });
    redraw(&mut rt);
    let mut focused = None;
    rt.update(|_, tx| focused = tx.focused().map(str::to_owned));
    assert_eq!(focused.as_deref(), Some("remote-access-set-up"));
}

#[test]
fn add_a_device_opens_on_github_with_the_connect_app_origin() {
    // React's sheet opens on the recommended way, with the QR ready when the link exists.
    let mut rt = page(|s| {
        signed_in(s);
        linked(s, true);
        s.troupe_connect.model.meta = Some(model::connect::ConnectMetaReply {
            connect_public_url: "https://connect.example.org".into(),
            app_public_url: "https://app.example.org/".into(),
            issuer_public_spki: String::new(),
            default_max_hosts: 3,
            pro_max_hosts: 10,
            dev_auth_enabled: false,
        });
    });
    tap(&mut rt, anchor::ADD_DEVICE);
    assert_eq!(rt.state.remote_access.choice, Some(AddChoice::Github));
    let id = rt.state.troupe_connect.model.host_status.as_ref().unwrap().host_id.clone();
    assert_eq!(rt.state.remote_access_host_link(), Some(format!("https://app.example.org/c/{id}")));
    assert!(rt.state.remote_access.github_qr.is_some(), "the QR is built on open");
}

#[test]
fn search_for_a_moved_row_opens_advanced_on_it() {
    let index = model::settings::search_index::app(false);
    let hits = model::settings::search::search("allow full control", &index);
    assert_eq!((hits[0].entry.page, hits[0].entry.anchor), (PAGE, Some(anchor::DEVICE_WRITES)));
    assert_eq!(hits[0].entry.reveal, Some(ADVANCED));
    let hits = model::settings::search::search("tunnel", &index);
    assert_eq!((hits[0].entry.page, hits[0].entry.reveal), (PAGE, Some(ADVANCED)));
    let hits = model::settings::search::search("same wi-fi", &index);
    assert_eq!((hits[0].entry.anchor, hits[0].entry.reveal), (Some(anchor::LAN), Some(ADVANCED)));
    let hits = model::settings::search::search("ask before a new device", &index);
    assert_eq!((hits[0].entry.anchor, hits[0].entry.reveal), (Some(anchor::DEVICE_APPROVAL), None));
    let hits = model::settings::search::search("share this computer", &index);
    assert_eq!((hits[0].entry.anchor, hits[0].entry.reveal), (Some(anchor::REACHABLE), None), "the Share switch is in the hero");
    let hits = model::settings::search::search("reachable", &index);
    assert_eq!((hits[0].entry.anchor, hits[0].entry.reveal), (Some(anchor::REACHABLE), None), "old keyword still finds the Share switch");
}

#[test]
fn hero_shared_shows_macos_lifetime_note_only_while_shared() {
    let shared = page(|s| {
        signed_in(s);
        linked(s, true);
    });
    assert_eq!(
        text_of(&shared, "remote-access-status-lifetime").as_deref(),
        Some("Closing the window keeps sharing on Mac. Quit Troupe stops sharing, and sleep pauses remote access.")
    );
    let off = page(|s| named(s, false, false));
    assert_eq!(text_of(&off, "remote-access-status-lifetime"), None);
}

/// Every element inside the panel keyed `panel` stays within its left and right edges.
fn assert_no_sideways_overflow(rt: &Runtime<State>, panel: &str) {
    let elements = rt.elements();
    let box_ = elements.iter().find(|e| e.key.as_deref() == Some(panel) && !e.exiting).unwrap_or_else(|| panic!("no {panel}"));
    let (left, right) = (box_.rect[0], box_.rect[0] + box_.rect[2]);
    for e in elements.iter().filter(|e| !e.exiting && e.path.starts_with(&box_.path) && e.path != box_.path) {
        assert!(
            e.rect[0] >= left - 0.5 && e.rect[0] + e.rect[2] <= right + 0.5,
            "{} ({:?}) spans {}..{} outside {left}..{right}",
            e.path,
            e.key,
            e.rect[0],
            e.rect[0] + e.rect[2]
        );
    }
}

#[test]
fn add_a_device_never_overflows_sideways_at_1673_px() {
    let mut s = loaded();
    s.device_trust.now_ms_override = Some(1_700_000_000_000);
    s.first_run.remote_policy = Some("unrestricted".into());
    s.first_run.config = Some(crate::device_trust_tests::host_config());
    s.about.host_allows_writes = true;
    s.about.tunnel.running = true;
    s.about.tunnel.host_writes_read = true;
    s.troupe_connect.notice_host_writes = Some(true);
    signed_in(&mut s);
    linked(&mut s, true);
    s.troupe_connect.model.host_status.as_mut().unwrap().host_id = "e7605a83-ebdc-41fd-b9bf-0f4b1affae2c".into();
    let mut rt = runtime_with(s, (1673.0, 1000.0));
    rt.update_if(|s, _| {
        s.open_settings(Some(PAGE));
        true
    });
    redraw(&mut rt);
    tap(&mut rt, anchor::ADD_DEVICE);
    redraw(&mut rt);
    assert!(shows(&rt, "app.usetroupe.dev/c/e7605a83"), "the long host link shows");
    assert_no_sideways_overflow(&rt, "remote-access-add-device-sheet-dialog");

    // Pair without GitHub with a ready code on a long address.
    rt.update_if(|s, _| {
        s.remote_access_choose(AddChoice::Pair);
        true
    });
    redraw(&mut rt);
    let (call, _) = crate::device_trust_tests::last_call_of(&rt, troupe_protocol::ws::WsRequestType::PairingCreate).expect("pairing.create sent");
    crate::device_trust_tests::reply_ok(
        &mut rt,
        call,
        json!({
            "url": "https://wiring-strengthen-adopted-trade-elaborate-generously.trycloudflare.com/#pair=secret&host=host-1&key=fp-1",
            "expiresAt": 1_700_000_000_000_u64 + 120_000,
        }),
    );
    redraw(&mut rt);
    assert!(present(&rt, "device-trust-pairing-qr"));
    assert_no_sideways_overflow(&rt, "remote-access-add-device-sheet-dialog");
}
