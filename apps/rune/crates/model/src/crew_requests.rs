//! Crew approvals (host B9): the request ledger the `crew` watch's `requests` scope pushes,
//! what each request offers, and how an answered one reads once it collapses.
//!
//! Pure client state. The app crate sends the commands and draws the cards.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

use crate::crew_offers::plain_label;

/// Host error code: an edit was answered (the tool rejected) but its replacement prompt was
/// not sent because the chat's agent is not running.
pub const FOLLOW_UP_NOT_DELIVERED: &str = "CREW_FOLLOW_UP_NOT_DELIVERED";
/// Host error code (B10): this device may view the crew but not approve.
pub const APPROVE_NOT_ALLOWED: &str = "APPROVE_NOT_ALLOWED";
/// The host caps edited text at 8 KiB of UTF-8.
pub const MAX_EDIT_BYTES: usize = 8192;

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
    /// The chat's turn that asked. For work in a group or a hand-off it is that turn's
    /// `chatTurnId`. None from an older host.
    #[serde(default)]
    pub turn_id: Option<String>,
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
    /// The exact words a message-like tool will send, never cut or masked. None when the host
    /// does not share them.
    #[serde(default)]
    pub draft: Option<String>,
    /// The Always-asks category the host put this request in. The outer None is a host that
    /// does not say; `Some(None)` is a host that says no guard fired.
    #[serde(default, rename = "alwaysAsks", deserialize_with = "told")]
    pub always_asks_id: Option<Option<String>>,
    /// The rule that let it through without a person.
    #[serde(default)]
    pub rule_id: Option<String>,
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
    #[serde(default)]
    pub created_at: Option<u64>,
    #[serde(default = "yes")]
    pub enabled: bool,
}

/// A field that is there, `null` included.
fn told<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(d).map(Some)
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

impl Offer {
    /// Whether the card can answer both ways. Without a once option to allow or to reject,
    /// the chat's own prompt, which draws every option, has to.
    #[must_use]
    pub fn answerable(&self) -> bool {
        self.allow.is_some() && self.reject.is_some()
    }
}

/// What the card shows of the request's content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Preview {
    /// The words themselves.
    Text(String),
    /// Only how much there is: the host kept sizes, not contents.
    Shape(String),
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

    /// It was answered with one of its allow options.
    #[must_use]
    pub fn allowed(&self) -> bool {
        let picked = self.answer.as_ref().and_then(|a| a.option_id.as_deref());
        self.options
            .iter()
            .any(|o| Some(o.option_id.as_str()) == picked && matches!(o.kind.as_str(), "allow_once" | "allow_always"))
    }

    fn drafted(&self) -> Option<&str> {
        self.draft.as_deref().filter(|d| !d.trim().is_empty())
    }

    /// The request answers someone ("Send reply" rather than "Send").
    #[must_use]
    pub fn replies(&self) -> bool {
        contains_word(self.tool_name.as_deref().unwrap_or_default(), &["reply"]) || contains_word(&self.title, &["reply"])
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
        // Edit sends the user's words as a message, which only makes sense for a message.
        let edit = edit_supported && reject.is_some() && (sends || self.drafted().is_some());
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

    /// The label of the Always-asks category this request falls in. The host's own answer
    /// (`alwaysAsks`) wins. Without it this mirrors the guards a client can recognise:
    /// payment words and deletes.
    #[must_use]
    pub fn always_asks(&self, categories: &[AlwaysAsk]) -> Option<String> {
        if let Some(told) = &self.always_asks_id {
            let id = told.as_deref().filter(|id| !id.is_empty())?;
            let label = categories.iter().find(|c| c.id == id).map(|c| c.label.as_str());
            return Some(label.filter(|l| !l.is_empty()).unwrap_or("Your crew always asks for this").to_owned());
        }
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
            && self.tool_name.as_deref().is_some_and(|t| !t.trim().is_empty())
            // The host always asks for these too (`must_ask`), so a rule would never apply.
            && !matches!(self.kind.as_deref(), None | Some("switch_mode"))
            && !(self.mcp_server.is_none() && self.tool_name.as_deref().is_some_and(|t| t.starts_with("mcp__")))
            && self.option("allow_once").is_some()
            && self.always_asks(categories).is_none()
    }

    /// Text the Edit field opens with: the exact draft, else nothing. Never the preview, which
    /// the host may cut or mask.
    #[must_use]
    pub fn edit_seed(&self) -> String {
        self.drafted().unwrap_or_default().to_owned()
    }

    /// Answered with an edit that still waits to reach its member.
    #[must_use]
    pub fn edit_queued(&self) -> bool {
        !self.is_pending() && self.answer.as_ref().is_some_and(|a| a.edited && a.follow_up.as_deref() == Some("queued"))
    }

    /// The preview box: the draft or plain text as is, a shape as a readable summary. The
    /// host cuts a shape at 2 KiB, so one that no longer parses is still a shape and its raw
    /// JSON never shows. None when there is nothing to show.
    #[must_use]
    pub fn preview_line(&self) -> Option<Preview> {
        if let Some(draft) = self.drafted() {
            return Some(Preview::Text(draft.trim().to_owned()));
        }
        let p = self.preview.trim();
        if p.is_empty() {
            return None;
        }
        let parses = serde_json::from_str::<Value>(p).is_ok();
        if !parses && !p.starts_with(['[', '{']) && !p.starts_with("\"[") {
            return Some(Preview::Text(p.to_owned()));
        }
        let fields = p.matches("\"fieldBytes\"").count();
        let bytes: usize = p
            .split("[text: ")
            .skip(1)
            .filter_map(|rest| rest.split_once(" bytes]")?.0.parse::<usize>().ok())
            .sum();
        let mut parts = Vec::new();
        if fields > 0 {
            parts.push(plural(fields, "detail"));
        }
        if bytes > 0 {
            parts.push(format!("{} of text", plural(bytes, "byte")));
        }
        if parts.is_empty() {
            return (!parses).then(|| Preview::Shape("Contents not shown".to_owned()));
        }
        // The host folds the fields that did not fit into one "N more fields" entry.
        let more = if parses && !p.contains(" more field") { "" } else { " or more" };
        Some(Preview::Shape(format!("Contents not shown · {}{more}", parts.join(", "))))
    }
}

fn plural(n: usize, word: &str) -> String {
    if n == 1 { format!("1 {word}") } else { format!("{n} {word}s") }
}

/// `gmail_send` → "Gmail send"; `whatsapp` → "Whatsapp".
pub(crate) fn humanize(name: &str) -> String {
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
    /// Per-request errors: on the card while it waits, on its result line once answered.
    pub errors: BTreeMap<String, String>,
}

impl Approvals {
    /// Replace the ledger from a watch frame or a command reply (`{requests: [...]}`).
    /// Entries that cannot be read are skipped; a frame without `requests` is an error.
    /// Returns the requests that resolved since the last ledger: answered ones, and ones a
    /// rule allowed. The first ledger returns none, as nothing was seen to change.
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
                    RequestState::Answered => was_pending,
                    RequestState::AutoAllowed => was_pending || before.is_none(),
                    _ => false,
                };
                seen.then(|| Resolved { id: r.request_id.clone(), was_pending, auto: r.state == RequestState::AutoAllowed })
            })
            .collect();
        self.errors.retain(|id, _| requests.iter().any(|r| r.is_pending() && &r.request_id == id));
        self.requests = requests;
        self.loaded = true;
        self.unsupported = false;
        Ok(resolved)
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

    /// Why an answered request's outcome did not reach the member: its edit was never
    /// delivered. The host resolves the request before it reports this, so it belongs on the
    /// result line, not only on the card.
    #[must_use]
    pub fn failure(&self, r: &ApprovalRequest, name: &str) -> Option<String> {
        if r.is_pending() {
            return None;
        }
        let undelivered = r.answer.as_ref().is_some_and(|a| a.edited && a.follow_up.as_deref() == Some("not_delivered"));
        self.errors.get(&r.request_id).cloned().or_else(|| undelivered.then(|| not_delivered_copy(name)))
    }

    /// The rule the host says let `r` through, or the first that `fits` when it names none.
    fn rule_named_or(&self, r: &ApprovalRequest, fits: impl Fn(&Rule) -> bool) -> Option<&Rule> {
        self.saved_rules.iter().find(|rule| r.rule_id.as_ref().map_or_else(|| fits(rule), |id| rule.id == *id))
    }

    /// The rule that let `r` through.
    #[must_use]
    pub fn rule_behind(&self, r: &ApprovalRequest) -> Option<&Rule> {
        self.rule_named_or(r, |rule| rule.let_through(r))
    }

    /// One-line outcome: "Sent", "Edited", "Didn't send", "Allowed by rule <label>", plus
    /// "· from <device>".
    #[must_use]
    pub fn result_line(&self, r: &ApprovalRequest) -> String {
        let sends = r.sends();
        let answer = r.answer.as_ref();
        let base = match r.state {
            RequestState::AutoAllowed => match self.rule_named_or(r, |rule| rule.matches(r)) {
                Some(rule) => format!("Allowed by rule {}", plain_label(&rule.label)),
                // A member set to allow everything has no rule to name.
                None => "Allowed without asking".to_owned(),
            },
            RequestState::Expired => "No longer waiting".to_owned(),
            _ if answer.is_some_and(|a| a.edited) => match answer.and_then(|a| a.follow_up.as_deref()) {
                Some("queued") => "Edit queued",
                _ => "Edited",
            }
            .to_owned(),
            _ if r.allowed() => (if sends { "Sent" } else { "Allowed" }).to_owned(),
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
    format!("Not sent: {name} isn't running. Your version wasn't delivered")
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
