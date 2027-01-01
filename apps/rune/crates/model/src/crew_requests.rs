//! Crew approvals (host B9): the request ledger the `crew` watch's `requests` scope pushes,
//! the rules behind it, and what changed since the last one. A request itself, what it offers and
//! its words are in `troupe-crew-words`, which the host reads too.
//!
//! Pure client state. The app crate sends the commands and draws the cards.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

pub use troupe_crew_words::changed::Changed;
pub use troupe_crew_words::requests::{
    AlwaysAsk, ApprovalRequest, CHECK_FIRST, Finding, FindingAbout, FindingKind, MAX_EDIT_BYTES, Offer, RequestAnswer,
    RequestOption, RequestState, Support,
};
pub use troupe_crew_words::shown_files::{FileKind, FileState, RequestFile};
use troupe_crew_words::shown_files::{FILE_CHANGED, FILE_UNREADABLE};

/// Host error code: an edit was answered (the tool rejected) but its replacement prompt was
/// not sent because the chat's agent is not running.
pub const FOLLOW_UP_NOT_DELIVERED: &str = "CREW_FOLLOW_UP_NOT_DELIVERED";
/// Host error code (B10): this device may view the crew but not approve.
pub const APPROVE_NOT_ALLOWED: &str = "APPROVE_NOT_ALLOWED";

pub const READ_ONLY_COPY: &str = "This device can't answer. Use one that can approve.";

/// A saved "without asking" rule (`ApprovalRule`), only what the result line needs.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub member_id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default, rename = "match")]
    pub matcher: RuleMatch,
    #[serde(default)]
    pub created_at: Option<u64>,
    #[serde(default = "yes")]
    pub enabled: bool,
}

const fn yes() -> bool {
    true
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RuleMatch {
    #[serde(default)]
    pub tool_name: Option<String>,
    #[serde(default)]
    pub mcp_server: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
}

impl Rule {
    /// The host's matcher: the member and every supplied field must match.
    #[must_use]
    pub fn matches(&self, r: &ApprovalRequest) -> bool {
        let m = &self.matcher;
        self.enabled
            && (m.tool_name.is_some() || m.mcp_server.is_some())
            && r.member_id.as_deref() == Some(self.member_id.as_str())
            && m.tool_name.as_ref().is_none_or(|v| r.tool_name.as_ref() == Some(v))
            && m.mcp_server.as_ref().is_none_or(|v| r.mcp_server.as_ref() == Some(v))
            && m.kind.as_ref().is_none_or(|v| r.kind.as_ref() == Some(v))
    }

    /// Whether this rule can be what let `r` through: it matches, it was there first, and it is
    /// for the kind "other" when the request is, as the host asks of a rule.
    #[must_use]
    pub fn let_through(&self, r: &ApprovalRequest) -> bool {
        self.matches(r)
            && self.created_at.is_some_and(|at| at < r.created_at)
            && (r.kind.as_deref() != Some("other") || self.matcher.kind.as_deref() == Some("other"))
    }
}

/// What the user does with a pending request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// This one, once.
    Allow,
    /// This one, and the rule that the card's switch names. Only for a card that shows it.
    AllowAndRule,
    Reject,
}

/// What the host has answered so far to a watch that says who needs the user. In order of what
/// may be said when two of them count together: the least one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Heard {
    /// It refused, and the link asks again by itself.
    Refused,
    #[default]
    Nothing,
    /// It sent its state over a link that dropped since. The rows of then may stay, and their
    /// number with them, but no "nobody" comes from them.
    Old,
    /// It sent its state over the link that is live, or it is too old to have any.
    Answer,
    /// It does not know this watch, and a link that comes back does not ask it again.
    HasNone,
}

impl Heard {
    /// A refusal does not take back what is on screen.
    pub fn refuse(&mut self) {
        if !self.known() {
            *self = Heard::Refused;
        }
    }

    /// Nothing can have changed since without this client hearing it.
    #[must_use]
    pub fn known(self) -> bool {
        self >= Heard::Answer
    }

    /// The link came back. What was sent over the one before it is old until the host sends it again.
    pub fn link_back(&mut self) {
        if *self == Heard::Answer {
            *self = Heard::Old;
        }
    }
}

/// The client's approvals: the ledger, which commands this host has, and per-card UI.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Approvals {
    /// Pending first (oldest first), then resolved (newest first).
    pub requests: Vec<ApprovalRequest>,
    /// The `requests` watch answered with a ledger.
    pub loaded: bool,
    /// The host has no request ledger (an older host): Today shows no group.
    pub unsupported: bool,
    /// Whether "nobody needs you" can be known at all.
    pub heard: Heard,
    pub edit: Support,
    pub rules: Support,
    pub always_asks: Vec<AlwaysAsk>,
    pub saved_rules: Vec<Rule>,
    /// This device may not approve (B10 `canApprove:false`, or `APPROVE_NOT_ALLOWED`).
    pub view_only: bool,
    /// Per-request errors: on the card while it waits, on its result line once answered.
    pub errors: BTreeMap<String, String>,
    /// What is different in the draft of each waiting request that has an earlier one. It is worked
    /// out here, because that takes too long for a frame.
    changes: BTreeMap<String, Changed>,
}

impl Approvals {
    /// Replace the ledger from a watch frame or a command reply (`{requests: [...]}`).
    /// Entries that cannot be read are skipped; a frame without `requests` is an error.
    /// Returns the requests that resolved since the last ledger: answered ones, ones that no
    /// longer wait, and ones a rule allowed. The first ledger returns none, as nothing was seen
    /// to change.
    pub fn apply(&mut self, value: &Value) -> Result<Vec<Resolved>, &'static str> {
        let list = value
            .get("requests")
            .and_then(Value::as_array)
            .ok_or("no requests list")?;
        let mut requests: Vec<ApprovalRequest> = list
            .iter()
            .filter_map(|v| serde_json::from_value(v.clone()).ok())
            .filter(|r: &ApprovalRequest| !r.request_id.is_empty())
            .collect();
        sort(&mut requests);
        let resolved = requests
            .iter()
            .filter(|_| self.loaded)
            .filter_map(|r| {
                let before = self.get(&r.request_id);
                let was_pending = before.is_some_and(ApprovalRequest::is_pending);
                let seen = match r.state {
                    RequestState::Answered | RequestState::Expired => was_pending,
                    RequestState::AutoAllowed => was_pending || before.is_none(),
                    _ => false,
                };
                seen.then(|| Resolved { id: r.request_id.clone(), was_pending, auto: r.state == RequestState::AutoAllowed })
            })
            .collect();
        self.errors.retain(|id, _| requests.iter().any(|r| r.is_pending() && &r.request_id == id));
        let changes = requests.iter().filter(|r| r.is_pending()).filter_map(|r| {
            let known = self.get(&r.request_id).filter(|had| had.is_pending() && had.before == r.before && had.draft == r.draft);
            let changed = match known {
                Some(_) => self.changed(&r.request_id).cloned(),
                None => r.changed(),
            };
            Some((r.request_id.clone(), changed?))
        });
        self.changes = changes.collect();
        self.requests = requests;
        self.loaded = true;
        self.unsupported = false;
        self.heard = Heard::Answer;
        Ok(resolved)
    }

    /// Pending requests, oldest first, which is the order they are answered in.
    pub fn pending(&self) -> impl Iterator<Item = &ApprovalRequest> {
        self.requests.iter().filter(|r| r.is_pending())
    }

    #[must_use]
    pub fn pending_count(&self) -> usize {
        self.pending().count()
    }

    #[must_use]
    pub fn get(&self, id: &str) -> Option<&ApprovalRequest> {
        self.requests.iter().find(|r| r.request_id == id)
    }

    /// What is different in the draft of the request `id` since the person last had it before them.
    /// None when that is not known, as from an older host.
    #[must_use]
    pub fn changed(&self, id: &str) -> Option<&Changed> {
        self.changes.get(id)
    }

    /// Why an answered request's outcome did not reach the member: its edit or its check was
    /// never delivered. The host resolves the request before it reports this, so it belongs on the
    /// result line, not only on the card.
    #[must_use]
    pub fn failure(&self, r: &ApprovalRequest, name: &str) -> Option<String> {
        if r.is_pending() {
            return None;
        }
        let lost = || {
            if r.check_failed() {
                return Some(r.check_not_delivered(name));
            }
            r.has_follow_up("not_delivered").then(|| not_delivered_copy(name))
        };
        self.errors.get(&r.request_id).cloned().or_else(lost)
    }

    /// The rule that let `r` through: the one the host names, or the first that fits when it names none.
    #[must_use]
    pub fn rule_behind(&self, r: &ApprovalRequest) -> Option<&Rule> {
        self.saved_rules.iter().find(|rule| r.rule_id.as_ref().map_or_else(|| rule.let_through(r), |id| rule.id == *id))
    }

    /// The `crew_always_asks` reply.
    pub fn set_always_asks(&mut self, value: &Value) {
        self.always_asks = serde_json::from_value(value.clone()).unwrap_or_default();
    }

    /// The `crew_rules` reply (`{rules}`) or a `crew_rule_from_request` reply (`{rule}`).
    pub fn note_rules(&mut self, value: &Value) {
        if let Some(list) = value.get("rules") {
            self.saved_rules = serde_json::from_value(list.clone()).unwrap_or_default();
        } else if let Some(rule) = value.get("rule").and_then(|r| serde_json::from_value::<Rule>(r.clone()).ok()) {
            self.saved_rules.retain(|r| r.id != rule.id);
            self.saved_rules.push(rule);
        }
    }

    /// A new link to the same host: the last ledger stays on screen until the fresh one
    /// replaces it. Whether this device may approve is told again, and a command the host did
    /// not have is asked for again: it may have been updated.
    pub fn relink(&mut self) {
        self.unsupported = false;
        self.view_only = false;
        for support in [&mut self.edit, &mut self.rules] {
            if *support == Support::No {
                *support = Support::Unknown;
            }
        }
    }
}

/// A request that resolved between two ledgers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub id: String,
    /// It waited on the user here first (a rule can allow one that never did).
    pub was_pending: bool,
    pub auto: bool,
}

/// An edit whose follow-up never reached the member.
#[must_use]
pub fn not_delivered_copy(name: &str) -> String {
    format!("Not sent, and {name} didn't get your version. Write to {name} in the chat")
}

/// Pending first, oldest first, so that a new one never takes the place of the one being read;
/// then resolved, newest first by when they resolved.
fn sort(requests: &mut [ApprovalRequest]) {
    let resolved = |r: &ApprovalRequest| r.resolved_at.or(r.answer.as_ref().map(|x| x.at)).unwrap_or(r.created_at);
    requests.sort_by(|a, b| match (a.is_pending(), b.is_pending()) {
        (true, true) => a.created_at.cmp(&b.created_at).then_with(|| a.request_id.cmp(&b.request_id)),
        (false, false) => resolved(b).cmp(&resolved(a)),
        (a, b) => b.cmp(&a),
    });
}

/// Whether a refusal means the host does not know the command (an older host).
#[must_use]
pub fn unknown_command(code: &str, message: &str) -> bool {
    code == "not_implemented"
        || code == "unknown_command"
        || code == "UNKNOWN_COMMAND"
        || message.to_lowercase().contains("unknown command")
        || message.to_lowercase().contains("unknown request")
}

/// Whether a yes did not count because a file of the request is another one by now, or is gone. The
/// card says so itself, with the new file in it.
#[must_use]
pub fn file_was_another(code: &str) -> bool {
    code == FILE_CHANGED || code == FILE_UNREADABLE
}

/// "8 min ago" style age, for the card's muted line.
#[must_use]
pub fn age(created_at: u64, now: u64) -> String {
    let mins = now.saturating_sub(created_at) / 60_000;
    match mins {
        0 => "just now".to_owned(),
        1..=59 => format!("{mins} min ago"),
        60..=1439 => format!("{} h ago", mins / 60),
        _ => format!("{} d ago", mins / 1440),
    }
}

#[cfg(test)]
#[path = "crew_requests_tests.rs"]
mod tests;
