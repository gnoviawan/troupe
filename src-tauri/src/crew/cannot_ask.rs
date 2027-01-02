//! Why a turn that must ask first did not start, in the words the user reads.

use super::rooms::AsksFor;
use crate::acp::antigravity_guard::Refusal;
use crate::acp::manager::BackgroundWork;

/// How many running commands a refusal names, and how much of each name.
const NAMED: usize = 3;
const NAME_CHARS: usize = 60;

/// A turn that must ask did not start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CannotAsk {
    /// The member's name.
    pub member: String,
    /// Who has the turn ask; `None` for the member's own setting.
    pub asks_for: Option<AsksFor>,
    /// The member is set to ask too, so that a change of the group alone does
    /// not help.
    pub member_asks: bool,
    pub why: CannotAskWhy,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CannotAskWhy {
    /// Every mode the agent offers that the host can judge acts without
    /// asking.
    NoAskingMode,
    /// The chat is in a mode that never asks. It offers others, but the host
    /// cannot tell whether they ask.
    UnclearModes,
    /// No mode the chat can be put in is known to ask about everything. Only
    /// work the member began by itself needs one.
    NotKnownToAsk,
    /// This option of the chat turns every question off.
    OptionNeverAsks(String),
    /// The same, and the option is saved for the member: turned off only in
    /// the chat, it comes back with the next one.
    SavedOptionNeverAsks(String),
    /// The agent did not switch to this mode.
    NotSet(String),
    /// The modes of the chat could not be read.
    Unreadable,
    /// The chat was opened without the rules that make its agent ask, and
    /// something it started still runs, which a reopen would stop.
    StillWorking(BackgroundWork),
    /// The chat is being closed, or opened again for a turn that was stopped.
    Reopening,
    /// The agent did not take those rules.
    NotReopened,
    /// The agent's saved settings let it act unasked in every mode.
    ActsUnasked(Refusal),
}

impl CannotAsk {
    /// The error code a refused turn carries.
    pub const CODE: &'static str = "CREW_CANNOT_ASK_FIRST";
    /// Why a turn of a group or a routine failed.
    pub const REASON: &'static str = "cannot_ask_first";

    /// Whether the same turn may get through later with nothing changed.
    #[must_use]
    pub fn may_pass(&self) -> bool {
        use CannotAskWhy::{NotReopened, NotSet, Reopening, StillWorking, Unreadable};
        matches!(
            self.why,
            NotSet(_) | Unreadable | StillWorking(_) | Reopening | NotReopened
        )
    }

    /// What it says when Troupe itself sends the turn again.
    #[must_use]
    pub fn tried_again(&self) -> String {
        self.text("Troupe tries again.")
    }

    /// `again` is what happens next where [`Self::may_pass`].
    fn text(&self, again: &str) -> String {
        let member = &self.member;
        let not_sent = match &self.asks_for {
            None => format!("{member} has to ask first, so this was not sent"),
            Some(AsksFor::Group(group)) => {
                format!("The group {group} has {member} ask first, so this was not sent")
            }
            Some(AsksFor::Helper(Some(group))) => format!(
                "A helper of {member} still works for the group {group}, which has it ask \
                 first, so this was not sent"
            ),
            Some(AsksFor::Helper(None)) => format!(
                "A helper of {member} still works, and Troupe cannot tell whether it has to \
                 ask first, so this was not sent"
            ),
            Some(AsksFor::Teammate(name)) => format!(
                "This came from {name}, who asks first, so {member} has to ask too, and this was \
                 not sent"
            ),
            Some(AsksFor::Alone) => {
                format!("{member} asks first in work it starts by itself, so this was not sent")
            }
            Some(AsksFor::Phone) => format!(
                "{member} asks first in work that you wrote on your phone, so this was not sent"
            ),
            Some(AsksFor::Unseen(Some(_))) => format!(
                "You haven't seen what was written in Telegram, so {member} has to ask first, and \
                 this was not sent"
            ),
            Some(AsksFor::Unseen(None)) => format!(
                "Troupe cannot tell whether you have seen what was written in Telegram, so \
                 {member} has to ask first, and this was not sent"
            ),
            Some(AsksFor::Unknown) => format!(
                "Troupe cannot tell which work this goes on with, so {member} has to ask first, \
                 and this was not sent"
            ),
        };
        let instead = self.instead();
        let why = match &self.why {
            CannotAskWhy::NoAskingMode => {
                let more = match &self.asks_for {
                    None => format!("To let it work without asking, {instead}."),
                    Some(_) => format!("Give {member} another agent, or {instead}."),
                };
                format!("{member}'s agent has no mode that asks before it runs commands. {more}")
            }
            CannotAskWhy::UnclearModes => format!(
                "{member}'s chat is in a mode that never asks. Pick another mode there, or \
                 {instead}."
            ),
            CannotAskWhy::NotKnownToAsk => format!(
                "Troupe does not know a mode of {member}'s agent that asks about everything. \
                 Give {member} another agent, or {instead}."
            ),
            CannotAskWhy::OptionNeverAsks(option) => format!(
                "the option {option} lets {member}'s agent act without asking. Turn it off in \
                 {member}'s chat, or {instead}."
            ),
            CannotAskWhy::SavedOptionNeverAsks(option) => format!(
                "the option {option}, which is saved for {member}, lets its agent act without \
                 asking. Turn it off in {member}'s settings and in its chat, or {instead}."
            ),
            CannotAskWhy::NotSet(mode) => format!(
                "{member}'s agent did not switch to its {mode} mode. {again} If that does not \
                 help, {instead}."
            ),
            CannotAskWhy::Unreadable => {
                format!("Troupe could not read which modes {member}'s chat has. {again}")
            }
            CannotAskWhy::StillWorking(work) => format!(
                "{member} still runs {} from before, and its chat has to open again first, which \
                 would stop that. Wait until it is done, or stop it with \"Reload this chat\" in \
                 {member}'s chat. {again}",
                what_runs(work)
            ),
            CannotAskWhy::Reopening => {
                format!("{member}'s chat is just being opened or closed. {again}")
            }
            CannotAskWhy::NotReopened => format!(
                "{member}'s agent did not take the rules that make it ask. {again} If that does \
                 not help, {instead}."
            ),
            CannotAskWhy::ActsUnasked(why) => {
                let remedy = why.remedy();
                let (first, rest) = remedy.split_at(1);
                let first = first.to_uppercase();
                format!("{}. {first}{rest}, or {instead}.", why.cause())
            }
        };
        format!("{not_sent}: {why}")
    }

    /// How the turn gets through without an asking mode.
    fn instead(&self) -> String {
        let member = &self.member;
        match &self.asks_for {
            None => format!("set {member} to \"Just do it\""),
            Some(AsksFor::Group(group)) if self.member_asks => {
                format!("set both the group {group} and {member} to \"Just do it\"")
            }
            Some(AsksFor::Group(group)) => format!("set the group {group} to \"Just do it\""),
            Some(AsksFor::Teammate(name)) if self.member_asks => {
                format!("set both {name} and {member} to \"Just do it\"")
            }
            Some(AsksFor::Teammate(name)) => format!("set {name} to \"Just do it\""),
            Some(AsksFor::Helper(_)) => "wait until that helper is done".to_string(),
            Some(AsksFor::Phone) => format!("write to {member} in Troupe"),
            Some(AsksFor::Unseen(Some(_))) => "read that in Troupe first".to_string(),
            Some(AsksFor::Unseen(None)) => "restart Troupe".to_string(),
            Some(AsksFor::Alone | AsksFor::Unknown) => format!("send {member} a new message"),
        }
    }
}

/// The work in the background, as the user may know it.
fn what_runs(work: &BackgroundWork) -> String {
    let commands = work.commands.iter().take(NAMED);
    let mut parts: Vec<String> = commands.map(|name| short_name(name)).collect();
    let more = work.commands.len().saturating_sub(NAMED);
    match more {
        0 => {}
        1 => parts.push("1 more command".to_string()),
        _ => parts.push(format!("{more} more commands")),
    }
    if work.sub_agent {
        parts.push("a helper".to_string());
    }
    let Some(last) = parts.pop() else {
        return "something in the background".to_string();
    };
    if parts.is_empty() {
        last
    } else {
        format!("{} and {last}", parts.join(", "))
    }
}

fn short_name(name: &str) -> String {
    let line = name.lines().next().unwrap_or_default().trim();
    if line.is_empty() {
        return "a command".to_string();
    }
    let mut short: String = line.chars().take(NAME_CHARS).collect();
    if short.len() < line.len() {
        short.push('…');
    }
    format!("\"{short}\"")
}

impl std::fmt::Display for CannotAsk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text("Send it again."))
    }
}

impl std::error::Error for CannotAsk {}

#[cfg(test)]
#[path = "cannot_ask_tests.rs"]
mod tests;
