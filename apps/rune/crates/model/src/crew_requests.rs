//! Crew approvals (host B9): the request ledger the `crew` watch's `requests` scope pushes,
//! what each request offers, and how an answered one reads once it collapses.
//!
//! Pure client state. The app crate sends the commands and draws the cards.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::Value;

/// Host error code: an edit was answered (the tool rejected) but its replacement prompt was
/// not sent because the chat's agent is not running.
pub const FOLLOW_UP_NOT_DELIVERED: &str = "CREW_FOLLOW_UP_NOT_DELIVERED";
/// Host error code (B10): this device may view the crew but not approve.
pub const APPROVE_NOT_ALLOWED: &str = "APPROVE_NOT_ALLOWED";
/// The host caps edited text at 8 KiB of UTF-8.
pub const MAX_EDIT_BYTES: usize = 8192;

pub const FOLLOW_UP_COPY: &str =
    "Didn't send the edit: this chat's agent isn't running. The original was not sent either.";
pub const READ_ONLY_COPY: &str = "Waiting for someone who can approve";

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RequestState {
    #[default]
    Pending,
    Answered,
    Expired,
    AutoAllowed,
    /// A state a newer host added; never shown as pending.
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RequestAnswer {
    #[serde(default)]
    pub option_id: Option<String>,
    #[serde(default)]
    pub at: u64,
    #[serde(default)]
    pub device_id: Option<String>,
    #[serde(default)]
    pub device_name: Option<String>,
    #[serde(default)]
    pub edited: bool,
    #[serde(default)]
    pub follow_up: Option<String>,
}

/// One ACP permission option (`PermissionOption`).
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RequestOption {
    #[serde(default)]
    pub option_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub kind: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalRequest {
    pub request_id: String,
    #[serde(default)]
    pub agent_id: String,
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub member_id: Option<String>,
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub tool_call_id: String,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub tool_name: Option<String>,
    #[serde(default)]
    pub mcp_server: Option<String>,
    #[serde(default)]
    pub options: Vec<RequestOption>,
    #[serde(default)]
    pub preview: String,
    #[serde(default)]
    pub state: RequestState,
    #[serde(default)]
    pub answer: Option<RequestAnswer>,
    #[serde(default)]
    pub resolved_at: Option<u64>,
}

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
        (m.tool_name.is_some() || m.mcp_server.is_some())
            && r.member_id.as_deref() == Some(self.member_id.as_str())
            && m.tool_name.as_ref().is_none_or(|v| r.tool_name.as_ref() == Some(v))
            && m.mcp_server.as_ref().is_none_or(|v| r.mcp_server.as_ref() == Some(v))
            && m.kind.as_ref().is_none_or(|v| r.kind.as_ref() == Some(v))
    }
}

/// Whether a newer-host command is there: unknown until it answers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Support {
    #[default]
    Unknown,
    Yes,
    No,
}

/// One Always-asks category the host exposes (`crew_always_asks`).
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct AlwaysAsk {
    pub id: String,
    #[serde(default)]
    pub label: String,
}

/// What the user does with a pending request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Allow,
    Reject,
}

/// The buttons a request offers. `allow_always` is never offered: a standing yes goes
/// through a host rule instead.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Offer {
    /// The `allow_once` option and its label ("Send" or "Allow").
    pub allow: Option<(String, &'static str)>,
    /// The `reject_once` option and its label ("Don't send" or "Don't allow").
    pub reject: Option<(String, &'static str)>,
    /// Edit answers `reject_once` and sends the edited text as a follow-up.
    pub edit: bool,
}

const SEND_WORDS: [&str; 7] = ["send", "reply", "message", "email", "post", "publish", "dm"];
/// The host guard's payment words (`crew::approvals`), matched on the tool name and title.
const PAYMENT_WORDS: [&str; 12] = [
    "pay", "payment", "payout", "refund", "charge", "invoice", "checkout", "subscription",
    "transfer", "purchase", "billing", "send_money",
];

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
}

fn contains_word(text: &str, list: &[&str]) -> bool {
    words(text).any(|w| list.iter().any(|l| w == *l || w.split('_').any(|part| part == *l)))
}

impl ApprovalRequest {
    #[must_use]
    pub fn is_pending(&self) -> bool {
        self.state == RequestState::Pending
    }

    fn option(&self, kind: &str) -> Option<String> {
        self.options
            .iter()
            .find(|o| o.kind == kind && !o.option_id.is_empty())
            .map(|o| o.option_id.clone())
    }

    /// The request sends something on the user's behalf (a reply, a post, a message).
    #[must_use]
    pub fn sends(&self) -> bool {
        let tool = self.tool_name.as_deref().unwrap_or_default();
        contains_word(tool, &SEND_WORDS) || contains_word(&self.title, &SEND_WORDS)
    }

    /// Option mapping. Only `allow_once` and `reject_once` are buttons; `allow_always`
    /// and `reject_always` never are.
    #[must_use]
    pub fn offer(&self, edit_supported: bool) -> Offer {
        let sends = self.sends();
        let allow = self
            .option("allow_once")
            .map(|id| (id, if sends { "Send" } else { "Allow" }));
        let reject = self
            .option("reject_once")
            .map(|id| (id, if sends { "Don't send" } else { "Don't allow" }));
        let edit = edit_supported && reject.is_some();
        Offer { allow, reject, edit }
    }

    /// The muted line under the member's name: the app, server or tool it uses.
    #[must_use]
    pub fn source(&self) -> Option<String> {
        if let Some(server) = self.mcp_server.as_deref().filter(|s| !s.is_empty()) {
            return Some(humanize(server));
        }
        self.tool_name
            .as_deref()
            .filter(|t| !t.is_empty())
            .map(|t| humanize(t.rsplit("__").next().unwrap_or(t)))
    }

    /// The Always-asks categories (of those the host lists) this request falls in. The host
    /// does not label requests, so this mirrors its recognisable guards: payments, deletes
    /// and an unassigned app it already refused to auto-allow are not knowable here, so only
    /// payment words and delete kinds/names count.
    #[must_use]
    pub fn always_asks(&self, categories: &[AlwaysAsk]) -> Option<String> {
        let tool = self.tool_name.as_deref().unwrap_or_default();
        let hit = |id: &str| -> bool {
            match id {
                // The host matches these as substrings of the tool name and title.
                "payments" => {
                    let hay = format!("{tool} {}", self.title).to_lowercase();
                    PAYMENT_WORDS.iter().any(|w| hay.contains(w))
                }
                "delete" => {
                    self.kind.as_deref() == Some("delete")
                        || contains_word(tool, &["delete", "remove", "trash", "destroy"])
                }
                _ => false,
            }
        };
        categories.iter().find(|c| hit(&c.id)).map(|c| c.label.clone())
    }

    /// Whether "Send replies like this without asking" can show: the host supports rules,
    /// the request names a member and a tool or server, and it is not an Always-asks one.
    #[must_use]
    pub fn rule_switch(&self, rules: Support, categories: &[AlwaysAsk]) -> bool {
        rules != Support::No
            && self.member_id.is_some()
            && (self.tool_name.is_some() || self.mcp_server.is_some())
            && self.option("allow_once").is_some()
            && self.always_asks(categories).is_none()
    }

    /// Text the Edit field opens with. The host stores only argument shapes, never the
    /// drafted words, so a shape summary seeds nothing; plain text (a newer host's draft)
    /// does.
    #[must_use]
    pub fn edit_seed(&self) -> String {
        let p = self.preview.trim();
        if p.is_empty() || serde_json::from_str::<Value>(p).is_ok() {
            String::new()
        } else {
            p.to_owned()
        }
    }

    /// A readable line for the preview box: plain text as is, a shape as its field count
    /// and text sizes. None when there is nothing to show.
    #[must_use]
    pub fn preview_line(&self) -> Option<String> {
        let p = self.preview.trim();
        if p.is_empty() {
            return None;
        }
        let Ok(shape) = serde_json::from_str::<Value>(p) else {
            return Some(p.to_owned());
        };
        let mut fields = 0usize;
        let mut texts = 0usize;
        let mut bytes = 0usize;
        let mut lists = 0usize;
        fn walk(v: &Value, f: &mut usize, t: &mut usize, b: &mut usize, l: &mut usize) {
            match v {
                Value::Array(a) => {
                    for item in a {
                        if item.get("fieldBytes").is_some() {
                            *f += 1;
                        }
                        walk(item.get("value").unwrap_or(item), f, t, b, l);
                    }
                }
                Value::Object(o) if o.contains_key("items") => *l += 1,
                Value::Object(o) => {
                    if let Some(v) = o.get("value") {
                        walk(v, f, t, b, l);
                    }
                }
                Value::String(s) => {
                    if let Some(n) = s
                        .strip_prefix("[text: ")
                        .and_then(|r| r.strip_suffix(" bytes]"))
                        .and_then(|n| n.parse::<usize>().ok())
                    {
                        *t += 1;
                        *b += n;
                    }
                }
                _ => {}
            }
        }
        walk(&shape, &mut fields, &mut texts, &mut bytes, &mut lists);
        if fields == 0 && texts == 0 && lists == 0 {
            return None;
        }
        let mut parts = vec![plural(fields, "field")];
        if texts > 0 {
            parts.push(format!("{} ({bytes} bytes)", plural(texts, "text")));
        }
        if lists > 0 {
            parts.push(plural(lists, "list"));
        }
        Some(parts.join(" · "))
    }
}

fn plural(n: usize, word: &str) -> String {
    if n == 1 { format!("1 {word}") } else { format!("{n} {word}s") }
}

/// `gmail_send` → "Gmail send"; `whatsapp` → "Whatsapp".
fn humanize(name: &str) -> String {
    let spaced = name.replace(['_', '-'], " ");
    let mut chars = spaced.trim().chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// The client's approvals: the ledger, which commands this host has, and per-card UI.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Approvals {
    /// Pending first (newest first), then resolved (newest first).
    pub requests: Vec<ApprovalRequest>,
    /// The `requests` watch answered with a ledger.
    pub loaded: bool,
    /// The host has no request ledger (an older host): Today shows no group.
    pub unsupported: bool,
    pub edit: Support,
    pub rules: Support,
    pub always_asks: Vec<AlwaysAsk>,
    pub saved_rules: Vec<Rule>,
    /// This device may not approve (B10 `canApprove:false`, or `APPROVE_NOT_ALLOWED`).
    pub view_only: bool,
    /// Requests this client saw pending and then resolve: they collapse to a result line
    /// instead of dropping out.
    pub seen_resolve: BTreeSet<String>,
    /// Requests that were pending when this client last saw the ledger.
    seen_pending: BTreeSet<String>,
    /// Per-request errors to show on the card (follow-up not delivered, a refusal).
    pub errors: BTreeMap<String, String>,
}

impl Approvals {
    /// Replace the ledger from a watch frame or a command reply (`{requests: [...]}`).
    /// Entries that cannot be read are skipped; a frame without `requests` is an error.
    pub fn apply(&mut self, value: &Value) -> Result<(), &'static str> {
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
        for r in &requests {
            if !r.is_pending() && self.seen_pending.contains(&r.request_id) {
                self.seen_resolve.insert(r.request_id.clone());
            }
        }
        self.seen_pending = requests
            .iter()
            .filter(|r| r.is_pending())
            .map(|r| r.request_id.clone())
            .collect();
        let live: BTreeSet<&str> = requests.iter().map(|r| r.request_id.as_str()).collect();
        self.seen_resolve.retain(|id| live.contains(id.as_str()));
        self.errors.retain(|id, _| live.contains(id.as_str()));
        self.requests = requests;
        self.loaded = true;
        self.unsupported = false;
        Ok(())
    }

    /// Pending requests, newest first.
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

    /// The pending request behind a chat's permission card.
    #[must_use]
    pub fn for_permission(&self, session_id: &str, request_id: &str, tool_call_id: Option<&str>) -> Option<&ApprovalRequest> {
        self.pending().find(|r| {
            r.request_id == request_id
                || (r.session_id == session_id && tool_call_id.is_some_and(|t| t == r.tool_call_id))
        })
    }

    /// Answered requests that collapse to a line: seen resolving here, and not expired.
    pub fn collapsed(&self) -> impl Iterator<Item = &ApprovalRequest> {
        self.requests.iter().filter(|r| {
            self.seen_resolve.contains(&r.request_id)
                && matches!(r.state, RequestState::Answered | RequestState::AutoAllowed)
        })
    }

    /// The newest result line for a chat: a request answered while watched, or one a rule
    /// allowed after this link started.
    #[must_use]
    pub fn last_result_in(&self, session_id: &str) -> Option<&ApprovalRequest> {
        self.requests
            .iter()
            .filter(|r| r.session_id == session_id && !r.is_pending())
            .filter(|r| {
                self.seen_resolve.contains(&r.request_id) || r.state == RequestState::AutoAllowed
            })
            .max_by_key(|r| r.resolved_at.or(r.answer.as_ref().map(|a| a.at)).unwrap_or(r.created_at))
    }

    /// One-line outcome: "Sent", "Edited", "Didn't send", "Allowed by rule <label>", plus
    /// "· from <device>".
    #[must_use]
    pub fn result_line(&self, r: &ApprovalRequest) -> String {
        let sends = r.sends();
        let answer = r.answer.as_ref();
        let picked_kind = answer
            .and_then(|a| a.option_id.as_deref())
            .and_then(|id| r.options.iter().find(|o| o.option_id == id))
            .map(|o| o.kind.as_str());
        let base = match r.state {
            RequestState::AutoAllowed => match self.saved_rules.iter().find(|rule| rule.matches(r)) {
                Some(rule) => format!("Allowed by rule {}", rule.label),
                None => "Allowed by a rule".to_owned(),
            },
            RequestState::Expired => "No longer waiting".to_owned(),
            _ if answer.is_some_and(|a| a.edited) => "Edited".to_owned(),
            _ if matches!(picked_kind, Some("allow_once" | "allow_always")) => {
                (if sends { "Sent" } else { "Allowed" }).to_owned()
            }
            _ => (if sends { "Didn't send" } else { "Didn't allow" }).to_owned(),
        };
        match answer.and_then(|a| a.device_name.as_deref()).filter(|n| !n.is_empty()) {
            Some(device) => format!("{base} · from {device}"),
            None => base,
        }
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

    /// A new link: the ledger is read again; what this host supports is asked again.
    pub fn relink(&mut self) {
        *self = Self::default();
    }
}

/// Pending first, newest first; then resolved, newest first by when they resolved.
fn sort(requests: &mut [ApprovalRequest]) {
    requests.sort_by(|a, b| {
        b.is_pending().cmp(&a.is_pending()).then_with(|| {
            let at = |r: &ApprovalRequest| {
                if r.is_pending() {
                    r.created_at
                } else {
                    r.resolved_at.or(r.answer.as_ref().map(|x| x.at)).unwrap_or(r.created_at)
                }
            };
            at(b).cmp(&at(a))
        })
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
