use rune::Runtime;
use serde_json::json;
use troupe_protocol::ws::WsRequestType;

use super::{can_go_on, goes_on};
use crate::composer_accounts_tests::calls;
use crate::crew::{member_limit_scene, member_limit_told_scene, member_limit_wait_scene};
use crate::crew_rooms_tests::update;
use crate::tests::{present, runtime_with, tap};
use crate::State;

const SIZES: [(f32, f32); 2] = [(1440.0, 900.0), (390.0, 844.0)];
const CHAT: &str = "crew-mia";
const DOCK: &str = "limit-claude-crew-mia";
const NOTICE: &str = "chat-error-crew-mia";

fn drawn(scene: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    let mut s = State::default();
    scene(&mut s);
    s.session.sync.sent.clear();
    s.session.host = Some(crate::host::Host::quiet());
    runtime_with(s, size)
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    let holds = |text: &Option<String>| text.as_deref().is_some_and(|text| text.contains(words));
    rt.elements().iter().any(|e| !e.exiting && holds(&e.text))
}

#[test]
fn a_used_up_plan_is_told_once_with_the_ways_that_exist() {
    for size in SIZES {
        let mut rt = drawn(member_limit_scene, size);
        assert!(present(&rt, DOCK) && !present(&rt, NOTICE), "one notice");
        assert!(says(&rt, "Claude's limit is reached."));
        assert!(says(&rt, "Mia can go on "), "the time is known");
        assert!(!says(&rt, "5-hour") && !says(&rt, "Your draft"), "the words of Code stay in Code");
        assert!(present(&rt, &format!("{DOCK}-switch")), "the other account");
        tap(&mut rt, &format!("{DOCK}-pick-ai"));
        assert!(says(&rt, "Thinks with"));
    }
}

#[test]
fn without_another_account_the_teammate_goes_on_when_it_resets() {
    for size in SIZES {
        let mut rt = drawn(member_limit_wait_scene, size);
        assert!(!present(&rt, &format!("{DOCK}-switch")));
        assert!(says(&rt, "Let Mia go on then"));
        tap(&mut rt, &format!("{DOCK}-resume"));
        let sent = calls(&rt.state, WsRequestType::SetClaudeResume);
        let at = sent.last().and_then(|(_, sent)| sent["at"].as_f64()).expect("the time goes out");

        // As the host's answer leaves it.
        update(&mut rt, |s| {
            let resume = crate::limits::Resume { at, turn: None };
            s.session.composer.limits.resume.insert(CHAT.into(), resume);
        });
        assert!(says(&rt, "Mia goes on "));
        assert!(!says(&rt, "Mia can go on "), "the time stands there once");
        assert!(present(&rt, &format!("{DOCK}-cancel-resume")));
        assert!(present(&rt, &format!("{DOCK}-pick-ai")));
    }
}

#[test]
fn a_limit_without_a_time_names_none() {
    let mut s = State::default();
    member_limit_wait_scene(&mut s);
    let usage = s.session.chat.acp.session_usage.get_mut(CHAT).expect("usage");
    usage.rate_limit = Some(json!({"status": "rejected", "kind": null, "resetsAt": null}));
    let rt = runtime_with(s, SIZES[0]);
    assert!(says(&rt, "Claude's limit is reached."));
    assert!(!says(&rt, "can go on"));
    assert!(!present(&rt, &format!("{DOCK}-resume")));
}

#[test]
fn an_ai_that_says_it_in_its_error_gets_the_same_words() {
    for size in SIZES {
        let mut rt = drawn(member_limit_told_scene, size);
        assert!(present(&rt, NOTICE));
        assert!(says(&rt, "Assistant's limit is reached. Mia can go on when it is over."));
        tap(&mut rt, &format!("{NOTICE}-fix"));
        assert!(says(&rt, "Thinks with"));
    }
}

#[test]
fn a_time_in_the_error_is_told() {
    let mut s = State::default();
    member_limit_told_scene(&mut s);
    let at = (crate::ids::now_ms() + 7_200_000.0).floor();
    let mia = s.session.chat.acp.sessions.get_mut(CHAT).expect("her chat");
    mia.last_error = Some(Some("Antigravity reached its usage limit".into()));
    let data = json!({"errorKind": "quota_exhausted", "agent": "antigravity", "resetsAt": at});
    mia.last_error_data = Some(Some(data));
    let rt = runtime_with(s, SIZES[0]);
    assert!(says(&rt, &can_go_on("Mia", at)));
}

#[test]
fn a_time_that_is_over_is_not_named() {
    let now = crate::ids::now_ms();
    assert_eq!(can_go_on("Leo", now - 60_000.0), "Leo can go on now.");
    let at = now + 7_200_000.0;
    assert_eq!(can_go_on("Leo", at), format!("{}.", goes_on("Leo", at).replace("goes on", "can go on")));
}

/// The host's verdict on a failed OpenCode turn, in the words every teammate has.
#[test]
fn a_verdict_of_the_host_is_told_in_the_words_of_crew() {
    let at = (crate::ids::now_ms() + 7_200_000.0).floor();
    let drawn = |verdict: serde_json::Value| {
        let mut s = State::default();
        member_limit_told_scene(&mut s);
        let mia = s.session.chat.acp.sessions.get_mut(CHAT).expect("her chat");
        mia.last_error = Some(Some("No".into()));
        mia.last_error_data = None;
        mia.rest.insert("opencodeFailure".into(), verdict);
        runtime_with(s, SIZES[0])
    };
    let rt = drawn(json!({"kind": "limit", "name": "provider.quota", "message": "No", "resetsAt": at}));
    assert!(says(&rt, "'s limit is reached.") && says(&rt, &can_go_on("Mia", at)));
    assert!(!says(&rt, "Usage limit reached."), "the words of Code stay in Code");
    let mut rt = drawn(json!({"kind": "sign-in", "message": "No"}));
    assert!(says(&rt, "Mia's AI is not signed in.") && !says(&rt, "Sign in to continue."));
    tap(&mut rt, &format!("{NOTICE}-fix"));
    assert!(says(&rt, "Thinks with"));
    let rt = drawn(json!({"kind": "failed", "name": "provider.no-route", "message": "No"}));
    assert!(says(&rt, "The model Mia thinks with is not there any more."));
}
