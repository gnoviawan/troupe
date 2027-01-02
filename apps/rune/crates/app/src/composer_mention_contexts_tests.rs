use client::ws::{Command, Output};
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;
use ui::composer::Pill;
use ui::composer::field::{put_pill, trigger};

use crate::composer::Host;
use crate::tests::loaded;

fn prompts(s: &crate::State) -> Vec<Value> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: WsRequestType::SendPrompt, payload, .. } => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

fn tail_reads(s: &crate::State) -> Vec<(u64, Value)> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind: WsRequestType::GetSessionPayloadTail, payload, .. } => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

/// A chat whose draft mentions `chat-2`.
fn mentioning() -> (crate::State, Host) {
    let mut s = loaded();
    s.install_new_chat("chat-1", "agent-1");
    let host = Host::Chat("chat-1".into());
    let draft = s.draft_mut(&host);
    draft.edit.insert("see @");
    let t = trigger(&draft.edit, false).expect("mention");
    put_pill(&mut draft.edit, t.range, &Pill::Conversation { title: "Build fix".into(), session_id: "chat-2".into() });
    (s, host)
}

fn payload() -> Value {
    json!({
        "messages": [
            { "id": "u", "role": "user", "blocks": [{ "type": "text", "text": "Fix the build" }], "streaming": false, "timestamp": 1.0, "seq": 1 },
            { "id": "a", "role": "agent", "blocks": [{ "type": "text", "text": "Fixed it." }], "streaming": false, "timestamp": 2.0, "seq": 2 },
        ],
        "toolCalls": [],
    })
}

fn context_text(prompt: &Value) -> String {
    prompt["content"].as_array().expect("blocks").iter().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n--\n")
}

#[test]
fn a_cold_mentioned_chat_is_read_then_its_transcript_rides_the_send() {
    let (mut s, host) = mentioning();
    s.composer_send(&host);
    assert!(prompts(&s).is_empty(), "Send waits for the transcript");
    let reads = tail_reads(&s);
    assert_eq!(reads.len(), 1);
    assert_eq!(reads[0].1, json!({ "sessionId": "chat-2", "limit": 200 }));
    s.composer_send(&host);
    assert_eq!(tail_reads(&s).len(), 1, "a second Send does not read again");

    s.apply(Output::Reply { call: reads[0].0, result: Ok(Some(payload())) });
    let sent = prompts(&s);
    assert_eq!(sent.len(), 1, "the send goes once the read is back");
    let text = context_text(&sent[0]);
    assert!(text.starts_with("see (conversation: Build fix [termul-chat:chat-2])"), "{text}");
    assert!(text.contains("<termul-conversation id=\"chat-2\" title=\"Build fix\">"), "{text}");
    assert!(text.contains("User: Fix the build\nAgent: Fixed it."), "{text}");
    assert_eq!(s.draft(&host).map(|d| d.edit.text.as_str()), Some(""), "the draft clears");
    assert!(s.session.composer.mention_reads.is_empty());
}

#[test]
fn a_loaded_mentioned_chat_sends_at_once_from_the_store() {
    let (mut s, host) = mentioning();
    let records = model::acp::mention_transcript::payload_records(&payload()).expect("records");
    s.session.chat.acp.messages.insert("chat-2".into(), records.0);
    s.composer_send(&host);
    assert!(tail_reads(&s).is_empty());
    let sent = prompts(&s);
    assert_eq!(sent.len(), 1);
    assert!(context_text(&sent[0]).contains("User: Fix the build"));
}

#[test]
fn an_unreadable_chat_sends_its_label_marked_unavailable() {
    let (mut s, host) = mentioning();
    s.composer_send(&host);
    let call = tail_reads(&s)[0].0;
    let error = troupe_protocol::ws::WsError { code: "not_found".into(), message: String::new(), details: None };
    s.apply(Output::Reply { call, result: Err(error) });
    let sent = prompts(&s);
    assert_eq!(sent.len(), 1);
    let text = context_text(&sent[0]);
    assert_eq!(text.trim_end(), "see (conversation: Build fix, transcript unavailable [termul-chat:chat-2])");
}

#[test]
fn an_edit_while_reading_drops_the_send_and_keeps_the_draft() {
    let (mut s, host) = mentioning();
    s.composer_send(&host);
    let call = tail_reads(&s)[0].0;
    s.draft_mut(&host).edit.insert(" more");
    s.apply(Output::Reply { call, result: Ok(Some(payload())) });
    assert!(prompts(&s).is_empty());
    assert!(s.draft(&host).is_some_and(|d| d.edit.text.ends_with(" more")));
}

#[test]
fn an_attachment_change_while_reading_drops_the_send() {
    let (mut s, host) = mentioning();
    s.composer_send(&host);
    let call = tail_reads(&s)[0].0;
    s.draft_mut(&host).attachments.push(ui::composer::Attachment::FileRef {
        id: "/w/a.txt".into(),
        name: "a.txt".into(),
        mime_type: "text/plain".into(),
        path: "/w/a.txt".into(),
        preview_url: None,
        app_owned_temp: false,
    });
    s.apply(Output::Reply { call, result: Ok(Some(payload())) });
    assert!(prompts(&s).is_empty());
    assert_eq!(s.draft(&host).map(|d| d.attachments.len()), Some(1), "the draft is kept");
}

fn toast_titles(s: &crate::State) -> Vec<String> {
    s.toasts.visible().iter().map(|t| t.title.clone()).collect()
}

/// A drawn quick launcher whose draft mentions `chat-2`, its Send waiting on the read.
fn quick_launcher_waiting() -> (rune::Runtime<crate::State>, Host, u64) {
    let mut s = loaded();
    s.new_chat.quick = Some(crate::new_chat::QuickView::Launcher);
    let mut rt = crate::tests::runtime_with(s, (1280.0, 800.0));
    let s = &mut rt.state;
    // The saved agent was read; no agent configs, so a resumed launch stops at "No agent to start".
    s.session.composer.picked_read = true;
    let host = Host::Launcher(crate::new_chat::QUICK.into());
    let draft = s.draft_mut(&host);
    draft.edit.insert("see @");
    let t = trigger(&draft.edit, false).expect("mention");
    put_pill(&mut draft.edit, t.range, &Pill::Conversation { title: "Build fix".into(), session_id: "chat-2".into() });
    s.composer_send(&host);
    let call = tail_reads(s)[0].0;
    (rt, host, call)
}

#[test]
fn a_shown_launcher_takes_the_read_back_to_its_send() {
    let (mut rt, host, call) = quick_launcher_waiting();
    let s = &mut rt.state;
    s.apply(Output::Reply { call, result: Ok(Some(payload())) });
    assert!(!s.session.composer.mention_reads.contains_key(&host), "the contexts were taken");
    assert!(toast_titles(s).iter().any(|t| t == "No agent to start"), "the shown launcher's Send resumed");
}

#[test]
fn dismissing_the_launcher_drops_its_waiting_send() {
    let (mut rt, host, call) = quick_launcher_waiting();
    rt.update_if(|s, _| {
        s.new_chat.quick = None;
        true
    });
    rt.frame(0.1);
    let s = &mut rt.state;
    s.apply(Output::Reply { call, result: Ok(Some(payload())) });
    assert!(!s.session.composer.mention_reads.contains_key(&host), "a late reply resumes nothing");
    assert!(s.session.composer.launching.is_none());
    assert!(!toast_titles(s).iter().any(|t| t == "No agent to start"), "no launch was attempted");
    assert!(s.draft(&host).is_some_and(|d| !d.edit.text.is_empty()), "the draft is kept");
}

#[test]
fn a_second_send_with_new_attachments_supersedes_the_first_and_sends_them() {
    let (mut s, host) = mentioning();
    s.composer_send(&host);
    let call = tail_reads(&s)[0].0;
    s.draft_mut(&host).attachments.push(ui::composer::Attachment::FileRef {
        id: "/w/a.txt".into(),
        name: "a.txt".into(),
        mime_type: "text/plain".into(),
        path: "/w/a.txt".into(),
        preview_url: None,
        app_owned_temp: false,
    });
    s.composer_send(&host);
    assert!(prompts(&s).is_empty(), "the later Send still waits for the read");
    s.apply(Output::Reply { call, result: Ok(Some(payload())) });
    let sent = prompts(&s);
    assert_eq!(sent.len(), 1, "the later Send goes once the read is back");
    assert!(sent[0].to_string().contains("a.txt"), "with the current attachments: {}", sent[0]);
    assert!(context_text(&sent[0]).contains("User: Fix the build"));
}

#[test]
fn the_context_names_the_agent_of_a_chat_never_opened_here() {
    let (mut s, host) = mentioning();
    s.chats_listed(Ok(Some(json!([{ "sessionId": "chat-2", "projectId": "p-a", "title": "Build fix", "stableAgentNamespace": "config:scenario", "lastActivityAt": 1.0 }]))));
    s.session.chat.acp.agent_configs = vec![json!({ "id": "scenario", "name": "Chat Scenario Agent", "command": "x" }).as_object().cloned().expect("a config")];
    s.composer_send(&host);
    let call = tail_reads(&s)[0].0;
    s.apply(Output::Reply { call, result: Ok(Some(payload())) });
    let text = context_text(&prompts(&s)[0]);
    assert!(
        text.contains("Transcript of the Troupe chat \"Build fix\" with Chat Scenario Agent, attached by the user as context."),
        "{text}"
    );
}

#[test]
fn a_mentioned_switched_chat_never_opened_here_reads_its_whole_chain() {
    let (mut s, host) = mentioning();
    s.chats_listed(Ok(Some(json!([
        { "sessionId": "chat-2", "projectId": "p-a", "title": "Build fix", "continuedFrom": "chat-0", "createdAt": 2.0, "lastActivityAt": 2.0 },
        { "sessionId": "chat-0", "projectId": "p-a", "title": "Build fix", "createdAt": 1.0, "lastActivityAt": 1.0 },
    ]))));
    s.composer_send(&host);
    let read: Vec<Value> = tail_reads(&s).into_iter().map(|(_, p)| p["sessionId"].clone()).collect();
    assert_eq!(read, [json!("chat-0"), json!("chat-2")], "both sessions of the conversation are read");
}
