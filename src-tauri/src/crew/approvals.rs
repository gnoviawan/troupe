//! Host-owned Crew approval rules and the fixed must-ask boundary.
use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::requests::{ApprovalRequest, RequestState};
use super::store::now_ms;
use super::tool_name::{bare_delete_verb, controls_a_screen, deletes, deletes_as, is_generic, may_run_commands, may_send, may_send_as, on_public_network, posts_as, posts_publicly, takes_a_query, word_parts};
use super::{CrewError, CrewMember, CrewStore};
use crate::acp::approval_reach::{listed_asking_mode, setup_asks_less, unsets_a_known_mode, StartSetup};
use crate::acp::orchestrator::SubagentApprovals;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleMatch {
    pub tool_name: Option<String>,
    pub mcp_server: Option<String>,
    pub kind: Option<String>,
}

impl RuleMatch {
    /// What a rule made from `request` matches.
    pub(super) fn of(request: &ApprovalRequest) -> Self {
        Self { tool_name: request.tool_name.clone(), mcp_server: request.mcp_server.clone(), kind: request.kind.clone() }
    }

    pub(super) fn covers(&self, request: &ApprovalRequest) -> bool {
        (self.tool_name.is_some() || self.mcp_server.is_some())
            && self.tool_name.as_ref().is_none_or(|v| request.tool_name.as_ref() == Some(v))
            && self.mcp_server.as_ref().is_none_or(|v| request.mcp_server.as_ref() == Some(v))
            && self.kind.as_ref().is_none_or(|v| request.kind.as_ref() == Some(v))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalRule {
    pub id: String,
    pub member_id: String,
    pub label: String,
    #[serde(rename = "match")]
    pub matcher: RuleMatch,
    pub created_at: u64,
    pub created_by_device: Option<String>,
    pub uses: u64,
    pub last_used_at: Option<u64>,
    pub enabled: bool,
    /// Made from an offer of the host (`super::offers`), not by a person's own
    /// hand. It never covers what [`ApprovalRequest::beyond_offer`] marks.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub offered: bool,
}

impl ApprovalRule {
    pub fn matches(&self, request: &ApprovalRequest) -> bool {
        self.enabled && request.member_id.as_deref() == Some(&self.member_id) && self.matcher.covers(request)
            && !(self.offered && request.beyond_offer)
    }

    /// Whether it may allow something in work the member began by itself.
    pub(super) fn counts_alone(&self) -> bool {
        let kind = self.matcher.kind.as_deref();
        kind != Some("fetch") && !tool_acts_unseen(kind, self.matcher.tool_name.as_deref().unwrap_or_default())
    }
}

/// Whether a tool can do more than its name says, by its kind and name: it may
/// send a message, or it runs a command, a click or a query, and any of these
/// may send, pay or delete.
fn tool_acts_unseen(kind: Option<&str>, tool_name: &str) -> bool {
    kind == Some("execute") || may_run_commands(tool_name) || may_send(tool_name)
        || controls_a_screen(tool_name) || takes_a_query(tool_name)
}

pub fn always_asks() -> Value {
    json!([
        {"id":"payments", "label":"Paying, refunding or making payment links"},
        {"id":"mass_messaging", "label":"Messaging more than 10 people at once"},
        {"id":"delete", "label":"Deleting email, chats or files"},
        {"id":"public_posting", "label":"Posting publicly"},
        {"id":"unassigned_app", "label":"Using an app the member wasn't given"},
        {"id":"unverified", "label":"Anything Troupe can't check or allow just once"}
    ])
}

pub fn mcp_server(name: &str) -> Option<String> {
    let (server, tool) = name.strip_prefix("mcp__")?.split_once("__")?;
    (!server.is_empty() && !tool.is_empty()).then(|| server.to_string())
}

/// Cache only guard results, the short names of actions and a redacted
/// preview, never raw arguments or message text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GuardContext {
    pub known: bool,
    pub many_recipients: bool,
    /// The unredacted title named a payment; the stored title may not.
    pub payment_title: bool,
    pub preview: String,
    /// The call is for one of the host's own tools that never ask
    /// ([`never_asks`](super::host_tools::never_asks)).
    pub own_tool: bool,
    /// The member began this work by itself, or nobody knows who did
    /// ([`began_alone`](super::rooms::began_alone)): only a rule counts, and
    /// only for what `asks_alone` leaves to rules.
    pub began_alone: bool,
    /// Every file the call names is in the folder of the chat and none is
    /// protected: the check of a headless session (`acp::session::tool_policy`).
    pub in_own_folder: bool,
    /// The arguments hold what the host does not judge: a command, code or a
    /// query (`{sql: ".."}`), someone who gets something (`{attendees: [..]}`),
    /// an action told in a sentence, or arguments packed into a text.
    holds_unjudged: bool,
    /// The arguments name a file or a web address.
    names_place: bool,
    /// The arguments choose what the tool does, whatever they say.
    names_action: bool,
    /// The arguments name a delete, as in `{tool_slug: "GMAIL_DELETE_MESSAGE"}`.
    names_delete: bool,
    /// Delete words that are a whole action, as in `{action: "remove"}`. What
    /// they act on is in the tool's name.
    delete_verbs: Vec<&'static str>,
    /// What the arguments ask the tool to do, as in `{action: "create"}` or
    /// `{tool_slug: "TWITTER_CREATE_POST"}`. Whether that posts publicly is
    /// judged with the tool's name.
    actions: BTreeSet<String>,
}

impl GuardContext {
    pub fn from_raw(raw: Option<&Value>) -> Self {
        let mut context = Self { known: raw.is_some(), many_recipients: raw.is_some_and(many_recipients), payment_title: false, preview: super::requests::preview(raw), ..Self::default() };
        if let Some(raw) = raw {
            context.holds_unjudged = is_packed(raw);
            context.note_actions(raw);
        }
        context
    }

    /// Adds what arguments the agent sent `earlier` for the same call say, so
    /// that emptier ones do not hide it.
    pub fn keep(&mut self, earlier: &Self) {
        self.many_recipients |= earlier.many_recipients;
        self.holds_unjudged |= earlier.holds_unjudged;
        self.names_place |= earlier.names_place;
        self.names_action |= earlier.names_action;
        self.names_delete |= earlier.names_delete;
        self.delete_verbs.extend(&earlier.delete_verbs);
        self.actions.extend(earlier.actions.iter().cloned());
    }

    /// Look for actions and tool names in the arguments of a generic tool.
    /// Only fields that hold one are read, never free text.
    fn note_actions(&mut self, raw: &Value) {
        match raw {
            Value::Object(map) => {
                // `{name, arguments}` is a call of the tool `name`.
                let call = ARGUMENT_KEYS.iter().any(|key| map.contains_key(*key));
                for (key, value) in map {
                    // An action may be spelled out ("Delete Event"), a sentence is not one.
                    let longest = if action_key(key) { 3 } else { usize::from(call && key == "name") };
                    self.names_action |= longest > 0;
                    self.holds_unjudged |= command_key(key) || (addressee_key(key) && says_something(value))
                        || (ARGUMENT_KEYS.contains(&key.as_str()) && is_packed(value));
                    self.names_place |= place_key(key) && says_something(value);
                    if longest > 0 {
                        let several = value.as_array().into_iter().flatten().filter_map(Value::as_str);
                        for action in value.as_str().into_iter().chain(several) { self.note_action(action, longest); }
                    }
                    self.note_actions(value);
                }
            }
            Value::Array(values) => for value in values { self.note_actions(value); },
            _ => {}
        }
    }

    fn note_action(&mut self, action: &str, longest: usize) {
        if action.len() > 128 || action.split_whitespace().count() > longest {
            self.holds_unjudged = true;
            return;
        }
        self.actions.insert(action.to_string());
        match bare_delete_verb(action) {
            Some(verb) if !self.delete_verbs.contains(&verb) => self.delete_verbs.push(verb),
            Some(_) => {}
            None => self.names_delete |= deletes(action),
        }
    }

    fn deletes(&self, tool_name: &str) -> bool {
        self.names_delete || self.delete_verbs.iter().any(|verb| deletes_as(verb, tool_name))
    }

    /// Whether `request` can do more than its name says, also by what its
    /// arguments hold: see [`tool_acts_unseen`].
    fn acts_unseen(&self, request: &ApprovalRequest) -> bool {
        let tool_name = request.tool_name.as_deref().unwrap_or_default();
        self.holds_unjudged || tool_acts_unseen(request.kind.as_deref(), tool_name)
            || self.actions.iter().any(|action| tool_acts_unseen(None, action) || may_send_as(action, tool_name))
    }

    /// Whether nothing allows `request` but a person in work the member began
    /// by itself: it can do more than its name says, it loads a web address,
    /// which can carry text out, or it touches files outside the chat's own
    /// folder or the settings in it, which can allow commands. An app says
    /// nothing about the files it touches, so there any path asks.
    fn asks_alone(&self, request: &ApprovalRequest) -> bool {
        let (kind, of_app) = (request.kind.as_deref(), request.mcp_server.is_some());
        let on_files = matches!(kind, Some("read" | "search" | "edit" | "move" | "delete"));
        self.began_alone
            && (self.acts_unseen(request) || kind == Some("fetch") || (on_files && !self.in_own_folder)
                || (of_app && self.names_place))
    }

    /// See [`ApprovalRequest::beyond_offer`].
    pub(super) fn beyond_offer(&self, request: &ApprovalRequest) -> bool {
        self.names_action || is_generic(request.tool_name.as_deref().unwrap_or_default()) || self.acts_unseen(request)
    }

    fn posts(&self, tool_name: &str) -> bool {
        // On a public network the action says what a generic tool does.
        let by_name = self.actions.is_empty() || !on_public_network(tool_name);
        (by_name && posts_publicly(tool_name)) || self.actions.iter().any(|action| posts_as(action, tool_name))
    }
}

/// Whether an argument of this name holds an action or a tool name.
fn action_key(key: &str) -> bool {
    matches!(word_parts(key).concat().as_str(),
        "action" | "actions" | "actionname" | "actionslug" | "actiontype" | "operation" | "operations" | "operationname"
        | "operationtype" | "op" | "method" | "methodname" | "verb" | "function" | "functionname" | "tool" | "tools"
        | "toolname" | "toolnames" | "toolslug" | "toolslugs" | "toolid")
}

/// Arguments that hold the arguments of another call.
const ARGUMENT_KEYS: [&str; 5] = ["arguments", "args", "input", "params", "parameters"];

/// Whether an argument of this name holds a command, code or a query that can
/// write. Not `query`, which is mostly what to search for.
fn command_key(key: &str) -> bool {
    matches!(word_parts(key).concat().as_str(),
        "command" | "commands" | "commandline" | "cmd" | "shell" | "script" | "code" | "argv"
        | "sql" | "statement" | "statements" | "expression" | "javascript" | "js" | "python" | "mutation"
        | "program" | "executable")
}

/// Whether an argument of this name says who gets something, also a single one.
fn addressee_key(key: &str) -> bool {
    recipient_key(key) || matches!(word_parts(key).concat().as_str(),
        "channel" | "channelid" | "chatid" | "phone" | "phonenumber" | "tonumber" | "email" | "emailaddress"
        | "toemail" | "attendee" | "participant" | "contact" | "guest" | "guests" | "invitee" | "invitees")
}

/// Whether an argument of this name holds a file or a web address.
fn place_key(key: &str) -> bool {
    let key = word_parts(key).concat();
    ["path", "paths", "url", "urls", "uri", "uris", "filename", "directory"].iter().any(|end| key.ends_with(end))
        || matches!(key.as_str(), "file" | "files" | "folder" | "destination" | "href" | "link" | "endpoint")
}

fn says_something(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => false,
        Value::String(text) => !text.trim().is_empty(),
        Value::Array(values) => !values.is_empty(),
        Value::Object(map) => !map.is_empty(),
        _ => true,
    }
}

/// Whether `value` is an object or a list written as a text.
fn is_packed(value: &Value) -> bool {
    value.as_str().is_some_and(|text| text.trim_start().starts_with(['{', '[']))
}

/// Conservative: a false positive only costs one extra ask.
const PAYMENT_WORDS: [&str; 12] = [
    "pay", "payment", "payout", "refund", "charge", "invoice", "checkout",
    "subscription", "transfer", "purchase", "billing", "send_money",
];

pub fn mentions_payment(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    PAYMENT_WORDS.iter().any(|word| text.contains(word))
}

/// More recipients than this in one call is mass messaging.
const MAX_RECIPIENTS: usize = 10;

fn recipient_key(key: &str) -> bool {
    let key: String = key.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
    key.contains("recipient") || matches!(key.as_str(),
        "to" | "cc" | "bcc" | "emails" | "emailaddresses" | "addresses" | "phonenumbers" | "phones"
        | "numbers" | "users" | "userids" | "members" | "memberids" | "contacts" | "attendees"
        | "participants" | "channels" | "channelids")
}

fn listed(text: &str) -> usize {
    text.split([',', ';']).filter(|part| !part.trim().is_empty()).count()
}

fn recipient_count(value: &Value) -> usize {
    match value {
        Value::Array(items) => items.iter()
            .map(|item| item.as_str().map_or(1, listed))
            .fold(0, usize::saturating_add),
        Value::String(text) => listed(text),
        _ => 0,
    }
}

/// Recipients are counted across every list-like field of one object
/// (`to` + `cc` + `bcc` + …), and nested objects are checked on their own.
fn many_recipients(raw: &Value) -> bool {
    match raw {
        Value::Object(map) => {
            let count = map.iter().filter(|(key, _)| recipient_key(key))
                .map(|(_, value)| recipient_count(value))
                .fold(0usize, usize::saturating_add);
            count > MAX_RECIPIENTS || map.values().any(many_recipients)
        }
        Value::Array(values) => values.iter().any(many_recipients),
        _ => false,
    }
}

/// Longest stored title, in characters.
pub const MAX_TITLE_CHARS: usize = 200;

/// The title as it may be stored and shown: secrets removed and capped at
/// [`MAX_TITLE_CHARS`]. A command keeps only its leading command words.
pub fn redact_title(title: &str, tool_name: Option<&str>, kind: Option<&str>) -> String {
    let title = title.trim();
    if title.is_empty() { return String::new(); }
    let text = if tool_name == Some("Bash") || kind == Some("execute") {
        command_words(title)
    } else {
        let mut previous = "";
        title.split_whitespace().map(|word| {
            let scheme = previous.trim_end_matches(':').to_ascii_lowercase();
            previous = word;
            if matches!(scheme.as_str(), "bearer" | "basic" | "token") { "[redacted]".to_string() } else { redact_word(word) }
        }).collect::<Vec<_>>().join(" ")
    };
    let mut chars = text.chars();
    let capped: String = chars.by_ref().take(MAX_TITLE_CHARS).collect();
    if chars.next().is_none() { return capped; }
    let mut capped: String = capped.chars().take(MAX_TITLE_CHARS - 1).collect();
    capped.push('…');
    capped
}

fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
}

/// `git push origin main` → `git push …`; arguments, flags and leading
/// `NAME=value` assignments are dropped.
fn command_words(command: &str) -> String {
    let command = command.trim_matches('`').trim();
    let mut cut = command.split_whitespace().next().is_some_and(is_assignment);
    let mut kept: Vec<&str> = Vec::new();
    for word in command.split_whitespace().skip_while(|word| is_assignment(word)) {
        let keep = if kept.is_empty() {
            !word.starts_with('-') && word.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'))
        } else {
            kept.len() < 2 && word.len() <= 24 && word.starts_with(|c: char| c.is_ascii_lowercase())
                && word.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        };
        if !keep { cut = true; break; }
        let word = if kept.is_empty() { word.rsplit('/').next().unwrap_or(word) } else { word };
        kept.push(word);
    }
    if kept.is_empty() { return "Run a command".into(); }
    let mut text = kept.join(" ");
    if cut { text.push_str(" …"); }
    text
}

fn secret_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["token", "secret", "password", "passwd", "key", "auth", "credential", "signature", "session"].iter().any(|s| name.contains(s))
}

/// How well-known credentials start.
pub(super) const TOKEN_PREFIXES: [&str; 22] = [
    "sk-", "sk_", "pk_", "rk_", "ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_", "xox", "glpat-", "AKIA", "ASIA",
    "AIza", "eyJ", "SG.", "ya29.", "npm_", "hf_", "whsec_", "shpat_",
];

fn looks_like_token(word: &str) -> bool {
    let word = word.trim_matches(|c: char| matches!(c, '"' | '\'' | '`' | ',' | ';' | '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>'));
    if word.len() >= 12 && TOKEN_PREFIXES.iter().any(|prefix| word.starts_with(prefix)) { return true; }
    word.len() >= 24
        && word.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '='))
        && word.chars().any(|c| c.is_ascii_digit())
        && word.chars().any(|c| c.is_ascii_alphabetic())
}

fn redact_word(word: &str) -> String {
    if let Some(at) = word.find("://") {
        let (scheme, rest) = (&word[..at], &word[at + 3..]);
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let authority = &rest[..end];
        let host = authority.rsplit('@').next().unwrap_or(authority);
        let tail = &rest[end..];
        let path_end = tail.find(['?', '#']).unwrap_or(tail.len());
        let path = tail[..path_end].split('/')
            .map(|segment| if looks_like_token(segment) { "[redacted]" } else { segment })
            .collect::<Vec<_>>().join("/");
        let credentials = if authority.contains('@') { "[redacted]@" } else { "" };
        let query = if path_end < tail.len() { "?[redacted]" } else { "" };
        return format!("{scheme}://{credentials}{host}{path}{query}");
    }
    if let Some((name, value)) = word.split_once(['=', ':']) {
        if !value.is_empty() && secret_name(name) { return format!("{name}=[redacted]"); }
    }
    if looks_like_token(word) { "[redacted]".into() } else { word.into() }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum App {
    /// The tool belongs to no app, or to one the member was given.
    Fine,
    /// The host knows the app and the member was not given it.
    NotGiven,
    /// The host cannot tell which app this is, or whether it was given.
    Unknown,
}

/// Whether the member was given the app behind `tool_name`. Everything but
/// [`App::Fine`] asks the user; the difference is only what the user is told.
fn app_of(member: &CrewMember, tool_name: &str, name: Option<&str>, registry: &[crate::automation::mcp::McpServerEntry]) -> App {
    let Some(name) = name else {
        return if tool_name.starts_with("mcp__") { App::Unknown } else { App::Fine };
    };
    let given: Vec<_> = member.mcp_servers.iter().map(|id| crate::automation::mcp::find_server(registry, id)).collect();
    if given.iter().flatten().any(|server| server.name == name && server.acp_server().is_some()) { return App::Fine; }
    // Agents rewrite names: `My Mail` is exposed as `My_Mail`.
    let same = |server: &crate::automation::mcp::McpServerEntry| exposed_name(&server.name) == exposed_name(name);
    // An assigned app that is gone from the registry could be this one.
    let unsure = given.iter().any(|server| server.is_none_or(same));
    if !unsure && registry.iter().any(same) { App::NotGiven } else { App::Unknown }
}

fn exposed_name(name: &str) -> String {
    name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect()
}

/// The [`always_asks`] id of the guard that sends this request to the user,
/// or `None` when host policy may answer it. A specific category wins over
/// `unverified`, which covers what the host cannot judge or allow only once.
#[must_use]
pub fn fired_guard(member: &CrewMember, request: &ApprovalRequest, context: &GuardContext, registry: &[crate::automation::mcp::McpServerEntry]) -> Option<&'static str> {
    let tool_name = request.tool_name.as_deref().unwrap_or_default();
    // An app's delete tool reports kind `other`; only its name tells, or the
    // action in its arguments.
    if request.kind.as_deref() == Some("delete") || deletes(tool_name) || context.deletes(tool_name) { return Some("delete"); }
    if context.payment_title || mentions_payment(&format!("{tool_name} {}", request.title)) { return Some("payments"); }
    if context.many_recipients { return Some("mass_messaging"); }
    if context.posts(tool_name) { return Some("public_posting"); }
    let app = app_of(member, tool_name, request.mcp_server.as_deref(), registry);
    if app == App::NotGiven { return Some("unassigned_app"); }
    let unverified = app == App::Unknown
        || !context.known || request.title.trim().is_empty() || tool_name.trim().is_empty()
        || matches!(request.kind.as_deref(), None | Some("switch_mode")) || request.option("allow_once").is_none();
    unverified.then_some("unverified")
}

fn start_setup(member: &CrewMember) -> StartSetup<'_> {
    StartSetup {
        agent: &member.brain.agent_id,
        mode: member.brain.mode.as_deref(),
        options: &member.brain.config_options,
        asks_when_unset: member.approvals == SubagentApprovals::Ask,
    }
}

/// Whether `member` would ask less than `stored`, or than a new member that
/// always asks: approvals set to allow everything, a mode that asks less, a
/// mode left to an agent that may never ask, or one more app whose tools
/// already run without asking. The host puts a member that asks in an asking
/// mode, but only on an agent it knows one of.
pub(super) fn asks_less(stored: Option<&CrewMember>, member: &CrewMember, rules: &[ApprovalRule]) -> bool {
    let allows_all = member.approvals == SubagentApprovals::AllowAll;
    if allows_all && stored.is_none_or(|stored| stored.approvals != SubagentApprovals::AllowAll) {
        return true;
    }
    if setup_asks_less(stored.map(start_setup), start_setup(member)) {
        return true;
    }
    let start_mode_counts = allows_all || listed_asking_mode(&member.brain.agent_id).is_none();
    if start_mode_counts && stored.is_some_and(|stored| unsets_a_known_mode(start_setup(stored), start_setup(member))) {
        return true;
    }
    let skips_asking = allows_all || rules.iter().any(|rule| rule.enabled && rule.member_id == member.id);
    skips_asking
        && member.mcp_servers.iter().any(|app| stored.is_none_or(|stored| !stored.mcp_servers.contains(app)))
}

impl CrewStore {
    /// The member the first of `chats` that is a member's chat belongs to.
    #[must_use]
    pub fn member_for_chats(&self, chats: &[String]) -> Option<super::MemberId> {
        chats.iter().find_map(|chat| self.member_of_chat(chat))
    }

    pub fn change_rule(&self, id: &str, enabled: Option<bool>) -> Result<(), CrewError> {
        let _writer = self.writer.lock();
        let mut next = self.prepare()?;
        let rule = next.rules.iter_mut().find(|r| r.id == id)
            .ok_or_else(|| CrewError::Invalid("unknown ruleId".into()))?;
        if let Some(enabled) = enabled { rule.enabled = enabled; }
        let deleted = enabled.is_none().then(|| rule.clone());
        if deleted.is_some() { next.rules.retain(|r| r.id != id); }
        self.finish(next)?;
        if let Some(rule) = &deleted { self.hold_offers(rule); }
        log::info!("[crew-approvals] rule changed");
        Ok(())
    }

    /// The rule a person makes from `request` by hand.
    pub fn rule_from_request(&self, request: &ApprovalRequest, label: Option<&str>, device: Option<String>) -> Result<ApprovalRule, CrewError> {
        let _writer = self.writer.lock();
        self.save_rule(request, label.unwrap_or(&request.title), device, false)
    }

    /// Makes the rule from `request`, or turns it on. Call with the writer
    /// lock held.
    pub(super) fn save_rule(&self, request: &ApprovalRequest, label: &str, device: Option<String>, offered: bool) -> Result<ApprovalRule, CrewError> {
        let mut next = self.prepare()?;
        let member = request.member_id.as_ref().filter(|id| next.member(id).is_some())
            .cloned().ok_or_else(|| CrewError::Invalid("request has no current crew member".into()))?;
        if request.tool_name.is_none() && request.mcp_server.is_none() {
            return Err(CrewError::Invalid("request has no recognizable tool or MCP server".into()));
        }
        let label = label.trim();
        if label.is_empty() || label.len() > 512 { return Err(CrewError::Invalid("label must contain 1 to 512 bytes".into())); }
        let matcher = RuleMatch::of(request);
        let rule = if let Some(rule) = next.rules.iter_mut().find(|r| r.member_id == member && r.matcher == matcher) {
            rule.enabled = true;
            rule.offered &= offered;
            rule.clone()
        } else {
            if next.rules.len() >= 1000 { return Err(CrewError::Invalid("too many approval rules".into())); }
            let rule = ApprovalRule { id: uuid::Uuid::new_v4().to_string(), member_id: member, label: label.into(), matcher, created_at: now_ms(), created_by_device: device, uses: 0, last_used_at: None, enabled: true, offered };
            next.rules.push(rule.clone());
            rule
        };
        self.finish(next)?;
        log::info!("[crew-approvals] rule enabled from request");
        Ok(rule)
    }

    /// None means ask the user. Persistence failure also fails closed.
    /// `asks_first` is the group's word on the turn (`rooms::asks_first`): it
    /// takes the member's `AllowAll` away, not its rules. In work the member
    /// began alone a message and a command ask as well. One of the host's own
    /// tools is allowed without a ledger entry and leaves the request pending.
    pub fn approve_request(&self, request: &mut ApprovalRequest, context: &GuardContext, registry: &[crate::automation::mcp::McpServerEntry], asks_first: bool) -> Result<Option<String>, CrewError> {
        let _writer = self.writer.lock();
        let Some(member) = request.member_id.as_deref().and_then(|id| self.state().member(id).cloned()) else { return Ok(None); };
        if let Some(option) = request.option("allow_once").filter(|_| context.own_tool) {
            log::debug!("[crew-approvals] one of the host's own tools allowed once");
            return Ok(Some(option));
        }
        request.beyond_offer = context.beyond_offer(request);
        // Before `writable`, so a read-only crew still names the guard.
        request.always_asks = fired_guard(&member, request, context, registry).map(str::to_string);
        if request.always_asks.is_some() || context.asks_alone(request) { return Ok(None); }
        self.writable()?;
        let allow_all = member.approvals == SubagentApprovals::AllowAll && !asks_first && !context.began_alone;
        // `other` says nothing about what the tool does: only a rule made for
        // that exact kind, or AllowAll, covers it.
        let other = request.kind.as_deref() == Some("other");
        let rule = self.state().rules.iter()
            .find(|r| r.matches(request) && (!other || r.matcher.kind.as_deref() == Some("other")))
            .map(|r| r.id.clone());
        if rule.is_none() && !allow_all { return Ok(None); }
        // Some agents offer no "once": then nothing is decided here.
        let Some(option) = request.option("allow_once") else { return Ok(None); };
        request.rule_id.clone_from(&rule);
        request.state = RequestState::AutoAllowed;
        request.resolved_at = Some(now_ms());
        if let Err(error) = self.requests.insert(request.clone()) {
            // A rename may have landed despite a failed directory sync.
            if self.requests.expire(std::slice::from_ref(&request.request_id)).is_err() {
                log::warn!("[crew-approvals] unhanded automatic decision could not be synced");
            }
            return Err(error);
        }
        if let Some(rule) = &rule { self.count_rule_use(rule); }
        log::info!("[crew-approvals] request allowed once by host policy");
        Ok(Some(option))
    }
}

#[cfg(test)]
#[path = "approvals_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "approvals_turn_tests.rs"]
mod turn_tests;
