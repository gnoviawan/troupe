//! The words on an approval card: who wants to do what, what is in it, what follows from a yes, and
//! what "without asking" covers. A title is written by the member, so everything that says how much
//! a yes allows (the buttons, the consequence, the rule) comes from what the host tells instead.

use serde_json::{Map, Value};

use crate::finding_words::goes_along;
use crate::names::{act, arguments, file_work, humanize, is_tool_name, plain_label, plain_tool, runs_commands};
use crate::requests::{ApprovalRequest, CHECK_FIRST, MAX_EDIT_BYTES, RequestState};

/// What the buttons say, and what they allow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    Send,
    Post,
    Pay,
    /// Everything else, and everything that is not surely one of the others.
    Allow,
}

impl Verb {
    #[must_use]
    pub const fn yes(self) -> &'static str {
        match self {
            Self::Send => "Send",
            Self::Post => "Post",
            Self::Pay => "Pay",
            Self::Allow => "Allow",
        }
    }

    /// The yes of a request that has something strange in it.
    #[must_use]
    pub const fn anyway(self) -> &'static str {
        match self {
            Self::Send => "Send anyway",
            Self::Post => "Post anyway",
            Self::Pay => "Pay anyway",
            Self::Allow => "Allow anyway",
        }
    }

    #[must_use]
    pub const fn no(self) -> &'static str {
        match self {
            Self::Send => "Don't send",
            Self::Post => "Don't post",
            Self::Pay => "Don't pay",
            Self::Allow => "Don't allow",
        }
    }

    /// After a yes. The host knows the answer, not whether the app then did it.
    #[must_use]
    pub const fn allowed(self) -> &'static str {
        match self {
            Self::Send => "Allowed to send",
            Self::Post => "Allowed to post",
            Self::Pay => "Allowed to pay",
            Self::Allow => "Allowed",
        }
    }

    #[must_use]
    pub const fn refused(self) -> &'static str {
        match self {
            Self::Send => "Not sent",
            Self::Post => "Not posted",
            Self::Pay => "Not paid",
            Self::Allow => "Not allowed",
        }
    }
}

/// The parts of a tool's own name, in lower case: `chat.postMessage` is chat, post, message.
fn parts(tool: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut lower = false;
    for c in tool.rsplit("__").next().unwrap_or(tool).chars() {
        if !c.is_alphanumeric() || (c.is_uppercase() && lower) {
            out.push(String::new());
        }
        if c.is_alphanumeric() {
            out.last_mut()
                .expect("never empty")
                .extend(c.to_lowercase());
        }
        lower = c.is_lowercase();
    }
    out.retain(|part| !part.is_empty());
    out
}

/// What a tool name may start with before its verb: `email_send`, `chat_post_message`.
const THINGS: [&str; 12] = [
    "channel",
    "chat",
    "dm",
    "email",
    "emails",
    "gmail",
    "instagram",
    "mail",
    "message",
    "messages",
    "slack",
    "whatsapp",
];
const POSTS: [&str; 6] = ["post", "posts", "reel", "story", "tweet", "tweets"];
const PUBLISHED: [&str; 3] = ["media", "photo", "video"];
const MONEY: [&str; 7] = [
    "crypto",
    "funds",
    "money",
    "payment",
    "payout",
    "refund",
    "transaction",
];
/// A second thing the same call does, or something that is no message: then no single verb is the
/// whole truth.
const MORE: [&str; 20] = [
    "and", "archive", "command", "delete", "destroy", "draft", "drafts", "get", "input", "key",
    "keys", "list", "or", "query", "read", "remove", "request", "schedule", "signal", "webhook",
];

/// Whether a tool of this name sends or posts what it is given, so that the card says of its files
/// that they go along.
#[must_use]
pub fn sends_or_posts(tool: &str) -> bool {
    matches!(verb_of(tool), Verb::Send | Verb::Post)
}

fn verb_of(tool: &str) -> Verb {
    let parts = parts(tool);
    let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
    let start = parts
        .iter()
        .position(|part| !THINGS.contains(part))
        .unwrap_or(parts.len());
    let Some((verb, rest)) = parts[start..].split_first() else {
        return Verb::Allow;
    };
    if rest.iter().any(|part| MORE.contains(part)) {
        return Verb::Allow;
    }
    let has = |list: &[&str]| rest.iter().any(|part| list.contains(part));
    match *verb {
        "send" if has(&MONEY) => Verb::Pay,
        "send" | "reply" | "forward" => Verb::Send,
        "post" if has(&["message"]) => Verb::Send,
        "tweet" => Verb::Post,
        "post" if rest.is_empty() || has(&POSTS) || has(&["comment", "reply", "to"]) => Verb::Post,
        "publish" if has(&POSTS) || has(&PUBLISHED) => Verb::Post,
        "create" | "make" | "share" if rest.last().is_some_and(|last| POSTS.contains(last)) => {
            Verb::Post
        }
        "pay" => Verb::Pay,
        _ => Verb::Allow,
    }
}

/// What `r` says in the member's own chat, where the call is at hand in full, and elsewhere, where
/// only the ledger's copy is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Words {
    /// "Raka wants to post on Instagram". Always starts with the name.
    pub title: String,
    /// The tool and its app, when the title, which the member wrote, does not name them.
    pub uses: Option<String>,
    /// The command it would run, exactly as it is.
    pub command: Option<String>,
    /// "To", "Subject" and the rest of what the call carries.
    pub facts: Vec<(String, String)>,
    /// The words that would go out.
    pub text: Option<String>,
    pub missing: Missing,
    /// Something here only stands for what a yes allows, and says so where it stands: a secret, a
    /// file by its name, a title the host cut or masked. `missing` does not count it, so the card
    /// says it once.
    pub hides: bool,
}

impl Words {
    /// Whether these are all of what a yes allows. Whoever gives a yes to words alone, without the
    /// computer beside them, asks this.
    #[must_use]
    pub fn tell_all(&self) -> bool {
        self.missing == Missing::Nothing && !self.hides
    }

    /// What was asked, for the line after the answer: "Send the reply to Pak Budi".
    #[must_use]
    pub fn asked(&self, name: &str) -> String {
        if let Some(command) = &self.command {
            return format!("Run {command}");
        }
        let words = self.title.strip_prefix(name).unwrap_or(&self.title);
        let words = words
            .strip_prefix(" wants to ")
            .or_else(|| words.strip_prefix(" asks: "))
            .unwrap_or(words)
            .trim();
        let mut letters = words.chars();
        letters
            .next()
            .map(|first| first.to_uppercase().chain(letters).collect())
            .unwrap_or_default()
    }
}

/// How much of what a yes allows the card can't show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Missing {
    /// Only when that is known: a card may never claim to show it all when it does not.
    #[default]
    Nothing,
    /// So many things of the call, besides what is there.
    More(usize),
    /// A part is there and the rest is not.
    Rest,
    /// A part is there, and nothing says whether it is all.
    Maybe,
    All,
}

impl Missing {
    /// Something is on the card, and there is more to read or may be.
    #[must_use]
    pub const fn in_part(self) -> bool {
        matches!(self, Self::More(_) | Self::Rest | Self::Maybe)
    }

    const fn beside(others: usize) -> Self {
        match others {
            0 => Self::Nothing,
            others => Self::More(others),
        }
    }
}

/// The fields a message's words come in: the host's, in its order (`TEXT_FIELDS` in its
/// `crew/draft.rs`), then one more.
const TEXT_FIELDS: [&str; 8] = [
    "text", "body", "message", "content", "reply", "caption", "comment", "html",
];

/// What the ledger says of a call that is not at hand: how much there is, never what.
struct Shape {
    /// The fields it counts.
    fields: usize,
    /// The fields it leaves out because of their names. None from an older host, which leaves them
    /// out as well and does not say so.
    hidden: Option<usize>,
    /// How long each text is, in bytes.
    texts: Vec<usize>,
}

impl Shape {
    fn read(preview: &str) -> Option<Self> {
        let list: Vec<Value> = serde_json::from_str(preview).ok()?;
        let mut shape = Self {
            fields: 0,
            hidden: None,
            texts: Vec::new(),
        };
        for field in &list {
            if let Some(hidden) = field.get("hidden").and_then(Value::as_u64) {
                shape.hidden = Some(usize::try_from(hidden).unwrap_or(usize::MAX));
                continue;
            }
            // The host folds the fields that did not fit into one "3 more fields".
            let folded = field.get("…").and_then(Value::as_str);
            shape.fields += folded
                .and_then(|words| words.split(' ').next()?.parse().ok())
                .unwrap_or(1);
            let size = field.get("value").and_then(Value::as_str);
            let size = size
                .and_then(|size| size.strip_prefix("[text: ")?.strip_suffix(" bytes]"))
                .and_then(|size| size.parse::<usize>().ok());
            shape.texts.extend(size);
        }
        Some(shape)
    }

    fn all(&self) -> usize {
        self.fields.saturating_add(self.hidden.unwrap_or(0))
    }

    /// What is missing beside the one text `shown`.
    fn beside(&self, shown: &str) -> Missing {
        if self.hidden.is_some() && self.texts.contains(&shown.len()) {
            return Missing::beside(self.all() - 1);
        }
        if self.all() > 1 {
            Missing::Rest
        } else {
            Missing::Maybe
        }
    }
}

/// Whether the host counts a field of this name (`preview` in its `crew/requests.rs`).
fn counted(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    ![
        "token",
        "password",
        "key",
        "secret",
        "authorization",
        "credential",
    ]
    .iter()
    .any(|part| key.contains(part))
}

fn secret(key: &str) -> bool {
    let parts = parts(key);
    parts.iter().any(|part| {
        matches!(
            part.as_str(),
            "token"
                | "password"
                | "passwd"
                | "secret"
                | "authorization"
                | "credential"
                | "credentials"
                | "apikey"
                | "cookie"
        )
    }) || parts
        .windows(2)
        .any(|pair| pair[1] == "key" && matches!(pair[0].as_str(), "api" | "access" | "private"))
}

/// Whether `key` is a secret, or anything in `value` is.
fn holds_secret(key: &str, value: &Value) -> bool {
    secret(key)
        || match value {
            Value::Array(list) => list.iter().any(|value| holds_secret("", value)),
            Value::Object(map) => map.iter().any(|(key, value)| holds_secret(key, value)),
            _ => false,
        }
}

/// Whether the host neither cut `title` nor masked something in it (`redact_title` in its
/// `crew/approvals.rs`).
pub(crate) fn is_whole(title: &str) -> bool {
    !title.ends_with('…') && !title.contains("[redacted]")
}

fn plain(value: &Value) -> String {
    match value {
        Value::Null => "nothing".to_owned(),
        Value::Bool(on) => if *on { "yes" } else { "no" }.to_owned(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.trim().to_owned(),
        Value::Array(list) => list.iter().map(plain).collect::<Vec<_>>().join(", "),
        Value::Object(map) => map
            .iter()
            .map(|(k, v)| format!("{}: {}", humanize(k), shown(k, v)))
            .collect::<Vec<_>>()
            .join("; "),
    }
}

fn shown(key: &str, value: &Value) -> String {
    if secret(key) {
        "not shown, it is secret".to_owned()
    } else {
        plain(value)
    }
}

fn fact(verb: Verb, key: &str, value: &Value) -> (String, String) {
    if let Some(files) = goes_along(verb, key, value) {
        return files;
    }
    let label = match key {
        "old_string" => "Old text".to_owned(),
        "new_string" => "New text".to_owned(),
        "replace_all" => "Every place it is in".to_owned(),
        _ => humanize(&parts(key).join(" ")),
    };
    let label = match value {
        Value::Array(list) if list.len() > 1 => format!("{label} ({})", list.len()),
        _ => label,
    };
    (label, shown(key, value))
}

/// `value` without the words the card shows as the text already, which the host also takes from one
/// level down. None when nothing else is in it.
fn without(value: &Value, text: Option<&str>) -> Option<Value> {
    let (Some(text), Value::Object(map)) = (text, value) else {
        return Some(value.clone());
    };
    let said = |key: &str| map.get(key).and_then(Value::as_str).map(str::trim) == Some(text);
    let Some(twice) = TEXT_FIELDS.into_iter().find(|key| said(key)) else {
        return Some(value.clone());
    };
    let mut rest = map.clone();
    rest.remove(twice);
    (!rest.is_empty()).then_some(Value::Object(rest))
}

fn known(name: Option<&String>) -> Option<&str> {
    name.map(|name| name.trim()).filter(|name| !name.is_empty())
}

/// A command as it reads in a title: without the quotes an agent puts around it, and None when it
/// only says that there is one.
fn command_in(title: &str) -> Option<&str> {
    let title = title.trim().trim_matches('`').trim();
    let vague = runs_commands(title)
        || matches!(
            title.to_lowercase().as_str(),
            "" | "run a command" | "run command" | "command"
        );
    (!vague).then_some(title)
}

impl ApprovalRequest {
    fn app(&self) -> Option<String> {
        known(self.mcp_server.as_ref()).map(humanize)
    }

    /// The Always-asks category the host named.
    fn guard(&self) -> Option<&str> {
        self.always_asks_id
            .as_ref()?
            .as_deref()
            .filter(|id| !id.is_empty())
    }

    /// It runs a command, with the AI's own tool.
    #[must_use]
    pub fn is_command(&self) -> bool {
        self.app().is_none()
            && (self.kind.as_deref() == Some("execute")
                || known(self.tool_name.as_ref()).is_some_and(runs_commands))
    }

    /// The verb of the buttons, from the tool's name and never from the title, which the member
    /// wrote: a tool that deletes must not have a button that says "Send".
    #[must_use]
    pub fn verb(&self) -> Verb {
        let deletes = self.kind.as_deref() == Some("delete") || self.guard() == Some("delete");
        match known(self.tool_name.as_ref()) {
            Some(tool) if !deletes && !self.is_command() => verb_of(tool),
            _ => Verb::Allow,
        }
    }

    /// "\"Send reply\" in Gmail", or what the AI's own tool does.
    #[must_use]
    pub fn uses(&self) -> Option<String> {
        let tool = known(self.tool_name.as_ref())?;
        Some(match self.app() {
            Some(app) => format!("\"{}\" in {app}", plain_tool(tool)),
            None if file_work(tool).is_some() => plain_label(tool),
            None => format!("\"{}\"", plain_tool(tool)),
        })
    }

    /// The words of the card. `call` is the member's chat's own copy of the tool call, which has
    /// everything; without it the card says what it can't show.
    #[must_use]
    pub fn words(&self, name: &str, call: Option<&Map<String, Value>>) -> Words {
        let raw = call
            .and_then(|c| c.get("rawInput"))
            .and_then(Value::as_object)
            .and_then(|raw| arguments(self.tool_name.as_deref(), raw));
        let shape = Shape::read(&self.preview);
        let live = call
            .and_then(|c| c.get("title"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim();
        let cut = self.title.trim_end().ends_with('…');
        let title = if (cut || self.is_command()) && !live.is_empty() {
            live
        } else {
            self.title.trim()
        };

        let mut words = Words::default();
        let mut taken: Option<&str> = None;
        if self.is_command() {
            let exact = raw
                .and_then(|raw| raw.get("command"))
                .map(|command| match command {
                    Value::Array(list) => list.iter().map(plain).collect::<Vec<_>>().join(" "),
                    other => plain(other),
                });
            words.title = format!("{name} wants to run a command on your computer");
            taken = exact.is_some().then_some("command");
            words.command = exact.or_else(|| command_in(title).map(str::to_owned));
            // The ledger has the first words of a command, and says when it left something out. An
            // older host drops the folder of the program and does not say so.
            words.missing = match &words.command {
                None => Missing::All,
                Some(_) if taken.is_some() => Missing::Nothing,
                Some(command) if command.ends_with('…') => Missing::Rest,
                Some(command) => match shape.as_ref().map(|shape| shape.beside(command)) {
                    Some(Missing::Rest) | None => Missing::Maybe,
                    Some(missing) => missing,
                },
            };
        } else {
            let own = self.sentence(name, title);
            words.uses = self.uses().filter(|_| own.is_some());
            words.hides = own.is_some() && !is_whole(title);
            words.title = own.unwrap_or_else(|| self.nameless(name));
        }

        words.text = self
            .draft
            .as_deref()
            .map(str::trim)
            .filter(|draft| !draft.is_empty())
            .map(str::to_owned);
        if let Some(raw) = raw {
            let is_text = |key: &&str| {
                raw.get(*key)
                    .and_then(Value::as_str)
                    .is_some_and(|s| words.text.as_deref().is_none_or(|text| text == s.trim()))
            };
            if taken.is_none()
                && let Some(key) = TEXT_FIELDS.iter().copied().find(is_text)
            {
                words.text = raw[key]
                    .as_str()
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty());
                taken = Some(key);
            }
            words.hides |= raw.iter().any(|(key, value)| {
                holds_secret(key, value) || goes_along(self.verb(), key, value).is_some()
            });
            let twice = words.text.as_deref().filter(|_| taken.is_none());
            words.facts = raw
                .iter()
                .filter(|(key, _)| taken != Some(key.as_str()))
                .filter_map(|(key, value)| Some(fact(self.verb(), key, &without(value, twice)?)))
                .collect();
            // The chat drops a field too big to hold, so the ledger can know of more.
            let dropped = shape.map_or(0, |shape| match shape.hidden {
                Some(_) => shape.all().saturating_sub(raw.len()),
                None => {
                    let here = raw.keys().filter(|key| counted(key)).count();
                    shape.fields.saturating_sub(here)
                }
            });
            let empty = words.text.is_none() && words.command.is_none() && words.facts.is_empty();
            if dropped > 0 && empty {
                words.missing = Missing::All;
            } else if words.missing == Missing::Nothing {
                words.missing = Missing::beside(dropped);
            }
        } else if !self.is_command() {
            words.missing = self.unseen(shape.as_ref(), &mut words.text);
            if let Some(files) = self.files_fact() {
                words.facts.push(files);
                words.hides = true;
                words.missing = self.beside_files(words.missing, shape.as_ref());
            }
        }
        words
    }

    /// How much the ledger's copy leaves out, with the older hosts' plain preview as the text.
    fn unseen(&self, shape: Option<&Shape>, text: &mut Option<String>) -> Missing {
        let preview = self.preview.trim();
        if text.is_none()
            && !preview.is_empty()
            && serde_json::from_str::<Value>(preview).is_err()
            && !preview.starts_with(['[', '{', '"'])
        {
            *text = Some(preview.to_owned());
        }
        match (shape, &self.draft) {
            (Some(shape), Some(draft)) if text.is_some() => shape.beside(draft),
            _ if text.is_some() => Missing::Maybe,
            // Asked for with nothing else. An older host says the same of a call whose only field
            // it hides, so only a host that counts those is believed.
            (Some(shape), _) if shape.hidden == Some(0) && shape.fields == 0 => Missing::Nothing,
            _ => Missing::All,
        }
    }

    /// What is `missing` besides the files, which the card has. The ledger counts the fields of the
    /// call and does not say which of them the files came in, so a number would count too many.
    fn beside_files(&self, missing: Missing, shape: Option<&Shape>) -> Missing {
        let has_more = |fields: usize| if fields > self.files.len() { Missing::Rest } else { Missing::Maybe };
        match missing {
            Missing::More(others) => has_more(others),
            Missing::All if self.framed().any(|file| !file.is_out_of_sight()) => shape.map_or(Missing::Rest, |shape| has_more(shape.all())),
            missing => missing,
        }
    }

    /// The member's own words for it. None when they are only the tool's name, or none.
    fn sentence(&self, name: &str, title: &str) -> Option<String> {
        // "Gmail: send_reply", as some AIs name a call.
        let of_app = title
            .split_once(": ")
            .filter(|(app, _)| self.app() == Some(humanize(app)));
        let own = of_app.map_or(title, |(_, tool)| tool);
        let same = |tool: &str| title == tool || humanize(own) == plain_tool(tool);
        if title.is_empty()
            || is_tool_name(title)
            || known(self.tool_name.as_ref()).is_some_and(same)
        {
            return None;
        }
        Some(match act(title) {
            Some(act) => format!("{name} wants to {act}"),
            None => format!("{name} asks: {title}"),
        })
    }

    fn nameless(&self, name: &str) -> String {
        match (
            known(self.tool_name.as_ref()).filter(|_| self.app().is_none()),
            self.uses(),
        ) {
            (Some("Read"), _) => format!("{name} wants to read a file"),
            (Some("Edit"), _) => format!("{name} wants to change a file"),
            (Some("Write"), _) => format!("{name} wants to write a file"),
            (_, Some(uses)) => format!("{name} wants to use {uses}"),
            (_, None) => format!("{name} wants to do something Troupe can't name"),
        }
    }

    /// What can follow from a yes, for the kinds the host always asks about. The host's guards look
    /// at names and not at what the app does, so these say what can happen, never that it will.
    /// Where a finding is why it asks, the finding says so and nothing does a second time.
    #[must_use]
    pub fn consequence(&self, name: &str) -> Option<String> {
        const LASTING: &str = "Troupe can't undo it.";
        let id = self
            .guard()
            .or_else(|| (self.kind.as_deref() == Some("delete")).then_some("delete"))?;
        Some(match id {
            "payments" => format!("This can move money. {LASTING}"),
            "mass_messaging" => match self.people {
                Some(people) => format!("{people} people get this. {LASTING}"),
                None => format!("This can reach more than 10 people at once. {LASTING}"),
            },
            "delete" => format!("This can delete things. {LASTING}"),
            "public_posting" => format!("Anyone may be able to see this. {LASTING}"),
            "unassigned_app" => match self.app() {
                Some(app) => format!("{app} is not one of the apps you gave {name}."),
                None => format!("This is not one of the apps you gave {name}."),
            },
            CHECK_FIRST => return None,
            _ if self.looks_wrong() => return None,
            _ => "Troupe can't tell what this does, so it always asks.".to_owned(),
        })
    }

    /// The outcome in one line, for the member `name`: "Allowed to send", "Not sent · from Chrome
    /// on Windows". `this` is this device, whose own answers do not say where they came from.
    #[must_use]
    pub fn outcome(&self, name: &str, this: Option<&str>) -> String {
        let answer = self.answer.as_ref();
        let base = match self.state {
            RequestState::AutoAllowed => "Allowed without asking".to_owned(),
            RequestState::Expired => "No longer waiting".to_owned(),
            _ if answer.is_some_and(|a| a.edited) => {
                match answer.and_then(|a| a.follow_up.as_deref()) {
                    Some("queued") => format!(
                        "{}. Your version goes to {name} next",
                        self.verb().refused()
                    ),
                    _ => format!("{}. Your version went to {name}", self.verb().refused()),
                }
            }
            // Always a no: a yes that came first is the answer.
            _ if self.is_check() => format!("{}. {name} checks it.", self.verb().refused()),
            _ if self.allowed() => self.verb().allowed().to_owned(),
            _ => self.verb().refused().to_owned(),
        };
        match answer
            .and_then(|a| answered_on(a.device_id.as_deref(), a.device_name.as_deref(), this))
        {
            Some(device) => format!("{} · from {device}", base.trim_end_matches('.')),
            None => base,
        }
    }

    /// The words by the "without asking" switch. The rule matches the tool, whatever is in the call,
    /// so it never says "like this".
    #[must_use]
    pub fn rule_words(&self, name: &str) -> Option<RuleWords> {
        let tool = known(self.tool_name.as_ref())?;
        // A permission holds wherever the teammate works, also in a group that asks first.
        let words = |switch: String, what: &str, any: &str, short: &str| RuleWords {
            switch,
            covers: format!(
                "Covers {what}, in your chat and in every group{any}. You can change this in About {name}."
            ),
            brief: format!("Covers {what}, in any chat or group{short}."),
        };
        if self.is_command() {
            let switch = format!("Let {name} run any command without asking");
            return Some(words(switch, &format!("every command {name} runs"), "", ""));
        }
        let uses = self.uses()?;
        let every = format!("every {uses}");
        let whatever = ", whatever is in it";
        let Some(app) = self.app() else {
            let what = match tool {
                "Read" => "read any file",
                "Edit" => "change any file",
                "Write" => "write any file",
                _ => {
                    let switch = format!("Let {name} use {uses} without asking");
                    return Some(words(switch, &every, whatever, whatever));
                }
            };
            let switch = format!("Let {name} {what} without asking");
            return Some(words(switch, "every file, in any folder", "", ""));
        };
        Some(match self.verb() {
            Verb::Send => words(
                format!("Let {name} send with {app} without asking"),
                &every,
                ", whoever gets it and whatever it says",
                ", to anyone",
            ),
            Verb::Post => words(
                format!("Let {name} post with {app} without asking"),
                &every,
                ", whatever it says",
                ", whatever it says",
            ),
            Verb::Pay | Verb::Allow => words(
                format!("Let {name} use {uses} without asking"),
                &every,
                whatever,
                whatever,
            ),
        })
    }
}

/// The words by the "without asking" switch: what it does, and all it covers.
#[derive(Debug, PartialEq, Eq)]
pub struct RuleWords {
    pub switch: String,
    pub covers: String,
    /// The same in two lines of a phone.
    pub brief: String,
}

/// How much room an edit has left, from nine tenths of what the host takes on: the words, and
/// whether it is too long to go.
#[must_use]
pub fn room_words(text: &str) -> Option<(String, bool)> {
    let letters = |n: usize| format!("{n} character{}", if n == 1 { "" } else { "s" });
    if text.len() > MAX_EDIT_BYTES {
        let over = text
            .char_indices()
            .filter(|(at, c)| at + c.len_utf8() > MAX_EDIT_BYTES)
            .count();
        return Some((format!("{} too long", letters(over)), true));
    }
    let left = MAX_EDIT_BYTES - text.len();
    // The host counts bytes; the letters still to come are taken to be like the ones that are there.
    (left * 10 <= MAX_EDIT_BYTES).then(|| {
        (
            format!("{} left", letters(left * text.chars().count() / text.len())),
            false,
        )
    })
}

/// Where an answer came from, to follow "from". None when it came from this device or nobody knows.
#[must_use]
pub fn answered_on(device: Option<&str>, name: Option<&str>, this: Option<&str>) -> Option<String> {
    let name = name.map(str::trim).filter(|name| !name.is_empty())?;
    if device.is_some() && device == this {
        return None;
    }
    // Names an app gives itself: "Chrome on Android", "Rune on Linux".
    let Some((app, system)) = name.split_once(" on ") else {
        return Some(name.to_owned());
    };
    if matches!(system, "Android" | "iPhone" | "iOS") {
        return Some("your phone".to_owned());
    }
    let app = if app == "Rune" { "Troupe" } else { app };
    Some(format!("{app} on {system}"))
}

#[cfg(test)]
#[path = "request_words_tests.rs"]
mod tests;
