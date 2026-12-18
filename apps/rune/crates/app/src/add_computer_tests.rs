//! Add a computer's steps (React `AddComputerSteps.test.tsx`): the same tabs, lines, codes and
//! errors, mounted on their own the way a sheet or page would mount them.

use model::connect::PendingHeadlessHostRequest;
use rune::{El, Env, Key, KeyEvent, Mods, Runtime, col};
use serde_json::json;

use crate::State;
use crate::add_computer::{Tab, WATCH_SECS};
use crate::add_computer_view::add_computer_steps;
use crate::device_trust_tests::shows;
use crate::settings_troupe_connect_api::{ConnectApiError, ConnectControlAsk};
use crate::settings_troupe_connect_tests::sample_session;
use crate::tests::{loaded, present, tap};

const SIGNED_OUT: &str = "Sign in during setup and your other computers appear here.";

fn steps_view(s: &State, _cx: &mut rune::Cx<State>) -> El {
    col().w_full().padding(24.0).child(add_computer_steps(s, s.tokens(), false))
}

fn request() -> PendingHeadlessHostRequest {
    PendingHeadlessHostRequest {
        request_id: "req-1".into(),
        code: "482913".into(),
        host_id: "host-vps".into(),
        display_name: "vps-jakarta".into(),
        created_at_ms: 1,
        expires_at_ms: 99_999,
    }
}

/// The steps shown on `tab`, signed in as `@gnoviawan` (or signed out), with `requests` pending.
fn steps(signed_in: bool, tab: Tab, requests: Vec<PendingHeadlessHostRequest>) -> Runtime<State> {
    let mut s = loaded();
    if signed_in {
        s.troupe_connect.model.session = Some(sample_session());
    }
    s.troupe_connect.model.pending_requests = requests;
    s.add_computer_show(tab);
    let mut rt = Runtime::new(s, steps_view, (720.0, 720.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

/// The app's poll for these steps at the state's clock.
fn tick(rt: &mut Runtime<State>) {
    rt.update_if(|s, _| {
        let now = s.now;
        s.add_computer_tick(now);
        true
    });
    rt.frame(0.016);
}

fn type_into(rt: &mut Runtime<State>, key: &str, words: &str) {
    tap(rt, key);
    rt.key(KeyEvent { key: Key::Text(words.into()), mods: Mods::default() });
    rt.frame(0.016);
    tick(rt);
}

/// The account answers the approval of `req-1`.
fn answer(rt: &mut Runtime<State>, result: Result<serde_json::Value, ConnectApiError>) {
    rt.update_if(move |s, _| {
        s.troupe_connect_control_replied(ConnectControlAsk::ApproveHostRequest { request_id: "req-1".into() }, result.clone());
        true
    });
    rt.frame(0.016);
}

fn approvals(rt: &Runtime<State>) -> Vec<(String, Option<serde_json::Value>)> {
    rt.state
        .troupe_connect
        .sent_control
        .iter()
        .filter(|sent| matches!(sent.ask, ConnectControlAsk::ApproveHostRequest { .. }))
        .map(|sent| (sent.url.clone(), sent.body.clone()))
        .collect()
}

fn fleet_reads(rt: &Runtime<State>) -> usize {
    rt.state.troupe_connect.sent_control.iter().filter(|sent| matches!(sent.ask, ConnectControlAsk::Fleet { .. })).count()
}

#[test]
fn it_opens_on_it_has_a_screen_with_three_steps_and_the_watching_line() {
    let rt = steps(true, Tab::Screen, vec![]);
    for words in ["It has a screen", "It's a server", "I have a link"] {
        assert!(shows(&rt, words), "{words}");
    }
    for words in [
        "Install Troupe on it.",
        "Download",
        "Sign in with GitHub as @gnoviawan when it asks.",
        "That's all. It appears in Your computers.",
        "Watching @gnoviawan for a new computer…",
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    assert!(present(&rt, "add-computer-panel-screen"));
    assert!(present(&rt, "add-computer-download"));
}

#[test]
fn it_reads_the_account_while_it_shows_so_a_new_computer_appears_by_itself() {
    let mut rt = steps(true, Tab::Screen, vec![]);
    tick(&mut rt);
    assert_eq!(fleet_reads(&rt), 0, "not before the first interval");
    rt.state.now += WATCH_SECS;
    tick(&mut rt);
    assert_eq!(fleet_reads(&rt), 1);
    rt.update_if(|s, _| {
        s.add_computer_hide();
        true
    });
    rt.state.now += WATCH_SECS * 2.0;
    tick(&mut rt);
    assert_eq!(fleet_reads(&rt), 1, "hidden steps stop watching");
}

#[test]
fn its_a_server_shows_the_request_command_with_copy() {
    let mut rt = steps(true, Tab::Screen, vec![]);
    tap(&mut rt, "add-computer-tab-server");
    assert!(present(&rt, "add-computer-panel-server"));
    assert!(shows(&rt, "On the server, run"));
    assert!(shows(&rt, "troupe-server connect request --for gnoviawan"));
    assert!(shows(&rt, "Type the 6-digit code it prints"));
    tap(&mut rt, "add-computer-copy");
    assert!(rt.state.add_computer.copied_until.is_some(), "Copy shows its check");
}

#[test]
fn approve_takes_the_six_digit_code_and_says_the_server_joined() {
    let mut rt = steps(true, Tab::Server, vec![request()]);
    type_into(&mut rt, "add-computer-code", "482 91");
    assert_eq!(rt.state.add_computer.code.text, "48291");
    tap(&mut rt, "add-computer-approve");
    assert!(approvals(&rt).is_empty(), "Approve waits for six digits");

    type_into(&mut rt, "add-computer-code", "34");
    assert_eq!(rt.state.add_computer.code.text, "482913");
    tap(&mut rt, "add-computer-approve");
    let sent = approvals(&rt);
    assert_eq!(sent.len(), 1);
    assert!(sent[0].0.ends_with("/v1/host-requests/req-1/approve"), "{}", sent[0].0);
    assert_eq!(sent[0].1, Some(json!({ "code": "482913" })));

    answer(&mut rt, Ok(json!({ "approved": true })));
    assert!(shows(&rt, "vps-jakarta joined your account and is online."));
    assert_eq!(rt.state.add_computer.code.text, "");
}

#[test]
fn enter_in_the_code_field_approves_too() {
    let mut rt = steps(true, Tab::Server, vec![request()]);
    type_into(&mut rt, "add-computer-code", "482913");
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    rt.frame(0.016);
    assert_eq!(approvals(&rt).len(), 1);
}

#[test]
fn a_code_no_server_asked_with_reads_the_account_again_then_says_it_does_not_match() {
    let mut rt = steps(true, Tab::Server, vec![request()]);
    type_into(&mut rt, "add-computer-code", "111111");
    tap(&mut rt, "add-computer-approve");
    assert_eq!(fleet_reads(&rt), 1, "the request may be newer than the last read");
    assert!(approvals(&rt).is_empty());

    // The read lands without a matching request.
    rt.state.troupe_connect.fleet_floor = rt.state.troupe_connect.fleet_seq;
    tick(&mut rt);
    assert!(shows(&rt, "Approval code does not match."));
    assert!(approvals(&rt).is_empty());
}

#[test]
fn a_refused_approval_shows_the_account_error_and_no_joined_line() {
    let mut rt = steps(true, Tab::Server, vec![request()]);
    type_into(&mut rt, "add-computer-code", "482913");
    tap(&mut rt, "add-computer-approve");
    answer(
        &mut rt,
        Err(ConnectApiError { status: 400, code: Some("CODE_EXPIRED".into()), message: "That code expired.".into(), details: None }),
    );
    let error = rt.state.troupe_connect.model.error.clone().expect("the account error");
    assert!(shows(&rt, &error), "{error}");
    assert!(!present(&rt, "add-computer-joined"));
}

#[test]
fn i_have_a_link_opens_a_pasted_pairing_link_the_add_host_way() {
    let mut rt = steps(true, Tab::Link, vec![]);
    assert!(shows(&rt, "Someone gave you a pairing link, or a computer runs without Troupe Connect? Paste its link."));
    assert!(shows(&rt, "The computer's owner approves this browser before it can do anything."));

    type_into(&mut rt, "add-computer-link", "ftp://nope");
    tap(&mut rt, "add-computer-connect");
    assert!(shows(&rt, "Enter a valid http:// or https:// host or pairing link."));
    assert!(rt.state.host_switcher.connect_targets.is_empty());

    rt.state.add_computer.link = rune::TextEdit::default();
    type_into(&mut rt, "add-computer-link", "https://box.example.test/");
    tap(&mut rt, "add-computer-connect");
    assert_eq!(rt.state.host_switcher.connect_targets, vec!["https://box.example.test/".to_owned()]);
    assert!(!present(&rt, "add-computer-link-error"));
    assert_eq!(rt.state.add_computer.link.text, "");
}

#[test]
fn signed_out_the_account_tabs_ask_to_sign_in_and_the_link_tab_still_works() {
    let mut rt = steps(false, Tab::Screen, vec![]);
    assert!(shows(&rt, SIGNED_OUT));
    tap(&mut rt, "add-computer-tab-server");
    assert!(shows(&rt, SIGNED_OUT));
    tap(&mut rt, "add-computer-tab-link");
    assert!(present(&rt, "add-computer-connect"));
}
