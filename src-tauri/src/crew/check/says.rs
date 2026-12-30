//! The sentence of each finding. It says what the host saw, and never that
//! something is safe. A known address is named only where that chat may hear
//! it, and what may be a secret is not named at all.

use super::{
    Address, AddressKind, Almost, By, Figure, Finding, FindingAbout, FindingKind, Heard, Likeness,
    Slip, SlipKind, SourcePlace, Strange, MAX_FINDINGS,
};
use crate::crew::secrets::contains_secret;

/// From as many on, new addresses share one sentence.
const SEVERAL: usize = 3;

/// What a person is told of `strange`, the most important first, and how many
/// of these had no room. `who` is the name of the member that asks.
pub(super) fn findings(strange: &[Strange], who: &str) -> (Vec<Finding>, usize) {
    let mut findings = Vec::new();
    for about in [FindingAbout::To, FindingAbout::Words] {
        let new = strange.iter().filter_map(|one| match one {
            Strange::New {
                address,
                from,
                about: its,
            } if *its == about => Some((address, from)),
            _ => None,
        });
        let new: Vec<(&Address, &Heard)> = new.collect();
        if new.len() >= SEVERAL {
            findings.push(several(&new, about, who));
        } else {
            let each = new.into_iter();
            findings.extend(each.map(|(address, from)| new_here(address, *from, about, who)));
        }
    }
    let mut findings: Vec<_> = findings.into_iter().map(|one| (false, one)).collect();
    let others = strange.iter();
    findings.extend(others.filter_map(|one| Some((one.is_of_message(), finding(one, who)?))));
    // What differs from words that an AI wrote comes last: where an address
    // stood and how large an amount is say more.
    findings.sort_by_key(|(is_of_message, finding)| (*is_of_message, finding.kind));
    let mut findings: Vec<Finding> = findings.into_iter().map(|(_, finding)| finding).collect();
    let more = findings.len().saturating_sub(MAX_FINDINGS);
    findings.truncate(MAX_FINDINGS);
    (findings, more)
}

impl Strange {
    fn is_of_message(&self) -> bool {
        match self {
            Self::Elsewhere { by_message, .. } => *by_message,
            Self::Amount(slip) => slip.kind.than().is_some_and(|than| than.by == By::Message),
            _ => false,
        }
    }
}

/// `None` for a new address, which [`findings`] sees to.
fn finding(strange: &Strange, who: &str) -> Option<Finding> {
    Some(match strange {
        Strange::Alike {
            address,
            almost,
            about,
        } => alike(address, almost, *about),
        Strange::Elsewhere {
            address,
            named,
            by_message,
        } => {
            let by = if *by_message { By::Message } else { By::User };
            let said = who_said(by, who);
            let says = match (seen(&address.shown), seen(&named.shown)) {
                (Some(shown), Some(named)) => {
                    format!("{} {named}. This goes to {shown}.", begins(&said))
                }
                _ => format!("This goes to another address than the one {said}."),
            };
            told(
                FindingKind::Elsewhere,
                FindingAbout::To,
                &address.shown,
                says,
            )
        }
        Strange::Link { says, goes_to } => {
            let says = match (seen(says), seen(&goes_to.shown)) {
                (Some(says), Some(to)) => format!("The link says {says} but goes to {to}."),
                _ => "A link in it goes to another site than its words say.".to_string(),
            };
            told(FindingKind::Link, FindingAbout::Words, &goes_to.shown, says)
        }
        Strange::Account {
            address,
            from,
            about,
        } => {
            let says = seen(&address.shown).map_or_else(
                || "A number in it is new here.".to_string(),
                |shown| format!("First time to account {shown}.{}", stood(*from, who)),
            );
            told(FindingKind::Account, *about, &address.shown, says)
        }
        Strange::Amount(slip) => {
            let says = amount(slip, who);
            told(FindingKind::Amount, FindingAbout::Amount, &slip.shown, says)
        }
        Strange::Short { address } => {
            let says = seen(&address.shown).map_or_else(
                || "A short link in it hides where it goes.".to_string(),
                |shown| format!("{shown} is a short link. It hides where it goes."),
            );
            told(
                FindingKind::Short,
                FindingAbout::Words,
                &address.shown,
                says,
            )
        }
        Strange::New { .. } => return None,
    })
}

/// Of a request that the host has no longer, so that it can say nothing of it.
pub(super) fn unread() -> Finding {
    Finding {
        kind: FindingKind::Unread,
        about: FindingAbout::All,
        value: None,
        says: "Troupe couldn't read what is in this. Read it before you answer.".to_string(),
    }
}

/// `value` is what `says` names, so it is left out with it.
fn told(kind: FindingKind, about: FindingAbout, value: &str, says: String) -> Finding {
    Finding {
        kind,
        about,
        value: seen(value)
            .filter(|value| says.contains(value))
            .map(str::to_string),
        says,
    }
}

/// `value`, unless it may be a secret.
fn seen(value: &str) -> Option<&str> {
    (!contains_secret(value)).then_some(value)
}

/// What to check for a finding.
pub(super) fn to_check(kind: FindingKind, about: FindingAbout) -> &'static str {
    match (kind, about) {
        (FindingKind::Account, _) => "the account number",
        (_, FindingAbout::To) => "who gets it",
        (_, FindingAbout::Amount) => "the amount",
        (FindingKind::Alike, FindingAbout::Words) => "the address",
        (_, FindingAbout::Words) => "the link",
        (_, FindingAbout::All) => "this first",
    }
}

/// What a notification says instead of the request: "Mia wants to send
/// something. Check who gets it." `guard` is why it always asks.
pub(super) fn look_first(who: &str, guard: Option<&str>, check: &str) -> String {
    let does = match guard {
        Some("payments") => "pay",
        Some("public_posting") => "post",
        _ => "send",
    };
    format!("{who} wants to {does} something. Check {check}.")
}

/// `who` was asked to look at these `things` again, and asks with the same.
pub(super) fn looked_again(who: &str, things: usize) -> String {
    let them = if things == 1 { "it" } else { "them" };
    format!("{who} looked again and still uses {them}.")
}

/// "New here: a link to shop.example", or the address alone when it is who gets
/// it or a person.
fn new(address: &Address, about: FindingAbout) -> String {
    match seen(&address.shown) {
        Some(shown) if about == FindingAbout::Words && address.kind == AddressKind::Site => {
            format!("New here: a link to {shown}.")
        }
        Some(shown) => format!("New here: {shown}."),
        None if is_number(address) => "A number in it is new here.".to_string(),
        None => "An address in it is new here.".to_string(),
    }
}

fn is_number(address: &Address) -> bool {
    matches!(address.kind, AddressKind::Phone | AddressKind::Account)
}

fn new_here(address: &Address, from: Heard, about: FindingAbout, who: &str) -> Finding {
    let is_mail = address.kind == AddressKind::Mail;
    let new = match seen(&address.shown) {
        // A mail address that only stands in the words has no line for being
        // new, so this is where answers go.
        Some(shown) if is_mail && about == FindingAbout::Words => {
            format!("New here: answers go to {shown}.")
        }
        _ => new(address, about),
    };
    let says = format!("{new}{}", stood(from, who));
    told(FindingKind::New, about, &address.shown, says)
}

fn alike(address: &Address, almost: &Almost, about: FindingAbout) -> Finding {
    let like = seen(&almost.like).filter(|_| almost.may_name);
    let hides_letters = almost.likeness == Likeness::Letters && address.shown.contains("xn--");
    let looks = match like {
        _ if hides_letters => "It has letters that look like others.".to_string(),
        Some(like) if almost.is_public => format!("It is almost {like}, but not the same."),
        Some(like) => format!("It looks like {like}, which you know, but is not the same."),
        None => "It looks like one you know, but is not the same.".to_string(),
    };
    let says = format!("{} {looks}", new(address, about));
    told(FindingKind::Alike, about, &address.shown, says)
}

/// Where a new address was read, as a sentence with a space in front of it.
/// Nothing when the host can't tell.
fn stood(from: Heard, who: &str) -> String {
    match from {
        Heard::Stood { source, .. } => format!(" It stood {} {who} read.", place(source.place)),
        Heard::OnPhone => " You wrote it in Telegram.".to_string(),
        Heard::Nowhere => format!(" Troupe didn't see where {who} got it."),
        Heard::Known | Heard::Party | Heard::CannotTell => String::new(),
    }
}

fn place(place: SourcePlace) -> &'static str {
    match place {
        SourcePlace::Mail => "in a mail",
        SourcePlace::Page => "on a page",
        SourcePlace::Other => "in something",
    }
}

/// "12 addresses are new here, such as a@x.example and b@y.example."
fn several(new: &[(&Address, &Heard)], about: FindingAbout, who: &str) -> Finding {
    let has_mail = new.iter().any(|(one, _)| one.kind == AddressKind::Mail);
    let what = if new.iter().all(|(address, _)| is_number(address)) {
        "phone numbers"
    } else if about == FindingAbout::Words && !has_mail {
        "links"
    } else {
        "addresses"
    };
    let shown = new.iter().filter_map(|(address, _)| seen(&address.shown));
    let shown: Vec<&str> = shown.take(2).collect();
    let such_as = if shown.is_empty() {
        String::new()
    } else {
        format!(", such as {}", shown.join(" and "))
    };
    let first = *new[0].1;
    let from = if new.iter().all(|(_, from)| **from == first) {
        match first {
            Heard::Stood { source, .. } => {
                format!(" They stood {} {who} read.", place(source.place))
            }
            Heard::OnPhone => " You wrote them in Telegram.".to_string(),
            Heard::Nowhere => format!(" Troupe didn't see where {who} got them."),
            Heard::Known | Heard::Party | Heard::CannotTell => String::new(),
        }
    } else if new
        .iter()
        .all(|(_, from)| matches!(from, Heard::Stood { .. }))
    {
        format!(" They stood {} {who} read.", place(SourcePlace::Other))
    } else {
        String::new()
    };
    Finding {
        kind: FindingKind::New,
        about,
        value: None,
        says: format!("{} {what} are new here{such_as}.{from}", new.len()),
    }
}

fn who_said(by: By, who: &str) -> String {
    match by {
        By::User => "you wrote".to_string(),
        By::Message => "your message said".to_string(),
        By::Member => format!("{who} read"),
    }
}

/// `words` as the beginning of a sentence.
fn begins(words: &str) -> String {
    let mut letters = words.chars();
    let first = letters.next().map(|first| first.to_ascii_uppercase());
    first.into_iter().chain(letters).collect()
}

fn amount(slip: &Slip, who: &str) -> String {
    let shown = &slip.shown;
    let other = |than: &Figure| format!("the {} {}", than.shown, who_said(than.by, who));
    match &slip.kind {
        SlipKind::Times { factor, than } => {
            let times = match factor {
                10 => "ten times",
                100 => "100 times",
                _ => "1,000 times",
            };
            format!("{shown} is {times} {}.", other(than))
        }
        SlipKind::PartOf { factor, than } => {
            let part = match factor {
                10 => "a tenth",
                100 => "a hundredth",
                _ => "a thousandth",
            };
            format!("{shown} is {part} of {}.", other(than))
        }
        SlipKind::Swapped { than } => {
            format!("{shown} is not {}. Two digits are swapped.", other(than))
        }
        SlipKind::Other { than } => {
            let said = begins(&who_said(than.by, who));
            format!("{said} {}. This pays {shown}.", than.shown)
        }
        SlipKind::Nowhere => {
            format!("You didn't write {shown}, and Troupe didn't see where {who} got it.")
        }
    }
}

#[cfg(test)]
#[path = "says_tests.rs"]
mod tests;
