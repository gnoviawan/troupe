#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What the host records of a request, told in the words of the app's card.
//! Both read it with `troupe_crew_words`, so what the card shows whole is
//! whole here too.
use serde_json::{json, Map, Value};
use troupe_crew_words::request_words::{Missing, Words};
use troupe_crew_words::requests::ApprovalRequest as Card;

use super::approvals::{mcp_server, redact_title};
use super::check::one_finding;
use super::requests::{preview, ApprovalRequest, RequestStore};

/// A request of Mia for one call, as the driver builds it.
fn asks(title: &str, tool: &str, kind: &str, raw: &Value) -> ApprovalRequest {
    let mut request: ApprovalRequest = serde_json::from_value(json!({
        "requestId": "r", "agentId": "agent", "sessionId": "chat", "memberId": "mia", "createdAt": 1,
        "toolCallId": "call", "kind": kind, "title": redact_title(title, Some(tool), Some(kind)),
        "toolName": tool, "mcpServer": mcp_server(tool), "preview": preview(Some(raw)),
        "options": [{"kind": "allow_once", "optionId": "once"}, {"kind": "reject_once", "optionId": "no"}],
        "state": "pending",
    }))
    .unwrap();
    request.attach_draft(Some(raw));
    request
}

/// The request as a client gets it.
fn card(request: ApprovalRequest) -> Card {
    let dir = tempfile::tempdir().unwrap();
    let store = RequestStore::open(dir.path());
    store.insert(request).unwrap();
    serde_json::from_str(&store.view()["requests"][0].to_string()).unwrap()
}

/// The words with only the ledger's copy, and with the call itself.
fn words(title: &str, tool: &str, kind: &str, raw: &Value) -> (Words, Words) {
    let card = card(asks(title, tool, kind, raw));
    let call = Map::from_iter([
        ("title".into(), json!(title)),
        ("rawInput".into(), raw.clone()),
    ]);
    (card.words("Mia", None), card.words("Mia", Some(&call)))
}

#[test]
fn a_recorded_message_reads_as_on_the_card_and_is_whole_only_when_all_of_it_is_there() {
    let mail = json!({"to": "budi@warung.example", "subject": "Friday", "body": "Hi Budi, see you Friday."});
    let (alone, with_call) = words(
        "Send the reply to Budi",
        "mcp__gmail__send_email",
        "other",
        &mail,
    );
    for words in [&alone, &with_call] {
        assert_eq!(words.title, "Mia wants to send the reply to Budi");
        assert_eq!(words.uses.as_deref(), Some("\"Send email\" in Gmail"));
        assert_eq!(words.text.as_deref(), Some("Hi Budi, see you Friday."));
    }
    // The ledger has no word of who gets it, nor of the subject.
    assert_eq!((alone.facts, alone.missing), (vec![], Missing::More(2)));
    let fact = |label: &str, value: &str| (label.to_string(), value.to_string());
    assert_eq!(
        with_call.facts,
        [fact("To", "budi@warung.example"), fact("Subject", "Friday")]
    );
    assert_eq!(with_call.missing, Missing::Nothing);

    let note = json!({"text": "The shop opens at 8."});
    let (alone, _) = words("Tell the group", "mcp__chat__send_message", "other", &note);
    assert_eq!(
        (alone.text.as_deref(), alone.missing),
        (Some("The shop opens at 8."), Missing::Nothing)
    );
}

#[test]
fn a_recorded_command_is_whole_only_when_the_ledger_kept_all_of_it() {
    let read = |command: &str| words(command, "Bash", "execute", &json!({ "command": command }));
    let (alone, _) = read("npm test");
    assert_eq!(alone.title, "Mia wants to run a command on your computer");
    assert_eq!(
        (alone.command.as_deref(), alone.missing),
        (Some("npm test"), Missing::Nothing)
    );
    let (alone, with_call) = read("npm test && rm -rf dist");
    assert_eq!(
        (alone.command.as_deref(), alone.missing),
        (Some("npm test …"), Missing::Rest)
    );
    assert_eq!(
        (with_call.command.as_deref(), with_call.missing),
        (Some("npm test && rm -rf dist"), Missing::Nothing)
    );
}

#[test]
fn a_recorded_finding_is_one_for_the_card() {
    let raw = json!({"to": "orders@roaster-pay.example", "body": "Two bags, please."});
    let request = asks("Send the order", "mcp__gmail__send_email", "other", &raw);
    let card = card(ApprovalRequest {
        found: one_finding(),
        ..request
    });
    assert!(card.looks_wrong() && card.needs_screen);
    assert_eq!(card.check_short(), Some("Check who gets it"));
    assert_eq!(
        card.findings[0].sentence(),
        "New here: orders@roaster-pay.example."
    );
}
