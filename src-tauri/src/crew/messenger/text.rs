//! What a teammate said, as it goes to the phone: with who said it over it,
//! without anything that must not leave the computer, and with the files that
//! the turn made or that it links behind it.
//!
//! Whether it fits into one message is found out when it is sent
//! ([`outbox`](super::outbox)): only then the messenger can say no.

use std::path::PathBuf;

use super::files_out::Turns;
use super::files_later::FilesLater;
use super::routing::To;
use super::store::{About, Parcel, ReadUpTo, Say};
use super::{installed, now, words, MessageRef, Out, Words};
use crate::crew::model::CrewState;
use crate::crew::secrets::contains_secret;

/// So much of an answer that is too long is in the message, in characters.
const BEGINNING: usize = 3_000;

/// What a teammate said for the phone.
pub(super) struct Answer<'a> {
    /// What it is known by, the same however often it is told.
    pub id: &'a str,
    /// The teammate.
    pub who: &'a str,
    /// The group, when it was said there.
    pub group: Option<&'a str>,
    /// Whom an answer to it is for.
    pub to: &'a To,
    /// The turn from the phone that it is for.
    pub turn_id: &'a str,
    /// Its message there.
    pub answers: Option<MessageRef>,
    /// `None` for a turn that ended without words.
    pub text: Option<&'a str>,
    /// What the person has read with it.
    pub read: Option<ReadUpTo>,
    /// The real path of the teammate's home, if it can be read.
    pub home: Option<PathBuf>,
    /// Where it was said, for the files that were made there.
    pub said_in: Turns<'a>,
}

impl Answer<'_> {
    /// Everything to send for it, in order. While the host still looks at what
    /// the turn made it goes without files, and they come later
    /// ([`FilesLater`]).
    pub(super) fn says(self, crew: &CrewState) -> Vec<Say> {
        let id = format!("answer:{}", self.id);
        let about = |read| About {
            to: Some(self.to.key()),
            turn_id: Some(self.turn_id.to_string()),
            read,
            ..About::default()
        };
        let plain = |id: &str, words: &str| Say {
            id: id.to_string(),
            parcel: Parcel::Message(Out {
                answers: self.answers.clone(),
                ..super::link::plain(words)
            }),
            about: about(None),
        };
        // As it was said: what is taken out below could hide a part of one.
        if self.text.is_some_and(contains_secret) {
            return vec![plain(&id, &words::has_secret(self.who))];
        }
        let (text, links) = match self.text {
            Some(text) => {
                let (text, links) = without_files(text);
                (Some(text), links)
            }
            None => (None, Vec::new()),
        };
        let who = match self.group {
            Some(group) => words::in_group(self.who, group),
            None => self.who.to_string(),
        };
        let files = self.said_in.files();
        let sorted = files
            .as_ref()
            .map(|files| files.sort(self.home.as_deref(), &links, crew));
        if sorted.is_none() {
            if let Some(messenger) = installed() {
                messenger.queue.files_later.add(FilesLater {
                    answer: self.id.to_string(),
                    answers: self.answers.clone(),
                    about: about(None),
                    links,
                    home: self.home.clone(),
                    chat: self.said_in.chat.to_string(),
                    turns: self.said_in.turns.to_vec(),
                    since: now(),
                });
            }
        }
        let sorted = sorted.unwrap_or_default();
        let with_stay = |text: &str| match sorted.stay {
            0 => text.to_string(),
            stay => format!("{}\n\n{}", text.trim_end(), words::files_stay(stay)),
        };
        let first = match text {
            Some(text) => Say {
                id,
                parcel: Parcel::Message(Out {
                    who: Some(who.into()),
                    words: Words::Markdown(with_stay(&text).into()),
                    buttons: Vec::new(),
                    answers: self.answers.clone(),
                    silent: false,
                }),
                about: about(self.read.clone()),
            },
            None => match files.and_then(|files| files.under.sentence(&who)) {
                Some(made) => Say {
                    about: about(self.read.clone()),
                    ..plain(&id, &with_stay(&made))
                },
                None => plain(&id, &words::said_nothing(self.who)),
            },
        };
        let mut says = vec![first];
        for (at, file) in sorted.go.into_iter().enumerate() {
            says.push(file.say(self.id, at, None, about(None)));
        }
        says
    }
}

/// The beginning of `text` for a message whose rest is in a file, or `None` when
/// all of it is short enough. It ends with a paragraph, else with a line or a
/// word.
pub(super) fn beginning(text: &str) -> Option<&str> {
    let (end, _) = text.char_indices().nth(BEGINNING)?;
    let part = &text[..end];
    let end = ["\n\n", "\n", " "]
        .into_iter()
        .find_map(|mark| part.rfind(mark).filter(|at| *at > 0));
    Some(part[..end.unwrap_or(part.len())].trim_end())
}

/// `markdown` with only the words of each link that leads to no address of the
/// internet, since nobody can open it on the phone, and where those lead to, in
/// order. Code stays as it is.
fn without_files(markdown: &str) -> (String, Vec<String>) {
    let mut said = String::with_capacity(markdown.len());
    let mut links = Vec::new();
    let mut fence: Option<&str> = None;
    for line in markdown.split_inclusive('\n') {
        let mark = ["```", "~~~"]
            .into_iter()
            .find(|mark| line.trim_start().starts_with(mark));
        match (fence, mark) {
            (None, Some(_)) => fence = mark,
            (Some(open), Some(mark)) if open == mark => fence = None,
            (None, None) => {
                line_without_files(line, &mut said, &mut links);
                continue;
            }
            _ => {}
        }
        said.push_str(line);
    }
    (said, links)
}

fn line_without_files(line: &str, said: &mut String, links: &mut Vec<String>) {
    let mut rest = line;
    while let Some(at) = rest.find(['[', '`']) {
        let (before, from) = rest.split_at(at);
        if let Some(code) = from.strip_prefix('`') {
            // Up to the next one, or this is no code.
            let end = code.find('`').map_or(1, |end| end + 2);
            said.push_str(before);
            said.push_str(&from[..end]);
            rest = &from[end..];
            continue;
        }
        let Some((words, address, behind)) = link_at(from) else {
            said.push_str(before);
            said.push('[');
            rest = &from[1..];
            continue;
        };
        if is_internet(address) {
            said.push_str(before);
            said.push_str(&from[..from.len() - behind.len()]);
        } else {
            said.push_str(before.strip_suffix('!').unwrap_or(before));
            let name = address.rsplit(['/', '\\']).next().unwrap_or(address);
            said.push_str(if words.trim().is_empty() { name } else { words });
            links.push(address.to_string());
        }
        rest = behind;
    }
    said.push_str(rest);
}

/// The words and the address of the link that `text` begins with, and what
/// stands behind it.
fn link_at(text: &str) -> Option<(&str, &str, &str)> {
    let middle = text.find("](")?;
    let words = &text[1..middle];
    if words.contains('[') {
        return None;
    }
    let after = &text[middle + 2..];
    if let Some(inside) = after.strip_prefix('<') {
        let (address, behind) = inside.split_once('>')?;
        let (_, behind) = behind.split_once(')')?;
        return Some((words, address, behind));
    }
    // A name of a file may have both in it.
    let mut open = 0;
    let end = after.char_indices().find_map(|(at, letter)| {
        match letter {
            '(' => open += 1,
            ')' if open == 0 => return Some(at),
            ')' => open -= 1,
            _ => {}
        }
        None
    })?;
    let address = &after[..end];
    // A title may stand behind it.
    let address = address
        .split_once(" \"")
        .map_or(address, |(address, _)| address);
    Some((words, address.trim(), &after[end + 1..]))
}

/// Whether `address` is one that is not on this computer.
fn is_internet(address: &str) -> bool {
    let Some((scheme, rest)) = address.split_once(':') else {
        return address.to_ascii_lowercase().starts_with("www.");
    };
    // A line in a file.
    if rest.bytes().all(|b| b.is_ascii_digit() || b == b':') {
        return false;
    }
    let is_scheme = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.');
    // One letter is a drive.
    scheme.len() > 1 && scheme.chars().all(is_scheme) && !scheme.eq_ignore_ascii_case("file")
}

#[cfg(test)]
#[path = "text_tests.rs"]
mod tests;
