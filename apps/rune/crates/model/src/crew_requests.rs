//! Crew approvals (host B9): the request ledger the `crew` watch's `requests` scope pushes,
//! what each request offers, and how an answered one reads once it collapses.
//!
//! Pure client state. The app crate sends the commands and draws the cards.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

use crate::crew_request_words::Verb;

/// Host error code: an edit was answered (the tool rejected) but its replacement prompt was
/// not sent because the chat's agent is not running.
pub const FOLLOW_UP_NOT_DELIVERED: &str = "CREW_FOLLOW_UP_NOT_DELIVERED";
/// Host error code (B10): this device may view the crew but not approve.
pub const APPROVE_NOT_ALLOWED: &str = "APPROVE_NOT_ALLOWED";
/// The host caps edited text at 8 KiB of UTF-8.
pub const MAX_EDIT_BYTES: usize = 8192;

/// The Always-asks category of a request that has something strange in it. A computer that does not
/// know it looks for nothing.
pub const CHECK_FIRST: &str = "check_first";

pub const READ_ONLY_COPY: &str = "This device can't answer. Use one that can approve.";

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
    /// When the member was asked to look at what is strange again. Only with a no.
    #[serde(default)]
    pub check_at: Option<u64>,
    /// Whether an edit or a check reached the member's chat.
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

/// One strange thing in a request, as the host found it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    #[serde(default)]
    pub kind: FindingKind,
    #[serde(default)]
    pub about: FindingAbout,
    /// The address, link or amount in `says` that has to stay in one piece. None when there are
    /// several, or when it may be a secret.
    #[serde(default)]
    pub value: Option<String>,
    /// The whole sentence, shown as it is.
    #[serde(default)]
    pub says: String,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum FindingKind {
    /// Almost a known address.
    Alike,
    /// Not where the person said.
    Elsewhere,
    /// The words of a link show another site than it goes to.
    Link,
    /// A bank account nothing went to yet.
    Account,
    Amount,
    /// An address nobody named.
    New,
    /// A short link.
    Short,
    /// A kind a newer host added. Its sentence is shown all the same.
    #[default]
    #[serde(other)]
    Other,
}

/// What of the request to look at.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum FindingAbout {
    /// Who gets it.
    To,
    /// A link or an address in the words.
    Words,
    Amount,
    #[default]
    #[serde(other)]
    Other,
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
    /// The group entry that shows it, when that is not the turn in `turn_id`: the member asked
    /// after that turn had ended.
    #[serde(default)]
    pub entry_id: Option<String>,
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
    /// What is strange in it, the most important first, only while it waits. Empty when nothing
    /// is, and from an older host: nothing tells the two apart, so say neither.
    #[serde(default)]
    pub findings: Vec<Finding>,
    /// How many more there are than `findings` has.
    #[serde(default)]
    pub more_findings: usize,
    /// How many people get it, when the host could count them.
    #[serde(default)]
    pub people: Option<usize>,
    /// A yes counts only where the whole card is seen, as here. Not from a notification.
    #[serde(default)]
    pub needs_screen: bool,
    /// The member can be asked to look at what is strange again. Never from an older host.
    #[serde(default)]
    pub can_check: bool,
    /// The host's sentence for a member that was asked and still uses all of it.
    #[serde(default)]
    pub looked_again: Option<String>,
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
    /// This one, once.
    Allow,
    /// This one, and the rule that the card's switch names. Only for a card that shows it.
    AllowAndRule,
    Reject,
}

/// The buttons a request offers. `allow_always` is never offered: a standing yes goes
/// through a host rule instead.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Offer {
    /// The `allow_once` option and its label ("Send", "Send anyway").
    pub allow: Option<(String, &'static str)>,
    /// The `reject_once` option and its label ("Don't send", "Don't allow").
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

    /// Option mapping. Only `allow_once` and `reject_once` are buttons; `allow_always`
    /// and `reject_always` never are.
    #[must_use]
    pub fn offer(&self, edit_supported: bool) -> Offer {
        let verb = self.verb();
        let yes = if self.looks_wrong() { verb.anyway() } else { verb.yes() };
        let allow = self.option("allow_once").map(|id| (id, yes));
        let reject = self.option("reject_once").map(|id| (id, verb.no()));
        // Edit gives the member other words, which only makes sense for something with words.
        let worded = matches!(verb, Verb::Send | Verb::Post) || self.drafted().is_some();
        let edit = edit_supported && reject.is_some() && worded;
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

    /// The label of the mark on the card. None where a finding stands, which says why this asks.
    #[must_use]
    pub fn always_mark(&self, categories: &[AlwaysAsk]) -> Option<String> {
        let found = self.looks_wrong() || self.always_asks_id.as_ref().and_then(Option::as_deref) == Some(CHECK_FIRST);
        if found { None } else { self.always_asks(categories) }
    }

    /// Whether the "without asking" switch can show: the host supports rules,
    /// the request names a member and a tool or server, nothing in it is strange, and it is not an
    /// Always-asks one.
    #[must_use]
    pub fn rule_switch(&self, rules: Support, categories: &[AlwaysAsk]) -> bool {
        rules != Support::No
            && self.member_id.is_some()
            && self.tool_name.as_deref().is_some_and(|t| !t.trim().is_empty())
            // The host always asks for these too (`must_ask`), so a rule would never apply.
            && !matches!(self.kind.as_deref(), None | Some("switch_mode"))
            && !(self.mcp_server.is_none() && self.tool_name.as_deref().is_some_and(|t| t.starts_with("mcp__")))
            && self.option("allow_once").is_some()
            && !self.looks_wrong()
            && self.always_asks(categories).is_none()
    }

    /// Text the Edit field opens with: the exact draft, else nothing. Never the preview, which
    /// the host may cut or mask.
    #[must_use]
    pub fn edit_seed(&self) -> String {
        self.drafted().unwrap_or_default().to_owned()
    }

    /// Answered with an edit or a check that still waits to reach its member.
    #[must_use]
    pub fn is_follow_up_queued(&self) -> bool {
        self.has_follow_up("queued")
    }

    fn has_follow_up(&self, state: &str) -> bool {
        !self.is_pending() && self.answer.as_ref().is_some_and(|a| (a.edited || a.check_at.is_some()) && a.follow_up.as_deref() == Some(state))
    }

    /// Refused so that the member looks at what is strange again.
    #[must_use]
    pub fn is_check(&self) -> bool {
        self.answer.as_ref().is_some_and(|a| a.check_at.is_some())
    }

    /// The member could not be asked for that. The host tries once more when it is told to.
    #[must_use]
    pub fn check_failed(&self) -> bool {
        self.is_check() && self.has_follow_up("not_delivered")
    }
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
