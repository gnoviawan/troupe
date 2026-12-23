//! How much a teammate's agent asks before it acts, from its mode, its approval options and the
//! mode a new chat of it starts in. The names are the ones the host's
//! `src-tauri/src/acp/approval_reach.rs` knows. Agents name modes as they like, so a name that is
//! not there says nothing.

use serde_json::Value;

use crate::crew::CrewMemberView;

/// From the most careful to the least.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Asks {
    /// It does not ask: what it may not do is refused.
    Refuses,
    First,
    /// Nothing here says how much it asks.
    Unsaid,
    /// It does some things unasked: edits, or what it judges safe.
    SomeThings,
    Never,
}

/// Lowercase, without a URL-style prefix, `-`, `_` and spaces.
pub(crate) fn normalized(id: &str) -> String {
    id.rsplit('#').next().unwrap_or(id).chars().filter(|c| !matches!(c, '-' | '_' | ' ')).flat_map(char::to_lowercase).collect()
}

/// What a session mode or an approval policy says.
#[must_use]
pub fn mode_asks(mode: &str) -> Asks {
    let mode = normalized(mode);
    match mode.as_str() {
        "default" | "manual" | "normal" | "plan" | "ask" | "readonly" | "onrequest" | "untrusted" => Asks::First,
        "dontask" => Asks::Refuses,
        "acceptedits" | "autoedit" | "workspacewrite" | "onfailure" | "auto" | "agent" | "smart" => Asks::SomeThings,
        "autopilot" | "autonomous" | "never" => Asks::Never,
        _ if ["bypass", "yolo", "fullaccess", "autoapprove", "dangerous"].iter().any(|part| mode.contains(part)) => Asks::Never,
        _ => Asks::Unsaid,
    }
}

/// What a config option says. None for one that does not decide when the agent asks. An on/off
/// value depends on what it names: a shortcut (`skip_permissions`) asks when it is off, a
/// safeguard (`sandbox`) when it is on.
#[must_use]
pub fn option_asks(id: &str, value: &str) -> Option<Asks> {
    let id = normalized(id);
    if id == "mode" {
        return Some(mode_asks(value));
    }
    if !["permission", "approval", "sandbox"].iter().any(|word| id.contains(word)) {
        return None;
    }
    let on = match normalized(value).as_str() {
        "true" | "on" | "enabled" => true,
        "false" | "off" | "disabled" | "none" => false,
        _ => return Some(mode_asks(value)),
    };
    let shortcut = ["auto", "skip", "bypass", "allow", "disable"].iter().any(|word| id.contains(word));
    Some(if on == shortcut { Asks::Never } else { Asks::First })
}

/// What a new chat of this agent does before anybody picks a mode. None is known to ask: an
/// agent's own settings can start it in a mode that does not.
#[must_use]
pub fn start_asks(agent: &str) -> Asks {
    match agent.strip_prefix("acp-registry:").unwrap_or(agent) {
        "codex-acp" | "cursor" | "devin" => Asks::SomeThings,
        _ => Asks::Unsaid,
    }
}

/// What a teammate on `agent` does with this mode and these options. The least careful one counts.
pub fn setup_asks<'a>(agent: &str, mode: Option<&str>, options: impl IntoIterator<Item = (&'a str, &'a str)>) -> Asks {
    let mut mode = mode.filter(|mode| !mode.is_empty()).map(mode_asks);
    let mut rest = None;
    for (id, value) in options {
        let said = option_asks(id, value);
        let slot = if normalized(id) == "mode" { &mut mode } else { &mut rest };
        *slot = said.max(*slot);
    }
    let mode = mode.unwrap_or_else(|| start_asks(agent));
    rest.map_or(mode, |rest| mode.max(rest))
}

/// [`setup_asks`] of a member as the host lists them.
#[must_use]
pub fn member_asks(member: &CrewMemberView) -> Asks {
    let brain = member.rest.get("brain").unwrap_or(&Value::Null);
    let words = |key: &str| brain.get(key).and_then(Value::as_str);
    let options = brain.get("configOptions").and_then(Value::as_object).into_iter().flatten();
    setup_asks(
        words("agentId").unwrap_or_default(),
        words("mode"),
        options.filter_map(|(id, value)| Some((id.as_str(), value.as_str()?))),
    )
}

#[cfg(test)]
#[path = "crew_asks_tests.rs"]
mod tests;
