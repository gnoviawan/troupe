//! What a host that starts finds of the turn the one before it stopped in,
//! from what the chat saved. A step that may have changed something is never
//! done twice, so whatever is not known to only read counts as one. So does a
//! turn in which the host was killed: what it saved last may be lost.

use std::collections::HashMap;

use serde_json::Value;

use super::TurnEnd;
use crate::acp::session_persistence::PersistedEventRecord;
use crate::acp::subagents::SUBAGENT_META_KEY;
use crate::crew::circles::ended_so;
use crate::crew::requests::Asked;
use crate::crew::rooms::sink::goes_on;

/// The kinds of a step that changes nothing. To fetch may be to send.
const READS: [&str; 2] = ["read", "search"];
/// Tools of the kind `other` that only read, or tell the host how far a job is,
/// by the titles that the agents give them.
const READING_TOOLS: [&str; 5] = [
    "ToolSearch",
    "crew_until_done",
    "crew_look_back",
    "crew_projects",
    "crew_skill_read",
];
const HOST_PREFIXES: [&str; 3] = ["mcp__troupe__", "troupe.", "troupe: "];

/// The newest work of a chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::crew::rooms) struct Left {
    /// The turn that began it.
    pub root: String,
    /// The host sent that one. A person's message in a group is one too.
    pub is_from_host: bool,
    /// Its last turn ran when the host stopped.
    pub was_running: bool,
    /// How it ended. An error counts as a stop of the host, but for the one with
    /// which the host itself stops a member: an agent that a computer ends
    /// first, as it shuts down, is one.
    pub how: TurnEnd,
}

#[derive(Default)]
struct Call<'a> {
    kind: Option<&'a str>,
    title: Option<&'a str>,
    is_plan: bool,
    /// The newest record of the sub-agent it started.
    helper: Option<&'a Value>,
}

impl<'a> Call<'a> {
    fn note(&mut self, tool: &'a Value) {
        self.kind = tool["kind"].as_str().or(self.kind);
        self.title = tool["title"].as_str().or(self.title);
        self.is_plan |= tool["planTool"] == true;
        self.helper = tool["_meta"].get(SUBAGENT_META_KEY).or(self.helper);
    }

    fn only_reads(&self) -> bool {
        if self.helper.is_some() {
            return false;
        }
        let is_named = |title: &str| {
            let of_host = HOST_PREFIXES.iter().find_map(|at| title.strip_prefix(at));
            READING_TOOLS.contains(&of_host.unwrap_or(title))
        };
        match self.kind {
            Some(kind) if READS.contains(&kind) => true,
            None | Some("other" | "think") => self.is_plan || self.title.is_some_and(is_named),
            Some(_) => false,
        }
    }

    fn has_helper_at_work(&self) -> bool {
        let activity = self.helper.and_then(|helper| helper["activity"].as_str());
        matches!(activity, Some("running" | "requires_action"))
    }
}

/// The newest work in `records`, all that a chat saved. `asked` is what the
/// chat asked the person for. An error when it cannot be told.
pub(in crate::crew::rooms) fn left(
    records: &[PersistedEventRecord],
    asked: &[Asked],
) -> Result<Option<Left>, &'static str> {
    let turn_of = |record: &PersistedEventRecord| {
        let turn = record.payload["turnId"].as_str().unwrap_or_default();
        turn.to_string()
    };
    let is_prompt = |record: &PersistedEventRecord| record.type_ == "user_prompt";
    let begins = |record: &PersistedEventRecord| is_prompt(record) && !goes_on(&turn_of(record));
    let Some(prompt) = records.iter().rposition(begins) else {
        let has_turns = records.iter().any(is_prompt);
        return if has_turns {
            Err("nothing says what the last turn goes on with")
        } else {
            Ok(None)
        };
    };
    let root = turn_of(&records[prompt]);
    if root.is_empty() {
        return Err("the last turn has no id");
    }
    let work = &records[prompt..];
    let mut calls: HashMap<&str, Call<'_>> = HashMap::new();
    for record in work {
        let tool = match record.type_.as_str() {
            "tool_call" => &record.payload["toolCall"],
            "tool_call_update" => &record.payload["update"],
            _ => continue,
        };
        if crate::acp::session_trace::is_carrier(tool) {
            continue;
        }
        // A call without an id is one that nobody can look up.
        let id = tool["toolCallId"].as_str().unwrap_or_default();
        calls.entry(id).or_default().note(tool);
    }
    let was_let = |id: &str| {
        let of_it = asked.iter().filter(|asked| asked.call == id);
        // Asked twice, it may have been let through once.
        of_it.map(|asked| asked.was_let).max()
    };
    let acted = |(id, call): (&&str, &Call<'_>)| was_let(id).unwrap_or(!call.only_reads());
    let was_let_in_it = |asked: &Asked| asked.was_let && asked.turn.as_deref() == Some(&*root);
    let had_helpers = calls.values().any(Call::has_helper_at_work);
    let ends = |record: &&PersistedEventRecord| record.type_ == "prompt_complete";
    let last_turn = work.iter().rposition(is_prompt).unwrap_or(0);
    let end = work[last_turn..].iter().rfind(ends);
    let stop = end.and_then(|end| end.payload["stopReason"].as_str());
    let was_killed = match (stop, end) {
        (Some("interrupted"), Some(end)) => end.payload["atClose"] != true,
        (stop, _) => stop.is_none(),
    };
    let may_have_acted = was_killed || calls.iter().any(acted) || asked.iter().any(was_let_in_it);
    let in_circles = end.and_then(|end| ended_so(&end.payload));
    let how = match (stop, in_circles) {
        (_, Some(times)) => TurnEnd::InCircles(times),
        (Some("cancelled"), None) => TurnEnd::Stopped,
        (None | Some("interrupted" | "error" | "timeout" | "crashed"), None) => {
            TurnEnd::CutOff { may_have_acted }
        }
        (Some(_), None) if had_helpers => TurnEnd::CutOff { may_have_acted },
        (Some(_), None) => TurnEnd::Finished,
    };
    Ok(Some(Left {
        is_from_host: records[prompt].payload["origin"].is_object(),
        was_running: matches!(stop, None | Some("interrupted")),
        how,
        root,
    }))
}

#[cfg(test)]
#[path = "left_tests.rs"]
mod tests;
