use client::http::HttpError;
use model::connect::{FleetHostRecord, PendingHeadlessHostRequest, QuotaExceededState};
use model::setup::AuthGate;
use rune::{Env, Runtime};
use serde_json::json;

use crate::first_run::{Ask, Gate};
use crate::first_run_fleet::{FLEET_LOADING, TOKEN_FLEET_REFRESH_SECS};
use crate::settings_troupe_connect_api::ConnectControlAsk;
use crate::settings_troupe_connect_tests::{fleet_host, fleet_reply, sample_session, with_remote_fleet_target};
use crate::tests::{present, tap};
use crate::{State, view};

fn token_screen() -> State {
    let mut s = State::default();
    s.first_run.gate = Gate::Ok;
    s.first_run.auth = AuthGate::Unauthorized;
    s
}

/// A signed-in token screen whose account holds `hosts`, read once.
fn signed_in(hosts: Vec<FleetHostRecord>) -> State {
    let mut s = token_screen();
    s.troupe_connect.model.session = Some(sample_session());
    s.troupe_connect.model.fleet_hosts = hosts;
    s.troupe_connect.fleet_read_generation = Some(s.troupe_connect.model.sign_in_generation);
    s
}

/// The app's poll runs the home's tick; the test runtime has none of its own.
fn draw(rt: &mut Runtime<State>, at: f64) {
    rt.update_if(|s, _| {
        s.first_run_token_fleet_tick(s.now);
        true
    });
    rt.frame(at);
    rt.frame(at + 0.016);
}

fn runtime(s: State, size: (f32, f32)) -> Runtime<State> {
    let mut rt = Runtime::new(s, view, size, Env::new(true, 1.0));
    draw(&mut rt, 0.0);
    rt
}

fn has_text(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| e.text.as_deref() == Some(words) && !e.exiting)
}

/// The visible texts inside the element keyed `key`, in reading order.
fn texts_in(rt: &Runtime<State>, key: &str) -> Vec<String> {
    let elements = rt.elements();
    let Some(root) = elements.iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting) else {
        return Vec::new();
    };
    elements
        .iter()
        .filter(|e| !e.exiting && e.path.starts_with(&root.path))
        .filter_map(|e| e.text.clone())
        .collect()
}

const TEN_MINUTES_MS: u64 = 10 * 60_000;

fn contabo() -> FleetHostRecord {
    FleetHostRecord {
        display_name: "contabo".into(),
        repos: (0..8).map(|i| format!("octo/repo-{i}")).collect(),
        ..fleet_host("contabo")
    }
}

fn home_offline(now_ms: u64) -> FleetHostRecord {
    FleetHostRecord {
        display_name: "HOME".into(),
        online: false,
        relay_connected: false,
        last_seen_at_ms: now_ms - TEN_MINUTES_MS,
        ..fleet_host("HOME")
    }
}

fn pinned_now(s: &mut State) -> u64 {
    let now = 1_800_000_000_000;
    s.device_trust.now_ms_override = Some(now);
    now
}

#[test]
fn an_online_computer_with_one_project_says_1_project() {
    let mut s = signed_in(vec![]);
    s.troupe_connect.model.fleet_hosts = vec![FleetHostRecord { display_name: "solo".into(), repos: vec!["octo/only".into()], ..fleet_host("solo") }];
    let rt = runtime(s, (1280.0, 800.0));

    let row = texts_in(&rt, "token-fleet-solo");
    assert!(row.contains(&"Online · 1 project".to_owned()), "{row:?}");
    assert!(!row.contains(&"Online · 1 projects".to_owned()), "{row:?}");
}

#[test]
fn an_online_computer_has_one_open_and_an_offline_one_says_why_with_no_open() {
    let mut s = signed_in(vec![]);
    let now = pinned_now(&mut s);
    s.troupe_connect.model.fleet_hosts = vec![home_offline(now), contabo()];
    let rt = runtime(s, (1280.0, 800.0));

    assert!(has_text(&rt, "Your computers"));
    assert!(has_text(&rt, "Every computer you sign in to Troupe on shows up here."));
    let online = texts_in(&rt, "token-fleet-contabo");
    assert!(online.contains(&"Online · 8 projects".to_owned()), "{online:?}");
    assert!(present(&rt, "token-fleet-open-contabo"));
    assert!(present(&rt, "token-fleet-more-contabo"));
    assert!(!has_text(&rt, "Disconnect from my account"), "Disconnect waits in the menu");

    let offline = texts_in(&rt, "token-fleet-HOME");
    assert!(offline.contains(&"Offline · last seen 10m ago".to_owned()), "{offline:?}");
    assert!(offline.contains(&"Troupe isn't running on HOME. Start it there and Open comes back here.".to_owned()));
    assert!(!present(&rt, "token-fleet-open-HOME"), "no dead Open");

    // Online computers come first.
    let list = texts_in(&rt, "token-fleet-list");
    let at = |name: &str| list.iter().position(|t| t == name).unwrap();
    assert!(at("contabo") < at("HOME"), "{list:?}");
    assert!(has_text(&rt, "Free plan · 2 of 3 computers · phones and browsers don't count"));
    assert!(!present(&rt, "access-token"), "the token field belongs to a server, not to the account");
}

#[test]
fn open_opens_the_computer_and_the_opening_screen_takes_over() {
    let mut s = token_screen();
    with_remote_fleet_target(&mut s);
    s.troupe_connect.fleet_read_generation = Some(s.troupe_connect.model.sign_in_generation);
    let mut rt = runtime(s, (1280.0, 800.0));
    assert!(present(&rt, "token-fleet-host-remote-3"));
    assert!(!present(&rt, "token-connect-signin"), "a signed-in user is not asked to sign in again");

    tap(&mut rt, "token-fleet-open-host-remote-3");
    let s = &mut rt.state;
    let grant = s.troupe_connect.sent_control.last().expect("a host grant is requested");
    assert!(grant.url.ends_with("/v1/grants"));
    let (seq, generation) = (s.troupe_connect.switch_seq, s.troupe_connect.model.sign_in_generation);
    s.troupe_connect_control_replied(
        ConnectControlAsk::MintHostGrant { seq, host_id: "host-remote-3".into(), generation },
        Ok(json!({ "grant": "connect_grant_jwt" })),
    );
    assert_eq!(s.session.remote_host.as_ref().map(|h| h.id.as_str()), Some("host-remote-3"));
    assert_eq!(s.first_run.auth, AuthGate::Ok, "the opened computer replaces the token screen");
    draw(&mut rt, 1.0);
    assert!(!present(&rt, "token-fleet"));
    assert!(has_text(&rt, "Opening Remote Box"));
}

#[test]
fn disconnect_is_in_the_rows_menu_and_removes_the_computer_from_the_account() {
    let mut rt = runtime(signed_in(vec![contabo()]), (1280.0, 800.0));
    tap(&mut rt, "token-fleet-more-contabo");
    assert!(has_text(&rt, "Disconnect from my account"));
    let item = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some("Disconnect from my account"))
        .and_then(|e| e.key)
        .expect("the menu item");
    let (x, y) = rt.find(&item).expect("the item is on screen");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    draw(&mut rt, 1.0);
    let sent = rt.state.troupe_connect.sent_control.last().expect("a removal is sent");
    assert!(matches!(&sent.ask, ConnectControlAsk::RemoveFleetHost { host_id } if host_id == "contabo"));
    assert!(sent.url.ends_with("/v1/hosts/contabo"), "{}", sent.url);
}

#[test]
fn the_rows_menu_is_wide_enough_for_disconnect_from_my_account() {
    for size in [(1280.0, 800.0), (390.0, 844.0)] {
        let mut rt = runtime(signed_in(vec![contabo()]), size);
        tap(&mut rt, "token-fleet-more-contabo");
        draw(&mut rt, 1.0);
        let menu = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("home-computer-menu-contabo-menu"))
            .expect("the row's menu");
        // A fixed 176 px cut the label to "Disconnect from my acc…"; the row sets the width now.
        assert!(menu.rect[2] > 176.0, "at {size:?} the menu is {:?}", menu.rect);
        assert!(menu.rect[0] >= 0.0 && menu.rect[0] + menu.rect[2] <= size.0, "at {size:?} the menu leaves the window: {:?}", menu.rect);
    }
}

#[test]
fn an_account_with_no_computer_opens_add_a_computer_and_close_folds_it() {
    let mut rt = runtime(signed_in(vec![]), (1280.0, 800.0));
    assert!(present(&rt, "add-computer-tabs"), "Add a computer is open");
    assert!(present(&rt, "add-computer-panel-screen"));
    assert!(has_text(&rt, "Sign in with GitHub as @gnoviawan when it asks."));
    assert!(rt.state.add_computer.showing, "the steps watch the account");

    tap(&mut rt, "home-add-computer-close");
    draw(&mut rt, 1.0);
    assert!(!present(&rt, "add-computer-tabs"));
    assert!(!rt.state.add_computer.showing, "closed steps stop watching");
    tap(&mut rt, "home-add-computer");
    draw(&mut rt, 2.0);
    assert!(present(&rt, "add-computer-tabs"));
}

#[test]
fn a_server_waiting_to_join_opens_add_a_computer_on_its_a_server() {
    let mut s = signed_in(vec![contabo()]);
    s.troupe_connect.model.pending_requests = vec![PendingHeadlessHostRequest {
        request_id: "req-1".into(),
        code: "123456".into(),
        host_id: "host-vps".into(),
        display_name: "vps".into(),
        created_at_ms: 0,
        expires_at_ms: u64::MAX,
    }];
    let mut rt = runtime(s, (1280.0, 800.0));
    draw(&mut rt, 1.0);
    assert!(present(&rt, "add-computer-panel-server"));
    assert!(has_text(&rt, "troupe-server connect request --for gnoviawan"));
}

fn vps_request() -> PendingHeadlessHostRequest {
    PendingHeadlessHostRequest {
        request_id: "req-1".into(),
        code: "123456".into(),
        host_id: "host-vps".into(),
        display_name: "vps".into(),
        created_at_ms: 0,
        expires_at_ms: u64::MAX,
    }
}

#[test]
fn a_server_that_asks_to_join_after_add_a_computer_opened_brings_its_a_server_forward() {
    let mut rt = runtime(signed_in(vec![]), (1280.0, 800.0));
    assert!(present(&rt, "add-computer-panel-screen"));

    rt.state.troupe_connect.model.pending_requests = vec![vps_request()];
    draw(&mut rt, 1.0);
    assert!(present(&rt, "add-computer-panel-server"));
}

#[test]
fn a_tab_the_user_picked_stays_when_a_server_asks_to_join_later() {
    let mut rt = runtime(signed_in(vec![]), (1280.0, 800.0));
    tap(&mut rt, "add-computer-tab-screen");
    draw(&mut rt, 1.0);

    rt.state.troupe_connect.model.pending_requests = vec![vps_request()];
    draw(&mut rt, 2.0);
    assert!(present(&rt, "add-computer-panel-screen"));
}

#[test]
fn leaving_the_home_stops_add_a_computer_watching() {
    let mut rt = runtime(signed_in(vec![]), (1280.0, 800.0));
    assert!(rt.state.add_computer.showing);
    rt.state.first_run.auth = AuthGate::Ok;
    draw(&mut rt, 1.0);
    assert!(!rt.state.add_computer.showing);
}

#[test]
fn at_the_plan_limit_says_so_over_a_plain_error() {
    let mut s = signed_in(vec![contabo()]);
    s.troupe_connect.model.error = Some("Connect is down".into());
    let mut rt = runtime(s, (1280.0, 800.0));
    assert!(present(&rt, "token-fleet-error"), "a plain error is a danger notice");
    assert!(has_text(&rt, "Connect is down"));

    rt.state.troupe_connect.model.quota_exceeded = Some(QuotaExceededState {
        plan: "free".into(),
        max_hosts: 3,
        active_hosts: 3,
        message: "Limit reached.".into(),
    });
    draw(&mut rt, 1.0);
    assert!(has_text(&rt, "3 of 3 computers. Remove one, or go Pro"));
    assert!(!present(&rt, "token-fleet-error"), "the limit stands over the error, as in React");
}

#[test]
fn the_account_menu_signs_out_to_the_sign_in_card() {
    let tmp = with_temp_session_file();
    let mut rt = runtime(signed_in(vec![contabo()]), (1280.0, 800.0));
    assert!(has_text(&rt, "@gnoviawan"));
    tap(&mut rt, "home-account");
    let item = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some("Sign out"))
        .and_then(|e| e.key)
        .expect("Sign out");
    let (x, y) = rt.find(&item).expect("on screen");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    draw(&mut rt, 1.0);
    assert!(!present(&rt, "token-fleet"));
    assert!(present(&rt, "token-connect-signin"));
    done_with(tmp);
}

#[test]
fn the_own_server_link_takes_a_server_address_and_signs_in_there() {
    let tmp = with_temp_session_file();
    let mut rt = runtime(signed_in(vec![contabo()]), (1280.0, 800.0));
    assert!(!present(&rt, "home-server-url"));
    tap(&mut rt, "home-own-server");
    assert!(present(&rt, "home-server-url"));
    assert!(has_text(&rt, "Troupe Connect server"));

    rt.update_if(|s, _| {
        s.troupe_connect.url_edit = rune::TextEdit::new("https://connect.mine.test");
        true
    });
    draw(&mut rt, 1.0);
    tap(&mut rt, "home-save-server-url");
    draw(&mut rt, 2.0);
    assert_eq!(rt.state.troupe_connect.model.connect_url, "https://connect.mine.test");
    assert!(!present(&rt, "token-fleet"), "the other server's account is not signed in");
    assert!(present(&rt, "token-connect-signin"));
    done_with(tmp);
}

#[test]
fn a_signed_out_token_screen_offers_connect_sign_in_and_no_computers() {
    let rt = runtime(token_screen(), (1280.0, 800.0));
    assert!(present(&rt, "token-connect-signin"));
    assert!(!present(&rt, "token-fleet"));
}

#[test]
fn a_phone_gets_the_same_page_with_touch_sized_rows() {
    let mut s = signed_in(vec![]);
    let now = pinned_now(&mut s);
    s.troupe_connect.model.fleet_hosts = vec![contabo(), home_offline(now)];
    let rt = runtime(s, (390.0, 844.0));
    assert!(has_text(&rt, "Your computers"));
    assert!(has_text(&rt, "Online · 8 projects"));
    let open = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("token-fleet-open-contabo")).expect("Open");
    assert!(open.rect[3] >= 44.0, "Open is a 44 px target on a phone: {:?}", open.rect);
}

fn fleet_reads(s: &State) -> usize {
    s.troupe_connect.sent_control.iter().filter(|c| c.url.ends_with("/v1/fleet")).count()
}

fn with_temp_session_file() -> std::path::PathBuf {
    let tmp = std::env::temp_dir().join(format!("first-run-fleet-test-{}-{}", std::process::id(), crate::ids::uuid()));
    crate::remote_hosts::override_test_file(Some(tmp.join("remote").join("client.json")));
    tmp
}

fn done_with(tmp: std::path::PathBuf) {
    crate::remote_hosts::override_test_file(None);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn a_boot_refused_by_the_server_reads_the_saved_connect_sessions_fleet_once() {
    let tmp = with_temp_session_file();
    crate::settings_troupe_connect_api::save_persisted_session(&sample_session());
    let mut s = State::default();
    s.first_run.gate = Gate::Checking;
    s.first_run.auth = AuthGate::Checking;
    s.troupe_connect_boot_with("", None);
    assert!(s.troupe_connect.model.session.is_some(), "the saved session is restored at boot");
    assert_eq!(fleet_reads(&s), 1, "boot reads the fleet");
    s.first_run_replied(Ask::Health, Ok(json!({ "status": "ok" })));
    s.first_run_replied(
        Ask::Projects { submitted: false },
        Err(HttpError::Refused { status: 401, code: "UNAUTHORIZED".into(), message: "Unauthorized".into() }),
    );
    assert_eq!(s.first_run.auth, AuthGate::Unauthorized);
    assert_eq!(fleet_reads(&s), 1, "the token screen reuses the boot's fleet read");
    done_with(tmp);
}

#[test]
fn a_refusal_with_no_fleet_read_yet_still_lists_the_fleet() {
    let mut s = State::default();
    s.first_run.gate = Gate::Checking;
    s.first_run.auth = AuthGate::Checking;
    s.troupe_connect.model.session = Some(sample_session());
    s.first_run_replied(Ask::Health, Ok(json!({ "status": "ok" })));
    s.first_run_replied(
        Ask::Projects { submitted: false },
        Err(HttpError::Refused { status: 401, code: "UNAUTHORIZED".into(), message: "Unauthorized".into() }),
    );
    assert_eq!(fleet_reads(&s), 1);
}

#[test]
fn the_token_screen_refreshes_the_fleet_every_five_seconds_until_it_is_left() {
    let tmp = with_temp_session_file();
    let mut s = token_screen();
    s.troupe_connect.model.session = Some(sample_session());
    assert_eq!(s.first_run_token_fleet_tick(10.0), Some(10.0 + TOKEN_FLEET_REFRESH_SECS));
    assert_eq!(fleet_reads(&s), 0, "opening the screen already read it");
    assert_eq!(s.first_run_token_fleet_tick(12.0), Some(15.0), "not due yet");
    assert_eq!(fleet_reads(&s), 0);
    assert_eq!(s.first_run_token_fleet_tick(15.0), Some(20.0));
    assert_eq!(fleet_reads(&s), 1, "due: the fleet is read again");

    // Opening a computer leaves the screen: the refresh stops.
    s.first_run.auth = AuthGate::Ok;
    assert_eq!(s.first_run_token_fleet_tick(20.0), None);
    assert_eq!(fleet_reads(&s), 1);

    // Back on the screen, then signed out: it stops again.
    s.first_run.auth = AuthGate::Unauthorized;
    assert_eq!(s.first_run_token_fleet_tick(30.0), Some(35.0));
    s.troupe_connect_sign_out();
    assert_eq!(s.first_run_token_fleet_tick(40.0), None);
    assert_eq!(fleet_reads(&s), 1);
    done_with(tmp);
}

fn reply_fleet(s: &mut State, hosts: &[&str]) {
    let connect_url = s.troupe_connect.model.connect_url.clone();
    let (seq, generation) = (s.troupe_connect.fleet_seq, s.troupe_connect.model.sign_in_generation);
    s.troupe_connect_control_replied(ConnectControlAsk::Fleet { connect_url, seq, generation }, Ok(fleet_reply(hosts)));
}

/// #2983: after a reload the list said "0 of 3" with no computers for seconds before the real
/// computers arrived. Until the first fleet reply it is loading, not empty.
#[test]
fn a_signed_in_fleet_shows_loading_until_its_first_read_then_lists_the_computers() {
    let tmp = with_temp_session_file();
    let mut s = token_screen();
    s.troupe_connect.model.session = Some(sample_session());
    s.first_run_token_gate_fleet();
    assert_eq!(fleet_reads(&s), 1);
    let mut rt = runtime(s, (1280.0, 800.0));
    assert!(present(&rt, "token-fleet-loading"), "the unread list is loading");
    assert!(has_text(&rt, FLEET_LOADING));
    assert!(!present(&rt, "token-fleet-plan"), "no computer count before the first read");
    assert!(!present(&rt, "add-computer-tabs"), "no empty account before the first read");

    reply_fleet(&mut rt.state, &["host-a", "host-b"]);
    draw(&mut rt, 1.0);
    assert!(!present(&rt, "token-fleet-loading"));
    assert!(present(&rt, "token-fleet-host-a"));
    assert!(present(&rt, "token-fleet-host-b"));
    assert!(has_text(&rt, "Free plan · 2 of 3 computers · phones and browsers don't count"));
    done_with(tmp);
}

/// A failed first read leaves the list unknown: the error shows beside the loading row (the
/// 5 s refresh retries), never an empty account.
#[test]
fn a_failed_first_read_shows_the_error_without_claiming_there_are_no_computers() {
    let tmp = with_temp_session_file();
    let mut s = token_screen();
    s.troupe_connect.model.session = Some(sample_session());
    s.first_run_token_gate_fleet();
    let connect_url = s.troupe_connect.model.connect_url.clone();
    let (seq, generation) = (s.troupe_connect.fleet_seq, s.troupe_connect.model.sign_in_generation);
    s.troupe_connect_control_replied(
        ConnectControlAsk::Fleet { connect_url, seq, generation },
        Err(crate::settings_troupe_connect_api::ConnectApiError {
            status: 503,
            code: None,
            message: "Connect is down".into(),
            details: None,
        }),
    );
    let mut rt = runtime(s, (1280.0, 800.0));
    assert!(present(&rt, "token-fleet-error"));
    assert!(present(&rt, "token-fleet-loading"), "the list is still unknown");
    assert!(!present(&rt, "add-computer-tabs"));
    assert!(!present(&rt, "token-fleet-plan"));

    rt.state.troupe_connect.fleet_seq += 1;
    reply_fleet(&mut rt.state, &["host-a"]);
    draw(&mut rt, 1.0);
    assert!(!present(&rt, "token-fleet-loading"));
    assert!(present(&rt, "token-fleet-host-a"));
    done_with(tmp);
}

#[test]
fn signing_out_and_in_again_shows_loading_until_the_new_sessions_fleet_arrives() {
    let tmp = with_temp_session_file();
    let mut s = token_screen();
    s.troupe_connect.model.session = Some(sample_session());
    s.first_run_token_gate_fleet();
    reply_fleet(&mut s, &[]);
    assert!(s.troupe_connect_fleet_read());
    s.troupe_connect.model.bump_sign_in_generation();
    assert!(!s.troupe_connect_fleet_read(), "a new session has not read its fleet yet");
    done_with(tmp);
}
