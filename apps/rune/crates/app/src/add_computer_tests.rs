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
use crate::settings_troupe_connect_tests::{fleet_reply, sample_session};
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

/// The account answers the last fleet read sent.
fn reply_last_fleet(rt: &mut Runtime<State>, result: Result<serde_json::Value, ConnectApiError>) {
    let ask = rt
        .state
        .troupe_connect
        .sent_control
        .iter()
        .rev()
        .find(|sent| matches!(sent.ask, ConnectControlAsk::Fleet { .. }))
        .map(|sent| sent.ask.clone())
        .expect("a fleet read");
    rt.update_if(move |s, _| {
        s.troupe_connect_control_replied(ask.clone(), result.clone());
        true
    });
    rt.frame(0.016);
}

fn read_failed(rt: &mut Runtime<State>) {
    let down = ConnectApiError { status: 503, code: Some("UNAVAILABLE".into()), message: "Connect is down.".into(), details: None };
    reply_last_fleet(rt, Err(down));
}

fn focused(rt: &mut Runtime<State>) -> Option<String> {
    let mut out = None;
    rt.update(|_, tx| out = tx.focused().map(str::to_owned));
    out
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    rt.frame(0.016);
    rt.frame(0.032);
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
fn a_letter_refused_in_the_middle_of_the_code_leaves_the_caret_there() {
    let mut rt = steps(true, Tab::Server, vec![request()]);
    type_into(&mut rt, "add-computer-code", "12345");
    rt.state.add_computer.code.set_caret(1);
    for typed in ["x", "9"] {
        rt.key(KeyEvent { key: Key::Text(typed.into()), mods: Mods::default() });
        rt.frame(0.016);
        tick(&mut rt);
    }
    assert_eq!(rt.state.add_computer.code.text, "192345");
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
    reply_last_fleet(&mut rt, Ok(fleet_reply(&[])));
    tick(&mut rt);
    assert!(shows(&rt, "Approval code does not match."));
    assert!(approvals(&rt).is_empty());
}

/// An approval that lands while a code waits is not the read the code waits for: it only makes
/// older reads stale. The code waits for the read sent after it.
#[test]
fn an_approval_landing_meanwhile_is_not_the_read_a_waiting_code_needs() {
    let mut rt = steps(true, Tab::Server, vec![request()]);
    type_into(&mut rt, "add-computer-code", "482913");
    tap(&mut rt, "add-computer-approve");
    assert_eq!(approvals(&rt).len(), 1, "the approval for 482913 is out");
    rt.update_if(|s, _| {
        s.add_computer_hide();
        s.add_computer_show(Tab::Server);
        true
    });
    rt.frame(0.016);
    type_into(&mut rt, "add-computer-code", "111111");
    tap(&mut rt, "add-computer-approve");
    assert_eq!(fleet_reads(&rt), 1);

    answer(&mut rt, Ok(json!({})));
    tick(&mut rt);
    assert!(!shows(&rt, "Approval code does not match."), "no read has landed yet");
    assert!(rt.state.add_computer_busy(), "still waiting for the read");

    reply_last_fleet(&mut rt, Ok(fleet_reply(&[])));
    tick(&mut rt);
    assert!(shows(&rt, "Approval code does not match."));
}

/// A read that fails is not a mismatch: it says why, and the code stays to try again.
#[test]
fn a_failed_account_read_says_so_not_does_not_match_and_the_code_stays() {
    let mut rt = steps(true, Tab::Server, vec![]);
    type_into(&mut rt, "add-computer-code", "482913");
    tap(&mut rt, "add-computer-approve");
    read_failed(&mut rt);
    tick(&mut rt);
    let error = rt.state.troupe_connect.model.error.clone().expect("the read error");
    let line = format!("Could not refresh your computers: {error}");
    assert!(shows(&rt, &line), "{line}");
    assert!(!shows(&rt, "Approval code does not match."));
    assert_eq!(rt.state.add_computer.code.text, "482913");
    assert!(!rt.state.add_computer_busy(), "Approve works again");

    // The next watch read succeeds: the error goes.
    rt.state.now += WATCH_SECS;
    tick(&mut rt);
    reply_last_fleet(&mut rt, Ok(fleet_reply(&[])));
    tick(&mut rt);
    assert!(!present(&rt, "add-computer-server-error"));
}

/// Signed out there is nothing to watch: no deadline keeps the app waking. Signing in starts
/// the watch one interval out.
#[test]
fn signed_out_the_steps_ask_for_no_wake_until_sign_in_starts_the_watch() {
    let mut rt = steps(false, Tab::Screen, vec![]);
    let now = rt.state.now;
    let (_, next) = rt.state.add_computer_tick(now + 60.0);
    assert_eq!(next, None, "nothing to watch signed out");
    rt.state.troupe_connect.model.session = Some(sample_session());
    let (_, next) = rt.state.add_computer_tick(now + 61.0);
    assert_eq!(next, Some(now + 61.0 + WATCH_SECS));
    assert_eq!(fleet_reads(&rt), 0, "the first read waits one interval");
}

/// Arrows pick the next tab and focus it, and Tab visits only the chosen one (React's roving
/// tabIndex).
#[test]
fn arrows_pick_the_next_tab_and_focus_it_and_tab_visits_only_the_chosen_one() {
    let mut rt = steps(true, Tab::Screen, vec![]);
    press(&mut rt, Key::Tab);
    assert_eq!(focused(&mut rt).as_deref(), Some("add-computer-tab-screen"));
    press(&mut rt, Key::Right);
    assert_eq!(focused(&mut rt).as_deref(), Some("add-computer-tab-server"));
    assert_eq!(rt.state.add_computer.tab, Tab::Server);
    assert!(present(&rt, "add-computer-panel-server"));
    press(&mut rt, Key::Right);
    assert_eq!(focused(&mut rt).as_deref(), Some("add-computer-tab-link"));
    press(&mut rt, Key::Home);
    assert_eq!(focused(&mut rt).as_deref(), Some("add-computer-tab-screen"));
    press(&mut rt, Key::End);
    assert_eq!(rt.state.add_computer.tab, Tab::Link);
    // Tab leaves the tabs for the link field: the other two tabs are not Tab stops.
    press(&mut rt, Key::Tab);
    assert!(!focused(&mut rt).is_some_and(|key| key.starts_with("add-computer-tab-")), "{:?}", focused(&mut rt));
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
