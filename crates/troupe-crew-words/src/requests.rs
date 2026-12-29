//! One request of the approval ledger as the host sends it, and what it offers.

use serde::Deserialize;

use crate::changed::{Changed, changed};
use crate::names::humanize;
use crate::request_words::Verb;
use crate::shown_files::RequestFile;
use crate::talks::Talk;

/// The host caps edited text at 8 KiB of UTF-8.
pub const MAX_EDIT_BYTES: usize = 8192;

/// The Always-asks category of a request that has something strange in it. A computer that does not
/// know it looks for nothing.
pub const CHECK_FIRST: &str = "check_first";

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
    /// The words the person last had before them of this same message to the same person: an earlier
    /// draft they refused, or their own version of it. Only beside `draft`. None when the host is not
    /// sure that it is the same message, and from an older host. See [`Self::changed`].
    #[serde(default)]
    pub before: Option<String>,
    /// More than the words is another one than in the earlier request: the subject, a file, a time.
    /// Only beside `before`. False does not say that a file still holds the same.
    #[serde(default)]
    pub also_changed: bool,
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
    /// The files it would send, only while it waits. None from an older host, which does not look at
    /// them, and for a request without any.
    #[serde(default)]
    pub files: Vec<RequestFile>,
    /// How many more there are than `files` has.
    #[serde(default)]
    pub more_files: usize,
    /// The host's sentence for a file that was changed right after the yes.
    #[serde(default)]
    pub changed_after_yes: Option<String>,
    /// The member would not ask if the person had seen what was written in Telegram in this talk.
    #[serde(default)]
    pub unseen: Option<Talk>,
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

/// A field that is there, `null` included.
fn told<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(d).map(Some)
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

    /// What is different in the draft since the person last had this message before them. None when
    /// that is not known. Its places are those of the draft without the space around it, which is
    /// how the card shows it. Work it out once for a request, not for every frame.
    #[must_use]
    pub fn changed(&self) -> Option<Changed> {
        changed(self.before.as_deref()?, self.drafted()?.trim())
    }

    /// The quiet line under what is `changed` in the words, when something besides them is new. None
    /// where a file on the card says already that it is another one.
    #[must_use]
    pub fn also_new(&self, changed: &Changed) -> Option<&'static str> {
        let is_said = self.framed().any(|file| file.new_words().is_some());
        (self.also_changed && !is_said).then_some(match changed {
            Changed::Nothing => "Something besides the words is new.",
            Changed::Words(_) | Changed::NewText => "Something besides the words is new too.",
        })
    }

    /// Option mapping. Only `allow_once` and `reject_once` are buttons; `allow_always`
    /// and `reject_always` never are.
    #[must_use]
    pub fn offer(&self, edit_supported: bool) -> Offer {
        let verb = self.verb();
        let yes = if self.looks_wrong() || self.hides_a_file() { verb.anyway() } else { verb.yes() };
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

    pub fn has_follow_up(&self, state: &str) -> bool {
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

#[cfg(test)]
#[path = "requests_tests.rs"]
mod tests;
