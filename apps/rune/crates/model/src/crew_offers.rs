//! What a member may do without asking: the rules the host offers after the same yes five times,
//! what was done under one, and what a rule covers in plain words (`docs/api-contracts.md`, "Rule
//! offers" and "Done without asking").

use serde::Deserialize;
use serde_json::Value;
pub use troupe_crew_words::names::plain_label;
use troupe_crew_words::names::{file_work, humanize, plain_tool, runs_commands};

use crate::crew_rules::Rule;

/// "Should Leo do it without asking from now on?", as the host offers it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleOffer {
    pub id: String,
    pub member_id: String,
    /// The plain name of the tool: the rule covers every use of it.
    pub label: String,
    #[serde(default)]
    pub tool_name: Option<String>,
    #[serde(default)]
    pub mcp_server: Option<String>,
    /// The agent's own file tool, for all files in the folder of the chat but the protected ones.
    #[serde(default)]
    pub all_files_in_folder: bool,
    #[serde(default)]
    pub yeses: usize,
    #[serde(default)]
    pub last_at: i64,
}

fn said(name: Option<&String>) -> Option<&str> {
    name.map(|name| name.trim()).filter(|name| !name.is_empty())
}

impl RuleOffer {
    /// What was said yes to, to follow "yes 5 times to".
    fn work(&self) -> String {
        let file = self.tool_name.as_deref().and_then(file_work).filter(|_| self.all_files_in_folder);
        if let Some(work) = file {
            return work.to_owned();
        }
        match said(self.mcp_server.as_ref()) {
            Some(app) => format!("\"{}\" in {}", self.label, humanize(app)),
            None => format!("\"{}\"", self.label),
        }
    }

    #[must_use]
    pub fn question(&self, name: &str) -> String {
        format!("You said yes {} times to {}. Should {name} do it without asking from now on?", self.yeses, self.work())
    }

    /// Exactly what a yes covers, for a member called `name`.
    #[must_use]
    pub fn covers(&self, name: &str) -> String {
        // A rule counts wherever this member works, as the card of a request says too.
        let those = format!("in your chat and in every group, not only the {} you said yes to", self.yeses);
        if self.all_files_in_folder {
            return format!(
                "Covers every file in the folder of {name}'s chat, {those}. Protected files and files anywhere else still ask."
            );
        }
        match said(self.mcp_server.as_ref()) {
            Some(app) => format!(
                "Every time {name} uses \"{}\" in {}, {those}. One that Troupe can't tell is harmless still asks.",
                self.label,
                humanize(app)
            ),
            None if self.tool_name.as_deref().is_some_and(runs_commands) => {
                format!("Covers every command {name} runs, {those}.")
            }
            None => format!("Every time {name} uses \"{}\", {those}.", self.label),
        }
    }

    /// Whether the member already has the rule this offers, and it is on.
    #[must_use]
    pub fn is_allowed(&self, rules: &[Rule]) -> bool {
        rules.iter().any(|rule| {
            rule.enabled
                && rule.member_id == self.member_id
                && rule.matcher.tool_name == self.tool_name
                && rule.matcher.mcp_server == self.mcp_server
        })
    }
}

impl Rule {
    /// The rule's name, in the words Today has for what was done under it.
    #[must_use]
    pub fn title(&self) -> String {
        // The label is the one command the rule came from, and the rule is for every command.
        if self.for_commands() { "Running commands".to_owned() } else { plain_label(&self.label) }
    }

    fn for_commands(&self) -> bool {
        said(self.matcher.mcp_server.as_ref()).is_none()
            && said(self.matcher.tool_name.as_ref())
                .is_some_and(|tool| self.matcher.kind.as_deref() == Some("execute") || runs_commands(tool))
    }

    /// Whether it lets the agent change files in any folder. One made from an offer is for the folder of
    /// its chat only.
    #[must_use]
    pub fn changes_files_anywhere(&self) -> bool {
        self.enabled
            && !self.offered
            && !self.for_commands()
            && said(self.matcher.mcp_server.as_ref()).is_none()
            && matches!(said(self.matcher.tool_name.as_ref()), Some("Edit" | "Write"))
    }

    /// What the rule lets through, whatever its label says: a label made by hand is the title of
    /// the one request it came from. None when the host did not say what the rule matches.
    #[must_use]
    pub fn covers(&self) -> Option<String> {
        let tool = said(self.matcher.tool_name.as_ref());
        if let Some(app) = said(self.matcher.mcp_server.as_ref()).map(humanize) {
            return Some(match tool {
                Some(tool) => format!("Covers every \"{}\" in {app}", plain_tool(tool)),
                None => format!("Covers everything in {app}"),
            });
        }
        let tool = tool?;
        if self.for_commands() {
            return Some("Covers every command".to_owned());
        }
        Some(match file_work(tool) {
            Some(work) if self.offered => format!("Covers {work} in the folder of the chat"),
            Some(work) => format!("Covers {work} in any folder"),
            None => format!("Covers every \"{}\"", plain_tool(tool)),
        })
    }
}

/// What a member did without asking because of one rule, or with one tool when none is known.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DoneAlone {
    pub member_id: String,
    #[serde(default)]
    pub rule_id: Option<String>,
    pub label: String,
    pub count: usize,
    #[serde(default)]
    pub last_at: i64,
}

impl DoneAlone {
    /// Names the group in every read, whatever its place is.
    #[must_use]
    pub fn key(&self) -> String {
        self.rule_id.clone().unwrap_or_else(|| format!("{}-{}", self.member_id, self.label))
    }

    /// "Label mail", "Reading files".
    #[must_use]
    pub fn title(&self) -> String {
        plain_label(&self.label)
    }

    /// "8 times".
    #[must_use]
    pub fn times(&self) -> String {
        if self.count == 1 { "once".to_owned() } else { format!("{} times", self.count) }
    }
}

/// The groups of a `crew_done_alone` reply, newest first. Tools of one name with no rule behind
/// them read the same, so they are one group.
#[must_use]
pub fn done_alone(value: &Value) -> Option<Vec<DoneAlone>> {
    let mut out: Vec<DoneAlone> = Vec::new();
    for group in value.get("groups")?.as_array()? {
        let Ok(group) = DoneAlone::deserialize(group) else { continue };
        match out.iter_mut().find(|known| known.key() == group.key()) {
            Some(known) => known.count += group.count,
            None => out.push(group),
        }
    }
    Some(out)
}

#[cfg(test)]
#[path = "crew_offers_tests.rs"]
mod tests;
