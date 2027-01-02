//! Short conversations recorded from the real adapters on the v2 wire
//! (Claude 0.120.1, Codex 2.17.0), with names, paths and ids replaced. Every
//! test puts a whole one through the bridge and looks at what the host reads.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use agent_client_protocol::v1::schema::{
    LoadSessionResponse, NewSessionResponse, PromptResponse, RequestPermissionRequest,
    SessionNotification, SetSessionConfigOptionResponse,
};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

use super::Bridge;

/// Updates the host reads as raw JSON, before the v1 types.
const RAW_UPDATES: [&str; 2] = ["subagent_update", "session_message"];

struct Replayed {
    to_host: Vec<Value>,
    to_agent: Vec<Value>,
    /// The method of each request the host sent, by id.
    asked: Vec<(Value, String)>,
}

fn replay(recording: &str) -> Replayed {
    let mut lines = recording
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).expect("a JSON line"));
    let initialized = lines.next().expect("the initialize answer");
    let mut bridge =
        Bridge::for_agent(&initialized["m"]["result"], Arc::new(|_, _| None)).expect("a v2 agent");
    let mut replayed = Replayed {
        to_host: Vec::new(),
        to_agent: Vec::new(),
        asked: Vec::new(),
    };
    for mut line in lines {
        let message = line["m"].take();
        if line["from"] == "agent" {
            replayed.to_host.extend(bridge.agent_says(message));
            continue;
        }
        if let Some(method) = message["method"].as_str() {
            replayed
                .asked
                .push((message["id"].clone(), method.to_owned()));
        }
        let out = bridge.host_says(message);
        replayed.to_host.extend(out.to_host);
        replayed.to_agent.extend(out.to_agent);
    }
    replayed
}

fn reads_as<T: DeserializeOwned>(value: &Value) {
    if let Err(error) = serde_json::from_value::<T>(value.clone()) {
        panic!(
            "{} does not read {value}: {error}",
            std::any::type_name::<T>()
        );
    }
}

impl Replayed {
    /// Every message the host gets is one its v1 types read.
    fn assert_is_v1(&self) {
        for message in &self.to_host {
            let params = &message["params"];
            match message["method"].as_str() {
                Some("session/update") => {
                    let kind = params["update"]["sessionUpdate"].as_str().expect("a kind");
                    if !RAW_UPDATES.contains(&kind) {
                        reads_as::<SessionNotification>(params);
                    }
                }
                Some("session/request_permission") => reads_as::<RequestPermissionRequest>(params),
                Some(other) => panic!("unexpected {other}"),
                None if message.get("error").is_some() => {}
                None => {
                    let asked = self.asked.iter().find(|(id, _)| *id == message["id"]);
                    let result = &message["result"];
                    match asked.expect("an answer to a request").1.as_str() {
                        "session/new" => reads_as::<NewSessionResponse>(result),
                        "session/load" => reads_as::<LoadSessionResponse>(result),
                        "session/prompt" => reads_as::<PromptResponse>(result),
                        "session/set_config_option" => {
                            reads_as::<SetSessionConfigOptionResponse>(result);
                        }
                        "session/close" => {}
                        other => panic!("unexpected answer to {other}"),
                    }
                }
            }
        }
    }

    fn updates(&self) -> impl Iterator<Item = (&str, &Value)> + '_ {
        self.to_host
            .iter()
            .filter(|message| message["method"] == "session/update")
            .map(|message| {
                let params = &message["params"];
                (params["sessionId"].as_str().unwrap(), &params["update"])
            })
    }

    fn of_kind(&self, kind: &str) -> Vec<&Value> {
        self.updates()
            .map(|(_, update)| update)
            .filter(|update| update["sessionUpdate"] == kind)
            .collect()
    }

    /// The answers to prompts, and where each came among the host's messages.
    fn answers(&self) -> Vec<(usize, &Value)> {
        let is_prompt = |id: &Value| {
            self.asked
                .iter()
                .any(|(asked, method)| asked == id && method == "session/prompt")
        };
        self.to_host
            .iter()
            .enumerate()
            .filter(|(_, message)| message.get("method").is_none() && is_prompt(&message["id"]))
            .collect()
    }

    fn stop_reasons(&self) -> Vec<(u64, &str)> {
        self.answers()
            .into_iter()
            .map(|(_, answer)| {
                let reason = answer["result"]["stopReason"].as_str();
                (answer["id"].as_u64().unwrap(), reason.unwrap_or("error"))
            })
            .collect()
    }

    /// What tool calls went through: a status, or something of their command.
    fn tool_story(&self) -> Vec<String> {
        self.updates()
            .filter_map(|(_, update)| {
                let call = update["toolCallId"].as_str()?;
                let mut story = match update["sessionUpdate"].as_str()? {
                    "tool_call" => format!("{call} starts"),
                    _ => call.to_owned(),
                };
                let meta = &update["_meta"];
                if let Some(status) = update["status"].as_str() {
                    story.push_str(&format!(" {status}"));
                }
                if meta["terminal_info"].is_object() {
                    story.push_str(" shows a command");
                }
                if let Some(data) = meta["terminal_output_delta"]["data"].as_str() {
                    story.push_str(&format!(" {data:?}"));
                }
                if meta["terminal_exit"].is_object() {
                    story.push_str(&format!(" exit {}", meta["terminal_exit"]["exit_code"]));
                }
                (story != call).then_some(story)
            })
            .collect()
    }

    fn diffs(&self) -> Vec<(Option<&str>, &str)> {
        self.updates()
            .filter_map(|(_, update)| update["content"].as_array())
            .flatten()
            .filter(|item| item["type"] == "diff")
            .map(|diff| (diff["oldText"].as_str(), diff["newText"].as_str().unwrap()))
            .collect()
    }
}

#[test]
fn claude_edits_a_file_and_replays_it() {
    let edit = replay(include_str!("recordings/claude-edit.jsonl"));
    edit.assert_is_v1();
    let run = [
        "call-1 starts pending",
        "call-1 completed",
        "call-2 starts pending",
        "call-3 starts pending shows a command",
        "call-2 completed",
        "call-3 \"two\"",
        "call-3 exit 0",
        "call-3 completed",
    ];
    // The replay tells the same story from the start.
    assert_eq!(edit.tool_story(), [run, run].concat());
    assert_eq!(edit.diffs(), [(None, "one\n"), (Some("one\n"), "two\n")]);
    let tools: Vec<&Value> = edit
        .of_kind("tool_call")
        .iter()
        .map(|call| &call["_meta"]["claudeCode"]["toolName"])
        .collect();
    assert_eq!(tools, ["Write", "Edit", "Bash", "Write", "Edit", "Bash"]);

    assert_eq!(edit.stop_reasons(), [(5, "end_turn")]);
    let (_, answer) = edit.answers()[0];
    assert_eq!(
        answer["result"]["usage"],
        json!({
            "totalTokens": 114453, "inputTokens": 6, "outputTokens": 518,
            "cachedReadTokens": 89452, "cachedWriteTokens": 24477,
        })
    );
    assert_eq!(
        answer["result"]["_meta"]["quota"]["model_usage"][0]["model"],
        "claude-haiku-5-5"
    );
}

#[test]
fn the_user_message_reaches_the_host_only_in_a_replay() {
    for recording in [
        include_str!("recordings/claude-edit.jsonl"),
        include_str!("recordings/codex-edit.jsonl"),
    ] {
        let edit = replay(recording);
        let (answered, _) = edit.answers()[0];
        let echoes: Vec<usize> = edit
            .to_host
            .iter()
            .enumerate()
            .filter(|(_, message)| {
                message["params"]["update"]["sessionUpdate"] == "user_message_chunk"
            })
            .map(|(at, _)| at)
            .collect();
        assert_eq!(echoes.len(), 1);
        assert!(echoes[0] > answered);
    }
}

#[test]
fn codex_edits_a_file_and_replays_it() {
    let edit = replay(include_str!("recordings/codex-edit.jsonl"));
    edit.assert_is_v1();
    assert_eq!(
        edit.tool_story(),
        [
            "call-1 starts in_progress",
            "call-1 completed",
            "call-2 starts in_progress",
            "call-2 completed",
            "call-3 starts in_progress shows a command",
            "call-3 \"two\\n\" exit 0",
            "call-3 completed",
            "call-1 starts completed",
            "call-2 starts completed",
            "call-3 starts completed shows a command",
            "call-3 \"two\\n\" exit 0",
        ]
    );
    let changes = [(None, "one\n"), (Some("one\n"), "two\n")];
    assert_eq!(edit.diffs(), [changes, changes].concat());
    let (_, answer) = edit.answers()[0];
    assert_eq!(answer["result"]["stopReason"], "end_turn");
    assert_eq!(answer["result"]["usage"]["cachedReadTokens"], 47917);
}

#[test]
fn a_chat_opens_with_its_modes_and_commands() {
    for (recording, mode) in [
        (include_str!("recordings/claude-edit.jsonl"), "default"),
        (include_str!("recordings/codex-edit.jsonl"), "read-only"),
    ] {
        let edit = replay(recording);
        let opened = edit
            .to_host
            .iter()
            .position(|message| message["id"] == 2 && message.get("method").is_none())
            .expect("the session/new answer");
        let result = &edit.to_host[opened]["result"];
        assert_eq!(result["configOptions"][0]["id"], "model");
        assert!(result["modes"]["availableModes"][0]["id"].is_string());
        let commands = &edit.to_host[opened + 1]["params"]["update"];
        assert_eq!(commands["sessionUpdate"], "available_commands_update");
        assert_eq!(commands["availableCommands"].as_array().unwrap().len(), 2);

        let modes = edit.of_kind("current_mode_update");
        assert_eq!(modes.len(), 1, "one switch, one update");
        assert_eq!(modes[0]["currentModeId"], mode);
    }
}

#[test]
fn a_permission_names_its_tool_call() {
    let edit = replay(include_str!("recordings/codex-edit.jsonl"));
    let asked: Vec<&Value> = edit
        .to_host
        .iter()
        .filter(|message| message["method"] == "session/request_permission")
        .map(|message| &message["params"]["toolCall"])
        .collect();
    let titles: Vec<&Value> = asked.iter().map(|call| &call["title"]).collect();
    assert_eq!(
        titles,
        [
            "Edit files",
            "Edit files",
            "cat hello.txt && touch made.txt"
        ]
    );
    assert!(asked.iter().all(|call| call["status"] == "pending"));
    // The host's answers go back as they are.
    let answer = json!({ "outcome": { "outcome": "selected", "optionId": "allow_once" } });
    let allowed = edit
        .to_agent
        .iter()
        .filter(|message| message["result"] == answer);
    assert_eq!(allowed.count(), 3);
}

/// Prompt 5 is cancelled while it runs, 6 and 7 are sent together, 8 is
/// cancelled before the agent takes it.
#[test]
fn every_prompt_of_a_cancelled_chat_gets_one_answer() {
    for recording in [
        include_str!("recordings/claude-cancel.jsonl"),
        include_str!("recordings/codex-cancel.jsonl"),
    ] {
        let cancel = replay(recording);
        cancel.assert_is_v1();
        assert_eq!(
            cancel.stop_reasons(),
            [
                (5, "cancelled"),
                (6, "end_turn"),
                (7, "end_turn"),
                (8, "cancelled")
            ]
        );
        let counted: Vec<bool> = cancel
            .answers()
            .iter()
            .map(|(_, answer)| answer["result"]["usage"]["totalTokens"].as_u64() > Some(0))
            .collect();
        assert_eq!(
            counted,
            [false, false, true, false],
            "shared work counts once"
        );
    }
}

#[test]
fn a_background_command_of_claude_ends_after_the_turn() {
    let chat = replay(include_str!("recordings/claude-background.jsonl"));
    chat.assert_is_v1();
    let story = chat.tool_story();
    assert_eq!(story[0], "call-1 starts pending shows a command");
    assert!(story[1].starts_with("call-1 \"Command running in background"));
    // Over without an exit: what tells the host it runs on.
    assert_eq!(
        story[2..],
        [
            "call-1 completed",
            "call-1 \"\\nfinished\\n\"",
            "call-1 exit null"
        ]
    );
    assert_eq!(chat.stop_reasons(), [(5, "end_turn")]);
    let (answered, _) = chat.answers()[0];
    let exit = chat.to_host.iter().position(|message| {
        message
            .pointer("/params/update/_meta/terminal_exit")
            .is_some()
    });
    assert!(exit.expect("an exit") > answered);
}

#[test]
fn a_background_command_of_codex_ends_after_the_turn() {
    let chat = replay(include_str!("recordings/codex-background.jsonl"));
    chat.assert_is_v1();
    assert_eq!(
        chat.tool_story(),
        [
            "call-1 starts in_progress shows a command",
            "call-1 \"finished\\n\"",
            "call-1 exit null",
            "call-1 exit 0",
            "call-1 completed",
        ]
    );
    assert_eq!(chat.stop_reasons(), [(5, "end_turn")]);
}

#[test]
fn a_subagent_keeps_its_own_session() {
    let chat = replay(include_str!("recordings/claude-subagent.jsonl"));
    chat.assert_is_v1();
    let states: Vec<&Value> = chat
        .of_kind("subagent_update")
        .iter()
        .map(|update| &update["state"]["state"])
        .collect();
    assert_eq!(states, ["running", "idle"]);
    assert_eq!(chat.of_kind("session_message").len(), 3);
    let (session, call) = chat
        .updates()
        .find(|(_, update)| update["sessionUpdate"] == "tool_call")
        .expect("the tool call of the sub-agent");
    assert_eq!(session, "session-2");
    assert_eq!(call["_meta"]["claudeCode"]["toolName"], "Bash");
    assert!(call["_meta"]["claudeCode"]["parentToolUseId"].is_string());
    // The idle of the sub-agent is not the end of the turn.
    assert_eq!(chat.stop_reasons(), [(5, "end_turn")]);
}

#[test]
fn a_subagent_of_codex_keeps_its_own_session() {
    let chat = replay(include_str!("recordings/codex-subagent.jsonl"));
    chat.assert_is_v1();
    let calls: Vec<(&str, &str)> = chat
        .updates()
        .filter(|(_, update)| update["sessionUpdate"] == "tool_call")
        .map(|(session, call)| (session, call["title"].as_str().unwrap()))
        .collect();
    assert_eq!(
        calls,
        [
            ("session-1", "Wait for agent activity"),
            ("session-2", "echo hi")
        ]
    );
    assert_eq!(
        chat.tool_story(),
        [
            "call-1 starts in_progress",
            "call-2 starts in_progress shows a command",
            "call-2 \"hi\\n\" exit 0",
            "call-2 completed",
            "call-1 completed",
        ]
    );
    assert_eq!(chat.stop_reasons(), [(5, "end_turn")]);
}
