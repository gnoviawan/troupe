//! The desktop tool strip's Remote access popover (React `RemoteAccessPopover.tsx` and its
//! test): the status line for each state, the one next action, "Let my devices make changes"
//! and the way to the Remote access page.

use model::connect::{ConnectEntitlement, QuotaExceededState};
use rune::Runtime;
use serde_json::json;

use crate::State;
use crate::remote_access_popover::BUTTON;
use crate::settings_remote_access::PAGE;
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

fn text_of(rt: &Runtime<State>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .and_then(|e| e.text)
        .unwrap_or_default()
}

/// The active host is this desktop's own supervised server.
fn local(s: &mut State) {
    s.host_switcher.is_local_supervised = true;
    s.host_switcher.active_host_id = model::remote_cache::LOCAL_HOST_ID.into();
}

/// The strip with `setup` applied first, and the popover opened by its button.
fn popover(setup: impl FnOnce(&mut State)) -> Runtime<State> {
    let mut s = loaded();
    local(&mut s);
    s.first_run.remote_policy = Some("unrestricted".into());
    // The active host is this desktop: it holds the host-local credential.
    s.first_run.config = Some(crate::device_trust_tests::host_config());
    setup(&mut s);
    let mut rt = runtime_with(s, (1280.0, 800.0));
    redraw(&mut rt);
    tap(&mut rt, BUTTON);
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

#[test]
fn the_desktop_strip_has_a_remote_access_button_that_opens_the_popover() {
    let mut s = loaded();
    local(&mut s);
    s.first_run.config = Some(crate::device_trust_tests::host_config());
    let mut rt = runtime_with(s, (1280.0, 800.0));
    redraw(&mut rt);
    assert!(present(&rt, BUTTON), "the strip carries the Remote access button");
    assert!(!present(&rt, "remote-access-popover"));
    tap(&mut rt, BUTTON);
    redraw(&mut rt);
    assert!(present(&rt, "remote-access-popover"));
    // Opening reads the account, the link and the host's write setting, and the web address.
    let connect: Vec<_> = rt.state.troupe_connect.sent.iter().map(|(tag, _)| tag.clone()).collect();
    assert!(connect.contains(&ConnectFetch::HostStatus) && connect.contains(&ConnectFetch::NoticeHostWrites));
    let about: Vec<_> = rt.state.about.sent.iter().map(|(tag, _)| tag.clone()).collect();
    assert!(about.contains(&crate::settings_server::AboutFetch::TunnelStatus));
    // The button again closes it.
    tap(&mut rt, BUTTON);
    redraw(&mut rt);
    assert!(!present(&rt, "remote-access-popover"));
}

#[test]
fn not_set_up_offers_set_up_remote_access_and_no_write_switch() {
    let mut rt = popover(|_| {});
    assert_eq!(text_of(&rt, "remote-access-popover-status"), "Remote access is off");
    assert!(shows(&rt, "Set it up once, then open this computer from any phone or browser."), "the status card's body");
    assert!(present(&rt, "remote-access-popover-set-up"));
    assert!(!present(&rt, "remote-access-popover-writes-row"), "no switch before it is set up");
    assert!(!present(&rt, "remote-access-popover-open-on-device"));
    tap(&mut rt, "remote-access-popover-set-up");
    redraw(&mut rt);
    assert!(rt.state.remote_access_setup.open, "the guided flow starts");
    assert!(!rt.state.remote_popover.open, "the popover closes behind it");
}

#[test]
fn online_view_only_shows_the_switch_off_and_the_share_action() {
    let mut rt = popover(|s| {
        signed_in(s);
        linked(s, true);
        s.troupe_connect.notice_host_writes = Some(false);
    });
    assert_eq!(text_of(&rt, "remote-access-popover-status"), "HOME is online");
    assert!(shows(&rt, "Your devices can open it at app.usetroupe.dev. They can only view."));
    assert!(present(&rt, "remote-access-popover-open-on-device"));
    assert!(shows(&rt, "Let my devices make changes"));
    assert!(shows(&rt, "Applies right away."));
    tap(&mut rt, "remote-access-popover-writes");
    let (tag, req) = rt.state.troupe_connect.sent.last().unwrap();
    assert_eq!(*tag, ConnectFetch::SetHostWrites);
    assert_eq!(req.path, "/server/remote-writes");
    assert_eq!(req.body, Some(json!({ "allowWrites": true })));
    // The refusal shows in the switch's own line, as React's `writes.error`.
    rt.state.troupe_connect_fetched(ConnectFetch::SetHostWrites, Err(client::http::HttpError::Network("offline".into())));
    redraw(&mut rt);
    assert!(!shows(&rt, "Applies right away."), "the error replaces the description");
}

#[test]
fn the_switch_follows_the_host_and_waits_for_its_first_read() {
    let unread = popover(|s| {
        signed_in(s);
        linked(s, true);
        s.troupe_connect.notice_host_writes = None;
    });
    let before = unread.state.troupe_connect.sent.len();
    let mut unread = unread;
    tap(&mut unread, "remote-access-popover-writes");
    assert_eq!(unread.state.troupe_connect.sent.len(), before, "disabled while the setting is unread");

    let on = popover(|s| {
        signed_in(s);
        linked(s, true);
        s.troupe_connect.notice_host_writes = Some(true);
    });
    assert_eq!(text_of(&on, "remote-access-popover-status"), "HOME is online");
    assert!(shows(&on, "make changes."), "the body says devices can make changes");
    assert!(on.state.remote_popover_model().writes.unwrap().checked);
}

#[test]
fn a_view_only_policy_locks_the_switch_and_says_why() {
    let mut rt = popover(|s| {
        s.first_run.remote_policy = Some("view-only".into());
        signed_in(s);
        linked(s, true);
        s.troupe_connect.notice_host_writes = Some(true);
    });
    assert!(shows(&rt, "Set to view only by your administrator."));
    let writes = rt.state.remote_popover_model().writes.unwrap();
    assert!(writes.disabled && !writes.checked, "view-only never reads as on");
    let before = rt.state.troupe_connect.sent.len();
    tap(&mut rt, "remote-access-popover-writes");
    assert_eq!(rt.state.troupe_connect.sent.len(), before);
}

#[test]
fn a_client_that_is_not_the_host_cannot_change_the_setting() {
    let rt = popover(|s| {
        signed_in(s);
        linked(s, true);
        s.troupe_connect.notice_host_writes = Some(false);
        if let Some(config) = s.first_run.config.as_mut() {
            config.host_local = None;
        }
    });
    assert!(rt.state.remote_popover_model().writes.unwrap().disabled);
}

#[test]
fn connecting_and_the_administrator_off_policy_have_no_action() {
    let rt = popover(|s| {
        signed_in(s);
        linked(s, false);
    });
    assert_eq!(text_of(&rt, "remote-access-popover-status"), "Connecting HOME…");
    assert!(!present(&rt, "remote-access-popover-open-on-device"));
    assert!(present(&rt, "remote-access-popover-writes-row"), "the switch shows once it is set up");

    let off = popover(|s| s.first_run.remote_policy = Some("off".into()));
    assert_eq!(text_of(&off, "remote-access-popover-status"), "Remote access is turned off");
    assert!(!present(&off, "remote-access-popover-set-up"));
    assert!(!present(&off, "remote-access-popover-writes-row"), "admin off hides the switch");
    assert!(present(&off, "remote-access-popover-settings"), "the page link stays");
}

#[test]
fn signed_out_offers_sign_in_and_waits_on_a_load() {
    let rt = popover(|s| linked(s, true));
    assert!(present(&rt, "remote-access-popover-sign-in"));
    // Opening the popover reads the link: that load keeps Sign in disabled until it lands.
    assert_eq!(rt.state.remote_popover_model().action, Some(crate::remote_access_popover::Action::SignIn { loading: true }));
    let mut idle = popover(|s| linked(s, true));
    idle.update_if(|s, _| {
        s.troupe_connect.model.loading = false;
        s.troupe_connect.model.linking_host = false;
        true
    });
    redraw(&mut idle);
    assert_eq!(
        idle.state.remote_popover_model().action,
        Some(crate::remote_access_popover::Action::SignIn { loading: false })
    );
    tap(&mut idle, "remote-access-popover-sign-in");
    redraw(&mut idle);
    assert!(idle.state.remote_access_setup.open, "Sign in is the setup flow");
}

#[test]
fn at_the_computer_limit_the_line_links_to_your_computers() {
    let mut rt = popover(|s| {
        signed_in(s);
        s.troupe_connect.model.entitlement = Some(ConnectEntitlement { plan: "free".into(), max_hosts: 3, active_hosts: 3 });
        s.troupe_connect.model.quota_exceeded = Some(QuotaExceededState { plan: "free".into(), active_hosts: 3, max_hosts: 3, message: String::new() });
    });
    assert!(present(&rt, "remote-access-popover-computers"));
    tap(&mut rt, "remote-access-popover-computers");
    redraw(&mut rt);
    assert_eq!(rt.state.settings_page().id, PAGE);
    assert!(!rt.state.remote_popover.open);
}

#[test]
fn the_footer_opens_the_remote_access_page() {
    let mut rt = popover(|_| {});
    tap(&mut rt, "remote-access-popover-settings");
    redraw(&mut rt);
    assert_eq!(rt.state.settings_page().id, PAGE);
    assert!(!rt.state.remote_popover.open);
}

#[test]
fn open_on_another_device_goes_to_the_flows_last_step_when_linked() {
    let mut rt = popover(|s| {
        signed_in(s);
        linked(s, true);
        s.troupe_connect.notice_host_writes = Some(false);
    });
    tap(&mut rt, "remote-access-popover-open-on-device");
    redraw(&mut rt);
    assert!(rt.state.remote_access_setup.open);
    assert_eq!(rt.state.remote_access_setup.step, crate::remote_access_setup::Step::Open);
}

#[test]
fn open_on_another_device_with_only_a_web_address_opens_the_add_device_sheet() {
    let mut rt = popover(|s| {
        s.about.tunnel.running = true;
        s.about.tunnel.status = Some(json!({ "tunnel": "https://abc.trycloudflare.com" }));
    });
    assert_eq!(text_of(&rt, "remote-access-popover-status"), "This computer is online");
    assert!(shows(&rt, "Devices you pair can open it at https://abc.trycloudflare.com."));
    tap(&mut rt, "remote-access-popover-open-on-device");
    redraw(&mut rt);
    assert_eq!(rt.state.settings_page().id, PAGE);
    assert!(rt.state.remote_access.sheet_open, "a web address alone needs a paired device");
}

#[test]
fn end_to_end_encrypted_only_shows_the_lock_while_online() {
    let rt = popover(|s| {
        signed_in(s);
        linked(s, true);
        if let Some(status) = s.troupe_connect.model.host_status.as_mut() {
            status.e2ee_only = true;
        }
    });
    assert!(present(&rt, "remote-access-popover-lock"));
    let connecting = popover(|s| {
        signed_in(s);
        linked(s, false);
        if let Some(status) = s.troupe_connect.model.host_status.as_mut() {
            status.e2ee_only = true;
        }
    });
    assert!(!present(&connecting, "remote-access-popover-lock"), "only while online");
}

#[test]
fn a_desktop_connected_to_a_remote_host_has_no_remote_access_button() {
    // React's popover is about this computer (the Tauri host's own status), so another host's
    // sharing state must not read as "this computer".
    let mut s = loaded();
    local(&mut s);
    s.host_switcher.active_host_id = "remote-1".into();
    s.first_run.config = Some(crate::device_trust_tests::host_config());
    let mut rt = runtime_with(s, (1280.0, 800.0));
    redraw(&mut rt);
    assert!(!present(&rt, BUTTON));
    let mut attached = loaded();
    attached.host_switcher.is_local_supervised = false;
    let mut rt = runtime_with(attached, (1280.0, 800.0));
    redraw(&mut rt);
    assert!(!present(&rt, BUTTON), "an attached server may be on another machine too");
}

fn button_info(rt: &Runtime<State>) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(BUTTON) && !e.exiting).expect("the button")
}

#[test]
fn the_button_is_named_remote_access_and_says_the_status_while_online() {
    let rt = popover(|_| {});
    let info = button_info(&rt);
    assert_eq!(info.label.as_deref(), Some("Remote access"));
    assert_eq!(info.description, None, "nothing extra while it is off");
    let rt = popover(|s| {
        signed_in(s);
        linked(s, true);
    });
    let info = button_info(&rt);
    assert_eq!(info.label.as_deref(), Some("Remote access"), "the name stays the page's");
    assert_eq!(info.description.as_deref(), Some("HOME is online"), "React's sr-only title");
}

#[test]
fn a_lost_link_offers_link_again_which_relinks() {
    let mut rt = popover(|s| {
        s.troupe_connect.model.session = Some(sample_session());
        linked(s, false);
        s.troupe_connect.model.host_status.as_mut().unwrap().link_lost = true;
    });
    rt.update_if(|s, _| {
        s.troupe_connect.model.loading = false;
        s.troupe_connect.model.linking_host = false;
        true
    });
    redraw(&mut rt);
    let model = rt.state.remote_popover_model();
    assert_eq!(model.state_name, "link-lost");
    assert_eq!(model.action, Some(crate::remote_access_popover::Action::LinkAgain { loading: false }));
    assert_eq!(text_of(&rt, "remote-access-popover-status"), "Troupe Connect lost HOME's link");
    assert!(shows(&rt, "Your devices cannot reach it through Troupe Connect until you link it again."));

    rt.state.troupe_connect.sent.clear();
    tap(&mut rt, "remote-access-popover-link-again");
    let sent: Vec<_> = rt.state.troupe_connect.sent.iter().map(|(tag, req)| (tag.clone(), req.path.clone())).collect();
    assert_eq!(sent, vec![(ConnectFetch::LinkHost, "/connect/link".to_owned())]);
}

/// #2983: the status line and the switch read one value, so a view-only policy never leaves the
/// line saying devices can make changes while the switch is off.
#[test]
fn the_status_line_follows_the_switch_under_a_view_only_policy() {
    let rt = popover(|s| {
        s.first_run.remote_policy = Some("view-only".into());
        signed_in(s);
        linked(s, true);
        s.troupe_connect.notice_host_writes = Some(true);
    });
    assert!(shows(&rt, "Your devices can open it at app.usetroupe.dev. They can only view."));
    assert!(!shows(&rt, "and make changes."));
    assert!(!rt.state.remote_popover_model().writes.unwrap().checked);
}

#[test]
fn while_the_host_setting_is_unread_the_status_line_makes_no_claim() {
    let rt = popover(|s| {
        signed_in(s);
        linked(s, true);
        s.troupe_connect.notice_host_writes = None;
    });
    assert!(shows(&rt, "Your devices can open it at app.usetroupe.dev."));
    assert!(!shows(&rt, "They can only view."));
    assert!(!shows(&rt, "and make changes."));
}
