use client::ws::{Command, Output};
use model::acp::types::SessionStatus;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::composer::Host;
use crate::chat_lifecycle::RESUME_GRACE_S;
use crate::chat_lifecycle_tests::tick;
use crate::tests::{present, tap};

/// "Resuming chat…" in the empty field, and the words beside Send.
const LINE: &str = "composer-chat-chat-1-resuming";
const HINT: &str = "composer-chat-chat-1-send-hint";
const SEND: &str = "composer-chat-chat-1-send";

fn shell() -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    let mut rt = Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

pub(crate) fn set(rt: &mut Runtime<State>, f: impl Fn(&mut State)) {
    rt.update_if(|s, _| {
        f(s);
        true
    });
    let now = rt.state.now;
    rt.frame(now + 0.1);
    rt.frame(now + 0.15);
}

/// The history reads of the type sent, by call id and chat.
pub(crate) fn reads(s: &State, kind: WsRequestType) -> Vec<(u64, String)> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind: sent, payload, .. } if *sent == kind => {
                Some((*call, payload["sessionId"].as_str().unwrap_or_default().to_owned()))
            }
            _ => None,
        })
        .collect()
}

/// The history opens sent (each reads its tail first), by call id and chat.
fn payload_reads(s: &State) -> Vec<(u64, String)> {
    reads(s, WsRequestType::GetSessionPayloadTail)
}

pub(crate) fn read_of(s: &State, session: &str) -> Option<u64> {
    payload_reads(s).into_iter().rev().find(|(_, id)| id == session).map(|(call, _)| call)
}

fn index(s: &mut State, session: &str) {
    s.session.chat.acp.session_index.push(json!({ "id": session, "agentId": "agent-1" }).as_object().cloned().expect("a row"));
}

/// Answers an open's tail read. A tail that fails or finds nothing makes the open read the
/// whole payload, which gets the same answer.
fn reply(rt: &mut Runtime<State>, call: u64, result: Result<Option<Value>, WsError>) {
    let full = reads(&rt.state, WsRequestType::GetSessionPayload).len();
    answer(rt, call, &result);
    if let Some(&(fallback, _)) = reads(&rt.state, WsRequestType::GetSessionPayload).get(full) {
        answer(rt, fallback, &result);
    }
}

fn answer(rt: &mut Runtime<State>, call: u64, result: &Result<Option<Value>, WsError>) {
    set(rt, |s| {
        s.apply(Output::Reply { call, result: result.clone() });
        s.flush_chat();
    });
}

/// `sync_chats` with its restore, which the test runtime (no live host) skips. It reads what
/// the last frame drew, so the tab changes before it need a frame first (`set` draws two).
fn restore(rt: &mut Runtime<State>) {
    set(rt, |s| {
        s.sync_chats();
        let tabs = s.open_chat_tabs();
        s.restore_shown_chats(&tabs);
    });
}

fn add_tab(s: &mut State, session: &str) {
    s.session.workspace.step(model::workspace::Event::AddAgentChatTab(session.into(), None));
}

#[test]
fn only_the_shown_chat_tab_restores_and_a_hidden_one_waits_until_it_shows() {
    let mut rt = shell();
    set(&mut rt, |s| {
        add_tab(s, "hidden");
        add_tab(s, "shown");
    });
    restore(&mut rt);
    let read: Vec<String> = payload_reads(&rt.state).into_iter().map(|(_, id)| id).collect();
    assert_eq!(read, ["shown"], "the hidden restored tab starts no agent");
    set(&mut rt, |s| {
        let leaf = model::workspace::leaves(s.session.workspace.root())[0].clone();
        let tab = leaf.tabs.iter().find(|t| matches!(t, model::workspace::Tab::AgentChat { session_id, .. } if session_id == "hidden")).cloned();
        s.session.workspace.select(&leaf.id, tab.expect("the hidden tab").id());
    });
    restore(&mut rt);
    assert!(read_of(&rt.state, "hidden").is_some(), "the tab restores once its pane shows it");
}

#[test]
fn a_chat_that_stays_on_screen_is_read_again_after_pairing_again() {
    let mut rt = shell();
    set(&mut rt, |s| {
        index(s, "c1");
        add_tab(s, "c1");
    });
    restore(&mut rt);
    let s = &mut rt.state;
    assert!(read_of(s, "c1").is_some());
    s.reset_for_host_switch();
    s.connect(crate::host::Host::quiet());
    assert_eq!(read_of(s, "c1"), None);
    // As a chat outside the panes, a member's or the quick one: the switch leaves it on screen.
    s.restore_shown_chats(&["c1".to_owned()]);
    assert!(read_of(s, "c1").is_some(), "no endless Loading chat…");
}

#[test]
fn a_failed_restore_shows_retry_which_restores_again() {
    let mut rt = shell();
    set(&mut rt, |s| {
        index(s, "c1");
        add_tab(s, "c1");
    });
    restore(&mut rt);
    assert!(present(&rt, "chat-loading-c1"));
    let call = read_of(&rt.state, "c1").expect("the restore reads the history");
    reply(&mut rt, call, Err(WsError { code: "internal".into(), message: "store down".into(), details: None }));
    assert_eq!(rt.state.session.chat.restore.error("c1"), Some("Error: store down"), "`String(err)`, as React shows it");
    assert!(!present(&rt, "chat-loading-c1"), "no endless Loading chat…");
    assert!(present(&rt, "chat-restore-failed-c1"), "Failed to restore chat. shows");
    tap(&mut rt, "chat-restore-retry-c1");
    assert_eq!(payload_reads(&rt.state).len(), 2, "Retry reads the history again");
    assert!(present(&rt, "chat-loading-c1"));
    assert_eq!(rt.state.session.chat.restore.error("c1"), None);
}

#[test]
fn a_chat_missing_from_the_history_is_unavailable_and_closes_its_tab() {
    let mut rt = shell();
    set(&mut rt, |s| {
        s.session.chats.replace(Vec::new());
        add_tab(s, "gone");
    });
    restore(&mut rt);
    let call = read_of(&rt.state, "gone").expect("the restore reads the history");
    reply(&mut rt, call, Ok(None));
    assert!(rt.state.session.chat.restore.error("gone").is_some());
    assert!(present(&rt, "chat-restore-close-gone"), "This chat is unavailable. offers Close tab");
    assert!(!present(&rt, "chat-restore-retry-gone"));
    tap(&mut rt, "chat-restore-close-gone");
    let open = model::workspace::leaves(rt.state.session.workspace.root())
        .into_iter()
        .flat_map(|leaf| leaf.tabs.iter())
        .any(|t| matches!(t, model::workspace::Tab::AgentChat { session_id, .. } if session_id == "gone"));
    assert!(!open, "Close tab closes the chat's tab");
}

#[test]
fn a_restore_still_without_its_chat_after_the_watchdog_shows_retry() {
    let mut rt = shell();
    set(&mut rt, |s| {
        s.now = 100.0;
        index(s, "slow");
        add_tab(s, "slow");
    });
    restore(&mut rt);
    let (fired, next) = rt.state.restore_tick(110.0);
    assert!(!fired);
    assert_eq!(next, Some(100.0 + crate::chat_restore::RESTORE_WATCHDOG_S));
    let fired = rt.state.restore_tick(130.0).0;
    set(&mut rt, |_| {});
    assert!(fired);
    assert_eq!(rt.state.session.chat.restore.error("slow"), Some(crate::chat_restore::TOO_LONG));
    assert!(present(&rt, "chat-restore-retry-slow"));
}

/// A loaded chat the idle reaper stopped.
pub(crate) fn stopped_chat() -> Runtime<State> {
    let mut rt = shell();
    set(&mut rt, |s| {
        // The field takes input once a host is set.
        s.session.host = Some(crate::host::Host::quiet());
        s.install_new_chat("chat-1", "agent-1");
        add_tab(s, "chat-1");
        s.session.chat.acp.sessions.get_mut("chat-1").expect("the chat").status = SessionStatus::Closed;
    });
    rt
}

fn type_into(rt: &mut Runtime<State>, text: &str) {
    let host = Host::Chat("chat-1".into());
    set(rt, |s| {
        s.draft_mut(&host).edit = rune::TextEdit::new(text).rich();
        // The field's user `changed` hook.
        s.draft_started(&host, false);
        s.composer_changed(&host);
    });
}

#[test]
fn a_cleanly_stopped_chat_keeps_its_composer_and_resumes_on_the_first_keystroke() {
    let mut rt = stopped_chat();
    assert!(rt.state.resumable_stop("chat-1"));
    assert!(!present(&rt, "chat-stopped-chat-1"), "no stopped dock over a clean stop");
    assert!(crate::chat_view::composer_shown(&rt.state, "chat-1"));
    let before = payload_reads(&rt.state).len();
    type_into(&mut rt, "h");
    assert_eq!(payload_reads(&rt.state).len(), before + 1, "the keystroke reopens the chat");
    assert!(rt.state.session.chat.acp.history_opening("chat-1"));
    wait_past_grace(&mut rt);
    assert_eq!(label(&rt, HINT).as_deref(), Some("Resuming…"), "said beside Send, which still takes the draft");
    assert!(!present(&rt, LINE), "a draft keeps the field");
    type_into(&mut rt, "hi");
    assert_eq!(payload_reads(&rt.state).len(), before + 1, "one automatic resume per stop");
}

fn label(rt: &Runtime<State>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).and_then(|e| e.label)
}

/// Polls when the reopen is seen, just before its grace ends, and as it ends.
fn wait_past_grace(rt: &mut Runtime<State>) {
    let now = rt.state.now + 0.1;
    let (_, next) = tick(rt, now);
    assert_eq!(next, Some(now + RESUME_GRACE_S), "the window wakes when the grace ends");
    tick(rt, now + RESUME_GRACE_S - 0.01);
    assert!(!present(rt, LINE) && !present(rt, HINT), "nothing shows within the grace");
    let (changed, _) = tick(rt, now + RESUME_GRACE_S);
    assert!(changed, "and it redraws");
    let settled = rt.state.now + 0.3;
    rt.frame(settled);
}

#[test]
fn a_reopen_within_the_grace_shows_nothing() {
    use crate::composer_accounts_tests::{answer, claude_chat, reopen, settle};
    let mut rt = claude_chat();
    rt.update_if(|s, _| {
        s.acp_step(model::acp::Event::CloseSession("chat-1".into()));
        true
    });
    settle(&mut rt);
    answer(&mut rt, WsRequestType::CloseSession, json!({}));
    set(&mut rt, |s| s.open_chat("chat-1"));
    let now = rt.state.now;
    tick(&mut rt, now);
    assert!(rt.state.chat_reopening("chat-1"));
    assert!(!present(&rt, LINE) && !present(&rt, HINT));
    reopen(&mut rt, "agent-2");
    assert!(!rt.state.chat_reopening("chat-1"), "the chat is back");
    tick(&mut rt, now + RESUME_GRACE_S + 1.0);
    assert!(!present(&rt, LINE) && !present(&rt, HINT), "a fast reopen never said so");
}

#[test]
fn a_prompt_sent_while_the_chat_resumes_waits_without_steer_and_says_when_it_goes() {
    let mut rt = stopped_chat();
    type_into(&mut rt, "hello");
    wait_past_grace(&mut rt);
    let send = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(SEND)).expect("Send");
    assert!(send.focusable, "Send stays usable with a draft");
    tap(&mut rt, SEND);
    assert_eq!(rt.state.session.chat.acp.prompt_queues.get("chat-1").map(Vec::len), Some(1), "it queues behind the reopen");
    assert_eq!(label(&rt, HINT).as_deref(), Some("Sends when the chat is ready"));
    assert!(present(&rt, LINE), "the empty field says the chat resumes");
    assert!(present(&rt, "composer-chat-chat-1-queue-remove-0"));
    assert!(!present(&rt, "composer-chat-chat-1-queue-steer-0"), "nothing can take it yet");
}

#[test]
fn a_reopen_that_fails_keeps_the_queued_text_on_screen_with_resume_chat() {
    let mut rt = stopped_chat();
    let host = Host::Chat("chat-1".into());
    set(&mut rt, |s| {
        s.draft_mut(&host).edit = rune::TextEdit::new("hello").rich();
        s.composer_send(&host);
    });
    wait_past_grace_sent(&mut rt);
    let call = read_of(&rt.state, "chat-1").expect("the resume reads the history");
    reply(&mut rt, call, Err(WsError { code: "internal".into(), message: "store down".into(), details: None }));
    let now = rt.state.now;
    tick(&mut rt, now);
    assert!(present(&rt, "chat-stopped-chat-1-action"), "Resume chat comes back");
    assert!(!present(&rt, LINE) && !present(&rt, HINT), "nothing says it resumes any more");
    let texts: Vec<String> = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect();
    assert!(texts.iter().any(|t| t == "hello"), "the queued text stays readable: {texts:?}");
    // Resume chat tries again with the text still queued, and a new send joins it.
    tap(&mut rt, "chat-stopped-chat-1-action");
    assert!(rt.state.chat_reopening("chat-1"));
    set(&mut rt, |s| {
        s.draft_mut(&host).edit = rune::TextEdit::new("and this").rich();
        s.composer_send(&host);
    });
    assert_eq!(rt.state.session.chat.acp.prompt_queues.get("chat-1").map(Vec::len), Some(2));
}

/// The grace of a reopen a send started.
fn wait_past_grace_sent(rt: &mut Runtime<State>) {
    let now = rt.state.now;
    tick(rt, now);
    tick(rt, now + RESUME_GRACE_S);
    assert_eq!(label(rt, HINT).as_deref(), Some("Sends when the chat is ready"));
}

#[test]
fn a_send_into_a_stopped_chat_resumes_it_and_queues_the_prompt() {
    let mut rt = stopped_chat();
    let host = Host::Chat("chat-1".into());
    set(&mut rt, |s| {
        s.draft_mut(&host).edit = rune::TextEdit::new("hello").rich();
        s.composer_send(&host);
    });
    assert!(rt.state.session.chat.acp.history_opening("chat-1"), "the send reopens the chat");
    assert_eq!(rt.state.session.chat.acp.prompt_queues.get("chat-1").map(Vec::len), Some(1), "the prompt waits for the agent");
    assert!(rt.state.draft(&host).is_none_or(|d| d.edit.text.is_empty()), "the draft went");
}

/// #3570: the prompt used to go to the dead agent, which refused it as unknown.
/// A chat whose agent crashed, with its tab open.
fn crashed_chat() -> Runtime<State> {
    let mut rt = stopped_chat();
    set(&mut rt, |s| {
        let acp = &mut s.session.chat.acp;
        acp.agent_status.insert("agent-1".into(), json!("error"));
        acp.sessions.get_mut("chat-1").expect("the chat").status = SessionStatus::Error;
        // The restore a crash itself starts is over; only the send counts.
        s.session.chat.requested.insert("chat-1".into());
    });
    rt
}

#[test]
fn a_failed_reopen_of_a_crashed_chat_keeps_the_prompt_queued_for_the_next_send() {
    let mut rt = crashed_chat();
    let host = Host::Chat("chat-1".into());
    let send = |rt: &mut Runtime<State>, text: &str| {
        set(rt, |s| {
            s.draft_mut(&host).edit = rune::TextEdit::new(text).rich();
            s.composer_send(&host);
        })
    };
    send(&mut rt, "hello");
    let call = read_of(&rt.state, "chat-1").expect("the send reads the history");
    reply(&mut rt, call, Err(WsError { code: "internal".into(), message: "store down".into(), details: None }));
    let queued = |rt: &Runtime<State>| rt.state.session.chat.acp.prompt_queues.get("chat-1").map(Vec::len);
    assert!(!rt.state.session.chat.acp.history_opening("chat-1"), "the open is over");
    assert_eq!(queued(&rt), Some(1), "the prompt does not go to the dead agent");
    let toasts: Vec<String> = rt.state.toasts.visible().iter().map(|t| t.title.clone()).collect();
    assert!(toasts.iter().any(|m| m == crate::chat_restore::CRASH_RESUME_FAILED_QUEUED), "{toasts:?}");
    send(&mut rt, "again");
    assert!(rt.state.session.chat.acp.history_opening("chat-1"), "the next send tries again");
    assert_eq!(queued(&rt), Some(2));
}

#[test]
fn steer_on_a_queued_prompt_of_a_crashed_chat_reopens_it_first() {
    steer_reopens_the_chat_and_leads_the_queue(crashed_chat());
}

#[test]
fn steer_on_a_queued_prompt_of_a_stopped_chat_reopens_it_first() {
    steer_reopens_the_chat_and_leads_the_queue(stopped_chat());
}

fn steer_reopens_the_chat_and_leads_the_queue(mut rt: Runtime<State>) {
    let host = Host::Chat("chat-1".into());
    let queued = |id: &str| json!({ "id": id, "createdAt": 1, "blocks": [{ "type": "text", "text": id }] });
    set(&mut rt, |s| {
        s.session.chat.acp.prompt_queues.insert("chat-1".into(), vec![queued("q1"), queued("q2")]);
        s.composer_queue(&host, ui::composer::view::QueueAct::Steer("q2".into()), &mut rune::Tx::default());
    });
    let acp = &rt.state.session.chat.acp;
    assert!(acp.history_opening("chat-1"), "the chat gets a new agent first");
    let ids: Vec<&str> = acp.prompt_queues["chat-1"].iter().filter_map(|q| q["id"].as_str()).collect();
    assert_eq!(ids, ["q2", "q1"], "the steered prompt waits at the head of the queue");
    assert!(!acp.suppress_queue_flush.contains_key("chat-1"), "the open can send it");
}

#[test]
fn a_send_into_a_crashed_chat_resumes_it_and_queues_the_prompt() {
    let mut rt = crashed_chat();
    let host = Host::Chat("chat-1".into());
    type_into(&mut rt, "hello");
    assert!(!rt.state.session.chat.acp.history_opening("chat-1"), "typing alone starts nothing");
    set(&mut rt, |s| s.composer_send(&host));
    assert!(rt.state.session.chat.acp.history_opening("chat-1"), "the send reopens the chat");
    assert_eq!(rt.state.session.chat.acp.prompt_queues.get("chat-1").map(Vec::len), Some(1), "the prompt waits for the agent");
}

#[test]
fn a_failed_automatic_resume_brings_back_resume_chat_and_says_the_message_is_queued() {
    let mut rt = stopped_chat();
    let host = Host::Chat("chat-1".into());
    set(&mut rt, |s| {
        s.draft_mut(&host).edit = rune::TextEdit::new("hello").rich();
        s.composer_send(&host);
    });
    let call = read_of(&rt.state, "chat-1").expect("the resume reads the history");
    reply(&mut rt, call, Err(WsError { code: "internal".into(), message: "store down".into(), details: None }));
    assert!(!rt.state.resumable_stop("chat-1"), "the failure is recorded on the chat");
    assert!(present(&rt, "chat-stopped-chat-1"), "the stopped dock and Resume chat come back");
    let toasts: Vec<String> = rt.state.toasts.visible().iter().map(|t| t.title.clone()).collect();
    assert!(toasts.iter().any(|m| m == crate::chat_restore::AUTO_RESUME_FAILED_QUEUED), "{toasts:?}");
    let reads = payload_reads(&rt.state).len();
    set(&mut rt, |s| s.draft_mut(&host).edit = rune::TextEdit::new("").rich());
    type_into(&mut rt, "again");
    assert_eq!(payload_reads(&rt.state).len(), reads, "no second automatic resume after it failed");
}

#[test]
fn opening_a_stopped_chat_resumes_it_without_a_keystroke() {
    let mut rt = stopped_chat();
    let before = payload_reads(&rt.state).len();
    set(&mut rt, |s| s.open_chat("chat-1"));
    assert_eq!(payload_reads(&rt.state).len(), before + 1, "the press reopens the chat");
    assert!(rt.state.session.chat.acp.history_opening("chat-1"));
    wait_past_grace(&mut rt);
    assert!(present(&rt, LINE), "Resuming chat… takes the placeholder's place");
    type_into(&mut rt, "h");
    assert_eq!(payload_reads(&rt.state).len(), before + 1, "a keystroke joins the open in flight");
}

#[test]
fn opening_a_live_chat_reads_no_history() {
    let mut rt = stopped_chat();
    set(&mut rt, |s| s.session.chat.acp.sessions.get_mut("chat-1").expect("the chat").status = SessionStatus::Active);
    let before = payload_reads(&rt.state).len();
    set(&mut rt, |s| s.open_chat("chat-1"));
    assert_eq!(payload_reads(&rt.state).len(), before);
}

#[test]
fn a_failed_open_of_a_stopped_chat_says_so() {
    let mut rt = stopped_chat();
    set(&mut rt, |s| s.open_chat("chat-1"));
    let call = read_of(&rt.state, "chat-1").expect("the press reads the history");
    reply(&mut rt, call, Err(WsError { code: "internal".into(), message: "store down".into(), details: None }));
    let toasts: Vec<String> = rt.state.toasts.visible().iter().map(|t| t.title.clone()).collect();
    assert!(toasts.iter().any(|m| m == crate::chat_restore::OPEN_FAILED), "{toasts:?}");
}

#[test]
fn a_seeded_draft_or_an_edit_to_a_kept_draft_does_not_resume() {
    let mut rt = stopped_chat();
    let host = Host::Chat("chat-1".into());
    let before = payload_reads(&rt.state).len();
    // A programmatic seed (Edit message, a hand-off draft) runs no user `changed` hook.
    set(&mut rt, |s| {
        s.draft_mut(&host).edit = rune::TextEdit::new("seeded").rich();
        s.composer_changed(&host);
    });
    assert_eq!(payload_reads(&rt.state).len(), before, "a seeded draft does not resume");
    type_into(&mut rt, "seeded more");
    assert_eq!(payload_reads(&rt.state).len(), before, "typing into a non-empty draft does not resume");
    set(&mut rt, |s| {
        s.draft_mut(&host).edit = rune::TextEdit::new("").rich();
    });
    set(&mut rt, |s| s.draft_started(&host, true));
    assert_eq!(payload_reads(&rt.state).len(), before + 1, "a paste into the empty draft resumes");
}

#[test]
fn close_tab_on_an_unavailable_quick_chat_leaves_the_quick_chat_view() {
    let mut rt = shell();
    set(&mut rt, |s| {
        s.session.chats.replace(Vec::new());
        s.new_chat.quick = Some(crate::new_chat::QuickView::Chat("gone".into()));
    });
    restore(&mut rt);
    let call = read_of(&rt.state, "gone").expect("the quick chat restores");
    reply(&mut rt, call, Ok(None));
    set(&mut rt, |s| s.close_unavailable_chat("gone"));
    assert_eq!(rt.state.new_chat.quick, None, "the quick chat view closes");
}

/// The host closes the agent of a chat before a turn when the teammate has other apps.
#[test]
fn a_prompt_whose_agent_was_closed_first_goes_out_once_the_chat_is_back() {
    use crate::composer_accounts_tests::{calls, claude_chat, reopen, settle};
    let mut rt = claude_chat();
    let host = Host::Chat("chat-1".into());
    rt.update_if(|s, _| {
        s.draft_mut(&host).edit = rune::TextEdit::new("hello").rich();
        s.composer_send(&host);
        true
    });
    settle(&mut rt);
    let sent = calls(&rt.state, WsRequestType::SendPrompt);
    let (_, prompt) = sent.last().expect("the prompt goes out");
    let turn = prompt["turnId"].as_str().expect("turn id").to_owned();
    let refused = WsError {
        code: "not_found".into(),
        message: "session does not belong to the supplied live agent".into(),
        details: None,
    };
    rt.update_if(|s, _| {
        let session = s.session.chat.acp.sessions.get_mut("chat-1").expect("the chat");
        session.status = SessionStatus::Closed;
        s.prompt_settled("chat-1".into(), turn.clone(), Err(refused.clone()));
        true
    });
    settle(&mut rt);
    assert!(rt.state.toasts.visible().is_empty(), "nothing failed");
    reopen(&mut rt, "agent-2");
    let again = calls(&rt.state, WsRequestType::SendPrompt);
    assert_eq!(again.len(), sent.len() + 1);
    let (_, last) = again.last().expect("the prompt again");
    assert_eq!((&last["agentId"], &last["content"]), (&json!("agent-2"), &prompt["content"]));
}

#[test]
fn a_prompt_queued_during_the_automatic_resume_goes_out_once_the_chat_is_back() {
    use crate::composer_accounts_tests::{answer, calls, claude_chat, reopen, settle};
    let mut rt = claude_chat();
    let host = Host::Chat("chat-1".into());
    // The chat stopped idle: its agent closed it.
    rt.update_if(|s, _| {
        s.acp_step(model::acp::Event::CloseSession("chat-1".into()));
        true
    });
    settle(&mut rt);
    answer(&mut rt, WsRequestType::CloseSession, json!({}));
    assert!(rt.state.resumable_stop("chat-1"), "a clean stop");
    let sent = calls(&rt.state, WsRequestType::SendPrompt).len();
    rt.update_if(|s, _| {
        s.draft_mut(&host).edit = rune::TextEdit::new("hello").rich();
        s.composer_send(&host);
        true
    });
    settle(&mut rt);
    assert_eq!(calls(&rt.state, WsRequestType::SendPrompt).len(), sent, "nothing goes to the stopped agent");
    reopen(&mut rt, "agent-2");
    let prompts = calls(&rt.state, WsRequestType::SendPrompt);
    assert_eq!(prompts.len(), sent + 1, "the queued prompt goes out once the chat is back");
    assert_eq!(prompts.last().map(|(_, p)| p["agentId"].clone()), Some(json!("agent-2")), "on the resumed agent");
    // The chat stops again: its next stop resumes automatically too.
    rt.update_if(|s, _| {
        let session = s.session.chat.acp.sessions.get_mut("chat-1").expect("the chat");
        session.status = SessionStatus::Closed;
        session.active_turn = false;
        session.open_turn_id = None;
        s.draft_mut(&host).edit = rune::TextEdit::new("").rich();
        true
    });
    settle(&mut rt);
    assert!(rt.state.resumable_stop("chat-1"), "a clean stop again");
    let reads = payload_reads(&rt.state).len();
    rt.update_if(|s, _| {
        s.draft_mut(&host).edit = rune::TextEdit::new("x").rich();
        s.draft_started(&host, false);
        true
    });
    assert_eq!(payload_reads(&rt.state).len(), reads + 1, "the second stop resumes on its first keystroke");
}

#[test]
fn a_failed_restore_offers_retry_until_the_host_chat_list_proves_the_chat_gone() {
    let mut rt = shell();
    set(&mut rt, |s| {
        add_tab(s, "early");
    });
    restore(&mut rt);
    let call = read_of(&rt.state, "early").expect("the restore reads the history");
    reply(&mut rt, call, Err(WsError { code: "internal".into(), message: "store down".into(), details: None }));
    assert!(present(&rt, "chat-restore-retry-early"), "no chat list yet: absence proves nothing, Retry");
    assert!(!present(&rt, "chat-restore-close-early"));
    // The host's list names the chat: still a failed restore, not a missing chat.
    let chat = host_row("early", false);
    set(&mut rt, |s| s.session.chats.replace(vec![chat.clone()]));
    assert!(present(&rt, "chat-restore-retry-early"));
    set(&mut rt, |s| s.session.chats.replace(Vec::new()));
    assert!(present(&rt, "chat-restore-close-early"), "a loaded list without the chat: unavailable");
}

#[test]
fn picking_from_the_add_menu_into_an_empty_draft_resumes_a_stopped_chat() {
    let mut rt = stopped_chat();
    let host = Host::Chat("chat-1".into());
    let before = payload_reads(&rt.state).len();
    rt.update_if(|s, tx| {
        s.composer_add(&host, "@", tx);
        true
    });
    assert_eq!(payload_reads(&rt.state).len(), before + 1, "@ from the add menu starts the resume");
}

fn host_row(session: &str, discovered: bool) -> model::chats::Chat {
    serde_json::from_value(json!({ "sessionId": session, "projectId": "p-a", "title": "t", "lastActivityAt": 1.0, "discovered": discovered }))
        .expect("a chat row")
}

#[test]
fn once_the_host_list_loads_it_alone_decides_whether_a_chat_exists() {
    let mut rt = shell();
    set(&mut rt, |s| {
        index(s, "deleted");
        add_tab(s, "deleted");
    });
    restore(&mut rt);
    let call = read_of(&rt.state, "deleted").expect("the restore reads the history");
    reply(&mut rt, call, Ok(None));
    assert!(present(&rt, "chat-restore-retry-deleted"), "before the list loads, the local row counts");
    set(&mut rt, |s| s.session.chats.replace(vec![host_row("other", false)]));
    assert!(present(&rt, "chat-restore-close-deleted"), "a stale local row does not outvote the host's list");
}

#[test]
fn a_stopped_discovered_chat_does_not_resume_on_its_own() {
    let mut rt = stopped_chat();
    assert!(rt.state.resumable_stop("chat-1"));
    set(&mut rt, |s| s.session.chats.replace(vec![host_row("chat-1", true)]));
    assert!(!rt.state.resumable_stop("chat-1"), "a discovered chat keeps the stopped dock");
    assert!(present(&rt, "chat-stopped-chat-1"));
}

fn close_tab(s: &mut State, session: &str) {
    let tab = model::workspace::leaves(s.session.workspace.root())
        .into_iter()
        .flat_map(|leaf| leaf.tabs.iter())
        .find(|t| matches!(t, model::workspace::Tab::AgentChat { session_id, .. } if session_id == session))
        .map(|t| t.id().to_owned())
        .expect("the chat's tab");
    s.session.workspace.close(&tab);
}

#[test]
fn a_restored_chat_that_lands_active_reopens_after_a_later_crash() {
    let mut rt = shell();
    set(&mut rt, |s| {
        index(s, "c1");
        add_tab(s, "c1");
    });
    restore(&mut rt);
    assert!(rt.state.session.chat.requested.contains("c1"), "the restore runs");
    set(&mut rt, |s| s.install_new_chat("c1", "agent-1"));
    restore(&mut rt);
    // The installed chat ends the first restore's watchdog.
    let now = rt.state.now;
    rt.state.restore_tick(now);
    assert!(!rt.state.session.chat.restore.restoring("c1"), "a healthy chat starts no restore");
    set(&mut rt, |s| s.session.chat.acp.sessions.get_mut("c1").expect("the chat").status = SessionStatus::Error);
    restore(&mut rt);
    assert!(rt.state.session.chat.restore.restoring("c1"), "the crashed chat reopens from history");
}

#[test]
fn a_closed_tab_drops_its_restore_so_the_watchdog_stays_quiet() {
    let mut rt = shell();
    set(&mut rt, |s| {
        index(s, "slow");
        add_tab(s, "slow");
    });
    rt.state.now = 100.0;
    restore(&mut rt);
    assert!(rt.state.session.chat.restore.restoring("slow"));
    set(&mut rt, |s| {
        close_tab(s, "slow");
        s.sync_chats();
    });
    let (fired, next) = rt.state.restore_tick(140.0);
    assert!(!fired, "no watchdog for a closed tab");
    assert_eq!(next, None);
    assert_eq!(rt.state.session.chat.restore.error("slow"), None);
}

#[test]
fn a_reopened_tab_drops_its_old_failure_and_restores_afresh() {
    let mut rt = shell();
    set(&mut rt, |s| {
        index(s, "c1");
        add_tab(s, "c1");
    });
    restore(&mut rt);
    let call = read_of(&rt.state, "c1").expect("the restore reads the history");
    reply(&mut rt, call, Err(WsError { code: "internal".into(), message: "store down".into(), details: None }));
    assert!(rt.state.session.chat.restore.error("c1").is_some());
    set(&mut rt, |s| {
        close_tab(s, "c1");
        s.sync_chats();
    });
    assert_eq!(rt.state.session.chat.restore.error("c1"), None, "closing the tab forgets its failure");
    set(&mut rt, |s| add_tab(s, "c1"));
    restore(&mut rt);
    assert_eq!(payload_reads(&rt.state).len(), 2, "the reopened tab restores again");
    assert!(present(&rt, "chat-loading-c1"), "Loading chat…, not the old failure");
}

#[test]
fn a_chat_tab_under_the_quick_chat_view_waits_until_it_shows() {
    let mut rt = shell();
    set(&mut rt, |s| {
        index(s, "c1");
        add_tab(s, "c1");
        s.new_chat.quick = Some(crate::new_chat::QuickView::Chat("q".into()));
    });
    restore(&mut rt);
    assert!(read_of(&rt.state, "q").is_some(), "the quick chat restores");
    assert_eq!(read_of(&rt.state, "c1"), None, "the covered tab starts no agent");
    set(&mut rt, |s| s.new_chat.quick = None);
    restore(&mut rt);
    assert!(read_of(&rt.state, "c1").is_some(), "it restores once uncovered");
}

#[test]
fn a_chat_tab_under_the_ssh_workspace_waits_until_it_shows() {
    let mut rt = shell();
    set(&mut rt, |s| {
        index(s, "c1");
        add_tab(s, "c1");
        s.first_run.config = Some(client::Config {
            base_url: "http://localhost".into(),
            token: None,
            device_id: "device".into(),
            client_instance_id: "client".into(),
            seed: 0,
            expected_host_id: None,
            host_local: Some(client::HostLocalCredential::new(|| None)),
            device: None,
        });
        s.ssh.model.workspace_open = true;
    });
    assert!(present(&rt, "ssh-workspace"), "the SSH workspace owns the main area");
    restore(&mut rt);
    assert_eq!(read_of(&rt.state, "c1"), None, "the covered tab starts no agent");
    set(&mut rt, |s| s.ssh.model.workspace_open = false);
    restore(&mut rt);
    assert!(read_of(&rt.state, "c1").is_some(), "it restores once uncovered");
}

#[test]
fn a_tab_a_project_switch_parks_keeps_its_restore_failure() {
    let mut rt = shell();
    set(&mut rt, |s| {
        index(s, "c1");
        add_tab(s, "c1");
    });
    restore(&mut rt);
    let call = read_of(&rt.state, "c1").expect("the restore reads the history");
    reply(&mut rt, call, Err(WsError { code: "internal".into(), message: "store down".into(), details: None }));
    set(&mut rt, |s| {
        // Alpha's tree parks (another project shows); its chat tab stays open there.
        let parked = s.session.workspace.store.tree.clone();
        s.session.workspace.store.parked_trees.insert("p-a".into(), parked);
        close_tab(s, "c1");
        s.session.workspace.store.active_project_id = "p-b".into();
        s.sync_chats();
    });
    assert_eq!(rt.state.session.chat.restore.error("c1"), Some("Error: store down"), "a parked tab is hidden, not closed");
}

#[test]
fn a_stopped_chat_frees_its_messages_when_its_last_tab_closes_and_reopens_from_history() {
    let mut rt = stopped_chat();
    let kept = |rt: &Runtime<State>| rt.state.session.chat.acp.messages.contains_key("chat-1");
    set(&mut rt, |s| {
        s.session.chat.acp.messages.entry("chat-1".into()).or_default();
        s.sync_chats();
        // Its project's tree parks: another project shows, and the tab stays open there.
        let parked = s.session.workspace.store.tree.clone();
        s.session.workspace.store.parked_trees.insert("p-z".into(), parked);
        close_tab(s, "chat-1");
        s.sync_chats();
    });
    assert!(kept(&rt), "a tab off screen still shows it");
    assert!(rt.state.session.chat.acp.book.chat_tabs_anywhere.contains("chat-1"));
    set(&mut rt, |s| {
        s.session.workspace.store.parked_trees.clear();
        s.sync_chats();
    });
    assert!(!kept(&rt), "no tab shows it any more");
    let before = payload_reads(&rt.state).len();
    set(&mut rt, |s| s.open_chat("chat-1"));
    assert_eq!(payload_reads(&rt.state).len(), before + 1, "opening it reads its history");
}

#[test]
fn a_stopped_members_chat_keeps_its_messages_for_the_way_back_to_their_page() {
    let mut rt = stopped_chat();
    set(&mut rt, |s| {
        s.session.chat.acp.messages.entry("chat-1".into()).or_default();
        let mia = json!({ "id": "mia", "name": "Mia", "title": "Teammate", "brain": { "agentId": "assistant" }, "chatId": "chat-1" });
        s.crew.apply_watch(json!({ "members": [mia] })).expect("the crew");
        s.sync_chats();
        close_tab(s, "chat-1");
        s.sync_chats();
    });
    assert!(rt.state.session.chat.acp.messages.contains_key("chat-1"));
}

#[test]
fn a_stopped_chat_on_crews_page_is_freed_once_that_page_is_left_and_read_again_on_the_next_press() {
    use model::crew::{CrewPage, WorkspaceMode};
    let mut rt = stopped_chat();
    let kept = |rt: &Runtime<State>| rt.state.session.chat.acp.messages.contains_key("chat-1");
    set(&mut rt, |s| {
        s.session.chat.acp.messages.entry("chat-1".into()).or_default();
        s.switch_workspace(WorkspaceMode::Crew);
        s.open_crew_page(CrewPage::Chat { session_id: "chat-1".into() });
        s.sync_chats();
        close_tab(s, "chat-1");
        s.sync_chats();
        s.switch_workspace(WorkspaceMode::Code);
        s.sync_chats();
    });
    assert!(kept(&rt), "Crew comes back to this page as it was");
    set(&mut rt, |s| {
        s.switch_workspace(WorkspaceMode::Crew);
        s.sync_chats();
        s.open_crew_page(CrewPage::Today);
        s.sync_chats();
    });
    assert!(!kept(&rt), "no page shows it any more");
    let before = payload_reads(&rt.state).len();
    set(&mut rt, |s| s.open_crew_chat("chat-1"));
    assert_eq!(payload_reads(&rt.state).len(), before + 1, "opening it reads its history");
}

#[test]
fn a_stopped_chat_on_crews_page_is_freed_when_crew_comes_back_on_another_page() {
    use model::crew::{CrewPage, WorkspaceMode};
    let mut rt = stopped_chat();
    let kept = |rt: &Runtime<State>| rt.state.session.chat.acp.messages.contains_key("chat-1");
    set(&mut rt, |s| {
        s.session.chat.acp.messages.entry("chat-1".into()).or_default();
        s.switch_workspace(WorkspaceMode::Crew);
        s.open_crew_page(CrewPage::Chat { session_id: "chat-1".into() });
        s.sync_chats();
        close_tab(s, "chat-1");
        s.sync_chats();
        s.switch_workspace(WorkspaceMode::Code);
        s.sync_chats();
    });
    assert!(kept(&rt), "Crew comes back to this page as it was");
    set(&mut rt, |s| {
        s.leave_code_for(CrewPage::Today);
        s.sync_chats();
    });
    assert!(!kept(&rt), "no page shows it any more");
}

#[test]
fn a_members_page_reads_the_messages_again_when_the_host_stopped_the_chat_off_screen() {
    use model::crew::WorkspaceMode;
    let mut rt = stopped_chat();
    set(&mut rt, |s| {
        let mia = json!({ "id": "mia", "name": "Mia", "title": "Teammate", "brain": { "agentId": "assistant" }, "chatId": "chat-1" });
        s.crew.apply_watch(json!({ "members": [mia] })).expect("the crew");
        close_tab(s, "chat-1");
        s.sync_chats();
        s.session.chat.acp.messages.remove("chat-1");
        s.switch_workspace(WorkspaceMode::Crew);
        s.open_crew_member("mia");
    });
    let before = payload_reads(&rt.state).len();
    let (call, _) = reads(&rt.state, WsRequestType::CrewMemberOpenChat).pop().expect("the page asks for her chat");
    answer(&mut rt, call, &Ok(Some(json!({ "memberId": "mia", "chatId": "chat-1" }))));
    assert_eq!(payload_reads(&rt.state).len(), before + 1, "the page reads its history");
}

#[test]
fn crews_chat_page_reads_the_messages_again_when_the_host_stopped_the_chat_while_code_showed() {
    use model::crew::{CrewPage, WorkspaceMode};
    let mut rt = stopped_chat();
    set(&mut rt, |s| {
        s.session.chat.acp.messages.entry("chat-1".into()).or_default();
        s.switch_workspace(WorkspaceMode::Crew);
        s.open_crew_page(CrewPage::Chat { session_id: "chat-1".into() });
        s.sync_chats();
        close_tab(s, "chat-1");
        s.sync_chats();
        s.switch_workspace(WorkspaceMode::Code);
        s.sync_chats();
    });
    let before = payload_reads(&rt.state).len();
    set(&mut rt, |s| {
        s.switch_workspace(WorkspaceMode::Crew);
        s.switch_workspace(WorkspaceMode::Code);
    });
    assert_eq!(payload_reads(&rt.state).len(), before, "a chat that kept its messages shows at once");
    set(&mut rt, |s| {
        s.session.chat.acp.messages.remove("chat-1");
        s.switch_workspace(WorkspaceMode::Crew);
    });
    assert_eq!(payload_reads(&rt.state).len(), before + 1, "the page reads its history");
}

#[test]
fn a_switched_chat_follows_live_only_from_its_whole_history() {
    let mut rt = stopped_chat();
    set(&mut rt, |s| {
        s.session.chat.loaded.remove("chat-1");
        s.open_chat("chat-1");
    });
    let subscribes = |s: &State| s.session.sync.sent.iter().filter(|c| matches!(c, Command::Subscribe { session_id, .. } if session_id == "chat-1")).count();
    let before = subscribes(&rt.state);
    let messages: Vec<Value> = (0..model::acp::window::HISTORY_TAIL_MESSAGES)
        .map(|seq| json!({ "id": format!("m{seq}"), "role": "user", "blocks": [{ "type": "text", "text": "hi" }], "streaming": false, "timestamp": 1, "seq": seq }))
        .collect();
    let tail = json!({ "metadata": { "id": "chat-1", "agentId": "agent-1", "continuedFrom": "chat-0" }, "messages": messages });
    let full = reads(&rt.state, WsRequestType::GetSessionPayload).len();
    let call = read_of(&rt.state, "chat-1").expect("the tail read");
    answer(&mut rt, call, &Ok(Some(tail)));
    assert_eq!(reads(&rt.state, WsRequestType::GetSessionPayload).len(), full + 1, "the cut tail reads the whole history");
    assert_eq!(subscribes(&rt.state), before, "nothing follows before the whole history installs");
    assert!(!rt.state.session.chat.loaded.contains("chat-1"));
}

/// Opens `chat-1` from a tail answered with `metadata` and `messages`, its agent
/// `connected` or not, and returns the cursors its follow subscribed with.
fn follow_cursors(metadata: Value, messages: Value, connected: bool) -> (Runtime<State>, Vec<(Option<String>, u64)>) {
    let mut rt = stopped_chat();
    set(&mut rt, |s| {
        s.session.chat.loaded.remove("chat-1");
        if connected {
            s.session.chat.acp.agent_status.insert("agent-1".into(), json!("connected"));
        }
        s.open_chat("chat-1");
    });
    let before = rt.state.session.sync.sent.len();
    let tail = json!({ "metadata": metadata, "messages": messages });
    let call = read_of(&rt.state, "chat-1").expect("the tail read");
    answer(&mut rt, call, &Ok(Some(tail)));
    let cursors = rt.state.session.sync.sent[before..]
        .iter()
        .filter_map(|c| match c {
            Command::Subscribe { session_id, cursor } if session_id == "chat-1" => Some((cursor.log_epoch.clone(), cursor.last_seq)),
            _ => None,
        })
        .collect();
    (rt, cursors)
}

pub(crate) fn row(id: &str, role: &str, seq: u64) -> Value {
    json!({ "id": id, "role": role, "blocks": [{ "type": "text", "text": "hi" }], "streaming": false, "timestamp": 1, "seq": seq })
}

#[test]
fn an_opened_chat_follows_its_log_under_the_history_epoch() {
    let metadata = json!({ "id": "chat-1", "agentId": "agent-1", "lastSeq": 7, "logEpoch": "epoch-1", "turnActive": false });
    let (_, cursors) = follow_cursors(metadata, json!([row("m1", "user", 6), row("m2", "agent", 7)]), false);
    assert_eq!(cursors, [(Some("epoch-1".to_owned()), 7)], "a cursor the client can check, so no snapshot recovery");
}

#[test]
fn an_opened_chat_knows_that_its_last_turn_went_in_circles() {
    let kept = |error: Value| {
        let metadata = json!({ "id": "chat-1", "agentId": "agent-1", "lastSeq": 7, "turnActive": false, "lastTurnError": error });
        let (rt, _) = follow_cursors(metadata, json!([row("m1", "user", 6), row("m2", "agent", 7)]), false);
        rt.state.session.chat.acp.sessions["chat-1"].last_error_data.clone().flatten()
    };
    let circles = json!({ "providerCode": "went_in_circles", "times": 5 });
    assert_eq!(kept(json!({ "message": "It stopped", "providerCode": "went_in_circles", "times": 5 })), Some(circles));
    assert_eq!(kept(json!({ "message": "It stopped", "providerCode": "provider_session_limit" })), None);
}

#[test]
fn a_chat_opened_mid_turn_follows_from_before_its_prompt() {
    let metadata = json!({ "id": "chat-1", "agentId": "agent-1", "lastSeq": 9, "logEpoch": "epoch-1", "turnActive": true });
    let (rt, cursors) = follow_cursors(metadata, json!([row("m1", "user", 5), row("m2", "agent", 9)]), true);
    assert_eq!(cursors, [(Some("epoch-1".to_owned()), 4)], "the log replays the running turn's tool calls in full");
    assert_eq!(rt.state.session.chat.acp.book.live_turn_replay_floors.get("chat-1"), Some(&4.0), "and the model lets them through");
}

#[test]
fn a_host_owned_live_turn_follows_from_before_its_prompt_after_the_owner_lookup() {
    let mut rt = stopped_chat();
    set(&mut rt, |s| {
        s.session.chat.loaded.remove("chat-1");
        s.open_chat("chat-1");
    });
    let subscribes = |s: &State| s.session.sync.sent.iter().filter(|c| matches!(c, Command::Subscribe { session_id, .. } if session_id == "chat-1")).count();
    let before = subscribes(&rt.state);
    let metadata = json!({ "id": "chat-1", "agentId": "agent-1", "agentConfigId": "claude", "cwd": "/work", "projectId": "p-a",
        "lastSeq": 9, "logEpoch": "epoch-1", "turnActive": true });
    let tail = json!({ "metadata": metadata, "messages": [row("m1", "user", 5), row("m2", "agent", 9)] });
    let call = read_of(&rt.state, "chat-1").expect("the tail read");
    answer(&mut rt, call, &Ok(Some(tail)));
    assert_eq!(subscribes(&rt.state), before, "the owner lookup decides the replay cursor first");
    assert!(rt.state.session.chat.requested.contains("chat-1"), "the open in flight is not started again");
    let owner_call = rt.state.session.sync.sent.iter().rev().find_map(|c| match c {
        Command::Call { call, kind: WsRequestType::ListAgents, .. } => Some(*call),
        _ => None,
    }).expect("the open asks the host who owns the chat");
    assert!(rt.state.session.sync.pending.contains_key(&owner_call));
    let owners = json!([{ "id": "host-agent", "configId": "claude", "ownsSession": ["chat-1"],
        "capabilities": { "loadSession": true }, "workingSessions": ["chat-1"] }]);
    answer(&mut rt, owner_call, &Ok(Some(owners)));
    assert_eq!(subscribes(&rt.state), before + 1, "the adopted owner's chat is followed");
    let cursor = rt.state.session.sync.sent.iter().rev().find_map(|c| match c {
        Command::Subscribe { session_id, cursor } if session_id == "chat-1" => Some((cursor.log_epoch.clone(), cursor.last_seq)),
        _ => None,
    }).expect("the follow");
    assert_eq!(cursor, (Some("epoch-1".to_owned()), 4), "the log replays the running turn's tool calls in full");
    assert_eq!(rt.state.session.chat.acp.book.live_turn_replay_floors.get("chat-1"), Some(&4.0));
}

#[test]
fn a_host_owned_live_turn_waits_for_a_switch_source_walk_before_following() {
    let mut rt = stopped_chat();
    set(&mut rt, |s| {
        s.session.chat.loaded.remove("chat-1");
        s.open_chat("chat-1");
    });
    let subscribes = |s: &State| s.session.sync.sent.iter().filter(|c| matches!(c, Command::Subscribe { session_id, .. } if session_id == "chat-1")).count();
    let before = subscribes(&rt.state);
    let metadata = json!({ "id": "chat-1", "agentId": "agent-1", "agentConfigId": "claude", "cwd": "/work", "projectId": "p-a",
        "continuedFrom": "chat-0", "lastSeq": 9, "logEpoch": "epoch-1", "turnActive": true });
    let tail = json!({ "metadata": metadata, "messages": [row("m1", "user", 5), row("m2", "agent", 9)] });
    let call = read_of(&rt.state, "chat-1").expect("the tail read");
    answer(&mut rt, call, &Ok(Some(tail)));
    assert_eq!(subscribes(&rt.state), before, "the source walk decides the replay cursor first");
    let source_call = reads(&rt.state, WsRequestType::GetSessionPayload).into_iter().rev().find_map(|(call, session)| {
        (session == "chat-0").then_some(call)
    }).expect("the reopen walks the continued-from source");
    let source = json!({
        "metadata": { "id": "chat-0", "agentId": "agent-1", "lastSeq": 2, "turnActive": false },
        "messages": [row("s1", "user", 1), row("s2", "agent", 2)],
        "toolCalls": [],
        "switches": [],
    });
    answer(&mut rt, source_call, &Ok(Some(source)));
    assert_eq!(subscribes(&rt.state), before, "the owner lookup after the walk still decides the cursor");
    let owner_call = rt.state.session.sync.sent.iter().rev().find_map(|c| match c {
        Command::Call { call, kind: WsRequestType::ListAgents, .. } => Some(*call),
        _ => None,
    }).expect("the open asks the host who owns the chat");
    let owners = json!([{ "id": "host-agent", "configId": "claude", "ownsSession": ["chat-1"],
        "capabilities": { "loadSession": true }, "workingSessions": ["chat-1"] }]);
    answer(&mut rt, owner_call, &Ok(Some(owners)));
    assert_eq!(subscribes(&rt.state), before + 1, "the adopted owner's chat is followed");
    let cursor = rt.state.session.sync.sent.iter().rev().find_map(|c| match c {
        Command::Subscribe { session_id, cursor } if session_id == "chat-1" => Some((cursor.log_epoch.clone(), cursor.last_seq)),
        _ => None,
    }).expect("the follow");
    assert_eq!(cursor, (Some("epoch-1".to_owned()), 4), "the log replays the running turn's tool calls in full");
    assert_eq!(rt.state.session.chat.acp.book.live_turn_replay_floors.get("chat-1"), Some(&4.0));
}

#[test]
fn a_live_turn_follows_when_a_switch_source_walk_ends_without_an_owner_lookup() {
    let mut rt = stopped_chat();
    set(&mut rt, |s| {
        s.session.chat.loaded.remove("chat-1");
        s.session.chat.acp.agent_status.insert("agent-1".into(), json!("connected"));
        s.open_chat("chat-1");
    });
    let subscribes = |s: &State| s.session.sync.sent.iter().filter(|c| matches!(c, Command::Subscribe { session_id, .. } if session_id == "chat-1")).count();
    let before = subscribes(&rt.state);
    let metadata = json!({ "id": "chat-1", "agentId": "agent-1", "continuedFrom": "chat-0",
        "lastSeq": 9, "logEpoch": "epoch-1", "turnActive": true });
    let tail = json!({ "metadata": metadata, "messages": [row("m1", "user", 5), row("m2", "agent", 9)] });
    let call = read_of(&rt.state, "chat-1").expect("the tail read");
    answer(&mut rt, call, &Ok(Some(tail)));
    assert_eq!(subscribes(&rt.state), before, "the source walk decides the replay cursor first");
    let source_call = reads(&rt.state, WsRequestType::GetSessionPayload).into_iter().rev().find_map(|(call, session)| {
        (session == "chat-0").then_some(call)
    }).expect("the reopen walks the continued-from source");
    let source = json!({
        "metadata": { "id": "chat-0", "agentId": "agent-1", "lastSeq": 2, "turnActive": false },
        "messages": [row("s1", "user", 1), row("s2", "agent", 2)],
        "toolCalls": [],
        "switches": [],
    });
    answer(&mut rt, source_call, &Ok(Some(source)));
    assert_eq!(subscribes(&rt.state), before + 1, "no owner lookup is needed for the connected agent");
    let cursor = rt.state.session.sync.sent.iter().rev().find_map(|c| match c {
        Command::Subscribe { session_id, cursor } if session_id == "chat-1" => Some((cursor.log_epoch.clone(), cursor.last_seq)),
        _ => None,
    }).expect("the follow");
    assert_eq!(cursor, (Some("epoch-1".to_owned()), 4), "the log replays the running turn's tool calls in full");
    assert_eq!(rt.state.session.chat.acp.book.live_turn_replay_floors.get("chat-1"), Some(&4.0));
}

#[test]
fn a_superseded_live_turn_open_does_not_follow_when_the_owner_lookup_answers() {
    let mut rt = stopped_chat();
    set(&mut rt, |s| {
        s.session.chat.loaded.remove("chat-1");
        s.open_chat("chat-1");
    });
    let subscribes = |s: &State| s.session.sync.sent.iter().filter(|c| matches!(c, Command::Subscribe { session_id, .. } if session_id == "chat-1")).count();
    let before = subscribes(&rt.state);
    let metadata = json!({ "id": "chat-1", "agentId": "agent-1", "agentConfigId": "claude", "cwd": "/work", "projectId": "p-a",
        "lastSeq": 9, "logEpoch": "epoch-1", "turnActive": true });
    let tail = json!({ "metadata": metadata, "messages": [row("m1", "user", 5), row("m2", "agent", 9)] });
    let call = read_of(&rt.state, "chat-1").expect("the tail read");
    answer(&mut rt, call, &Ok(Some(tail)));
    let owner_call = rt.state.session.sync.sent.iter().rev().find_map(|c| match c {
        Command::Call { call, kind: WsRequestType::ListAgents, .. } => Some(*call),
        _ => None,
    }).expect("the open asks the host who owns the chat");
    set(&mut rt, |s| {
        s.acp_step(model::acp::Event::DeleteHistorySession("chat-1".into()));
    });
    let owners = json!([{ "id": "host-agent", "configId": "claude", "ownsSession": ["chat-1"], "workingSessions": ["chat-1"] }]);
    answer(&mut rt, owner_call, &Ok(Some(owners)));
    assert_eq!(subscribes(&rt.state), before, "the late owner answer belongs to the deleted open");
}

#[test]
fn a_turn_whose_agent_is_gone_follows_from_the_end_of_its_history() {
    let metadata = json!({ "id": "chat-1", "agentId": "agent-1", "lastSeq": 9, "logEpoch": "epoch-1", "turnActive": true });
    let (_, cursors) = follow_cursors(metadata, json!([row("m1", "user", 5), row("m2", "agent", 9)]), false);
    assert_eq!(cursors, [(Some("epoch-1".to_owned()), 9)], "a dead turn does not replay");
}
