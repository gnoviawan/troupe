//! One session of the agent, its own or a sub-agent's.

use serde_json::{json, Value};

use super::config::{self, Mode};
use super::prompts::Prompts;
use super::terminals::Terminals;
use super::tool_calls::ToolCalls;
use super::updates::{self, Messages};
use super::Object;

#[derive(Default)]
pub(super) struct Session {
    pub(super) prompts: Prompts,
    /// The host opened it. The others are sub-agents.
    is_open: bool,
    is_replaying: bool,
    /// `_session/read` tells its history. Nothing is open.
    is_reading: bool,
    tool_calls: ToolCalls,
    terminals: Terminals,
    messages: Messages,
    mode: Option<Mode>,
    usage: Object,
    plan: Option<Value>,
}

impl Session {
    /// A session whose history `_session/read` tells.
    pub(super) fn reading() -> Self {
        Self {
            is_open: true,
            is_replaying: true,
            is_reading: true,
            ..Self::default()
        }
    }

    pub(super) fn is_reading(&self) -> bool {
        self.is_reading
    }

    /// The host asked for it again. A replay tells its entities from the start.
    /// The answers of prompts that a close left open.
    pub(super) fn reopen(&mut self, replays: bool) -> Vec<Value> {
        self.is_open = true;
        self.is_replaying = replays;
        self.is_reading = false;
        if replays {
            self.forget_entities();
        }
        std::mem::take(&mut self.prompts).end_all()
    }

    /// The agent answered the host's request for it.
    pub(super) fn opened(&mut self) {
        self.is_open = true;
        self.is_replaying = false;
    }

    fn forget_entities(&mut self) {
        self.tool_calls = ToolCalls::default();
        self.terminals = Terminals::default();
        self.messages = Messages::default();
    }

    pub(super) fn mode_option(&self) -> Option<&str> {
        Some(self.mode.as_ref()?.option.as_str())
    }

    /// Note v1 `options`; the mode update v1 sends when the mode changed.
    pub(super) fn took_options(&mut self, options: &Value) -> Option<Value> {
        let mode = config::mode_of(options)?;
        let changed = self.mode.as_ref() != Some(&mode);
        let update =
            json!({ "sessionUpdate": "current_mode_update", "currentModeId": mode.current });
        self.mode = Some(mode);
        changed.then_some(update)
    }

    /// The answer to `session/new` or `session/resume`, in place, and the
    /// command list v1 sends apart from it. A resumed session without one has
    /// none, and the host may still show an old list.
    pub(super) fn setup_to_v1(&mut self, result: &mut Value, is_resumed: bool) -> Option<Value> {
        let result = result.as_object_mut()?;
        if let Some(options) = result.get("configOptions") {
            let options = config::options_to_v1(options);
            self.took_options(&options);
            if let Some(modes) = config::modes_of(&options) {
                result.insert("modes".to_owned(), modes);
            }
            result.insert("configOptions".to_owned(), options);
        }
        let commands = result
            .remove("availableCommands")
            .or_else(|| is_resumed.then(|| json!([])))?;
        Some(json!({
            "sessionUpdate": "available_commands_update",
            "availableCommands": config::commands_to_v1(&commands),
        }))
    }

    pub(super) fn state(&mut self, update: &Object) -> Vec<Value> {
        let answers = self.prompts.state(update);
        if update.get("state") == Some(&json!("idle")) {
            self.tool_calls.rest();
            self.messages.rest();
        }
        answers
    }

    /// One `session/update` of the agent, other than its state.
    pub(super) fn update(&mut self, mut update: Object, is_claude: bool) -> Vec<Value> {
        let kind = update
            .get("sessionUpdate")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        match kind.as_str() {
            "user_message" | "user_message_chunk" if self.is_open && !self.is_replaying => {
                // The host shows what it sent itself. v1 agents do not echo it.
                if let Some(id) = update.get("messageId").and_then(Value::as_str) {
                    self.prompts.joined(id);
                }
                Vec::new()
            }
            "user_message_chunk" | "agent_message_chunk" | "agent_thought_chunk" => {
                self.messages.chunk(&kind, update).into_iter().collect()
            }
            "user_message" | "agent_message" | "agent_thought" => {
                self.messages.whole(&kind, &update)
            }
            "tool_call_update" => {
                let update = self.tool_calls.patch(update, is_claude);
                self.with_terminals(update)
            }
            "tool_call_content_chunk" => {
                let update = self.tool_calls.append(&update);
                self.with_terminals(update)
            }
            "terminal_update" => self
                .terminals
                .update(&update)
                .map(tool_call_meta)
                .into_iter()
                .collect(),
            "terminal_output_chunk" => self
                .terminals
                .append(&update)
                .map(tool_call_meta)
                .into_iter()
                .collect(),
            "config_option_update" => {
                let options =
                    config::options_to_v1(update.get("configOptions").unwrap_or(&Value::Null));
                let mode = self.took_options(&options);
                update.insert("configOptions".to_owned(), options);
                mode.into_iter().chain([Value::Object(update)]).collect()
            }
            "available_commands_update" => {
                let commands =
                    config::commands_to_v1(update.get("availableCommands").unwrap_or(&Value::Null));
                update.insert("availableCommands".to_owned(), commands);
                vec![Value::Object(update)]
            }
            "usage_update" => updates::usage(&mut self.usage, update)
                .into_iter()
                .collect(),
            "plan_update" => {
                let plan = update.remove("plan").unwrap_or_default();
                let shown = updates::plan(&plan);
                if shown.is_some() {
                    self.plan = Some(plan["planId"].clone());
                }
                shown.into_iter().collect()
            }
            "plan_removed" if self.plan.as_ref() == update.get("planId") => {
                self.plan = None;
                vec![json!({ "sessionUpdate": "plan", "entries": [] })]
            }
            // The host looks up where to fork in a read.
            "cursor_update" if self.is_reading => vec![Value::Object(update)],
            "replay_complete" => {
                self.is_replaying = false;
                Vec::new()
            }
            "session_info_update"
            | "subagent_update"
            | "session_message"
            | "session_message_chunk"
            | "prompt_suggestions_update" => {
                if update.get("_meta").is_some_and(Value::is_null) {
                    update.remove("_meta");
                }
                vec![Value::Object(update)]
            }
            _ => {
                log::debug!("[acp-v2] {kind} has no v1 form, dropped");
                Vec::new()
            }
        }
    }

    /// `update`, with what the terminals it shows have to say.
    fn with_terminals(&mut self, update: Option<Object>) -> Vec<Value> {
        let Some(mut update) = update else {
            return Vec::new();
        };
        let id = update["toolCallId"].as_str().unwrap_or_default().to_owned();
        let shown: Vec<String> = update
            .get("content")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|item| Some(item.get("terminalId")?.as_str()?.to_owned()))
            .collect();
        let mut after = Vec::new();
        for terminal in shown {
            let Some((info, output)) = self.terminals.show(&terminal, &id) else {
                continue;
            };
            let meta = update.entry("_meta").or_insert_with(|| json!({}));
            if let Some(meta) = meta.as_object_mut() {
                meta.extend(info);
            }
            after.extend(output.map(|output| tool_call_meta((id.clone(), output))));
        }
        [Value::Object(update)].into_iter().chain(after).collect()
    }
}

fn tool_call_meta((tool_call, meta): (String, Object)) -> Value {
    json!({
        "sessionUpdate": "tool_call_update",
        "toolCallId": tool_call,
        "_meta": meta,
    })
}
