//! What a card says about something strange in a request, beside the sentence the host made of it,
//! and what it says of the parts nobody judged: the files that go along, and a command that may send.
//! None of it tells that a request was looked at: a card without a finding reads as it always did.

use std::ops::Range;

use serde_json::Value;

use crate::crew_request_words::Verb;
use crate::crew_requests::{ApprovalRequest, Finding, FindingAbout, FindingKind};

/// How many findings a card shows before the rest is one press away.
pub const FIRST_CHECKS: usize = 3;

/// Under the open field of a request whose finding is about who gets it.
pub const EDIT_KEEPS_WHO: &str = "This changes the words, not who gets it.";

/// The button under what looks wrong.
#[must_use]
pub fn ask_to_check(name: &str) -> String {
    format!("Ask {name} to check")
}

/// Over the buttons of a command that may send a mail.
pub const COMMAND_MAY_SEND: &str = "This command may send something. Troupe doesn't check commands.";

impl Finding {
    /// The host's sentence. A finding that came without one still has to be seen.
    #[must_use]
    pub fn sentence(&self) -> &str {
        match self.says.trim() {
            "" => "Something in this looks wrong. Read it before you answer.",
            says => says,
        }
    }

    /// Where an address, a link or an amount stands in [`Self::sentence`]. Each reads from left to
    /// right, whatever is beside it.
    #[must_use]
    pub fn values(&self) -> Vec<Range<usize>> {
        let says = self.sentence();
        let mut found: Vec<Range<usize>> = Vec::new();
        let value = self.value.as_deref().map(str::trim).filter(|value| !value.is_empty());
        if let Some(value) = value {
            let places = says.match_indices(value).map(|(at, _)| at..at + value.len());
            found.extend(places.filter(|place| stands_alone(says, place)));
        }
        let mut from = 0;
        for word in says.split(char::is_whitespace) {
            let start = from;
            from = start + word.len() + says[start + word.len()..].chars().next().map_or(0, char::len_utf8);
            let left = word.trim_start_matches(AROUND);
            let start = start + word.len() - left.len();
            let bare = left.trim_end_matches(AROUND);
            let place = start..start + bare.len();
            let taken = found.iter().any(|other| other.start < place.end && place.start < other.end);
            if !taken && is_value(bare) {
                found.push(place);
            }
        }
        found.sort_unstable_by_key(|place| place.start);
        found
    }
}

/// What stands around an address in a sentence and is no part of it.
const AROUND: [char; 15] = ['.', '…', ',', ';', ':', '!', '?', '(', ')', '"', '\'', '<', '>', '“', '”'];

/// Whether `place` is a whole word of `says`, and not the site in a longer address.
fn stands_alone(says: &str, place: &Range<usize>) -> bool {
    let inside = |c: char| c.is_alphanumeric() || matches!(c, '@' | '-' | '_' | '/');
    let (before, after) = (&says[..place.start], &says[place.end..]);
    let ends = after.strip_prefix('.').is_none_or(|rest| !rest.starts_with(char::is_alphanumeric));
    !before.ends_with(|c: char| c == '.' || inside(c)) && !after.starts_with(inside) && ends
}

/// An address, a site, a link or a number with its dots.
fn is_value(word: &str) -> bool {
    let inner_dot = word.char_indices().any(|(at, c)| {
        c == '.' && at > 0 && word[at + 1..].starts_with(char::is_alphanumeric)
    });
    inner_dot || is_mail(word)
}

fn is_mail(word: &str) -> bool {
    let Some((who, site)) = word.rsplit_once('@') else {
        return false;
    };
    !who.is_empty()
        && site.starts_with(char::is_alphanumeric)
        && site.trim_end_matches(AROUND).contains('.')
}

impl ApprovalRequest {
    /// Something in it looks wrong. The opposite says nothing about the request.
    #[must_use]
    pub fn looks_wrong(&self) -> bool {
        !self.findings.is_empty()
    }

    /// The findings to show, and how many more there are to open.
    #[must_use]
    pub fn checks(&self, open: bool) -> (&[Finding], usize) {
        let shown = if open { self.findings.len() } else { self.findings.len().min(FIRST_CHECKS) };
        let rest = (self.findings.len() - shown).saturating_add(self.more_findings);
        (&self.findings[..shown], rest)
    }

    /// The few words behind the title where the card is only a row. A notification of the host has
    /// the same ones.
    #[must_use]
    pub fn check_short(&self) -> Option<&'static str> {
        let first = self.findings.first()?;
        Some(match (first.kind, first.about) {
            (FindingKind::Account, _) => "Check the account number",
            (_, FindingAbout::To) => "Check who gets it",
            (_, FindingAbout::Amount) => "Check the amount",
            (FindingKind::Alike, FindingAbout::Words) => "Check the address",
            (_, FindingAbout::Words) => "Check the link",
            (_, FindingAbout::Other) => "Check this first",
        })
    }

    /// The line of a check whose member could not be asked, before "Try again".
    #[must_use]
    pub fn check_not_delivered(&self, name: &str) -> String {
        format!("{}. {name} couldn't be asked.", self.verb().refused())
    }

    /// Editing changes the words alone, which has to be said where the wrong part is somewhere else.
    #[must_use]
    pub fn edit_keeps_who(&self) -> bool {
        self.findings.iter().any(|finding| finding.about == FindingAbout::To)
    }
}

/// The names of the files that go along with a message or a post. None when `key` holds no files.
pub(crate) fn goes_along(verb: Verb, key: &str, value: &Value) -> Option<(String, String)> {
    let sends = matches!(verb, Verb::Send | Verb::Post);
    if !sends || !FILE_FIELDS.contains(&key.to_ascii_lowercase().as_str()) {
        return None;
    }
    let names: Vec<&str> = match value {
        Value::Array(list) => list.iter().map(file_name).collect::<Option<Vec<_>>>()?,
        one => vec![file_name(one)?],
    };
    let label = match names.len() {
        0 => return None,
        1 => "Goes along".to_owned(),
        many => format!("Goes along ({many})"),
    };
    Some((label, names.join(", ")))
}

const FILE_FIELDS: [&str; 9] = [
    "attachment",
    "attachments",
    "file",
    "file_path",
    "file_paths",
    "files",
    "media_path",
    "media_paths",
    "mediapath",
];

/// A path's last part, the name an app gives its file, or a link as it is.
fn file_name(value: &Value) -> Option<&str> {
    let words = match value {
        Value::String(words) => words,
        Value::Object(map) => {
            let named = |key: &&str| map.get(*key).and_then(Value::as_str);
            ["filename", "file_name", "name", "path"].iter().find_map(named)?
        }
        _ => return None,
    };
    let words = words.trim();
    // Anything with a line in it is the file itself and not its name.
    if words.is_empty() || words.contains('\n') || words.starts_with("data:") {
        return None;
    }
    if words.contains("://") {
        return Some(words);
    }
    words.rsplit(['/', '\\']).find(|part| !part.is_empty())
}

/// Whether `command` names an address and a program that sends mail. Every other command says
/// nothing of the kind.
#[must_use]
pub fn may_send(command: &str) -> bool {
    let words = || command.split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '`' | '=' | '<' | '>'));
    let mails = |word: &str| {
        word.split(|c: char| !c.is_alphanumeric())
            .any(|part| ["mail", "sendmail", "mutt", "smtp", "msmtp"].contains(&part.to_lowercase().as_str()))
    };
    words().any(|word| is_mail(word.trim_matches(AROUND))) && words().any(|word| !word.contains('@') && mails(word))
}

#[cfg(test)]
#[path = "crew_finding_words_tests.rs"]
mod tests;
