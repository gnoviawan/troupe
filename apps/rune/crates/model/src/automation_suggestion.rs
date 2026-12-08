//! The automation suggestion a chat offers above its composer after a repeated ask
//! (`ChatAutomationSuggestion.tsx`, `use-chat-automation-suggestion.ts`,
//! `AutomationSuggestionCard.tsx`, `suggestion-snooze.ts`, `automation-suggestion-launch.ts`).
//! After the user sends a prompt in a chat, the host is asked whether it repeats an ask; on a
//! hit the chat shows one card, at most once per chat. "Not now" hides it on this device for a
//! day.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::acp::types::{ChatMessage, Role};

/// "Not now" hides a suggestion of one project on this device for a day (`SNOOZE_MS`).
pub const SNOOZE_MS: f64 = 24.0 * 60.0 * 60.0 * 1000.0;

/// Where this device keeps its snoozes, React's `localStorage` key (`STORAGE_KEY`), under the
/// host store's device scope.
pub const SNOOZES_STORAGE_KEY: &str = "termul.automation-suggestion-snoozes";

/// An ask the user repeated across chats on several days (`AutomationSuggestion`).
#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub fingerprint: String,
    pub representative: String,
    pub days: f64,
    pub cadence_label: String,
}

/// `parseSuggestionMatch`: the suggestion a match reply names, `Ok(None)` for `null`, or
/// `Err` for a reply of the wrong shape.
pub fn parse_match(reply: &Value) -> Result<Option<Suggestion>, &'static str> {
    if reply.is_null() {
        return Ok(None);
    }
    let field = |key: &str| reply.get(key).and_then(Value::as_str).map(str::to_owned);
    let cadence = reply.get("cadence").ok_or("match.cadence")?;
    Ok(Some(Suggestion {
        fingerprint: field("fingerprint").ok_or("match.fingerprint")?,
        representative: field("representative").ok_or("match.representative")?,
        days: reply.get("days").and_then(Value::as_f64).ok_or("match.days")?,
        cadence_label: cadence.get("label").and_then(Value::as_str).ok_or("match.cadence.label")?.to_owned(),
    }))
}

fn count(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 { format!("{}", n as i64) } else { n.to_string() }
}

/// `suggestionCopy`: the card's sentence.
#[must_use]
pub fn copy(s: &Suggestion) -> String {
    format!(
        "You've asked something like \u{201c}{}\u{201d} on {} days (usually {}). Make it a background automation?",
        s.representative,
        count(s.days),
        s.cadence_label
    )
}

/// `suggestionPrompt`: what "Create automation" asks the new chat's agent.
#[must_use]
pub fn prompt(s: &Suggestion) -> String {
    format!(
        "Turn this repeated request into a scheduled background automation: \u{ab}{}\u{bb}. I've asked it on {} days, usually {}. Ask me at most 3 questions with your question tool (schedule, where results go), then build it with the automation tools and propose it.",
        s.representative,
        count(s.days),
        s.cadence_label
    )
}

/// The chat's last user message that is not a sub-agent update (`lastUserMessage`): its id,
/// whether this client sent it (`sentHere`) and its text blocks joined (`promptText`).
#[must_use]
pub fn last_user_prompt(messages: &[ChatMessage]) -> Option<(String, bool, String)> {
    let message = messages.iter().rev().find(|m| m.role == Role::User && !m.rest.get("subagentUpdate").is_some_and(|v| !v.is_null() && v != &Value::Bool(false)))?;
    let text = message
        .blocks
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|b| b.get("text").and_then(Value::as_str).filter(|t| !t.is_empty()))
        .collect::<Vec<_>>()
        .join("\n");
    let sent_here = message.rest.get("sentHere") == Some(&Value::Bool(true));
    Some((message.id.clone(), sent_here, text.trim().to_owned()))
}

/// The snoozes of this device: `projectId:fingerprint` to the time each ends.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snoozes(pub BTreeMap<String, f64>);

fn snooze_key(project_id: &str, fingerprint: &str) -> String {
    format!("{project_id}:{fingerprint}")
}

impl Snoozes {
    /// `snooze`: expired ones go, this one ends a day from `now`.
    pub fn snooze(&mut self, project_id: &str, fingerprint: &str, now: f64) {
        self.0.retain(|_, end| *end > now);
        self.0.insert(snooze_key(project_id, fingerprint), now + SNOOZE_MS);
    }

    /// `load`: the saved map, numbers only; anything else reads as no snoozes. A snooze made
    /// on this screen before the read keeps the later end.
    pub fn restore(&mut self, saved: Option<&Value>) {
        let Some(Value::Object(map)) = saved else { return };
        for (key, end) in map {
            if let Some(end) = end.as_f64() {
                let kept = self.0.entry(key.clone()).or_insert(end);
                *kept = kept.max(end);
            }
        }
    }

    /// The map as React stores it: `{ "projectId:fingerprint": endMs }`.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::Object(self.0.iter().map(|(k, end)| (k.clone(), Value::from(*end))).collect())
    }

    /// `isSnoozed`.
    #[must_use]
    pub fn is_snoozed(&self, project_id: &str, fingerprint: &str, now: f64) -> bool {
        self.0.get(&snooze_key(project_id, fingerprint)).copied().unwrap_or(0.0) > now
    }

    /// The soonest snooze end after `now`: a card hidden until then shows again.
    #[must_use]
    pub fn next_end(&self, now: f64) -> Option<f64> {
        self.0.values().copied().filter(|end| *end > now).reduce(f64::min)
    }
}

/// Every chat's offer: which chats already showed a card, which prompts the host answered,
/// and the card each chat shows now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Offers {
    /// Chats that already showed a card; at most one per chat (`offeredChats`).
    offered: BTreeSet<String>,
    /// Sent prompts the host already answered (`answeredMessages`).
    answered: BTreeSet<String>,
    /// Per chat, the last user message a match was asked for (`matched`).
    matched: BTreeMap<String, String>,
    /// Per chat, the card and its project.
    shown: BTreeMap<String, (String, Suggestion)>,
    /// Chats whose card has an answer in flight (`busy`).
    busy: BTreeSet<String>,
    /// Per chat, a prompt whose match failed: asked again once the setting turns back on
    /// (the hook's cleanup clears an unanswered `matched`).
    failed: BTreeMap<String, String>,
}

impl Offers {
    /// The match to ask for `session_id` now, if any: the text of a prompt this client sent
    /// that was not asked about yet. Marks it asked.
    pub fn want_match(&mut self, session_id: &str, project_id: Option<&str>, last: Option<(String, bool, String)>, enabled: bool) -> Option<(String, String)> {
        if !enabled {
            self.reset_failed(|_| false);
            return None;
        }
        let (id, sent_here, text) = last?;
        if project_id.is_none_or(str::is_empty) || self.matched.get(session_id) == Some(&id) {
            return None;
        }
        if self.answered.contains(&id) || self.offered.contains(session_id) {
            return None;
        }
        self.matched.insert(session_id.to_owned(), id.clone());
        (sent_here && !text.is_empty()).then_some((id, text))
    }

    /// The host's match reply for the prompt `message_id` of `session_id`. A hit not snoozed
    /// becomes the chat's card, unless a newer prompt of the chat is being asked about.
    pub fn matched(&mut self, session_id: &str, project_id: &str, message_id: &str, reply: Option<Suggestion>, snoozes: &Snoozes, now: f64) -> bool {
        self.answered.insert(message_id.to_owned());
        if self.matched.get(session_id).map(String::as_str) != Some(message_id) {
            return false;
        }
        let Some(s) = reply else { return false };
        if snoozes.is_snoozed(project_id, &s.fingerprint, now) || self.offered.contains(session_id) {
            return false;
        }
        self.offered.insert(session_id.to_owned());
        self.shown.insert(session_id.to_owned(), (project_id.to_owned(), s));
        true
    }

    /// Failed matches of chats `keep` rejects are asked again on their next run: the setting
    /// turned off, or the chat closed (the hook's cleanup on unmount clears an unanswered
    /// `matched`).
    pub fn reset_failed(&mut self, keep: impl Fn(&str) -> bool) {
        let failed = std::mem::take(&mut self.failed);
        for (session, message) in failed {
            if keep(&session) {
                self.failed.insert(session, message);
            } else if self.matched.get(&session) == Some(&message) {
                self.matched.remove(&session);
            }
        }
    }

    /// A match that failed: kept from asking again until the setting turns off and on.
    pub fn match_failed(&mut self, session_id: &str, message_id: &str) {
        if self.matched.get(session_id).map(String::as_str) == Some(message_id) {
            self.failed.insert(session_id.to_owned(), message_id.to_owned());
        }
    }

    /// The card `session_id` shows: none while the setting is off, without a project, or
    /// while its suggestion is snoozed.
    #[must_use]
    pub fn shown(&self, session_id: &str, project_id: Option<&str>, enabled: bool, snoozes: &Snoozes, now: f64) -> Option<&Suggestion> {
        let (project, s) = self.shown.get(session_id)?;
        if !enabled || project_id != Some(project.as_str()) || snoozes.is_snoozed(project, &s.fingerprint, now) {
            return None;
        }
        Some(s)
    }

    /// The card's project and suggestion, for its answers.
    #[must_use]
    pub fn card(&self, session_id: &str) -> Option<&(String, Suggestion)> {
        self.shown.get(session_id)
    }

    pub fn set_busy(&mut self, session_id: &str, busy: bool) {
        if busy {
            self.busy.insert(session_id.to_owned());
        } else {
            self.busy.remove(session_id);
        }
    }

    #[must_use]
    pub fn is_busy(&self, session_id: &str) -> bool {
        self.busy.contains(session_id)
    }

    /// The answer took effect: the card goes (`onAnswered`).
    pub fn answered(&mut self, session_id: &str) {
        self.shown.remove(session_id);
        self.busy.remove(session_id);
    }
}

#[cfg(test)]
#[path = "automation_suggestion_tests.rs"]
mod tests;
