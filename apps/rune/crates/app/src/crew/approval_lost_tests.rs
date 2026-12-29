//! An answer whose link dropped is not asked for again before the host's list says how it ended.

use client::ws::{Command, Output};
use rune::Runtime;
use serde_json::{json, Value};
use troupe_protocol::ws::{WsError, WsRequestType};

use super::{MAYBE_ALLOWED, MAYBE_ANSWERED, MAYBE_SENT};
use crate::crew::ask_scenes::{brought, for_good};
use crate::crew_approval_guard_tests::wait;
use crate::crew_approvals_tests::{ledger, requests_frame};
use crate::sync::CLOSED;
use crate::tests::{present, runtime_with, tap};
use crate::{crew, State};

const SIZES: [(f32, f32); 2] = [(1440.0, 900.0), (390.0, 844.0)];
const LOST: &str = "crew-approval-lost-perm-mia";
const SEND: &str = "crew-approval-send-perm-mia";

fn chat(scene: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    let mut s = State::default();
    scene(&mut s);
    runtime_with(s, size)
}

/// The answers that left, by any of their three ways.
fn left(s: &State) -> Vec<u64> {
    let sent = s.session.sync.sent.iter();
    let answers = sent.filter_map(|c| match c {
        Command::Call {
            call,
            kind: WsRequestType::RespondPermission,
            ..
        } => Some(*call),
        Command::RawCall { call, kind, .. }
            if ["crew_rule_from_request", "crew_request_edit"].contains(&kind.as_str()) =>
        {
            Some(*call)
        }
        _ => None,
    });
    answers.collect()
}

/// The link drops with the last answer on it.
fn drop_link(rt: &mut Runtime<State>) {
    let call = *left(&rt.state).last().expect("an answer left");
    let error = WsError {
        code: CLOSED.into(),
        message: "socket closed".into(),
        details: None,
    };
    let result = Err(error);
    rt.update(|s, _| s.apply(Output::Reply { call, result }));
    rt.frame(0.2);
}

fn hear(rt: &mut Runtime<State>, list: Value) {
    rt.update(|s, _| s.apply(requests_frame(list)));
    rt.frame(0.2);
}

fn text(rt: &Runtime<State>, key: &str) -> String {
    let all = rt.elements();
    let found = all
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key));
    let found = found.unwrap_or_else(|| panic!("no element keyed {key}"));
    found.text.clone().unwrap_or_default()
}

fn says_try_again(rt: &Runtime<State>) -> bool {
    let toasts = rt.state.toasts.visible();
    toasts.iter().any(|t| t.title.contains("Try again"))
        || rt.elements().iter().any(|e| {
            let text = e.text.as_deref().unwrap_or_default();
            !e.exiting && text.contains("Try again")
        })
}

#[test]
fn a_lost_answer_waits_for_the_list_and_then_reads_what_it_says() {
    let ways = [
        ("crew-approval-rule-switch-perm-mia", SEND, MAYBE_ALLOWED),
        ("", SEND, MAYBE_ALLOWED),
        ("", "crew-approval-reject-perm-mia", MAYBE_ANSWERED),
    ];
    for ((first, press, says), size) in ways.into_iter().zip(SIZES.into_iter().cycle()) {
        for (in_crew, scene) in [
            (true, crew::approval_chat_scene as fn(&mut State)),
            (false, crew::code_approval_scene),
        ] {
            let mut rt = chat(scene, size);
            let list = ledger(&rt.state);
            wait(&mut rt);
            if !first.is_empty() {
                tap(&mut rt, first);
            }
            tap(&mut rt, press);
            assert_eq!(left(&rt.state).len(), 1);
            drop_link(&mut rt);
            assert_eq!(text(&rt, LOST), says);
            assert!(!says_try_again(&rt), "nobody knows that it failed");
            tap(&mut rt, SEND);
            assert_eq!(left(&rt.state).len(), 1, "not before the list");

            // The host never had it.
            hear(&mut rt, list.clone());
            assert!(!present(&rt, LOST));
            wait(&mut rt);
            tap(&mut rt, press);
            assert_eq!(left(&rt.state).len(), 2);

            // It had this one.
            drop_link(&mut rt);
            assert!(present(&rt, LOST));
            let mut done = list;
            done[0]["state"] = json!("answered");
            done[0]["answer"] = json!({"optionId": "allow", "at": 1, "edited": false});
            hear(&mut rt, done);
            assert!(!present(&rt, LOST) && !present(&rt, SEND));
            // The line stands among the messages, which only Crew draws itself.
            assert!(!in_crew || present(&rt, "crew-approval-result-perm-mia"));
        }
    }
}

#[test]
fn a_lost_version_keeps_its_words_until_the_list_comes() {
    let mut rt = chat(crew::approval_edit_scene, SIZES[1]);
    let list = ledger(&rt.state);
    let words = "Halo Pak Budi, ongkir gratis ya.";
    rt.update(|s, _| {
        let edit = rune::TextEdit::new(words);
        s.crew_ui.approval.edits.insert("perm-mia".into(), edit);
    });
    wait(&mut rt);
    tap(&mut rt, "crew-approval-edit-send");
    drop_link(&mut rt);
    assert_eq!(text(&rt, LOST), MAYBE_SENT);
    assert!(!says_try_again(&rt));
    tap(&mut rt, "crew-approval-edit-send");
    tap(&mut rt, "crew-approval-edit-cancel");
    assert_eq!(left(&rt.state).len(), 1);
    hear(&mut rt, list);
    assert!(!present(&rt, LOST));
    assert_eq!(rt.state.crew_ui.approval.edits["perm-mia"].text, words);
}

#[test]
fn a_lost_answer_to_the_ais_own_prompt_is_not_asked_for_again() {
    let mut s = State::default();
    crew::approval_chat_scene(&mut s);
    let entry = for_good(ledger(&s)[0].clone());
    brought(&mut s, &entry, &json!({"to": "budi@tokorasa.example"}));
    s.apply(requests_frame(json!([entry])));
    let mut rt = runtime_with(s, SIZES[0]);
    wait(&mut rt);
    tap(&mut rt, "permission-option-always");
    drop_link(&mut rt);
    assert!(!present(&rt, "permission-perm-mia"), "it has buttons");
    assert_eq!(text(&rt, LOST), MAYBE_ALLOWED);
    assert!(!present(&rt, "crew-approval-no-answers-perm-mia"));
    assert!(!says_try_again(&rt));
    hear(&mut rt, json!([entry]));
    assert!(present(&rt, "permission-perm-mia"));
}

#[test]
fn a_replaced_link_leaves_the_answer_unsure_until_its_list() {
    let mut s = State::default();
    crew::approval_chat_scene(&mut s);
    s.crew.host = Some(s.host_switcher.active_host_id.clone());
    s.session.chat.acp.pending_permissions.clear();
    let list = ledger(&s);
    s.crew_approval_act("perm-mia", model::crew_requests::Act::Allow);
    let call = left(&s)[0];
    let error = WsError {
        code: CLOSED.into(),
        message: String::new(),
        details: None,
    };
    // `connect` begins on the new link, then ends what the old one took with it.
    s.begin();
    assert!(!s.crew_answer_out("perm-mia"));
    let result = Err(error);
    s.apply(Output::Reply { call, result });
    assert_eq!(s.crew_answer_unsure("perm-mia"), Some(MAYBE_ALLOWED));
    s.apply(requests_frame(list));
    assert!(!s.crew_answer_out("perm-mia"));
}
