//! Host-owned Crew approval rules and the fixed must-ask boundary.
use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use troupe_crew_words::secrets::TOKEN_PREFIXES;
use troupe_crew_words::talks::Talk;

use super::harmless::{is_plain_argument, known_tool, only_reads, FileArguments, KnownTool};
use super::requests::{ApprovalRequest, RequestState};
use super::store::now_ms;
use super::tool_name::{bare_delete_verb, deletes, deletes_as, on_public_network, posts_as, posts_publicly, split, word_parts};
use super::{CrewError, CrewMember, CrewState, CrewStore};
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

    /// Whether it can cover a request that [`runs_commands`]. A field that it
    /// leaves open can be anything there.
    fn covers_commands(&self) -> bool {
        let is_own = self.mcp_server.is_none() && self.kind.as_deref().is_none_or(|kind| kind == "execute");
        is_own || self.tool_name.as_deref().is_none_or(names_command)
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
    /// Saved, switched off, for an answer that has not counted yet
    /// ([`CrewStore::save_rule_off`]). One left like this by a host that
    /// stopped goes at the next start: nobody made it, and it would keep the
    /// host from offering a rule for that tool.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unanswered: bool,
}

impl ApprovalRule {
    pub fn matches(&self, request: &ApprovalRequest) -> bool {
        self.enabled && request.member_id.as_deref() == Some(&self.member_id) && self.matcher.covers(request)
            && !(self.offered && request.beyond_offer)
    }

    /// Whether it may allow something in work the member began by itself.
    pub(super) fn counts_alone(&self) -> bool {
        let tool_name = self.matcher.tool_name.as_deref().unwrap_or_default();
        known_tool(self.matcher.kind.as_deref(), tool_name, &BTreeSet::new()).is_some()
    }
}

pub fn always_asks() -> Value {
    json!([
        {"id":"payments", "label":"Paying, refunding or making payment links"},
        {"id":"mass_messaging", "label":"Messaging more than 10 people at once"},
        {"id":"delete", "label":"Deleting email, chats or files"},
        {"id":"public_posting", "label":"Posting publicly"},
        {"id":"unassigned_app", "label":"Using an app the member wasn't given"},
        {"id":"check_first", "label":"An address, link or amount that is new or looks wrong"},
        {"id":"unverified", "label":"Anything Troupe can't check or allow just once"}
    ])
}

pub fn mcp_server(name: &str) -> Option<String> {
    let (server, tool) = name.strip_prefix("mcp__")?.split_once("__")?;
    (!server.is_empty() && !tool.is_empty()).then(|| server.to_string())
}

/// Whether `arguments` say nothing: some agents begin or end a call with such.
pub(crate) fn has_nothing(arguments: &Value) -> bool {
    arguments.is_null() || arguments.as_object().is_some_and(serde_json::Map::is_empty)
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
    /// The arguments are there and empty.
    says_nothing: bool,
    /// The call is for one of the host's own tools that never ask
    /// ([`never_asks`](super::host_tools::never_asks)).
    pub own_tool: bool,
    /// The member began this work by itself, or nobody knows who did
    /// ([`began_alone`](super::rooms::began_alone)): only a rule counts, and
    /// only for what the host recognises as harmless.
    pub began_alone: bool,
    /// The user wrote it on their phone
    /// ([`began_on_phone`](super::rooms::began_on_phone)): no rule for a
    /// command counts.
    pub on_phone: bool,
    /// Unseen words from the phone have it ask: it counts as on the phone.
    pub unseen: Option<BecauseUnseen>,
    /// Every file the call names is in the folder of the chat, and none can
    /// allow commands or steer the member (`acp::session::tool_policy`).
    pub in_own_folder: bool,
    /// Something in the request looks wrong ([`super::check`]), or nobody could
    /// look because its arguments are gone. `false` says nothing about it.
    pub looks_wrong: bool,
    /// An app's tool gets an argument that is not on the list of plain ones,
    /// see [`is_plain_argument`].
    holds_unknown: bool,
    /// What the arguments say to one of the agent's own file tools.
    file: FileArguments,
    /// The arguments have the path of an API for payments, "/v1/refunds".
    payment_path: bool,
    /// The arguments choose what the tool does, whatever they say.
    names_action: bool,
    /// The arguments name a delete, as in `{tool_slug: "GMAIL_DELETE_MESSAGE"}`.
    names_delete: bool,
    /// Delete words that are a whole action, as in `{action: "remove"}`. What
    /// they act on is in the tool's name.
    delete_verbs: BTreeSet<&'static str>,
    /// What the arguments ask the tool to do, as in `{action: "create"}` or
    /// `{tool_slug: "TWITTER_CREATE_POST"}`. Whether that posts publicly is
    /// judged with the tool's name.
    actions: BTreeSet<String>,
}

/// The member asks in work that is not from the phone, because the user has not
/// seen in Troupe what they wrote there ([`unseen_in`](super::rooms::unseen_in)).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BecauseUnseen {
    /// Where it stands; `None` when the host cannot tell.
    pub talk: Option<Talk>,
    /// The work asks first without that too.
    pub asks_anyway: bool,
}

impl GuardContext {
    pub fn from_raw(raw: Option<&Value>) -> Self {
        let mut context = Self { known: raw.is_some(), many_recipients: raw.is_some_and(many_recipients), payment_title: false, preview: super::requests::preview(raw), ..Self::default() };
        if let Some(raw) = raw {
            context.says_nothing = has_nothing(raw);
            context.holds_unknown = !raw.is_object();
            context.file = FileArguments::of(raw);
            context.note_actions(raw);
        }
        context
    }

    /// Adds what arguments the agent sent `earlier` for the same call say, so
    /// that emptier ones do not hide it.
    pub fn keep(&mut self, earlier: &Self) {
        // Else a card, a notification and a messenger would take the call for
        // one with nothing in it, and say that they show it whole.
        if self.says_nothing && earlier.known {
            self.preview.clone_from(&earlier.preview);
            self.says_nothing = earlier.says_nothing;
        }
        self.many_recipients |= earlier.many_recipients;
        self.holds_unknown |= earlier.holds_unknown;
        self.file = self.file.max(earlier.file);
        self.names_action |= earlier.names_action;
        self.names_delete |= earlier.names_delete;
        self.payment_path |= earlier.payment_path;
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
                    let is_known = if longest > 0 { value.is_string() }
                        else if ARGUMENT_KEYS.contains(&key.as_str()) { value.is_object() }
                        else { is_plain_argument(key, value) };
                    self.holds_unknown |= !is_known;
                    self.payment_path |= is_api_path(key) && value.as_str().is_some_and(mentions_payment);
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
            self.holds_unknown = true;
            return;
        }
        self.actions.insert(action.to_string());
        match bare_delete_verb(action) {
            Some(verb) => { self.delete_verbs.insert(verb); }
            None => self.names_delete |= deletes(action),
        }
    }

    fn deletes(&self, tool_name: &str) -> bool {
        self.names_delete || self.delete_verbs.iter().any(|verb| deletes_as(verb, tool_name))
    }

    /// Whether the host recognises `request` as harmless, by its tool, by what
    /// its arguments ask for and by every argument it has: see [`super::harmless`].
    pub(super) fn is_harmless(&self, request: &ApprovalRequest) -> bool {
        let tool_name = request.tool_name.as_deref().unwrap_or_default();
        self.known && match known_tool(request.kind.as_deref(), tool_name, &self.actions) {
            Some(KnownTool::File) => self.file == FileArguments::OneFile && self.in_own_folder,
            Some(KnownTool::App) => !self.holds_unknown,
            None => false,
        }
    }

    /// Whether the call only reads: one file that it names, or what an app has.
    pub(super) fn only_reads(&self, request: &ApprovalRequest) -> bool {
        let tool_name = request.tool_name.as_deref().unwrap_or_default();
        self.known && match known_tool(request.kind.as_deref(), tool_name, &self.actions) {
            Some(KnownTool::File) => self.file == FileArguments::OneFile && request.kind.as_deref() == Some("read"),
            Some(KnownTool::App) => only_reads(tool_name, &self.actions),
            None => false,
        }
    }

    /// Whether the arguments choose what the tool does, whatever they say.
    pub(super) fn names_action(&self) -> bool {
        self.names_action
    }

    fn posts(&self, tool_name: &str) -> bool {
        // On a public network the action says what a generic tool does.
        let by_name = self.actions.is_empty() || !on_public_network(tool_name);
        (by_name && posts_publicly(tool_name)) || self.actions.iter().any(|action| posts_as(action, tool_name))
    }
}

/// Whether an argument of this name holds an action or a tool name.
pub(super) fn action_key(key: &str) -> bool {
    matches!(word_parts(key).concat().as_str(),
        "action" | "actions" | "actionname" | "actionslug" | "actiontype" | "operation" | "operations" | "operationname"
        | "operationtype" | "op" | "method" | "methodname" | "verb" | "function" | "functionname" | "tool" | "tools"
        | "toolname" | "toolnames" | "toolslug" | "toolslugs" | "toolid")
}

/// Whether an argument of this name says what a tool for a whole app does.
pub(super) fn is_api_path(key: &str) -> bool {
    matches!(word_parts(key).concat().as_str(), "endpoint" | "path" | "route" | "url")
}

/// Whether `tool_name` is a tool for a whole app: its arguments have the path.
pub(super) fn is_api(tool_name: &str) -> bool {
    word_parts(split(tool_name).1).iter().any(|word| word == "api")
}

/// Arguments that hold the arguments of another call.
pub(super) const ARGUMENT_KEYS: [&str; 5] = ["arguments", "args", "input", "params", "parameters"];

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

pub(super) fn recipient_key(key: &str) -> bool {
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

/// `git push origin main` → `git push …`; arguments, flags, leading
/// `NAME=value` assignments and the program's folder are dropped.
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
        let name = if kept.is_empty() { word.rsplit('/').next().unwrap_or(word) } else { word };
        cut |= name.len() < word.len();
        kept.push(name);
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

pub(crate) fn exposed_name(name: &str) -> String {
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
    let pays_by_path = context.payment_path && is_api(tool_name);
    if pays_by_path || context.payment_title || mentions_payment(&format!("{tool_name} {}", request.title)) { return Some("payments"); }
    if context.many_recipients { return Some("mass_messaging"); }
    if context.posts(tool_name) { return Some("public_posting"); }
    let app = app_of(member, tool_name, request.mcp_server.as_deref(), registry);
    if app == App::NotGiven { return Some("unassigned_app"); }
    if context.looks_wrong { return Some("check_first"); }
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
/// mode left to an agent that may never ask, one more project, whose folder its
/// agent then opens, or one more app whose tools already run without asking.
/// The host puts a member that asks in an asking mode, but only on an agent it
/// knows one of.
/// A project of the whole crew is its own already.
pub(super) fn asks_less(stored: Option<&CrewMember>, member: &CrewMember, crew: &CrewState) -> bool {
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
    let is_new = |one: &String, of: fn(&CrewMember) -> &Vec<String>| stored.is_none_or(|stored| !of(stored).contains(one));
    if member.works_in.iter().any(|id| is_new(id, |of| &of.works_in) && !crew.projects.contains(id)) {
        return true;
    }
    let skips_asking = allows_all || crew.rules.iter().any(|rule| rule.enabled && rule.member_id == member.id);
    skips_asking && member.mcp_servers.iter().any(|app| is_new(app, |of| &of.mcp_servers))
}

/// Where in `crew` the rule for `request` is. A new one is switched off.
fn rule_for(crew: &mut CrewState, request: &ApprovalRequest, label: &str, device: Option<String>, offered: bool) -> Result<usize, CrewError> {
    let member = request.member_id.as_ref().filter(|id| crew.member(id).is_some())
        .cloned().ok_or_else(|| CrewError::Invalid("request has no current crew member".into()))?;
    if request.tool_name.is_none() && request.mcp_server.is_none() {
        return Err(CrewError::Invalid("request has no recognizable tool or MCP server".into()));
    }
    let label = label.trim();
    if label.is_empty() || label.len() > 512 { return Err(CrewError::Invalid("label must contain 1 to 512 bytes".into())); }
    let matcher = RuleMatch::of(request);
    if let Some(at) = crew.rules.iter().position(|r| r.member_id == member && r.matcher == matcher) {
        return Ok(at);
    }
    if crew.rules.len() >= 1000 { return Err(CrewError::Invalid("too many approval rules".into())); }
    crew.rules.push(ApprovalRule { id: uuid::Uuid::new_v4().to_string(), member_id: member, label: label.into(), matcher, created_at: now_ms(), created_by_device: device, uses: 0, last_used_at: None, enabled: false, offered, unanswered: false });
    Ok(crew.rules.len() - 1)
}

/// Whether `request` is to run a command on this computer, with the agent's own
/// tool or one of an app.
pub(super) fn runs_commands(request: &ApprovalRequest) -> bool {
    let is_own = request.mcp_server.is_none() && request.kind.as_deref() == Some("execute");
    is_own || request.tool_name.as_deref().is_some_and(names_command)
}

/// Whether a tool of this name runs commands.
fn names_command(tool_name: &str) -> bool {
    const WORDS: [&str; 9] = ["bash", "shell", "command", "commands", "cmd", "exec", "terminal", "powershell", "script"];
    word_parts(tool_name).iter().any(|word| WORDS.contains(&word.as_str()))
}

/// Whether one of `rules` that is on may let a command of `member` through,
/// whatever its label says: "npm test" can cover every command.
pub(super) fn lets_commands_through(rules: &[ApprovalRule], member: &str) -> bool {
    rules.iter().any(|rule| rule.enabled && rule.member_id == member && rule.matcher.covers_commands())
}

/// The answer that lets `request` of `member` through and the rule it is by,
/// `None` for the member's own setting. Nothing when the user is to be asked.
pub(super) fn allowed_by(rules: &[ApprovalRule], member: &CrewMember, request: &mut ApprovalRequest, context: &GuardContext, registry: &[crate::automation::mcp::McpServerEntry], asks_first: bool) -> Option<(String, Option<String>)> {
    // One yes to a tool that does what its arguments say, tells nothing about
    // the next call.
    request.beyond_offer = context.names_action || !context.is_harmless(request);
    request.always_asks = fired_guard(member, request, context, registry).map(str::to_string);
    if request.always_asks.is_some() || (context.began_alone && !context.is_harmless(request)) { return None; }
    let allow_all = member.approvals == SubagentApprovals::AllowAll && !asks_first && !context.began_alone;
    // `other` says nothing about what the tool does: only a rule made for that
    // exact kind, or AllowAll, covers it.
    let other = request.kind.as_deref() == Some("other");
    let no_rule = (context.on_phone || context.unseen.is_some()) && runs_commands(request);
    let rule = rules.iter()
        .filter(|_| !no_rule)
        .find(|r| r.matches(request) && (!other || r.matcher.kind.as_deref() == Some("other")))
        .map(|r| r.id.clone());
    if rule.is_none() && !allow_all { return None; }
    // Some agents offer no "once": then nothing is decided here.
    Some((request.option("allow_once")?, rule))
}

/// The talk with the unseen words, when nothing else has `request` wait.
fn waits_for_a_look(rules: &[ApprovalRule], member: &CrewMember, request: &ApprovalRequest, context: &GuardContext, registry: &[crate::automation::mcp::McpServerEntry]) -> Option<Talk> {
    let BecauseUnseen { talk, asks_anyway } = context.unseen.clone()?;
    let seen = GuardContext { unseen: None, ..context.clone() };
    allowed_by(rules, member, &mut request.clone(), &seen, registry, asks_anyway)?;
    talk
}

impl CrewStore {
    /// The member on the crew the first of `chats` that is a member's chat
    /// belongs to. When that member left, nobody's policy counts: see
    /// [`Self::member_left`].
    #[must_use]
    pub fn member_for_chats(&self, chats: &[String]) -> Option<super::MemberId> {
        let chat = chats.iter().find(|chat| self.member_of_chat(chat).is_some())?;
        super::MemberId::parse(&self.member_working_in(chat)?.id).ok()
    }

    /// Whether the first of `chats` that is a member's chat belongs to one who
    /// was let go. Then every call asks: another member may have the id by
    /// now, and what an agent's own profile allows was for the member's work.
    #[must_use]
    pub fn member_left(&self, chats: &[String]) -> bool {
        let chat = chats.iter().find(|chat| self.member_of_chat(chat).is_some());
        chat.is_some_and(|chat| self.member_working_in(chat).is_none())
    }

    pub fn change_rule(&self, id: &str, enabled: Option<bool>) -> Result<(), CrewError> {
        let _writer = self.writer.lock();
        let mut next = self.prepare()?;
        let rule = next.rules.iter_mut().find(|r| r.id == id)
            .ok_or_else(|| CrewError::Invalid("unknown ruleId".into()))?;
        if let Some(enabled) = enabled { (rule.enabled, rule.unanswered) = (enabled, false); }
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

    /// Saves the rule of an answer that is still to be given, switched off: a
    /// rule that cannot be saved answers nothing, and one whose answer does not
    /// count lets nothing through. [`Self::rule_from_request`] turns it on. One
    /// that is there already stays as it is. Answers the id of a new one.
    pub fn save_rule_off(&self, request: &ApprovalRequest, label: Option<&str>, device: Option<String>) -> Result<Option<String>, CrewError> {
        let _writer = self.writer.lock();
        let mut next = self.prepare()?;
        let known = next.rules.len();
        let at = rule_for(&mut next, request, label.unwrap_or(&request.title), device, false)?;
        if at < known { return Ok(None); }
        next.rules[at].unanswered = true;
        let id = next.rules[at].id.clone();
        self.finish(next)?;
        Ok(Some(id))
    }

    /// The answer of [`Self::save_rule_off`] did not count, so its new rule goes,
    /// unless somebody turned it on since.
    pub fn drop_rule_left_off(&self, id: &str) -> Result<(), CrewError> {
        let _writer = self.writer.lock();
        let mut next = self.prepare()?;
        next.rules.retain(|r| r.id != id || r.enabled);
        self.finish(next)?;
        Ok(())
    }

    /// Makes the rule from `request`, or turns it on. Call with the writer
    /// lock held.
    pub(super) fn save_rule(&self, request: &ApprovalRequest, label: &str, device: Option<String>, offered: bool) -> Result<ApprovalRule, CrewError> {
        let mut next = self.prepare()?;
        let at = rule_for(&mut next, request, label, device, offered)?;
        let rule = &mut next.rules[at];
        (rule.enabled, rule.unanswered) = (true, false);
        rule.offered &= offered;
        let rule = rule.clone();
        self.finish(next)?;
        log::info!("[crew-approvals] rule enabled from request");
        Ok(rule)
    }

    /// None means ask the user. Persistence failure also fails closed.
    /// `asks_first` is the group's word on the turn (`rooms::asks_first`): it
    /// takes the member's `AllowAll` away, not its rules. Work the member began
    /// alone does so too, and there all asks that is not harmless. One of the
    /// host's own tools is allowed without a ledger entry and leaves the
    /// request pending.
    pub fn approve_request(&self, request: &mut ApprovalRequest, context: &GuardContext, registry: &[crate::automation::mcp::McpServerEntry], asks_first: bool) -> Result<Option<String>, CrewError> {
        let _writer = self.writer.lock();
        let Some(member) = request.member_id.as_deref().and_then(|id| self.state().member(id).cloned()) else { return Ok(None); };
        if let Some(option) = request.option("allow_once").filter(|_| context.own_tool) {
            log::debug!("[crew-approvals] one of the host's own tools allowed once");
            return Ok(Some(option));
        }
        let state = self.state();
        let rules = &state.rules;
        let Some((option, rule)) = allowed_by(rules, &member, request, context, registry, asks_first) else {
            request.unseen = waits_for_a_look(rules, &member, request, context, registry);
            return Ok(None);
        };
        // After the guards, so a read-only crew still names the one that fired.
        self.writable()?;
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
        self.let_through(&request.session_id, &request.found.taught());
        if !context.only_reads(request) { super::rooms::left_something_in(&request.session_id); }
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
