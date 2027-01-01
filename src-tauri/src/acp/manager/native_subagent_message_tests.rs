//! Whose work a native sub-agent does after the member's chat or another
//! sub-agent wrote to it, as the adapters of Claude and Codex tell the host.

use parking_lot::Mutex;
use serde_json::{json, Value};

use super::native_subagent_work_tests::{
    run_of, tells, work_of, Member, ALONE, CHAT, CHILD, NESTED, RUN,
};
use super::native_subagents::{route_session_update, SessionRoute};
use super::DriverState;
use crate::acp::work_turn::WorkTurn;
use crate::crew::rooms::{asks_first, at_work_in, began_alone};

const SIBLING: &str = "sess-sibling";

fn update(driver: &Mutex<DriverState>, session: &str, update: Value) -> SessionRoute {
    let params = json!({ "sessionId": session, "update": update });
    route_session_update(driver, &params, 1)
}

/// The `view` of a message, without a sender when the agent names none.
fn sees(driver: &Mutex<DriverState>, view: &str, from: Option<&str>, to: &str) {
    let mut message = json!({
        "sessionUpdate": "session_message",
        "messageId": "toolu_send",
        "recipientSessionId": to,
        "content": [{ "type": "text", "text": "Do this too" }],
    });
    if let Some(from) = from {
        message["senderSessionId"] = json!(from);
    }
    assert!(matches!(
        update(driver, view, message),
        SessionRoute::Claimed(_)
    ));
}

/// Both views of a message, the sender's own one first.
fn writes(driver: &Mutex<DriverState>, from: &str, to: &str) {
    sees(driver, from, Some(from), to);
    sees(driver, to, Some(from), to);
}

/// A chat with a sub-agent that has one of its own, both in the turn `began`.
fn both_run(member: &Member, began: &str) -> Mutex<DriverState> {
    member.begins(began);
    let driver = Mutex::new(DriverState::new());
    tells(&driver, CHAT, CHILD, Some("running"));
    tells(&driver, CHILD, NESTED, Some("running"));
    driver
}

/// The chat writes to one that still runs, so the agent reports no new state.
#[tokio::test]
async fn a_sub_agent_at_work_takes_the_stricter_work_when_the_chat_writes_to_it() {
    let member = Member::new();
    let [one, two, free] = member.turns();
    for (began, of_chat, then) in [
        (free, one, one),
        ("own-1", one, one),
        (free, ALONE, ALONE),
        ("own-1", ALONE, ALONE),
        (one, ALONE, ALONE),
        (one, two, one),
        (one, free, one),
        (ALONE, one, ALONE),
        (free, "own-1", free),
    ] {
        for (to, other) in [(CHILD, NESTED), (NESTED, CHILD)] {
            let driver = both_run(&member, began);
            member.takes(of_chat);
            let said = format!("{began}, then {of_chat} for {to}");
            assert_eq!(work_of(&driver, to), began, "{said}");
            // The sender's view alone tells.
            sees(&driver, CHAT, Some(CHAT), to);
            assert_eq!(work_of(&driver, to), then, "{said}");
            sees(&driver, to, Some(CHAT), to);
            assert_eq!(work_of(&driver, to), then, "{said}");
            assert_eq!(work_of(&driver, other), began, "{said}");
            // The groups hear of it too.
            let mut at_work = at_work_in(CHAT);
            at_work.sort();
            let mut expected = vec![of_chat, then, began];
            // It may do either, and how strictly a group is may change.
            let either = [began, of_chat].into_iter();
            expected.extend(either.filter(|turn| *turn != then && !turn.starts_with("own-")));
            expected.sort_unstable();
            assert_eq!(at_work, expected, "{said}");

            // It stays that when the chat goes on.
            member.takes("own-2");
            writes(&driver, CHAT, to);
            assert_eq!(work_of(&driver, to), then, "{said}");
        }
    }
}

/// Neither started the other, and the chat does work of its own by then.
#[tokio::test]
async fn a_sub_agent_takes_the_stricter_work_of_another_that_writes_to_it() {
    let member = Member::new();
    let [one, _, free] = member.turns();
    for (began, of_sender, then) in [
        (free, one, one),
        ("own-1", ALONE, ALONE),
        (one, free, one),
        (one, ALONE, ALONE),
    ] {
        let driver = both_run(&member, began);
        member.takes(of_sender);
        tells(&driver, CHAT, SIBLING, Some("running"));
        member.takes("own-2");
        for to in [CHILD, NESTED] {
            writes(&driver, SIBLING, to);
            let said = format!("{began}, then {of_sender} for {to}");
            assert_eq!(work_of(&driver, to), then, "{said}");
        }
        assert_eq!(work_of(&driver, SIBLING), of_sender);
    }
}

/// One that was done runs again. The host guesses until it hears who had it
/// do that, whether that comes after the state, as from Claude, or before it.
#[tokio::test]
async fn a_sub_agent_that_was_done_counts_for_the_sender_it_runs_again_for() {
    let member = Member::new();
    let [one, two, free] = member.turns();
    for (began, of_sibling, of_chat, by_sibling, by_chat) in [
        (free, "own-1", one, free, one),
        ("own-1", free, one, free, one),
        ("own-1", one, ALONE, one, ALONE),
        (one, two, ALONE, two, ALONE),
        (one, free, two, one, two),
        (ALONE, free, "own-1", ALONE, ALONE),
        (free, one, "own-1", one, free),
    ] {
        for to in [CHILD, NESTED] {
            for (from, then) in [(SIBLING, by_sibling), (CHAT, by_chat)] {
                for state_first in [true, false] {
                    let driver = both_run(&member, began);
                    member.takes(of_sibling);
                    tells(&driver, CHAT, SIBLING, Some("running"));
                    member.takes(of_chat);
                    let parent = if to == CHILD { CHAT } else { CHILD };
                    tells(&driver, parent, to, Some("idle"));
                    let said = format!("{began}, {from} gives {to}, state first: {state_first}");
                    if state_first {
                        tells(&driver, parent, to, Some("running"));
                        writes(&driver, from, to);
                    } else {
                        sees(&driver, from, Some(from), to);
                        assert_eq!(work_of(&driver, to), began, "{said}");
                        tells(&driver, parent, to, Some("running"));
                        sees(&driver, to, Some(from), to);
                    }
                    assert_eq!(work_of(&driver, to), then, "{said}");
                    assert_eq!(work_of(&driver, SIBLING), of_sibling, "{said}");
                }
            }
        }
    }
}

/// Then the guess between the parent and the chat stands.
#[tokio::test]
async fn a_message_that_names_no_known_sender_changes_nothing() {
    let member = Member::new();
    let [one, _, free] = member.turns();
    let driver = both_run(&member, free);
    member.takes(one);
    for from in [None, Some("sess-unknown"), Some(NESTED)] {
        sees(&driver, NESTED, from, NESTED);
        assert_eq!(work_of(&driver, NESTED), free, "{from:?}");
    }
    tells(&driver, CHILD, NESTED, Some("idle"));
    tells(&driver, CHILD, NESTED, Some("running"));
    sees(&driver, NESTED, None, NESTED);
    assert_eq!(work_of(&driver, NESTED), one);
    assert_eq!(work_of(&driver, CHILD), free);
}

/// What a sub-agent reports to the one that started it does not say who had
/// that one run again, but it goes on with the work.
#[tokio::test]
async fn a_report_gives_no_work_and_counts_when_it_is_stricter() {
    let member = Member::new();
    let [one, _, free] = member.turns();
    let driver = both_run(&member, free);
    tells(&driver, CHAT, CHILD, Some("idle"));
    member.takes(one);
    tells(&driver, CHAT, CHILD, Some("running"));
    writes(&driver, NESTED, CHILD);
    assert_eq!(work_of(&driver, CHILD), one);

    let driver = both_run(&member, free);
    member.takes(one);
    writes(&driver, CHAT, NESTED);
    member.takes("own-1");
    // Also when the host hears of it before it hears who had it run again.
    tells(&driver, CHAT, CHILD, Some("idle"));
    tells(&driver, CHAT, CHILD, Some("running"));
    for from in [NESTED, CHAT] {
        writes(&driver, from, CHILD);
        assert_eq!(work_of(&driver, CHILD), one, "{from}");
    }
}

/// Codex may name the sender only once it can link the two views.
#[tokio::test]
async fn a_view_that_only_links_the_sender_tells_who_wrote() {
    let member = Member::new();
    let [one, _, free] = member.turns();
    let driver = both_run(&member, free);
    member.takes(one);
    let link = json!({
        "sessionUpdate": "session_message",
        "messageId": "item-1",
        "senderSessionId": CHAT,
        "senderMessageId": "item-1:to:child",
    });
    update(&driver, NESTED, link);
    assert_eq!(work_of(&driver, NESTED), one);
    assert_eq!(work_of(&driver, CHILD), free);
}

/// A call that Claude's adapter shows, which names the session `linked`.
fn call(tool: &str, status: &str, linked: Option<&str>) -> Value {
    let mut content = vec![json!({
        "type": "content", "content": { "type": "text", "text": "Queued" }
    })];
    content.extend(linked.map(|id| json!({ "type": "session", "sessionId": id })));
    json!({
        "sessionUpdate": "tool_call",
        "toolCallId": "toolu_send",
        "title": tool,
        "status": status,
        "content": content,
        "_meta": { "claudeCode": { "toolName": tool } },
    })
}

/// Claude's adapter shows the call of a message to one at work instead. It
/// links the sub-agent only when the call names it by its id.
#[tokio::test]
async fn a_shown_message_call_counts_for_whom_it_may_have_reached() {
    let member = Member::new();
    let [one, _, free] = member.turns();
    for (tool, status, linked, of_child, of_nested) in [
        ("SendMessage", "completed", Some(NESTED), free, one),
        ("SendMessage", "completed", Some(CHILD), one, free),
        ("SendMessage", "completed", None, one, one),
        // One that the host does not know may be any.
        ("SendMessage", "completed", Some("sess-dropped"), one, one),
        ("SendMessage", "failed", Some(NESTED), free, free),
        ("SendMessage", "failed", None, free, free),
        ("TaskStop", "completed", Some(NESTED), free, free),
    ] {
        let said = format!("{tool} {status} {linked:?}");
        let driver = both_run(&member, free);
        member.takes(one);
        tells(&driver, CHAT, SIBLING, Some("running"));
        for sender in [CHAT, SIBLING] {
            update(&driver, sender, call(tool, status, linked));
            assert_eq!(work_of(&driver, CHILD), of_child, "{sender}: {said}");
            assert_eq!(work_of(&driver, NESTED), of_nested, "{sender}: {said}");
        }
    }
}

/// It runs on another connection, where the chat reaches nobody.
#[tokio::test]
async fn the_sub_agent_of_a_run_keeps_its_work_when_the_run_writes_to_it() {
    let member = Member::new();
    let [one, _, free] = member.turns();
    member.takes(free);
    let driver = Mutex::new(DriverState::new());
    let run = run_of(WorkTurn::of_chat(CHAT));
    driver.lock().seed_child_route(&run, RUN);
    tells(&driver, RUN, CHILD, Some("running"));
    member.takes(one);
    writes(&driver, RUN, CHILD);
    writes(&driver, CHAT, CHILD);
    assert_eq!(work_of(&driver, CHILD), free);
    assert_eq!(work_of(&driver, RUN), free);
}

/// The host does not know the one it went to, or lost sight of one that runs.
#[tokio::test]
async fn a_message_to_one_the_host_does_not_know_counts_for_all_that_may_run() {
    let member = Member::new();
    let [one, _, free] = member.turns();
    let driver = both_run(&member, free);
    tells(&driver, CHILD, NESTED, Some("unknown"));
    tells(&driver, CHAT, SIBLING, Some("running"));
    tells(&driver, CHAT, SIBLING, Some("idle"));
    member.takes(one);
    sees(&driver, CHAT, Some(CHAT), "sess-dropped");
    assert_eq!(work_of(&driver, CHILD), one);
    assert_eq!(work_of(&driver, NESTED), one);
    assert_eq!(work_of(&driver, SIBLING), free, "it is done");
}

/// Whether a request of `session` asks, and whether it counts as begun alone.
fn judged(driver: &Mutex<DriverState>, session: &str) -> (bool, bool) {
    let beside = driver.lock().works_beside(session);
    let any = |judge: fn(&str) -> bool| beside.iter().any(|turn| judge(turn));
    (any(asks_first), any(began_alone))
}

/// The member began an idea with a sub-agent, and the user writes to it. In
/// that turn the sub-agent reports, and the chat goes on with what it did.
#[tokio::test]
async fn the_chat_asks_once_a_sub_agent_reported_work_that_asks() {
    let member = Member::new();
    let [one, _, free] = member.turns();
    let by_message = |driver: &Mutex<DriverState>| writes(driver, CHILD, CHAT);
    let by_end = |driver: &Mutex<DriverState>| tells(driver, CHAT, CHILD, Some("idle"));
    let lost = |driver: &Mutex<DriverState>| tells(driver, CHAT, CHILD, Some("unknown"));
    let by_call = |driver: &Mutex<DriverState>| {
        update(driver, CHILD, call("SendMessage", "completed", None));
    };
    let of_nested = |driver: &Mutex<DriverState>| {
        tells(driver, CHAT, CHILD, Some("idle"));
        tells(driver, CHILD, NESTED, Some("idle"));
    };
    let ways: [fn(&Mutex<DriverState>); 5] = [by_message, by_end, lost, by_call, of_nested];
    for (began, then) in [
        (ALONE, (true, true)),
        (one, (true, false)),
        (free, (false, false)),
        ("own-1", (false, false)),
    ] {
        for (how, reports) in ways.iter().enumerate() {
            let driver = both_run(&member, began);
            assert_eq!(judged(&driver, CHAT), (false, false), "{began} {how}");
            member.takes("own-2");
            assert_eq!(judged(&driver, CHAT), (false, false), "{began} {how}");
            reports(&driver);
            assert_eq!(judged(&driver, CHAT), then, "{began} {how}");
            // What it starts now may be for that too.
            tells(&driver, CHAT, SIBLING, Some("running"));
            assert_eq!(judged(&driver, SIBLING), then, "{began} {how}");
            // The agent may hear of the end only in the next turn.
            member.takes("own-3");
            assert_eq!(judged(&driver, CHAT), then, "{began} {how}");
            member.takes("own-4");
            assert_eq!(judged(&driver, CHAT), (false, false), "{began} {how}");
        }
    }
}

/// What the chat does anyway needs no second word, so nothing is left of a
/// sub-agent that did its part of the turn.
#[tokio::test]
async fn a_sub_agent_that_ends_in_its_own_turn_leaves_nothing() {
    let member = Member::new();
    let [one, _, _] = member.turns();
    for began in [ALONE, one] {
        let driver = both_run(&member, began);
        tells(&driver, CHILD, NESTED, Some("idle"));
        tells(&driver, CHAT, CHILD, Some("idle"));
        assert_eq!(judged(&driver, CHAT), (false, false), "{began}");
        member.takes("own-2");
        assert_eq!(judged(&driver, CHAT), (false, false), "{began}");
    }
}

/// It does the work of two groups that ask, and the first one stops asking.
#[tokio::test]
async fn each_work_a_sub_agent_may_do_is_judged_when_it_asks() {
    let member = Member::new();
    let [one, two, _] = member.turns();
    let driver = both_run(&member, one);
    member.takes(two);
    writes(&driver, CHAT, CHILD);
    member.begins("own-1");
    assert_eq!(work_of(&driver, CHILD), one);
    member.sets("one", "allowAll");
    assert_eq!(judged(&driver, CHILD), (true, false));
    member.sets("two", "allowAll");
    assert_eq!(judged(&driver, CHILD), (false, false));
}
