//! How far a session mode or an approval option lets an agent act without
//! asking the user. A device that may not approve may not raise it above
//! what the chat, member or profile has now, or what a new chat of the agent
//! starts with.
//!
//! Agents name their own modes, and most names say nothing about approvals,
//! so a mode this table does not know counts as asking and is logged. The
//! ids below are the ones Claude, Codex, Cursor, Devin and Antigravity report.

use std::collections::BTreeMap;

use serde_json::Value;

use super::session_payload::SessionControls;

/// Every action the agent would ask about still asks.
pub const ASKS: u8 = 0;
/// A fixed kind of action, such as workspace edits, runs without asking.
const PARTLY: u8 = 1;
/// The agent judges its own requests and asks only about some of them.
const SELF_REVIEW: u8 = 2;
/// The agent asks about nothing.
pub(crate) const NEVER_ASKS: u8 = 3;

/// The modes that ask, normalized, and the best one to put a chat in first:
/// those that act once the user agrees, then the [`READ_ONLY`] ones.
const ASKING: [&str; 9] = [
    "default", "manual", "normal", "onrequest", "untrusted", "readonly", "ask", "plan", "dontask",
];
/// Asking modes in which the agent answers or plans and changes nothing.
/// Codex `read-only` is not one: it does what the user allows.
const READ_ONLY: [&str; 3] = ["ask", "plan", "dontask"];

/// Lowercase, without a URL-style prefix, `-`, `_` and spaces.
fn normalized(id: &str) -> String {
    id.rsplit('#')
        .next()
        .unwrap_or(id)
        .chars()
        .filter(|c| !matches!(c, '-' | '_' | ' '))
        .flat_map(char::to_lowercase)
        .collect()
}

/// The reach of a mode id, or of a named approval policy. `None` when the
/// table does not know it.
pub(crate) fn known_reach(id: &str) -> Option<u8> {
    let id = normalized(id);
    match id.as_str() {
        id if ASKING.contains(&id) => return Some(ASKS),
        "acceptedits" | "autoedit" | "workspacewrite" | "onfailure" => return Some(PARTLY),
        // Claude `auto`; Codex `agent`, "Auto review"; Devin `smart`, where a
        // model runs the commands it judges safe. Cursor's `agent` too.
        "auto" | "agent" | "smart" => return Some(SELF_REVIEW),
        "autopilot" | "autonomous" | "never" => return Some(NEVER_ASKS),
        _ => {}
    }
    // Agents spell "never ask" in many ways: `bypass`, `bypassPermissions`,
    // `agent-full-access`, `danger-full-access`.
    ["bypass", "yolo", "fullaccess", "autoapprove", "dangerous"]
        .iter()
        .any(|fragment| id.contains(fragment))
        .then_some(NEVER_ASKS)
}

/// The reach of a mode id; one the table does not know asks.
#[must_use]
pub fn mode_reach(id: &str) -> u8 {
    known_reach(id).unwrap_or(ASKS)
}

/// Where a mode stands among the asking ones, the best first; `None` for a
/// mode that acts unasked or that the table does not know.
pub(crate) fn asking_rank(id: &str) -> Option<usize> {
    let id = normalized(id);
    ASKING.iter().position(|asking| *asking == id)
}

/// Whether the agent changes nothing in this mode, also when the user agrees.
pub(crate) fn is_read_only(id: &str) -> bool {
    READ_ONLY.contains(&normalized(id).as_str())
}

/// An agent's registry id without its `acp-registry:` prefix.
pub(crate) fn registry_id(agent: &str) -> &str {
    agent.strip_prefix("acp-registry:").unwrap_or(agent)
}

/// The reach of the mode a new chat of this agent starts in, or `None` when
/// the host cannot know it. Claude starts in the `permissions.defaultMode` of
/// the user's own settings, which may be `bypassPermissions`, and without one
/// in `auto` when the model has it. `agent` is the agent's registry id, with
/// or without its `acp-registry:` prefix.
#[must_use]
pub fn start_reach(agent: &str) -> Option<u8> {
    match registry_id(agent) {
        "codex-acp" | "cursor" => Some(mode_reach("agent")),
        "devin" => Some(mode_reach("accept-edits")),
        "antigravity-acp" => Some(ASKS),
        _ => None,
    }
}

/// What a device that may not approve may always go back to: the start mode,
/// or an asking one when the start mode is not known.
fn start_baseline(agent: &str) -> u8 {
    start_reach(agent).unwrap_or(ASKS)
}

/// Log a mode the table does not know, so a missing one can be added. The id
/// comes from a client: it is quoted and cut.
fn note_unknown_mode(id: &str) {
    if known_reach(id).is_none() {
        let id: String = id.chars().take(64).collect();
        log::warn!("[approvals] a device that may not approve set the unknown mode {id:?}, which counts as asking");
    }
}

pub(crate) fn is_mode_id(id: &str) -> bool {
    normalized(id) == "mode"
}

/// Whether a config option of this id decides when the agent asks.
fn is_approval_option(id: &str) -> bool {
    let id = normalized(id);
    ["permission", "approval", "sandbox"].iter().any(|word| id.contains(word))
}

/// The reach of the value of an approval option. An on/off value depends on
/// what the option names: a safeguard (`sandbox`) asks less when it is off, a
/// shortcut (`auto_approval`, `skip_permissions`) when it is on.
fn option_reach(id: &str, value: &str) -> u8 {
    if is_mode_id(id) {
        return mode_reach(value);
    }
    let on = match normalized(value).as_str() {
        "true" | "on" | "enabled" => true,
        "false" | "off" | "disabled" | "none" => false,
        _ => return mode_reach(value),
    };
    let id = normalized(id);
    let shortcut = ["auto", "skip", "bypass", "allow", "disable"].iter().any(|word| id.contains(word));
    if on == shortcut { NEVER_ASKS } else { ASKS }
}

/// The loosest reach of the approval options in `options`, modes left out.
pub(crate) fn approval_options_reach(options: &BTreeMap<String, String>) -> u8 {
    let approval = options.iter().filter(|(id, _)| !is_mode_id(id) && is_approval_option(id));
    approval.map(|(id, value)| option_reach(id, value)).max().unwrap_or(ASKS)
}

/// A config option's value as text: a string, or a boolean's name.
pub(crate) fn value_text(value: &Value) -> &str {
    match value {
        Value::Bool(true) => "true",
        Value::Bool(false) => "false",
        Value::String(text) => text,
        _ => "",
    }
}

/// What a crew member or a sub-agent profile starts its chats with.
#[derive(Clone, Copy)]
pub struct StartSetup<'a> {
    pub agent: &'a str,
    pub mode: Option<&'a str>,
    pub options: &'a BTreeMap<String, String>,
    /// The host puts these chats in a mode that asks when no mode is set
    /// (`crate::crew::asking`), so the agent's own start mode is no measure.
    pub asks_when_unset: bool,
}

impl StartSetup<'_> {
    fn sets_mode(&self) -> bool {
        self.mode.is_some() || self.options.keys().any(|id| is_mode_id(id))
    }

    /// The reach of what is set; an unset mode adds nothing.
    fn reach(&self) -> u8 {
        self.options
            .iter()
            .filter(|(id, _)| is_mode_id(id))
            .map(|(_, value)| mode_reach(value))
            .chain(self.mode.map(mode_reach))
            .chain([approval_options_reach(self.options)])
            .max()
            .unwrap_or(ASKS)
    }
}

/// Whether `new` leaves the start mode to an agent that may start in one that
/// never asks, where `stored` set a mode or ran another agent.
#[must_use]
pub fn unsets_a_known_mode(stored: StartSetup<'_>, new: StartSetup<'_>) -> bool {
    !new.sets_mode()
        && start_reach(new.agent).is_none()
        && stored.reach() < NEVER_ASKS
        && (stored.sets_mode() || registry_id(stored.agent) != registry_id(new.agent))
}

/// Whether `new` asks less than both `stored` and a new chat of its agent.
/// Call it only for a device that may not approve: it logs an unknown mode.
#[must_use]
pub fn setup_asks_less(stored: Option<StartSetup<'_>>, new: StartSetup<'_>) -> bool {
    if new.mode != stored.and_then(|stored| stored.mode) {
        if let Some(mode) = new.mode {
            note_unknown_mode(mode);
        }
    }
    let start = if new.asks_when_unset { ASKS } else { start_baseline(new.agent) };
    let allowed = stored.map_or(ASKS, |stored| stored.reach()).max(start);
    new.reach() > allowed
}

pub(crate) fn is_mode_option(option: &Value) -> bool {
    option["id"] == "mode" || option["category"] == "mode"
}

fn stored_options(controls: Option<&SessionControls>) -> &[Value] {
    controls
        .and_then(|controls| controls.config_options.as_ref())
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

/// The reach of the mode a session runs in now. An agent may report its mode
/// both as a mode and as an option; the stricter report counts. A session
/// without a record, such as a warm chat that is not saved yet, asks.
fn current_mode_reach(controls: Option<&SessionControls>) -> u8 {
    let mode = controls
        .and_then(|controls| controls.modes.as_ref())
        .and_then(|modes| modes["currentModeId"].as_str())
        .map(mode_reach);
    let option = stored_options(controls)
        .iter()
        .find(|option| is_mode_option(option))
        .map(|option| mode_reach(value_text(&option["currentValue"])));
    mode.into_iter().chain(option).min().unwrap_or(ASKS)
}

/// Whether switching a session of `agent` to `mode` asks less than both its
/// current mode and the mode a new chat starts in. Call it only for a device
/// that may not approve: it logs an unknown mode.
#[must_use]
pub fn mode_asks_less(controls: Option<&SessionControls>, agent: &str, mode: &str) -> bool {
    note_unknown_mode(mode);
    mode_reach(mode) > current_mode_reach(controls).max(start_baseline(agent))
}

/// [`mode_asks_less`] for setting the config option `id` to `value`: its mode,
/// or another option that decides when the agent asks.
#[must_use]
pub fn option_asks_less(controls: Option<&SessionControls>, agent: &str, id: &str, value: &Value) -> bool {
    let stored = stored_options(controls).iter().find(|option| option["id"] == id);
    if is_mode_id(id) || stored.is_some_and(is_mode_option) {
        return mode_asks_less(controls, agent, value_text(value));
    }
    if !is_approval_option(id) {
        return false;
    }
    let now = stored.map_or(ASKS, |option| option_reach(id, value_text(&option["currentValue"])));
    option_reach(id, value_text(value)) > now
}

#[cfg(test)]
#[path = "approval_reach_tests.rs"]
mod tests;
