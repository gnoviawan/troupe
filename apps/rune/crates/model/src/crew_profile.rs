//! Hiring from a sub-agent profile: what a teammate copies from one. A copy stays a copy: later
//! edits to the profile do not reach the teammate. A mode is copied only when it is known to ask
//! before acting; the rest is left out and named, so the form can say so.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::settings::subagents::{self as rules, Object};

/// One profile the hire form offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub id: String,
    pub agent_id: String,
    /// The agent's name. None when that agent is not installed on this host.
    pub agent_name: Option<String>,
    pub model: String,
    /// The session mode, when it is known to ask first.
    pub mode: Option<String>,
    /// Config options, without one that decides what runs unasked and is not known to ask.
    pub options: BTreeMap<String, String>,
    pub description: String,
    /// What was not copied, in words: "allow everything", "the auto mode".
    pub left_out: Vec<String>,
}

fn words(profile: &Object, key: &str) -> String {
    profile.get(key).and_then(Value::as_str).unwrap_or_default().trim().to_owned()
}

/// Lowercase, without a URL-style prefix, `-`, `_` and spaces.
fn normalized(id: &str) -> String {
    id.rsplit('#').next().unwrap_or(id).chars().filter(|c| !matches!(c, '-' | '_' | ' ')).flat_map(char::to_lowercase).collect()
}

/// A session mode or approval policy that asks before acting: the ids the host's `ASKS` level
/// names (`src-tauri/src/acp/approval_reach.rs`). Agents name modes as they like, so one this
/// list does not know counts as acting unasked.
fn asks_first(mode: &str) -> bool {
    matches!(
        normalized(mode).as_str(),
        "default" | "manual" | "normal" | "plan" | "ask" | "readonly" | "onrequest" | "untrusted" | "dontask"
    )
}

/// Whether a config option may be copied. One that decides when the agent asks must be known to
/// ask: a shortcut (`skip_permissions`) when it is off, a safeguard (`sandbox`) when it is on.
fn option_asks_first(id: &str, value: &str) -> bool {
    let id = normalized(id);
    if id != "mode" && !["permission", "approval", "sandbox"].iter().any(|word| id.contains(word)) {
        return true;
    }
    let on = match normalized(value).as_str() {
        "true" | "on" | "enabled" => true,
        "false" | "off" | "disabled" | "none" => false,
        _ => return asks_first(value),
    };
    id != "mode" && on != ["auto", "skip", "bypass", "allow", "disable"].iter().any(|word| id.contains(word))
}

impl Profile {
    fn of(view: &Object) -> Option<Profile> {
        // Every agent has a profile the host makes up. It holds nothing "Runs on" does not.
        if view.get("implicit") == Some(&json!(true)) {
            return None;
        }
        let (id, agent_id) = (words(view, "id"), words(view, "agentId"));
        if id.is_empty() || agent_id.is_empty() {
            return None;
        }
        let all: BTreeMap<String, String> = view
            .get("configOptions")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned())))
            .collect();
        let (options, dropped): (BTreeMap<String, String>, BTreeMap<String, String>) =
            all.into_iter().partition(|(key, value)| option_asks_first(key, value));
        let mode = words(view, "mode");
        let (mode, lax) = if mode.is_empty() || asks_first(&mode) { (mode, String::new()) } else { (String::new(), mode) };
        let mut left_out = Vec::new();
        if words(view, "approvals") == "allowAll" {
            left_out.push("allow everything".to_owned());
        }
        if !lax.is_empty() {
            left_out.push(format!("the {lax} mode"));
        }
        for (key, value) in &dropped {
            let words = if normalized(key) == "mode" { format!("the {value} mode") } else { format!("{key} {value}") };
            if !left_out.contains(&words) {
                left_out.push(words);
            }
        }
        Some(Profile {
            agent_name: view.get("agentName").and_then(Value::as_str).map(str::to_owned),
            model: words(view, "model"),
            mode: Some(mode).filter(|mode| !mode.is_empty()),
            description: words(view, "description"),
            left_out,
            id,
            agent_id,
            options,
        })
    }

    #[must_use]
    pub fn installed(&self) -> bool {
        self.agent_name.is_some()
    }

    /// The agent's name, else a short form of its id.
    #[must_use]
    pub fn agent_label(&self) -> String {
        self.agent_name.clone().unwrap_or_else(|| rules::agent_short_name(&self.agent_id))
    }

    /// Puts the copy on a new member's record: where it came from, and, while the member still
    /// runs on the profile's agent, that agent's mode and options. The form owns the rest.
    pub fn fill(&self, member: &mut Value) {
        member["fromProfile"] = json!(self.id);
        if member["brain"]["agentId"].as_str() == Some(self.agent_id.as_str()) {
            member["brain"]["mode"] = json!(self.mode);
            member["brain"]["configOptions"] = json!(self.options);
        }
    }
}

/// The profiles of a `subagent_settings_get` view, in the host's order.
#[must_use]
pub fn profiles(view: &Value) -> Vec<Profile> {
    rules::profiles_of(view).iter().filter_map(Profile::of).collect()
}

/// "reviewer, docs-writer, triage", then how many more.
#[must_use]
pub fn names(profiles: &[Profile]) -> String {
    const NAMED: usize = 3;
    let mut out = profiles.iter().take(NAMED).map(|p| p.id.as_str()).collect::<Vec<_>>().join(", ");
    if let Some(more) = profiles.len().checked_sub(NAMED).filter(|more| *more > 0) {
        out.push_str(&format!(" and {more} more"));
    }
    out
}

#[cfg(test)]
#[path = "crew_profile_tests.rs"]
mod tests;
