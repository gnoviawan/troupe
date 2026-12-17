//! Settings → Remote access (#2840 spec N1): each section in each state the spec's tables name,
//! the conflicts shown in place, the alias, search and the 30 s refresh.

use model::connect::{ConnectEntitlement, FleetHostRecord, QuotaExceededState};
use model::remote_access::anchor;
use rune::Runtime;
use serde_json::json;

use crate::State;
use crate::settings_remote_access::{AddChoice, PAGE, REFRESH_SECS};
use crate::settings_troupe_connect::ConnectFetch;
use crate::settings_troupe_connect_tests::{sample_host_status, sample_session};
use crate::tests::{loaded, present, runtime_with, tap};

fn redraw(rt: &mut Runtime<State>) {
    rt.update_if(|_, _| true);
    rt.frame(0.016);
    rt.frame(1.0);
}

fn shows(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).any(|t| t.contains(words))
}

/// Remote access open with `setup` applied to the state first.
fn page(setup: impl FnOnce(&mut State)) -> Runtime<State> {
    let mut s = loaded();
    s.first_run.remote_policy = Some("unrestricted".into());
    // The active host is this desktop: it holds the host-local credential.
    s.first_run.config = Some(crate::device_trust_tests::host_config());
    setup(&mut s);
    let mut rt = runtime_with(s, (1280.0, 2600.0));
    rt.update_if(|s, _| {
        s.open_settings(Some(PAGE));
        true
    });
    redraw(&mut rt);
    rt
}

fn linked(s: &mut State, relay: bool) {
    let mut status = sample_host_status("https://connect.usetroupe.dev");
    status.linked = true;
    status.relay_connected = relay;
    status.display_name = "HOME".into();
    s.troupe_connect.model.host_status = Some(status);
}

fn signed_in(s: &mut State) {
    s.troupe_connect.model.session = Some(sample_session());
}

fn host(id: &str, name: &str, online: bool) -> FleetHostRecord {
    FleetHostRecord {
        host_id: id.into(),
        display_name: name.into(),
        public_spki: "spki".into(),
        e2ee_only: false,
        online,
        relay_connected: online,
        last_seen_at_ms: 0,
        managed_hostname: None,
        routes: vec![],
        repos: vec![],
    }
}

fn status_title(rt: &Runtime<State>) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("remote-access-status-title") && !e.exiting)
        .and_then(|e| e.text)
        .unwrap_or_default()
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
    assert!(shows(&rt, "Open this computer from your phone or another computer, and choose what those devices can do."));
    let connect: Vec<_> = rt.state.troupe_connect.sent.iter().map(|(tag, _)| tag.clone()).collect();
    assert!(connect.contains(&ConnectFetch::HostStatus) && connect.contains(&ConnectFetch::NoticeHostWrites));
    let about: Vec<_> = rt.state.about.sent.iter().map(|(tag, _)| tag.clone()).collect();
    assert!(about.contains(&crate::settings_server::AboutFetch::TunnelStatus), "the web address loads here");
}

#[test]
fn sections_come_in_the_spec_order() {
    let rt = page(|s| {
        signed_in(s);
        linked(s, true);
    });
    let y = |key: &str| {
        rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).map(|e| e.rect[1]).unwrap_or_else(|| panic!("no {key}"))
    };
    let order = [anchor::STATUS, anchor::ACCOUNT, anchor::THIS_COMPUTER, anchor::DEVICES, anchor::COMPUTERS, anchor::CONNECTION, "remote-access-advanced-head"];
    for pair in order.windows(2) {
        assert!(y(pair[0]) < y(pair[1]), "{} above {}", pair[0], pair[1]);
    }
}

#[test]
fn status_card_not_set_up_holds_the_single_set_up_action() {
    let mut rt = page(|_| {});
    assert_eq!(status_title(&rt), "Remote access is off");
    assert!(shows(&rt, "Set it up once, then open this computer from any phone or browser."));
    assert!(present(&rt, "remote-access-set-up"));
    // Set up opens the guided flow (N2) at its first step.
    tap(&mut rt, "remote-access-set-up");
    assert!(rt.state.overlays.is_open(crate::remote_access_setup::KEY));
    assert!(present(&rt, "remote-access-setup-dialog"));
    assert!(shows(&rt, "Step 1 of 3"));
}

#[test]
fn status_card_connecting_online_and_view_only_link() {
    let rt = page(|s| {
        signed_in(s);
        linked(s, false);
    });
    assert_eq!(status_title(&rt), "Connecting HOME…");
    assert!(!present(&rt, "remote-access-set-up"));

    let mut rt = page(|s| {
        signed_in(s);
        linked(s, true);
        s.troupe_connect.notice_host_writes = Some(false);
    });
    assert_eq!(status_title(&rt), "HOME is online");
    assert!(shows(&rt, "Your devices can open it at app.usetroupe.dev. They can only view."));
    assert!(present(&rt, "remote-access-open-on-another-device"));
    // "Let devices make changes" scrolls to the switch and rings it.
    tap(&mut rt, "remote-access-status-writes-link");
    assert!(rt.state.remote_access_pulsing(anchor::DEVICE_WRITES));
    tap(&mut rt, "remote-access-open-on-another-device");
    assert!(rt.state.remote_access.sheet_open);

    let rt = page(|s| {
        signed_in(s);
        linked(s, true);
        s.troupe_connect.notice_host_writes = Some(true);
    });
    assert!(shows(&rt, "Your devices can open it at app.usetroupe.dev and make changes."));
    assert!(!present(&rt, "remote-access-status-writes-link"));
}

#[test]
fn status_card_link_lost_offers_link_again_which_relinks() {
    let mut rt = page(|s| {
        signed_in(s);
        linked(s, false);
        let status = s.troupe_connect.model.host_status.as_mut().unwrap();
        status.link_lost = true;
        status.last_error = Some("Troupe Connect no longer has this computer linked. Link it again.".into());
    });
    assert_eq!(status_title(&rt), "Troupe Connect lost HOME's link");
    assert!(shows(&rt, "Your devices cannot reach it through Troupe Connect until you link it again."));
    assert!(shows(&rt, "Link lost · "), "the Reachable row names the lost link, not Connecting");
    assert!(!shows(&rt, "Connecting HOME…"));
    assert!(present(&rt, "remote-access-status-link-again"));

    rt.state.troupe_connect.sent.clear();
    tap(&mut rt, "remote-access-status-link-again");
    let sent: Vec<_> = rt.state.troupe_connect.sent.iter().map(|(tag, req)| (tag.clone(), req.path.clone())).collect();
    assert_eq!(sent, vec![(ConnectFetch::LinkHost, "/connect/link".to_owned())]);
    assert!(rt.state.troupe_connect.model.linking_host);
}

#[test]
fn status_card_needs_you_and_admin_off() {
    let rt = page(|s| linked(s, true));
    assert_eq!(status_title(&rt), "Sign in again to keep HOME online");
    assert!(shows(&rt, "Your Troupe Connect session ended."));
    assert!(present(&rt, "remote-access-status-sign-in"));

    let rt = page(|s| {
        signed_in(s);
        s.troupe_connect.model.host_status = Some(sample_host_status("https://connect.usetroupe.dev"));
        s.troupe_connect.model.quota_exceeded =
            Some(QuotaExceededState { plan: "free".into(), max_hosts: 3, active_hosts: 3, message: String::new() });
    });
    assert!(status_title(&rt).ends_with("isn't linked"));
    assert!(shows(&rt, "You've linked 3 of 3 computers. Disconnect one below or upgrade to Pro."));
    assert!(present(&rt, "remote-access-status-computers-link"));

    let rt = page(|s| s.first_run.remote_policy = Some("off".into()));
    assert_eq!(status_title(&rt), "Remote access is turned off");
    assert!(shows(&rt, "Your administrator turned it off on this computer."));
    assert!(present(&rt, "device-trust-policy-off"), "Devices is replaced by the notice");
}

#[test]
fn status_card_web_address_only() {
    let rt = page(|s| {
        s.about.tunnel.running = true;
        s.about.tunnel.status = Some(json!({ "tunnel": "https://box.example.com", "tunnelRunning": true }));
    });
    assert!(shows(&rt, "Devices you pair can open it at https://box.example.com."));
}

#[test]
fn account_signed_out_signing_in_signed_in() {
    let rt = page(|_| {});
    assert!(shows(&rt, "Troupe Connect uses your GitHub account to find your computers. Nothing else is shared."));
    assert!(present(&rt, "remote-access-sign-in"));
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
fn this_computer_name_saves_only_a_change_and_reachable_follows_sign_in() {
    let mut rt = page(|s| {
        signed_in(s);
        linked(s, true);
        s.troupe_connect.name_edit = rune::TextEdit::new("HOME");
    });
    assert!(shows(&rt, "Shown on your other devices and in the computer picker."));
    assert!(!present(&rt, "remote-access-save-name"), "Save shows only when the text changed");
    assert!(shows(&rt, "Your signed-in devices can open HOME while Troupe is running."));
    assert!(shows(&rt, "Online · Reached through Troupe Connect"));
    rt.state.troupe_connect.name_edit = rune::TextEdit::new("studio");
    redraw(&mut rt);
    tap(&mut rt, "remote-access-save-name");
    let (tag, req) = rt.state.troupe_connect.sent.last().unwrap();
    assert_eq!(*tag, ConnectFetch::SaveHostSettings);
    assert_eq!(req.body, Some(json!({ "displayName": "studio" })));

    let mut rt = page(|s| s.troupe_connect.model.host_status = Some(sample_host_status("https://connect.usetroupe.dev")));
    assert!(shows(&rt, "Sign in with GitHub first."));
    assert!(present(&rt, "remote-access-reachable-sign-in"));
    let before = rt.state.troupe_connect.sent.len();
    tap(&mut rt, "remote-access-reachable-switch");
    assert_eq!(rt.state.troupe_connect.sent.len(), before, "disabled while signed out");
}

#[test]
fn devices_switch_changes_the_host_live_and_shows_a_refusal() {
    let mut rt = page(|s| s.troupe_connect.notice_host_writes = Some(false));
    assert!(shows(&rt, "Let my devices make changes"));
    assert!(shows(&rt, "Prompt agents, run commands and edit files. When off, devices can only watch."));
    assert!(shows(&rt, "All devices are view only while this is off."));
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
    assert!(!shows(&rt, "All devices are view only while this is off."));
    assert_eq!(rt.state.troupe_connect.notice_host_writes, Some(true));
}

#[test]
fn devices_switch_is_host_only_without_the_host_local_credential() {
    // Another computer, or a Rune web tab without host proof (React `writesUnavailable`).
    let mut rt = page(|s| {
        s.troupe_connect.notice_host_writes = Some(false);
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
fn devices_under_an_administrator_view_only_policy_lock_the_switch() {
    let mut rt = page(|s| {
        s.first_run.remote_policy = Some("view-only".into());
        s.troupe_connect.notice_host_writes = Some(false);
    });
    assert!(shows(&rt, "Set to view only by your administrator."));
    let before = rt.state.troupe_connect.sent.len();
    tap(&mut rt, "remote-access-device-writes-switch");
    assert_eq!(rt.state.troupe_connect.sent.len(), before);
}

#[test]
fn your_computers_lists_this_computer_once_and_first() {
    let mut rt = page(|s| {
        signed_in(s);
        linked(s, true);
        let this = s.troupe_connect.model.host_status.as_ref().unwrap().host_id.clone();
        s.troupe_connect.model.fleet_hosts = vec![host("zz-off", "build-box", false), host("b", "studio-mac", true), host(&this, "HOME", true)];
    });
    let this = rt.state.troupe_connect.model.host_status.as_ref().unwrap().host_id.clone();
    assert!(shows(&rt, "Your computers"));
    let y = |rt: &Runtime<State>, key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.rect[1]).unwrap();
    let home = y(&rt, &format!("remote-access-computer-{this}"));
    assert!(home < y(&rt, "remote-access-computer-b") && y(&rt, "remote-access-computer-b") < y(&rt, "remote-access-computer-zz-off"));
    assert!(present(&rt, &format!("remote-access-this-computer-tag-{this}")));
    assert!(!present(&rt, &format!("remote-access-computer-open-{this}")), "no Open on this computer");
    assert!(!present(&rt, "remote-access-computer-open-zz-off"), "no Open on an offline computer");
    assert!(present(&rt, "remote-access-computer-open-b"));
    assert!(shows(&rt, "3 of 3"));
    assert!(!shows(&rt, "Online · Cloud"), "the route is never the status");

    rt.state.troupe_connect.model.fleet_hosts.retain(|h| h.host_id == this);
    redraw(&mut rt);
    assert!(shows(&rt, "Only this computer so far."));
}

#[test]
fn end_to_end_encrypted_only_disables_the_web_address_with_a_change_link() {
    let mut rt = page(|s| {
        signed_in(s);
        let mut status = sample_host_status("https://connect.usetroupe.dev");
        status.e2ee_only = true;
        s.troupe_connect.model.host_status = Some(status);
        s.about.tunnel.relay_only = true;
    });
    assert!(shows(&rt, "Troupe Connect works everywhere and needs no setup. Use these only if you want a direct address."));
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
    let rt = page(|s| s.troupe_connect.model.host_status = Some(sample_host_status("https://connect.usetroupe.dev")));
    assert!(present(&rt, "remote-access-e2ee-signed-out"));
}

#[test]
fn advanced_starts_collapsed_with_its_summary() {
    let rt = page(|s| s.troupe_connect.model.host_status = Some(sample_host_status("https://connect.usetroupe.dev")));
    assert!(shows(&rt, "Your own Troupe Connect server, token sign-in, downloads folder"));
    assert!(!present(&rt, anchor::SERVER_URL));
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

    // Signed in but not reachable: the GitHub way points at Reachable through Troupe Connect.
    let mut rt = page(signed_in);
    rt.update_if(|s, _| {
        s.remote_access_open_sheet();
        s.remote_access_choose(AddChoice::Github);
        true
    });
    redraw(&mut rt);
    assert!(shows(&rt, "Turn on Reachable through Troupe Connect first."));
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
fn search_for_the_old_switch_lands_on_let_my_devices_make_changes() {
    let index = model::settings::search_index::app(false);
    let hits = model::settings::search::search("allow full control", &index);
    assert_eq!((hits[0].entry.page, hits[0].entry.anchor), (PAGE, Some(anchor::DEVICE_WRITES)));
    let hits = model::settings::search::search("tunnel", &index);
    assert_eq!(hits[0].entry.page, PAGE);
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
fn a_signed_in_account_at_its_limit_shows_the_limit_before_any_link_request() {
    // React derives the limit from the loaded entitlement when there is no quota error yet.
    let rt = page(|s| {
        signed_in(s);
        s.troupe_connect.model.entitlement = Some(ConnectEntitlement { plan: "free".into(), max_hosts: 3, active_hosts: 3 });
    });
    assert!(status_title(&rt).ends_with("isn't linked"), "{}", status_title(&rt));
    assert!(shows(&rt, "You've linked 3 of 3 computers."));
}
