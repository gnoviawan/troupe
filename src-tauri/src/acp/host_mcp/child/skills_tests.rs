#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `crew_skill_read`, `crew_skill_save` and `crew_note_change` as an agent calls them: an MCP
//! client on the child's stdio transport, through the real parent.

use std::sync::Arc;

use serde_json::{json, Value};

use super::super::tests::{
    handshake_config, list_tools, read_json_id, send_line, with_mcp_session,
};
use super::super::ChildConfig;
use crate::acp::host_mcp::gateway_harness::Harness;
use crate::crew::CrewStore;

const NAME: &str = "Monthly invoices";

/// What one call answers: its text, or the code of a refusal.
async fn call(config: ChildConfig, tool: &str, arguments: Value) -> Result<String, String> {
    let request = json!({
        "jsonrpc": "2.0", "id": 100, "method": "tools/call",
        "params": { "name": tool, "arguments": arguments },
    });
    let (tx, rx) = tokio::sync::oneshot::channel();
    let config = ChildConfig {
        member: true,
        ..config
    };
    with_mcp_session(config, |mut writer, mut reader| async move {
        send_line(&mut writer, &request.to_string()).await;
        let _ = tx.send(read_json_id(&mut reader, 100).await);
    })
    .await;
    let reply = rx.await.unwrap();
    let text = reply["result"]["content"][0]["text"].as_str().unwrap();
    if reply["result"]["isError"] != true {
        return Ok(text.to_string());
    }
    let refused: Value = serde_json::from_str(text).unwrap();
    assert!(!refused["message"].as_str().unwrap().is_empty());
    Err(refused["code"].as_str().unwrap().to_string())
}

fn a_member(id: &str, chat: &str) -> Arc<CrewStore> {
    let crew = crate::crew::installed_for_test();
    let member = crate::crew::test_member(id);
    let view = crew.upsert_member(member, None).unwrap();
    let hire = view.state.member(id).unwrap().created_at;
    let member = crate::crew::MemberId::parse(id).unwrap();
    crew.set_member_chat(&member, hire, Some(chat)).unwrap();
    crew
}

fn invoices() -> Value {
    json!({
        "name": NAME, "when": "the month ends", "steps": ["Take the list", "Total on top"],
        "because": "put the total on top",
    })
}

#[tokio::test]
async fn only_a_members_chat_is_offered_the_tools_for_what_it_knows_and_for_jobs() {
    let offered = |tools: Vec<Value>| {
        let names = tools.iter().filter_map(|tool| tool["name"].as_str());
        let of_members = names.filter(|name| {
            name.starts_with("crew_skill_")
                || ["crew_note_change", "crew_team_propose", "crew_until_done"].contains(name)
        });
        let mut of_members: Vec<String> = of_members.map(str::to_string).collect();
        of_members.sort();
        of_members
    };
    assert!(offered(list_tools(handshake_config()).await).is_empty());
    let config = ChildConfig {
        member: true,
        ..handshake_config()
    };
    let of_a_member = offered(list_tools(config).await);
    let all = [
        "crew_note_change",
        "crew_skill_read",
        "crew_skill_save",
        "crew_team_propose",
        "crew_until_done",
    ];
    assert_eq!(of_a_member, all);
}

#[test]
fn a_member_saves_what_the_user_said_and_reads_it_again() {
    let crew = a_member("mcp-skills", "mcp-skills-chat");
    let (harness, configs) = Harness::new(&[("mcp-skills-chat", None)]);
    let ask = |tool: &str, arguments: Value| {
        let call = call(configs[0].clone(), tool, arguments);
        harness.runtime.block_on(call)
    };

    let said = Some("From now on put the total on top");
    let _first = crew.answers("mcp-skills-chat", Some("turn-1"), None, said);
    assert_eq!(ask("crew_skill_save", invoices()).unwrap(), "saved");
    assert_eq!(
        ask("crew_skill_read", json!({})).unwrap(),
        "- Monthly invoices. Use when: the month ends"
    );
    let opened = ask("crew_skill_read", json!({ "skill": NAME })).unwrap();
    assert!(opened.contains("2. Total on top"), "{opened}");
    let another = json!({ "name": "Shop reviews", "when": "a review comes in",
        "steps": ["Thank the writer by name"], "lookOut": ["Never promise money"],
        "otherWork": true });
    let refused = ask("crew_skill_save", another.clone());
    assert_eq!(refused.unwrap_err(), "one_per_message");

    // The next message says nothing of it: the member's own idea.
    let _next = crew.answers("mcp-skills-chat", Some("turn-2"), None, Some("Thanks"));
    assert_eq!(
        ask("crew_skill_save", another).unwrap(),
        "waits for the user's yes at a screen of Troupe; go on without it"
    );
    let unknown = ask("crew_skill_read", json!({ "skill": "Shop reviews" }));
    assert_eq!(unknown.unwrap_err(), "no_such_skill");
}

#[test]
fn skills_are_for_the_member_that_answers_and_for_nobody_else() {
    let crew = a_member("mcp-skills-of", "mcp-skills-of-chat");
    let (harness, configs) = Harness::new(&[
        ("mcp-skills-of-chat", None),
        ("mcp-skills-of-nobody", Some("proj-1")),
    ]);
    let refused = |at: usize, is_only_one: bool| {
        for (tool, arguments) in [
            ("crew_skill_save", invoices()),
            ("crew_skill_read", json!({})),
            ("crew_note_change", json!({ "note": "none" })),
        ] {
            // Its notes are its own also while it gives no answer.
            if tool == "crew_note_change" && at == 0 && is_only_one {
                continue;
            }
            let call = call(configs[at].clone(), tool, arguments);
            let code = harness.runtime.block_on(call).unwrap_err();
            let expected = if at == 1 {
                "not_a_member_chat"
            } else {
                "no_turn"
            };
            assert_eq!(code, expected, "{tool}");
        }
    };
    refused(1, true);
    // It is at work, but no answer to anybody is being given.
    refused(0, true);
    let said = Some("put the total on top");
    let _answer = crew.answers("mcp-skills-of-chat", Some("turn-1"), None, said);
    // A second chat of the same agent at work: nobody knows which one asks.
    let agent = &configs[0].agent_id;
    harness.server().begin_turn(agent, "mcp-skills-of-group");
    refused(0, false);
}

#[test]
fn what_the_user_types_into_a_question_counts_and_what_the_user_picks_does_not() {
    const CHAT: &str = "mcp-skills-ask-chat";
    let crew = a_member("mcp-skills-ask", CHAT);
    let (harness, configs) = Harness::new(&[(CHAT, None)]);
    let _answer = crew.answers(CHAT, Some("turn-1"), None, Some("Make the invoices"));
    let proves_after = |answer: &str| {
        let question = json!({
            "question": "Where?", "options": [{ "label": "Put the total on top" }],
        });
        let asks = call(configs[0].clone(), "ask_user", question);
        let answers = async {
            loop {
                if let Some(id) = harness.server().open_ask_ids().pop() {
                    let answer = Some(vec![answer.to_string()]);
                    return harness.server().answer_ask(&id, answer);
                }
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        };
        let both = async { tokio::join!(asks, answers) };
        let (asked, is_answered) = harness.runtime.block_on(both);
        assert!(asked.is_ok() && is_answered);
        crew.said_in(CHAT).unwrap().proves("put the total on top")
    };
    assert!(!proves_after("Put the total on top"), "the member wrote it");
    assert!(proves_after("Always put the total on top"));
}

#[test]
fn a_member_changes_a_note_of_the_user_only_when_the_user_writes() {
    const CHAT: &str = "mcp-notes-chat";
    let crew = a_member("mcp-notes", CHAT);
    let add = crate::crew::memory::MemoryChange::Add("Total at the end");
    let note = crew.change_memory("mcp-notes", add).unwrap();
    let id = note.notes[0].id.clone();
    let (harness, configs) = Harness::new(&[(CHAT, None)]);
    let ask = |arguments: Value| {
        let call = call(configs[0].clone(), "crew_note_change", arguments);
        harness.runtime.block_on(call)
    };
    let new = json!({ "note": id, "text": "Total on top" });
    assert_eq!(ask(new.clone()).unwrap_err(), "users_note");

    let said = Some("The total goes on top now");
    let _answer = crew.answers(CHAT, Some("turn-1"), None, said);
    assert_eq!(ask(new).unwrap(), "changed");
    let notes = || crew.member_memory("mcp-notes").unwrap().notes;
    assert_eq!(notes()[0].text, "Total on top");
    assert_eq!(ask(json!({ "note": id })).unwrap(), "dropped");
    assert!(notes().is_empty());
    assert_eq!(ask(json!({ "note": id })).unwrap_err(), "unknown_note");
}
