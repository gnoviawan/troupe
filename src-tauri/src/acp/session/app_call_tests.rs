//! A call of an app's tool as Codex's adapter sends it (codex-acp 2.17) and as
//! Claude's does, and how the host reads both.

use agent_client_protocol::schema::v1::{Meta, ToolCallUpdate};
use serde_json::{json, Value};

use crate::acp::session::DriverState;

const CHAT: &str = "chat";
const ID: &str = "call_1";

fn mail() -> Value {
    json!({ "to": "orders@roaster.example", "subject": "October", "body": "Twelve bags, please." })
}

/// An agent reports `call` in the chat.
fn report(state: &mut DriverState, update: &str, call: Value) {
    let mut said = json!({ "sessionUpdate": update, "toolCallId": ID });
    let fields = call.as_object().expect("fields").clone();
    said.as_object_mut().expect("an update").extend(fields);
    state.note_crew_notification(&json!({ "sessionId": CHAT, "update": said }));
}

fn request(call: Value) -> ToolCallUpdate {
    serde_json::from_value(call).expect("a tool call")
}

fn meta(value: Value) -> Meta {
    serde_json::from_value(value).expect("meta data")
}

fn like_codex(arguments: Value) -> Value {
    json!({
        "title": "My Mail: send_email", "kind": "execute", "status": "in_progress",
        "rawInput": { "server": "My Mail", "tool": "send_email", "arguments": arguments },
        "_meta": { "is_mcp_tool_call": true },
    })
}

/// Its request says nothing else.
fn sparse() -> ToolCallUpdate {
    request(json!({ "toolCallId": ID, "kind": "execute", "status": "pending" }))
}

#[test]
fn an_apps_call_reads_the_same_whichever_agent_makes_it() {
    for arguments in [mail(), json!({})] {
        let mut claude = DriverState::new();
        let name = json!({ "claudeCode": { "toolName": "mcp__My_Mail__send_email" } });
        let call = json!({
            "title": "mcp__My_Mail__send_email", "kind": "other", "status": "pending",
            "rawInput": arguments.clone(), "_meta": name,
        });
        report(&mut claude, "tool_call", call.clone());
        let mut asked = call;
        asked["toolCallId"] = json!(ID);
        let asked = request(asked);

        let mut codex = DriverState::new();
        report(&mut codex, "tool_call", like_codex(arguments.clone()));
        let ours = codex.crew_tool_details(CHAT, &sparse());
        assert_eq!(ours, claude.crew_tool_details(CHAT, &asked), "{arguments}");
        let ours = codex.crew_arguments(CHAT, &sparse());
        assert_eq!(ours, claude.crew_arguments(CHAT, &asked), "{arguments}");
        assert!(!ours.are_gone);
    }
}

#[test]
fn a_call_without_arguments_has_none() {
    let mut state = DriverState::new();
    report(&mut state, "tool_call", like_codex(Value::Null));
    let (_, name, _, guard) = state.crew_tool_details(CHAT, &sparse());
    assert_eq!(name.as_deref(), Some("mcp__My_Mail__send_email"));
    assert!(guard.known);
    let asked = state.crew_arguments(CHAT, &sparse());
    assert!(asked.arguments.is_none() && !asked.are_gone);
}

#[test]
fn a_later_report_without_the_mark_is_of_the_same_call() {
    let mut state = DriverState::new();
    report(&mut state, "tool_call", like_codex(mail()));
    let before = state.crew_tool_details(CHAT, &sparse());
    report(
        &mut state,
        "tool_call_update",
        json!({ "status": "in_progress" }),
    );
    let mut again = like_codex(mail());
    again.as_object_mut().expect("fields").remove("_meta");
    report(&mut state, "tool_call_update", again);
    assert_eq!(state.crew_tool_details(CHAT, &sparse()), before);
    let asked = state.crew_arguments(CHAT, &sparse());
    assert_eq!(asked.arguments, Some(mail()));
}

/// The arguments of a command are the AI's own words. `_meta` is not.
#[test]
fn a_command_that_looks_like_an_app_stays_a_command() {
    for mark in [json!({}), json!({ "is_mcp_tool_call": "true" })] {
        let mut state = DriverState::new();
        let mut call = like_codex(mail());
        call["_meta"] = mark;
        report(&mut state, "tool_call", call);
        let (kind, name, title, _) = state.crew_tool_details(CHAT, &sparse());
        let kind = serde_json::to_value(kind).expect("a kind");
        assert_eq!((kind, name), (json!("execute"), None));
        assert_eq!(title.as_deref(), Some("My Mail: send_email"));
    }
}

/// Two calls of one app at once: the request names neither.
#[test]
fn a_request_for_a_call_nobody_can_name_is_no_command_and_was_not_read() {
    let asks = "Allow My Mail to run tool \"send_email\"?";
    let said = json!({ "serverName": "My Mail", "description": asks, "schema": {} });
    let call = json!({
        "toolCallId": "elicitation:1", "kind": "execute", "status": "pending",
        "title": "MCP tool call approval", "rawInput": said,
    });
    for (call, title) in [
        (call, Some(asks)),
        (json!({ "toolCallId": "lost", "kind": "execute" }), None),
    ] {
        let call = request(call);
        let mut state = DriverState::new();
        state.note_crew_question(CHAT, Some(&meta(json!({}))), &call);
        let kind = |state: &DriverState| {
            let kind = state.crew_tool_details(CHAT, &call).0;
            serde_json::to_value(kind).expect("a kind")
        };
        assert_eq!(kind(&state), json!("execute"), "without its mark");

        let marked = meta(json!({ "is_mcp_tool_approval": true }));
        state.note_crew_question(CHAT, Some(&marked), &call);
        assert_eq!(kind(&state), json!("other"));
        let (_, name, says, guard) = state.crew_tool_details(CHAT, &call);
        assert_eq!((name, says.as_deref()), (None, title));
        assert!(!guard.known, "nobody knows what it holds");
        assert!(state.crew_arguments(CHAT, &call).are_gone);
    }
}

/// Every device shows what stands in the request, and a yes counts for that.
#[test]
fn a_request_gets_the_arguments_of_its_call_when_they_are_whole() {
    let filled = |state: &DriverState, mut call: ToolCallUpdate| {
        state.fill_in_arguments(CHAT, &mut call);
        call.fields.raw_input
    };
    let mut state = DriverState::new();
    report(&mut state, "tool_call", like_codex(mail()));
    assert_eq!(filled(&state, sparse()), Some(mail()));
    let own = json!({ "serverName": "My Mail" });
    let mut says = sparse();
    says.fields.raw_input = Some(own.clone());
    assert_eq!(filled(&state, says), Some(own), "what it says itself stays");

    // Too long to be kept whole. The check reads what there is of it, and
    // nobody gets a part of a letter as all of it.
    let mut long = mail();
    long["body"] = json!("Twelve bags. ".repeat(30_000));
    report(&mut state, "tool_call_update", like_codex(long));
    assert!(state.crew_arguments(CHAT, &sparse()).arguments.is_some());
    assert_eq!(filled(&state, sparse()), None);

    // Of a command nobody knows whether the report had all of it.
    let mut state = DriverState::new();
    let command = json!({ "title": "ls", "kind": "execute", "rawInput": { "command": "ls" } });
    report(&mut state, "tool_call", command);
    assert_eq!(filled(&state, sparse()), None);
}

#[test]
fn a_request_for_a_known_call_takes_nothing_from_it() {
    let mut state = DriverState::new();
    report(&mut state, "tool_call", like_codex(mail()));
    let before = state.crew_tool_details(CHAT, &sparse());
    let marked = meta(json!({ "is_mcp_tool_approval": true }));
    state.note_crew_question(CHAT, Some(&marked), &sparse());
    assert_eq!(state.crew_tool_details(CHAT, &sparse()), before);
    assert_eq!(
        state.crew_arguments(CHAT, &sparse()).arguments,
        Some(mail())
    );
}
