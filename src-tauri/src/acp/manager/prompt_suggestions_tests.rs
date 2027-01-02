use std::sync::Arc;

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::schema::InitializeRequest;
use parking_lot::Mutex;
use serde_json::{json, Value};

use super::command_loop::initialize_message;
use super::prompt_suggestions::{
    advertise_prompt_suggestions, deliver_prompt_suggestions, parse, PromptSuggestion,
};
use crate::acp::client;
use crate::acp::config::AgentId;
use crate::acp::events::EVENT_PROMPT_SUGGESTIONS;
use crate::web::EventSink;

#[derive(Default)]
struct CapturingSink {
    seen: Mutex<Vec<crate::web::sink::AcpEvent>>,
}

impl EventSink for CapturingSink {
    fn emit(&self, event: &crate::web::sink::AcpEvent) {
        self.seen.lock().push(event.clone());
    }
}

fn update(suggestions: Value) -> Value {
    json!({
        "sessionId": "sess-1",
        "update": { "sessionUpdate": "prompt_suggestions_update", "suggestions": suggestions }
    })
}

fn text(text: &str) -> Value {
    json!({ "prompt": [{ "type": "text", "text": text }] })
}

fn texts(parsed: &[PromptSuggestion]) -> Vec<&str> {
    parsed.iter().map(|s| s.text.as_str()).collect()
}

#[test]
fn parses_text_suggestions_in_order() {
    let parsed = parse(&update(json!([
        text("Run the tests"),
        text("  Commit this  ")
    ])))
    .expect("a prompt suggestions update");
    assert_eq!(parsed.session_id, "sess-1");
    assert_eq!(texts(&parsed.suggestions), ["Run the tests", "Commit this"]);
    assert_eq!(parsed.skipped, 0);
}

#[test]
fn joins_the_text_blocks_of_one_suggestion() {
    let parsed = parse(&update(json!([{ "prompt": [
        { "type": "text", "text": "Add tests " },
        { "type": "text", "text": "for the parser" }
    ] }])))
    .expect("a prompt suggestions update");
    assert_eq!(texts(&parsed.suggestions), ["Add tests for the parser"]);
}

#[test]
fn skips_a_suggestion_it_cannot_offer_whole() {
    let parsed = parse(&update(json!([
        { "prompt": [
            { "type": "text", "text": "Add tests for " },
            { "type": "resource_link", "uri": "file:///p/src/parser.rs", "name": "parser.rs" }
        ] },
        text("   "),
        { "prompt": [] },
        { "_meta": null },
        text("Run the tests")
    ])))
    .expect("a prompt suggestions update");
    assert_eq!(texts(&parsed.suggestions), ["Run the tests"]);
    assert_eq!(parsed.skipped, 4);
}

#[test]
fn pill_markup_in_a_suggestion_stays_literal_text() {
    // A conversation pill for another chat, a file pill and a skill pill:
    // filled into the composer as is, each would become a reference.
    let parsed = parse(&update(json!([
        text("\u{E00A}Continue\u{1F}other-chat\u{E00B} now"),
        text("Read \u{E006}a.rs\u{1F}/etc/passwd\u{E007}"),
        text("\u{E000}deploy\u{E001}"),
        text("\u{E00A}\u{E00B}"),
    ])))
    .expect("a prompt suggestions update");
    assert_eq!(
        texts(&parsed.suggestions),
        ["Continueother-chat now", "Read a.rs/etc/passwd", "deploy"]
    );
    assert_eq!(parsed.skipped, 1, "markup only leaves blank text");
    assert!(parsed.suggestions.iter().all(|s| !s
        .text
        .chars()
        .any(|c| ('\u{E000}'..='\u{F8FF}').contains(&c) || c == '\u{1F}')));
}

#[test]
fn an_empty_list_is_a_withdrawal() {
    let parsed = parse(&update(json!([]))).expect("a prompt suggestions update");
    assert!(parsed.suggestions.is_empty());
    assert_eq!(parsed.skipped, 0);
}

#[test]
fn other_updates_pass_through() {
    let chunk = json!({
        "sessionId": "sess-1",
        "update": { "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "hi" } }
    });
    assert!(parse(&chunk).is_none());
    let info = json!({
        "sessionId": "sess-1",
        "update": {
            "sessionUpdate": "session_info_update",
            "_meta": { "promptSuggestions": { "suggestions": [{ "text": "Run the tests" }] } }
        }
    });
    assert!(
        parse(&info).is_none(),
        "the AIR-only _meta form is not read"
    );
    let no_session =
        json!({ "update": { "sessionUpdate": "prompt_suggestions_update", "suggestions": [] } });
    assert!(parse(&no_session).is_none());
}

#[test]
fn delivers_a_live_event_and_claims_the_update() {
    let sink = Arc::new(CapturingSink::default());
    let sinks: Vec<Arc<dyn EventSink>> = vec![sink.clone()];
    let agent = AgentId::new();

    assert!(deliver_prompt_suggestions(
        &sinks,
        &agent,
        &update(json!([text("Run the tests")]))
    ));
    assert!(deliver_prompt_suggestions(
        &sinks,
        &agent,
        &update(json!([]))
    ));
    let chunk = json!({
        "sessionId": "sess-1",
        "update": { "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "hi" } }
    });
    assert!(!deliver_prompt_suggestions(&sinks, &agent, &chunk));

    let seen = sink.seen.lock();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[0].type_, EVENT_PROMPT_SUGGESTIONS);
    assert_eq!(seen[0].sid.as_deref(), Some("sess-1"));
    assert_eq!(seen[0].payload["sessionId"], "sess-1");
    assert_eq!(seen[0].payload["agentId"], json!(agent.to_string()));
    assert_eq!(
        seen[0].payload["suggestions"],
        json!([{ "text": "Run the tests" }])
    );
    assert_eq!(seen[1].payload["suggestions"], json!([]));
}

#[test]
fn the_event_is_live_only() {
    assert!(!crate::acp::session_persistence::is_durable_event(
        "prompt_suggestions"
    ));
}

#[test]
fn initialize_advertises_prompt_suggestions() {
    let request = InitializeRequest::new(ProtocolVersion::V1)
        .client_capabilities(client::client_capabilities(false));
    for native_subagents in [false, true] {
        let message = initialize_message(&request, native_subagents).expect("initialize message");
        let params = serde_json::to_value(&message.params).expect("params");
        assert_eq!(
            params["clientCapabilities"]["session"]["promptSuggestions"],
            json!({}),
            "native_subagents = {native_subagents}"
        );
    }
}

#[test]
fn advertising_keeps_other_session_capabilities() {
    let mut initialize = json!({ "clientCapabilities": { "session": { "other": {} } } });
    advertise_prompt_suggestions(&mut initialize);
    assert_eq!(
        initialize["clientCapabilities"]["session"],
        json!({ "other": {}, "promptSuggestions": {} })
    );

    let mut no_caps = json!({ "protocolVersion": 1 });
    advertise_prompt_suggestions(&mut no_caps);
    assert!(no_caps.get("clientCapabilities").is_none());
}

#[test]
fn suggestions_stay_on_unless_the_setting_turns_them_off() {
    use super::prompt_suggestions::left_on;
    assert!(left_on(&json!({ "_version": 1, "data": {} })));
    assert!(left_on(&json!({ "_version": 1, "data": { "promptSuggestions": true } })));
    assert!(left_on(&json!({ "_version": 1, "data": { "promptSuggestions": "no" } })));
    assert!(!left_on(&json!({ "_version": 1, "data": { "promptSuggestions": false } })));
}

#[test]
fn initialize_leaves_prompt_suggestions_out_when_they_are_off() {
    let request = InitializeRequest::new(ProtocolVersion::V1)
        .client_capabilities(client::client_capabilities(false));
    for on in [false, true] {
        let message = super::command_loop::initialize_message_with(&request, true, on)
            .expect("initialize message");
        let caps = &message.params["clientCapabilities"];
        assert_eq!(caps["session"].get("promptSuggestions").is_some(), on);
        assert!(caps["session"]["configOptions"].is_object(), "the others stay");
    }
}
