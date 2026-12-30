//! What a person sees of a teammate who went in circles, and "Go on".

use client::ws::{Command, Output};
use model::crew_circles::ANOTHER_WAY;
use rune::{Runtime, TextEdit};
use serde_json::{Value, json};
use troupe_protocol::ws::{DeviceAccess, WsError, WsRequestType};

use crate::State;
use crate::composer::Host;
use crate::composer_accounts_tests::calls;
use crate::crew::failures::circle_scenes as scenes;
use crate::crew_groups_tests::{live, says, tells, update};
use crate::crew_rooms_tests::rect;
use crate::tests::{present, runtime_with, tap};

const SIZES: [(f32, f32); 2] = [(1440.0, 900.0), (390.0, 844.0)];
const CHAT: &str = "crew-mia";
const NOTICE: &str = "chat-error-crew-mia";
const GO_ON: &str = "chat-error-crew-mia-retry";
const DISMISS: &str = "chat-error-crew-mia-dismiss";
const FIVE: &str = "The same step gave the same answer 5 times.";

fn drawn(scene: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    let mut rt = runtime_with(live(scene), size);
    rt.settle_all();
    rt.frame(0.1);
    rt
}

fn sent(s: &State) -> Vec<Value> {
    let sent = s.session.sync.sent.iter().filter_map(|command| match command {
        Command::Call { kind: WsRequestType::SendPrompt, payload, .. } => Some(payload["content"].clone()),
        _ => None,
    });
    sent.collect()
}

fn hears(s: &mut State, event: Value) {
    s.acp_step(serde_json::from_value(event).expect("an event"));
    s.flush_chat();
}

fn session(s: &mut State) -> &mut model::acp::types::Session {
    s.session.chat.acp.sessions.get_mut(CHAT).expect("Mia's chat")
}

/// Mia's chat, where nothing went wrong yet.
fn quiet(s: &mut State) {
    scenes::chat_scene(s);
    let chat = session(s);
    chat.last_error = Some(None);
    chat.last_error_data = None;
}

/// Somebody writes to Mia on another device.
fn asked(s: &mut State, turn: &str) {
    let content = json!([{"type": "text", "text": format!("Look for order {turn}.")}]);
    hears(s, json!({"_onUserPrompt": [{"sessionId": CHAT, "turnId": turn, "content": content}, null]}));
}

/// The host stops that turn: the error first, and then the end of the turn.
fn stopped(s: &mut State, turn: &str, code: &str, times: Value) {
    let error = json!({"message": FIVE, "providerCode": code, "times": times});
    hears(s, json!({"_onAgentError": {"agentId": "assistant", "sessionId": CHAT, "message": FIVE, "providerCode": code, "times": times}}));
    hears(s, json!({"_onPromptComplete": [{"agentId": "assistant", "sessionId": CHAT, "turnId": turn, "stopReason": "error", "error": error}, null]}));
}

#[test]
fn it_says_that_they_stopped_and_why_and_one_press_goes_on() {
    for scene in [scenes::chat_scene as fn(&mut State), scenes::code_chat_scene] {
        for size in SIZES {
            let mut s = live(scene);
            let host = Host::Chat(CHAT.into());
            s.draft_mut(&host).edit = TextEdit::new("And the invoice");
            let mut rt = runtime_with(s, size);
            assert!(says(&rt, "Mia stopped.") && says(&rt, FIVE), "{size:?}");
            for other in ["Details", "Try again", "Retry", "Mia didn't finish.", "The last turn did not finish."] {
                assert!(!says(&rt, other), "{other} at {size:?}");
            }
            assert!(says(&rt, "Go on"));
            tap(&mut rt, GO_ON);
            assert_eq!(sent(&rt.state), [json!([{"type": "text", "text": "Go on, but try another way."}])]);
            assert!(!present(&rt, NOTICE), "an answer to it is on its way");
            assert_eq!(rt.state.draft_mut(&host).edit.text, "And the invoice");
        }
    }
}

#[test]
fn go_on_is_offered_only_where_it_can_be_sent() {
    let offered = |change: fn(&mut State)| {
        let mut s = live(scenes::chat_scene);
        change(&mut s);
        let rt = runtime_with(s, SIZES[0]);
        (says(&rt, FIVE), present(&rt, GO_ON))
    };
    assert_eq!(offered(|_| {}), (true, true));
    assert_eq!(offered(|s| session(s).active_turn = true), (true, false), "they work");
    let waits = |s: &mut State| {
        let message = json!({"id": "q1", "blocks": [{"type": "text", "text": "And the invoice"}]});
        s.session.chat.acp.prompt_queues.insert(CHAT.into(), vec![message]);
    };
    assert_eq!(offered(waits), (true, false), "a message waits");
    assert_eq!(offered(|s| s.crew.read_only = true), (true, false));
    assert_eq!(offered(|s| s.device_trust.list.current_device_access = Some(DeviceAccess::ViewOnly)), (true, false));
    assert!(!present(&drawn(scenes::chat_reads_scene, SIZES[1]), GO_ON));
}

/// Another device was faster, so it waits here until that turn is over. It goes out then as it was: the
/// host knows these words, and that nobody wrote them.
#[test]
fn what_waits_goes_out_unchanged() {
    let mut rt = drawn(scenes::chat_scene, SIZES[0]);
    tap(&mut rt, GO_ON);
    let call = calls(&rt.state, WsRequestType::SendPrompt).last().expect("the message").0;
    let busy = WsError { code: "rate_limited".into(), message: "a prompt turn is already in progress".into(), details: None };
    update(&mut rt, |s| s.apply(Output::Reply { call, result: Err(busy) }));
    assert_eq!(rt.state.session.chat.acp.prompt_queues.get(CHAT).map(Vec::len), Some(1));
    update(&mut rt, |s| {
        asked(s, "u8");
        let end = json!({"agentId": "assistant", "sessionId": CHAT, "turnId": "u8", "stopReason": "end_turn"});
        hears(s, json!({"_onPromptComplete": [end, null]}));
    });
    let go_on = json!([{"type": "text", "text": ANOTHER_WAY}]);
    assert_eq!(sent(&rt.state), [go_on.clone(), go_on]);
}

/// The host tells it as it happens. The message box stays where it is, and the notice goes once the
/// talk goes on, also when that is on another device.
#[test]
fn it_comes_with_the_turn_and_goes_when_the_talk_goes_on() {
    let field = format!("{}-field", Host::Chat(CHAT.into()).key());
    for size in SIZES {
        let mut rt = drawn(quiet, size);
        let bottom = |rt: &Runtime<State>| {
            let field = rect(rt, &field);
            field[1] + field[3]
        };
        let before = bottom(&rt);
        update(&mut rt, |s| {
            asked(s, "u7");
            stopped(s, "u7", "went_in_circles", json!(5));
        });
        assert!(says(&rt, FIVE) && present(&rt, GO_ON), "{size:?}");
        assert_eq!(bottom(&rt), before, "the message box at {size:?}");
        update(&mut rt, |s| asked(s, "u8"));
        assert!(!present(&rt, NOTICE), "the talk went on");
        update(&mut rt, |s| {
            let end = json!({"agentId": "assistant", "sessionId": CHAT, "turnId": "u8", "stopReason": "end_turn"});
            hears(s, json!({"_onPromptComplete": [end, null]}));
        });
        assert!(!present(&rt, NOTICE), "and ended well");
    }
}

#[test]
fn a_second_time_is_news_after_the_first_was_dismissed() {
    let mut rt = drawn(quiet, SIZES[0]);
    for turn in ["u7", "u8"] {
        update(&mut rt, |s| {
            asked(s, turn);
            stopped(s, turn, "went_in_circles", json!(5));
        });
        assert!(present(&rt, NOTICE), "{turn}");
        tap(&mut rt, DISMISS);
        assert!(!present(&rt, NOTICE), "{turn}");
    }
}

/// The ordinary notice stands there in two places, and Dismiss is the same press in both.
#[test]
fn the_ordinary_notice_of_it_can_be_dismissed_too() {
    let mut left = drawn(scenes::code_chat_scene, SIZES[0]);
    update(&mut left, |s| s.crew.members.retain(|m| m.id != "mia"));
    assert!(says(&left, "The last turn did not finish.") && !says(&left, "Mia stopped."), "a quick chat since she was let go");
    tap(&mut left, DISMISS);
    assert!(!present(&left, NOTICE));

    let mut changing = drawn(scenes::chat_scene, SIZES[0]);
    update(&mut changing, |s| {
        s.crew.takes_another_ai = true;
        s.go_on_with(CHAT, "acp-registry:codex-acp", true);
    });
    assert!(tells(&changing, "Mia goes on with") && !says(&changing, "Mia stopped."), "on her way to another AI");
    tap(&mut changing, DISMISS);
    assert!(!present(&changing, NOTICE));
}

#[test]
fn an_older_or_a_newer_computer_reads_as_it_can() {
    let shown = |code: &str, times: Value| {
        let mut rt = drawn(quiet, SIZES[0]);
        update(&mut rt, |s| {
            asked(s, "u7");
            stopped(s, "u7", code, times);
        });
        rt
    };
    let uncounted = shown("went_in_circles", Value::Null);
    assert!(says(&uncounted, "The same step gave the same answer again and again.") && !tells(&uncounted, "times"));
    let newer = shown("went_for_a_walk", json!(5));
    assert!(says(&newer, "Mia didn't finish.") && !says(&newer, "Mia stopped.") && !says(&newer, "Go on"));
}

/// The card says how the job stands and has its buttons, so nothing is said twice.
#[test]
fn a_jobs_turn_is_told_by_its_card() {
    let bima = |with_job: bool| {
        let mut s = live(scenes::until_scene);
        let error = json!({"agentId": "assistant", "sessionId": "crew-bima", "message": FIVE, "providerCode": "went_in_circles", "times": 5});
        hears(&mut s, json!({"_onAgentError": error}));
        if !with_job {
            s.crew_works_watched(&json!({"works": []}), false);
        }
        runtime_with(s, SIZES[0])
    };
    let rt = bima(true);
    assert!(says(&rt, "Bima is stuck") && tells(&rt, "The same step gave the same answer again and again."));
    assert!(!present(&rt, "chat-error-crew-bima"));
    assert!(present(&bima(false), "chat-error-crew-bima"));
}

#[test]
fn a_chat_that_is_only_to_read_says_it_without_a_button() {
    for size in SIZES {
        let rt = drawn(scenes::apart_scene, size);
        assert!(says(&rt, &format!("Bima stopped. {FIVE} You can only read this.")), "{size:?}");
        assert!(!says(&rt, "Go on"));
    }
}

#[test]
fn a_groups_turn_says_it_in_its_row_with_try_again() {
    for size in SIZES {
        let rt = drawn(scenes::group_scene, size);
        assert!(tells(&rt, "Mia stopped. The same step gave the same answer 10 times."), "{size:?}");
        assert!(tells(&rt, "Something went wrong while Raka was working."), "any other failure keeps its words");
        assert!(present(&rt, "crew-group-retry-t-mia"), "{size:?}");
    }
}

/// A run says who went in circles. In a group that is the teammate, and not the group.
#[test]
fn a_run_says_it_wherever_it_is_listed() {
    let (leo, raka) = ("Leo went round in circles", "Raka went round in circles");
    let sizes = [(1440.0, 1700.0), (390.0, 2400.0)];
    for (scene, both) in [
        (scenes::schedule_scene as fn(&mut State), true),
        (scenes::schedule_all_scene, true),
        (scenes::activity_scene, true),
        (scenes::panel_scene, false),
    ] {
        for size in sizes {
            let rt = drawn(scene, size);
            assert!(tells(&rt, raka) && (!both || tells(&rt, leo)), "{size:?}");
            assert!(!tells(&rt, "Shop team went"), "{size:?}");
        }
    }
}

/// On a phone the reason takes the lines it needs.
#[test]
fn a_long_reason_is_whole_in_all_routines_on_a_phone() {
    for size in [(390.0, 2400.0), (320.0, 2800.0)] {
        let rt = drawn(scenes::schedule_long_scene, size);
        for who in ["Leo", "Raka"] {
            assert!(tells(&rt, &format!("{who} couldn't go on after an account change")), "{who} at {size:?}");
        }
        let all = rt.elements();
        let lines: Vec<_> = all.iter().filter(|e| e.key.as_deref().is_some_and(|key| key.starts_with("crew-routine-line-"))).collect();
        let cut: Vec<_> = lines.iter().filter(|line| line.text_cut).map(|line| (line.key.as_deref(), line.rect)).collect();
        assert!(!lines.is_empty() && cut.is_empty(), "{cut:?} at {size:?}");
    }
}
