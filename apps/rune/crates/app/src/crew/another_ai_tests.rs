//! One press on another AI, and every way it can end: in the same talk, with nothing sent twice and
//! nothing lost.

use client::ws::Output;
use model::acp::Event;
use model::acp::types::SessionStatus;
use model::acp::window::{HISTORY_TAIL_MESSAGES, MAX_LIVE_WINDOW_MESSAGES};
use rune::{Runtime, TextEdit};
use serde_json::{Value, json};
use troupe_protocol::ws::{DeviceAccess, WsError, WsRequestType, WsWatchName};

use crate::State;
use crate::chat_follows_tests::hear;
use crate::chat_restore_tests::{read_of, reads, row as message};
use crate::composer::Host;
use crate::composer_accounts_tests::{calls, settle};
use crate::crew::{self, new_chat, others_set_up, with_new_chat};
use crate::crew_groups_tests::{disabled, says, tells, update};
use crate::history_relink_tests::owner_call;
use crate::sync::CLOSED;
use crate::tests::{present, runtime_with, tap, tap_settled};

const SIZES: [(f32, f32); 2] = [(1440.0, 900.0), (390.0, 844.0)];
const FROM: &str = "crew-mia";
const TO: &str = "crew-mia-2";
const AGENT: &str = "acp-registry:codex-acp";
const PICK: &str = "limit-claude-crew-mia-pick-ai";
const DOCK: &str = "limit-claude-crew-mia";
const OPEN: WsRequestType = WsRequestType::CrewMemberOpenChat;
const ASKED: &str = "Find Bu Sinta's order and write her a reply.";

/// Mia's chat with Claude used up, on a computer with two more AIs.
fn used_up() -> State {
    let mut s = State::default();
    crew::member_limit_wait_scene(&mut s);
    others_set_up(&mut s);
    s.session.sync.sent.clear();
    s.session.host = Some(crate::host::Host::quiet());
    s
}

fn drawn(size: (f32, f32)) -> Runtime<State> {
    runtime_with(used_up(), size)
}

/// The key of an AI's row in the open list. `nth` is its place there.
fn row(size: (f32, f32), nth: usize, id: &str) -> String {
    if size.0 < 500.0 { format!("crew-other-ai-{id}") } else { format!("crew-other-ai-item{nth}") }
}

fn pick(rt: &mut Runtime<State>, size: (f32, f32)) {
    tap_settled(rt, PICK);
    tap_settled(rt, &row(size, 0, AGENT));
}

fn answer(rt: &mut Runtime<State>, result: Result<Value, &str>) {
    let call = calls(&rt.state, OPEN).last().expect("a request on the wire").0;
    let result = result.map(Some).map_err(|code| WsError { code: code.into(), message: "raw words".into(), details: None });
    update(rt, |s| s.apply(Output::Reply { call, result }));
    settle(rt);
}

fn went(changed: bool) -> Result<Value, &'static str> {
    Ok(json!({"memberId": "mia", "chatId": TO, "changed": changed}))
}

fn watch(rt: &mut Runtime<State>) {
    let delta = with_new_chat(&rt.state, TO, AGENT);
    update(rt, |s| s.apply(Output::WatchDelta { watch: WsWatchName::Crew, scope: String::new(), delta }));
    settle(rt);
}

fn on_screen(rt: &Runtime<State>) -> Option<String> {
    rt.state.crew_chat_session()
}

/// What went out as a message, with the chat it went to.
fn sent(rt: &Runtime<State>) -> Vec<(String, String)> {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let sends = calls(&rt.state, WsRequestType::SendPrompt);
    sends.iter().map(|(_, sent)| (text(&sent["sessionId"]), text(&sent["content"][0]["text"]))).collect()
}

fn type_in(rt: &mut Runtime<State>, chat: &str, words: &str) {
    update(rt, |s| s.draft_mut(&Host::Chat(chat.into())).edit = TextEdit::new(words));
}

fn typed(rt: &Runtime<State>, chat: &str) -> String {
    rt.state.draft(&Host::Chat(chat.into())).map(|draft| draft.edit.text.clone()).unwrap_or_default()
}

#[test]
fn one_press_goes_on_in_the_same_talk_and_sends_the_message_once() {
    for size in SIZES {
        let mut rt = drawn(size);
        type_in(&mut rt, FROM, "And thank her.");
        pick(&mut rt, size);
        let asked = calls(&rt.state, OPEN);
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].1, json!({"memberId": "mia", "goOn": {"agentId": AGENT, "insteadOf": FROM}}));
        assert_eq!(on_screen(&rt).as_deref(), Some(FROM), "nothing moves before the computer has it");
        assert!(sent(&rt).is_empty());

        update(&mut rt, |s| new_chat(s, TO, AGENT));
        watch(&mut rt);
        assert_eq!(on_screen(&rt).as_deref(), Some(FROM), "the answer says whose press it was");
        answer(&mut rt, went(true));
        assert_eq!(on_screen(&rt).as_deref(), Some(TO));
        assert!(tells(&rt, "Two things: Kopi Senja wants 20 kg"), "what was said stays");
        assert!(says(&rt, "Mia goes on with ChatGPT"));
        assert_eq!(sent(&rt), [(TO.to_owned(), ASKED.to_owned())]);
        assert_eq!((typed(&rt, TO).as_str(), typed(&rt, FROM).as_str()), ("And thank her.", ""));
        assert!(says(&rt, "Mia thinks with ChatGPT now, in every chat."));
        watch(&mut rt);
        assert_eq!(sent(&rt).len(), 1, "later news sends nothing");
    }
}

#[test]
fn until_the_new_chat_is_read_the_old_one_stays_and_takes_no_message() {
    let mut rt = drawn(SIZES[0]);
    pick(&mut rt, SIZES[0]);
    assert!(says(&rt, "Mia goes on with ChatGPT in a moment…"));
    answer(&mut rt, went(true));
    assert_eq!(on_screen(&rt).as_deref(), Some(FROM));
    assert!(rt.state.goes_on_elsewhere(FROM) && !rt.state.only_reads(FROM), "the box and the draft are still there");
    assert!(present(&rt, &format!("{DOCK}-switching")) && sent(&rt).is_empty());
}

/// The computer stops the old chat with the change, and its answer can come a moment later.
#[test]
fn the_old_chat_closes_and_neither_the_talk_nor_the_message_goes_with_it() {
    for size in SIZES {
        let mut rt = drawn(size);
        pick(&mut rt, size);
        update(&mut rt, |s| s.session.chat.acp.sessions.get_mut(FROM).expect("the old chat").status = SessionStatus::Closed);
        settle(&mut rt);
        assert_eq!(on_screen(&rt).as_deref(), Some(FROM));
        assert!(present(&rt, &format!("{DOCK}-switching")) && !tells(&rt, "was closed"));
        update(&mut rt, |s| {
            new_chat(s, TO, AGENT);
            s.session.chat.acp.messages.remove(FROM);
        });
        answer(&mut rt, went(true));
        assert_eq!(on_screen(&rt).as_deref(), Some(TO));
        assert_eq!(sent(&rt), [(TO.to_owned(), ASKED.to_owned())]);
    }
}

#[test]
fn what_still_ran_is_said_to_be_stopped_and_only_then() {
    for ran in [true, false] {
        let mut rt = drawn(SIZES[0]);
        pick(&mut rt, SIZES[0]);
        update(&mut rt, |s| new_chat(s, TO, AGENT));
        answer(&mut rt, Ok(json!({"memberId": "mia", "chatId": TO, "changed": true, "stopped": ran})));
        assert!(says(&rt, "Mia thinks with ChatGPT now, in every chat."));
        assert_eq!(tells(&rt, "What Mia still had running in the background was stopped."), ran);
    }
}

/// Claude holds the turn open at its limit, and `words` wait behind it.
fn held_with(rt: &mut Runtime<State>, words: &str) {
    update(rt, |s| {
        s.session.chat.acp.sessions.get_mut(FROM).expect("a chat").active_turn = true;
        s.acp_step(Event::SendPrompt(FROM.into(), words.into()));
    });
    settle(rt);
    assert!(sent(rt).is_empty(), "it waits");
}

/// The turn that runs in `chat` ends.
fn ends(rt: &mut Runtime<State>, chat: &str, reason: &str) {
    let over = json!({"_onPromptComplete": [{"agentId": "other", "sessionId": chat, "stopReason": reason}, null]});
    update(rt, |s| s.acp_step(serde_json::from_value(over).expect("an event")));
    settle(rt);
}

#[test]
fn what_waits_goes_to_the_new_chat_behind_the_message_that_failed() {
    let mut rt = drawn(SIZES[0]);
    held_with(&mut rt, "And ask her for the date.");
    pick(&mut rt, SIZES[0]);
    // The computer ends the held turn before the new chat can be read here.
    ends(&mut rt, FROM, "cancelled");
    assert!(sent(&rt).is_empty(), "the old chat takes nothing any more");
    update(&mut rt, |s| new_chat(s, TO, AGENT));
    answer(&mut rt, went(true));
    assert_eq!(sent(&rt), [(TO.to_owned(), ASKED.to_owned())]);
    ends(&mut rt, TO, "end_turn");
    let both = [ASKED, "And ask her for the date."].map(|words| (TO.to_owned(), words.to_owned()));
    assert_eq!(sent(&rt), both);
}

/// The computer begins the next round of a job with the new AI. The first message of the job would
/// have the same done twice.
#[test]
fn the_first_message_of_a_job_is_not_sent_beside_its_next_round() {
    for (turn, goes_out) in [("first", false), ("another", true)] {
        let mut rt = drawn(SIZES[0]);
        let job = json!({
            "id": "w1", "rev": 2, "memberId": "mia", "chatId": FROM, "turnId": "first", "goal": "Bu Sinta's order",
            "parts": [{"text": "Find it", "done": false}], "state": "halted", "why": "ai_limit", "rounds": 0, "roundsMax": 10,
            "roundTurns": [], "workedMs": 0, "answers": ["go_on", "stop"], "createdAt": 1,
        });
        update(&mut rt, |s| {
            let said = s.session.chat.acp.messages.get_mut(FROM).expect("a talk");
            said.last_mut().expect("the message").id = format!("turn:{turn}");
            s.crew_works_watched(&json!({"works": [job]}), false);
        });
        pick(&mut rt, SIZES[0]);
        update(&mut rt, |s| new_chat(s, TO, AGENT));
        answer(&mut rt, went(true));
        assert_eq!(on_screen(&rt).as_deref(), Some(TO));
        assert_eq!(!sent(&rt).is_empty(), goes_out, "{turn}");
    }
}

#[test]
fn what_waits_goes_on_in_the_old_chat_when_nothing_changed() {
    let mut rt = drawn(SIZES[0]);
    held_with(&mut rt, "And ask her for the date.");
    pick(&mut rt, SIZES[0]);
    answer(&mut rt, Err("CREW_CHAT_FAILED"));
    assert!(sent(&rt).is_empty(), "the turn still runs");
    ends(&mut rt, FROM, "end_turn");
    assert_eq!(sent(&rt), [(FROM.to_owned(), "And ask her for the date.".to_owned())]);
}

#[test]
fn a_second_press_asks_nothing_more() {
    let mut rt = drawn(SIZES[0]);
    pick(&mut rt, SIZES[0]);
    update(&mut rt, |s| s.go_on_with(FROM, AGENT, true));
    assert_eq!(calls(&rt.state, OPEN).len(), 1);
}

#[test]
fn the_press_that_came_second_sends_nothing() {
    let mut rt = drawn(SIZES[0]);
    pick(&mut rt, SIZES[0]);
    update(&mut rt, |s| new_chat(s, TO, AGENT));
    answer(&mut rt, went(false));
    assert_eq!(on_screen(&rt).as_deref(), Some(TO));
    assert!(sent(&rt).is_empty(), "the other device sent it");
    assert!(!says(&rt, "Mia thinks with ChatGPT now, in every chat."));
}

#[test]
fn an_ai_that_does_not_start_changes_nothing_and_says_why() {
    for size in SIZES {
        for (code, why) in [
            ("CREW_CHAT_FAILED", "ChatGPT did not start. Try again, or pick another one."),
            ("CREW_MEMBER_BUSY", "Mia is still at work here. Press Stop or wait, then pick ChatGPT again."),
            ("APPROVE_NOT_ALLOWED", "With ChatGPT, Mia would ask you less. Pick it on a device that can approve."),
        ] {
            let mut rt = drawn(size);
            type_in(&mut rt, FROM, "And thank her.");
            pick(&mut rt, size);
            answer(&mut rt, Err(code));
            assert!(tells(&rt, why) && !tells(&rt, "raw words"), "{code}");
            assert_eq!(on_screen(&rt).as_deref(), Some(FROM));
            assert_eq!(typed(&rt, FROM), "And thank her.");
            assert!(present(&rt, PICK) && sent(&rt).is_empty(), "the same button tries again");
        }
    }
}

#[test]
fn a_computer_that_did_not_understand_is_told_from_one_that_changed() {
    let mut rt = drawn(SIZES[0]);
    pick(&mut rt, SIZES[0]);
    // It opens the chat there is, as it always did.
    answer(&mut rt, Ok(json!({"memberId": "mia", "chatId": FROM})));
    assert!(tells(&rt, "Your computer has an older Troupe. Update it to let Mia go on with another AI here."));
    assert!(present(&rt, PICK) && sent(&rt).is_empty());
    assert!(!says(&rt, "Mia thinks with ChatGPT now, in every chat."));
}

#[test]
fn a_computer_that_says_it_cannot_leads_to_brain() {
    let mut rt = drawn(SIZES[0]);
    update(&mut rt, |s| s.crew.takes.another_ai = false);
    tap_settled(&mut rt, PICK);
    // Her page asks for the chat she has, as it always does.
    let changes = calls(&rt.state, OPEN).iter().any(|(_, asked)| asked.get("goOn").is_some());
    assert!(says(&rt, "Thinks with") && !changes);
}

#[test]
fn a_lost_answer_is_read_from_the_crew() {
    let mut rt = drawn(SIZES[0]);
    pick(&mut rt, SIZES[0]);
    answer(&mut rt, Err(CLOSED));
    assert!(tells(&rt, "Your computer did not answer."));
    update(&mut rt, |s| new_chat(s, TO, AGENT));
    watch(&mut rt);
    assert_eq!(on_screen(&rt).as_deref(), Some(TO));
    assert_eq!(sent(&rt), [(TO.to_owned(), ASKED.to_owned())]);
}

/// The first press did it, and its answer is lost: the second one hears that nothing was left to do.
#[test]
fn pressing_again_after_a_lost_answer_sends_the_message_once() {
    for again_with in [AGENT, "assistant"] {
        let mut rt = drawn(SIZES[0]);
        pick(&mut rt, SIZES[0]);
        answer(&mut rt, Err(CLOSED));
        update(&mut rt, |s| s.go_on_with(FROM, again_with, true));
        assert_eq!(calls(&rt.state, OPEN).len(), 2);
        update(&mut rt, |s| new_chat(s, TO, AGENT));
        answer(&mut rt, went(false));
        assert_eq!(on_screen(&rt).as_deref(), Some(TO));
        assert_eq!(sent(&rt), [(TO.to_owned(), ASKED.to_owned())]);
        assert!(says(&rt, "Mia thinks with ChatGPT now, in every chat."), "the AI that it is");
        watch(&mut rt);
        assert_eq!(sent(&rt).len(), 1);
    }
}

#[test]
fn a_change_that_never_comes_lets_what_waits_go_on() {
    let mut rt = drawn(SIZES[0]);
    held_with(&mut rt, "And ask her for the date.");
    pick(&mut rt, SIZES[0]);
    answer(&mut rt, Err(CLOSED));
    let same = json!({"members": rt.state.crew.members, "takesAnotherAi": true});
    update(&mut rt, |s| s.apply(Output::WatchDelta { watch: WsWatchName::Crew, scope: String::new(), delta: same }));
    ends(&mut rt, FROM, "end_turn");
    assert!(sent(&rt).is_empty(), "the computer may still be at it");
    update(&mut rt, |s| {
        s.now += 121.0;
        s.crew_other_ai_tick();
    });
    settle(&mut rt);
    assert_eq!(sent(&rt), [(FROM.to_owned(), "And ask her for the date.".to_owned())]);
}

#[test]
fn a_change_on_another_device_takes_the_draft_along_and_sends_nothing() {
    let mut rt = drawn(SIZES[0]);
    type_in(&mut rt, FROM, "And thank her.");
    update(&mut rt, |s| new_chat(s, TO, AGENT));
    watch(&mut rt);
    assert_eq!(on_screen(&rt).as_deref(), Some(TO));
    assert_eq!((typed(&rt, TO).as_str(), typed(&rt, FROM).as_str()), ("And thank her.", ""));
    assert!(sent(&rt).is_empty());
}

/// The talk has what was said before in front of it, so a way to the same words says that something
/// is missing. It is there only for what this page has not.
#[test]
fn the_earlier_chat_can_be_read_where_this_talk_does_not_have_it() {
    const EARLIER: &str = "crew-apart-earlier";
    for size in SIZES {
        let mut s = State::default();
        crew::member_went_over_scene(&mut s);
        let mut rt = runtime_with(s, size);
        assert!(says(&rt, "Mia goes on with ChatGPT") && tells(&rt, "Two things: Kopi Senja wants 20 kg"));
        assert!(!present(&rt, EARLIER), "{size:?}");

        // A computer that could not read the old chat gives the new one alone.
        update(&mut rt, |s| {
            s.session.chat.acp.messages.get_mut(TO).expect("the new chat").retain(|message| !message.id.starts_with("switch-splice:"));
        });
        assert!(!tells(&rt, "Two things: Kopi Senja wants 20 kg"));
        tap_settled(&mut rt, EARLIER);
        assert!(rt.state.only_reads(FROM) && tells(&rt, "Two things: Kopi Senja wants 20 kg"));
        assert!(!says(&rt, "Mia goes on with ChatGPT"), "that came after it");
    }
}

#[test]
fn a_chat_from_before_the_ones_in_the_talk_can_still_be_read() {
    let mut s = State::default();
    crew::member_went_over_scene(&mut s);
    let mut crew = with_new_chat(&s, TO, AGENT);
    let mia = crew["members"].as_array_mut().expect("the crew").iter_mut().find(|m| m["id"] == "mia").expect("Mia");
    let personal = |chat: &str, ended: bool| json!({"chatId": chat, "place": {"kind": "personal"}, "ended": ended});
    mia["chats"] = json!([personal("crew-mia-0", true), personal(FROM, true), personal(TO, false)]);
    s.crew.apply_watch(crew).expect("the crew");
    s.session.host = Some(crate::host::Host::quiet());
    let mut rt = runtime_with(s, SIZES[1]);
    tap_settled(&mut rt, "crew-apart-earlier");
    assert!(matches!(&rt.state.crew.crew_page, model::crew::CrewPage::Chat { session_id } if session_id == "crew-mia-0"));
}

/// Mia's talk on ChatGPT, of which only the last page is here, with nothing of the chat before.
fn last_page() -> State {
    let mut s = State::default();
    crew::member_went_over_scene(&mut s);
    s.session.host = Some(crate::host::Host::quiet());
    let held = &mut s.session.chat;
    held.loaded.remove(TO);
    held.acp.sessions.remove(TO);
    held.acp.messages.remove(TO);
    held.acp.agent_switches.remove(TO);
    s.open_for_host_turn(TO);
    let call = read_of(&s, TO).expect("its last page is read");
    let last = HISTORY_TAIL_MESSAGES as u64 + 1;
    let messages: Vec<Value> = (2..=last).map(|n| message(&format!("m{n}"), if n % 2 == 0 { "agent" } else { "user" }, n)).collect();
    let metadata = json!({"id": TO, "crew": true, "agentId": "other", "cwd": "/work", "lastSeq": last, "logEpoch": "e1", "turnActive": false});
    hear(&mut s, Output::Reply { call, result: Ok(Some(json!({"metadata": metadata, "messages": messages}))) });
    let call = owner_call(&s).expect("who runs it");
    hear(&mut s, Output::Reply { call, result: Ok(Some(json!([]))) });
    s.session.chat.loaded.insert(TO.to_owned());
    assert!(s.session.chat.acp.history_cut(TO) && !s.session.chat.acp.history_opening(TO));
    s
}

/// The person goes back, and `messages` are all there is up to where the talk begins here.
fn read_back(rt: &mut Runtime<State>, messages: &[Value]) {
    update(rt, |s| s.acp_step(Event::LoadOlderMessages(TO.into(), 50)));
    let (call, _) = reads(&rt.state, WsRequestType::GetSessionPayloadBefore).pop().expect("the page before");
    let page = json!({"metadata": {"id": TO, "agentId": "other", "lastSeq": HISTORY_TAIL_MESSAGES + 1}, "messages": messages, "exhausted": true});
    update(rt, |s| hear(s, Output::Reply { call, result: Ok(Some(page)) }));
}

/// What was said before can stand on a page that is not here yet.
#[test]
fn the_earlier_chat_is_offered_once_the_talk_is_read_up_to_its_beginning() {
    for size in SIZES {
        let mut rt = runtime_with(last_page(), size);
        assert!(!present(&rt, "crew-apart-earlier"), "{size:?}: the last page says nothing about the first");
        let first = message("m1", "user", 1);
        read_back(&mut rt, &[first.clone(), message("m2", "agent", 2)]);
        read_back(&mut rt, &[first]);
        assert!(rt.state.session.chat.acp.history_complete(TO));
        assert!(present(&rt, "crew-apart-earlier"), "{size:?}: nothing of it is in the whole talk");
    }
}

#[test]
fn a_talk_that_let_go_of_its_beginning_does_not_offer_what_stood_there() {
    let mut s = last_page();
    let before = message(&format!("switch-splice:{FROM}:u1"), "user", 1);
    let own = (0..MAX_LIVE_WINDOW_MESSAGES as u64 + 40).map(|n| message(&format!("own-{n}"), "agent", n + 2));
    let long: Vec<Value> = std::iter::once(before).chain(own).collect();
    s.session.chat.acp.messages.insert(TO.into(), serde_json::from_value(json!(long)).expect("messages"));
    s.acp_step(Event::ClearSessionBackfill(TO.into()));
    assert_eq!(s.session.chat.acp.messages[TO].len(), MAX_LIVE_WINDOW_MESSAGES);
    assert!(!present(&runtime_with(s, SIZES[0]), "crew-apart-earlier"));
}

#[test]
fn undo_gives_back_what_they_thought_with() {
    let mut rt = drawn(SIZES[0]);
    pick(&mut rt, SIZES[0]);
    update(&mut rt, |s| new_chat(s, TO, AGENT));
    watch(&mut rt);
    answer(&mut rt, went(true));
    let toast = rt.state.crew_ui.other_ai.back.first().expect("a way back").toast;
    update(&mut rt, |s| s.run_brain_undo(toast));
    let saved = calls(&rt.state, WsRequestType::CrewMemberUpsert);
    assert_eq!(saved.last().expect("a change").1["member"]["brain"], json!({"agentId": "acp-registry:claude-acp"}));
    assert!(!says(&rt, "Mia thinks with ChatGPT now, in every chat."));
    assert!(!says(&rt, "Groups use Claude again."), "it is not saved yet");
    let mut crew = with_new_chat(&rt.state, TO, AGENT);
    let members = crew["members"].as_array_mut().expect("members");
    members.iter_mut().find(|m| m["id"] == "mia").expect("Mia")["brain"] = json!({"agentId": "acp-registry:claude-acp"});
    let call = calls(&rt.state, WsRequestType::CrewMemberUpsert).last().expect("a change").0;
    update(&mut rt, |s| s.apply(Output::Reply { call, result: Ok(Some(crew)) }));
    assert!(says(&rt, "Groups use Claude again.") && says(&rt, "Mia's own chat stays with ChatGPT."));
    assert_eq!(on_screen(&rt).as_deref(), Some(TO));
}

#[test]
fn an_undo_while_something_is_saved_leaves_its_button() {
    for size in SIZES {
        let mut rt = drawn(size);
        pick(&mut rt, size);
        update(&mut rt, |s| new_chat(s, TO, AGENT));
        watch(&mut rt);
        answer(&mut rt, went(true));
        let undo = rt.state.crew_ui.other_ai.back[0].toast;
        update(&mut rt, |s| {
            s.crew.read_only = true;
            s.run_brain_undo(undo);
        });
        assert!(says(&rt, "Not changed back") && says(&rt, super::super::member_view::READ_ONLY), "{size:?}");
        update(&mut rt, |s| {
            s.crew.read_only = false;
            s.crew_ui.mutation_pending = true;
            s.run_brain_undo(undo);
        });
        assert!(says(&rt, "Not changed back") && says(&rt, "Another change is being saved.") && says(&rt, "Try again"), "{size:?}");
        assert!(calls(&rt.state, WsRequestType::CrewMemberUpsert).is_empty());
        let again = rt.state.crew_ui.other_ai.back[0].toast;
        update(&mut rt, |s| {
            s.crew_ui.mutation_pending = false;
            s.run_brain_undo(undo);
        });
        assert!(calls(&rt.state, WsRequestType::CrewMemberUpsert).is_empty(), "the first notice is over");
        update(&mut rt, |s| s.run_brain_undo(again));
        let saved = calls(&rt.state, WsRequestType::CrewMemberUpsert);
        assert_eq!(saved.last().expect("a change").1["member"]["brain"], json!({"agentId": "acp-registry:claude-acp"}));
    }
}

#[test]
fn a_reason_goes_with_the_moment_it_was_about() {
    let why = "Mia is still at work here.";
    let refused = || {
        let mut rt = drawn(SIZES[0]);
        update(&mut rt, |s| s.session.chat.acp.sessions.get_mut(FROM).expect("a chat").active_turn = true);
        pick(&mut rt, SIZES[0]);
        answer(&mut rt, Err("CREW_MEMBER_BUSY"));
        assert!(tells(&rt, why));
        rt
    };
    let mut rt = refused();
    ends(&mut rt, FROM, "cancelled");
    assert!(present(&rt, PICK) && !tells(&rt, why), "she is not at work any more");
    let mut rt = refused();
    update(&mut rt, |s| {
        let said = s.session.chat.acp.messages.get_mut(FROM).expect("a talk");
        let mut later = said.last().expect("a message").clone();
        later.id = "turn:later".into();
        said.push(later);
    });
    assert!(present(&rt, PICK) && !tells(&rt, why), "that was another message");
}

/// Brain has no message in front of the person, and one that they stopped is over.
#[test]
fn a_press_in_brain_and_one_after_a_stop_send_no_message() {
    for (in_notice, stopped) in [(false, false), (true, true), (true, false)] {
        let mut rt = drawn(SIZES[0]);
        update(&mut rt, |s| {
            let acp = &mut s.session.chat.acp;
            acp.messages.get_mut(FROM).expect("a talk").last_mut().expect("a message").id = "turn:last".into();
            let session = acp.sessions.get_mut(FROM).expect("a chat");
            session.last_error = None;
            session.active_turn = stopped;
        });
        if stopped {
            let over = json!({"_onPromptComplete": [{"agentId": "other", "sessionId": FROM, "turnId": "last", "stopReason": "cancelled"}, null]});
            update(&mut rt, |s| s.acp_step(serde_json::from_value(over).expect("an event")));
            settle(&mut rt);
        }
        update(&mut rt, |s| s.go_on_with(FROM, AGENT, in_notice));
        update(&mut rt, |s| new_chat(s, TO, AGENT));
        answer(&mut rt, went(true));
        assert_eq!(on_screen(&rt).as_deref(), Some(TO));
        assert_eq!(sent(&rt).len(), usize::from(in_notice && !stopped));
    }
}

#[test]
fn a_device_that_only_looks_has_no_button() {
    let mut s = used_up();
    s.device_trust.list.current_device_access = Some(DeviceAccess::ViewOnly);
    let rt = runtime_with(s, SIZES[0]);
    assert!(present(&rt, DOCK) && !present(&rt, PICK));
}

#[test]
fn an_ai_without_a_sign_in_leads_to_it() {
    for size in SIZES {
        let mut rt = drawn(size);
        tap_settled(&mut rt, PICK);
        assert!(says(&rt, "ChatGPT") && says(&rt, "Needs sign-in") && says(&rt, "More in Brain"));
        tap_settled(&mut rt, &row(size, 1, "acp-registry:antigravity-acp"));
        assert!(rt.state.accounts_ui.sign_in.is_some() && calls(&rt.state, OPEN).is_empty());
    }
}

#[test]
fn the_way_to_go_on_changes_once_the_time_has_passed() {
    for (at, words) in [(7200.0, "Let Mia go on then"), (-60.0, "Let Mia go on")] {
        for size in SIZES {
            let mut s = used_up();
            let resets = (crate::ids::now_ms() / 1000.0).floor() + at;
            let usage = s.session.chat.acp.session_usage.get_mut(FROM).expect("usage");
            usage.rate_limit = Some(json!({"status": "rejected", "kind": "five_hour", "resetsAt": resets}));
            let rt = runtime_with(s, size);
            assert!(says(&rt, words), "{words}");
            assert_eq!(tells(&rt, "Mia can go on now."), at < 0.0);
            assert!(present(&rt, PICK));
        }
    }
}

/// In Code the notice goes when the time is over. Here it is the way to go on.
#[test]
fn the_notice_changes_when_the_time_is_over_and_stays() {
    let mut s = used_up();
    let usage = s.session.chat.acp.session_usage.get_mut(FROM).expect("usage");
    let over = crate::ids::now_ms() / 1000.0 - 0.1;
    usage.rate_limit = Some(json!({"status": "rejected", "kind": "five_hour", "resetsAt": over}));
    assert!(s.limits_tick(s.now).0, "it is drawn again");
    assert!(s.session.chat.acp.session_usage[FROM].rate_limit.is_some());
}

#[test]
fn brain_offers_the_same_for_the_own_chat() {
    for size in SIZES {
        let mut s = State::default();
        crew::about_brain_go_on_scene(&mut s);
        s.session.sync.sent.clear();
        s.session.host = Some(crate::host::Host::quiet());
        let mut rt = runtime_with(s, size);
        assert!(tells(&rt, "Mia's own chat stays with Second assistant"));
        tap(&mut rt, "crew-brain-go-on");
        let asked = calls(&rt.state, OPEN);
        assert_eq!(asked.last().expect("a request").1, json!({"memberId": "mia", "goOn": {"agentId": "assistant", "insteadOf": FROM}}));
        assert!(disabled(&rt, "crew-brain-go-on"));
        assert!(says(&rt, "Mia goes on with Assistant in a moment…") && !tells(&rt, "own chat stays with"));
        answer(&mut rt, Err("CREW_CHAT_FAILED"));
        assert!(says(&rt, "Mia did not change here"));
        assert!(!disabled(&rt, "crew-brain-go-on"));
    }
}

/// On a phone the button stands under the words. Its lower half was cut off by the card's edge.
#[test]
fn the_button_for_the_own_chat_lies_whole_in_its_card() {
    for size in [(390.0, 844.0), (320.0, 640.0), (1440.0, 900.0)] {
        let mut s = State::default();
        crew::about_brain_go_on_scene(&mut s);
        let rt = runtime_with(s, size);
        let rect = |key: &str| rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key}")).rect;
        let words = rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.contains("own chat stays with")));
        let (words, button, row) = (words.expect("the words").rect, rect("crew-brain-go-on"), rect("crew-brain-own-chat"));
        let card = rect("crew-brain-runs-card");
        assert!(words[1] >= row[1] + 7.5 && button[1] + button[3] <= row[1] + row[3] - 7.5, "{size:?}: {words:?} {button:?} in {row:?}");
        assert!(row[1] + row[3] <= card[1] + card[3], "{size:?}: {row:?} in {card:?}");
        assert!(button[0] >= row[0] && button[0] + button[2] <= row[0] + row[2], "{size:?}: {button:?} in {row:?}");
        if size.0 < 400.0 {
            assert!(button[1] >= words[1] + words[3] + 7.5, "{size:?}: the button is under the words");
        }
    }
}
