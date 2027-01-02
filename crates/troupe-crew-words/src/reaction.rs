//! The sign with which a member puts one emoji on the message it heard. No person ever reads it, also
//! not while it is being written: [`pass`](crate::pass) takes it out of every reply it reads.
//!
//! It counts at the start of a reply and at its end, where an AI writes it by mistake, and only with
//! one emoji in it: [`emoji::one`], or a name of one that AIs write. Between words, and with two emoji
//! or none, it is only left out. Like the word to pass it is read in every form that an AI gives it: in
//! capitals, with spaces in it, in backticks, as `&lt;react 👍/&gt;`, as `<react>👍</react>` or
//! `<react emoji="👍"/>`.
//!
//! "React" is also a word that people write about, so words are never a sign: not `<React>`, not
//! `Props<React>`, not "smaller < React". A sign stands on one line. In a block of code there is none,
//! unless the block is the whole reply, as some AIs send it, or begins with the sign and the reply too.

use crate::emoji;
use crate::pass::{AROUND, Named, begins, closes, is_fence, named, opens_block, says_nothing};

/// How a member writes it, with the emoji of its choice.
pub const SIGN: &str = "<react 👍/>";

/// What an AI may call the emoji in a sign, as in `<react emoji="👍"/>`.
const CALLED: [&str; 4] = ["emoji", "reaction", "value", "with"];

/// The names that AIs write in place of an emoji, also between colons.
const NAMES: [(&str, &str); 16] = [
    ("+1", "👍"),
    ("thumbsup", "👍"),
    ("thumbs_up", "👍"),
    ("heart", "❤\u{FE0F}"),
    ("tada", "🎉"),
    ("pray", "🙏"),
    ("clap", "👏"),
    ("fire", "🔥"),
    ("rocket", "🚀"),
    ("eyes", "👀"),
    ("ok_hand", "👌"),
    ("white_check_mark", "✅"),
    ("smile", "😄"),
    ("wave", "👋"),
    ("raised_hands", "🙌"),
    ("muscle", "💪"),
];

/// The marks that may stand around a sign, and how they end.
const PAIRS: [(char, char); 7] = [
    ('`', '`'),
    ('*', '*'),
    ('_', '_'),
    ('"', '"'),
    ('\'', '\''),
    ('(', ')'),
    ('[', ']'),
];

/// A reply without the signs in it.
pub(crate) struct Taken {
    pub(crate) emoji: Option<String>,
    pub(crate) text: String,
    /// Where the first one begins in the reply.
    pub(crate) at: usize,
}

/// Takes the signs out of `reply`. `None` when it has none. While more of it comes (`is_open`) the text
/// ends where a sign may begin, and what stands around one is not known yet.
pub(crate) fn take(reply: &str, is_open: bool) -> Option<Taken> {
    let mut text = String::new();
    let mut first = None;
    // The emoji that count when nothing is said after them, with where they stood.
    let mut at_end: Vec<(usize, String)> = Vec::new();
    let mut rest = reply;
    let mut begins_at = None;
    while let Some((before, sign)) = next_sign(rest, is_open) {
        text.push_str(&rest[..before]);
        rest = &rest[before..];
        let after = &rest[sign.len..];
        let stands = stands(&sign, &text, after, begins_at.is_some(), is_open);
        if let Stands::No = stands {
            // It begins with a `<` or a `&`.
            text.push_str(&rest[..1]);
            rest = &rest[1..];
            continue;
        }
        let at = *begins_at.get_or_insert(text.len());
        if let Stands::NotKnown = stands {
            hold(&mut text);
            return Some(Taken {
                emoji: first,
                text,
                at,
            });
        }
        let is_start = says_nothing(&text);
        let after = close_gap(&mut text, after, is_open);
        for (at, _) in &mut at_end {
            *at = text.len().min(*at);
        }
        if let Some(emoji) = sign.emoji {
            if is_start {
                first.get_or_insert(emoji);
            } else {
                at_end.push((text.len(), emoji));
            }
        }
        let Some(after) = after else {
            hold(&mut text);
            return Some(Taken {
                emoji: first,
                text,
                at,
            });
        };
        rest = after;
    }
    let at = begins_at?;
    text.push_str(rest);
    let is_last = |(at, _): &(usize, String)| !is_open && says_nothing(&text[*at..]);
    let last = at_end.into_iter().find(is_last).map(|(_, emoji)| emoji);
    Some(Taken {
        emoji: first.or(last),
        text,
        at,
    })
}

/// What has the form of a sign.
struct Sign {
    len: usize,
    /// What counts of it.
    emoji: Option<String>,
    form: Form,
    /// The text goes on after it. Else more of it can still come.
    is_whole: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    /// It has an emoji, and its end.
    Clear,
    /// It lacks one of them. Words may stand there so, for something else.
    Bare,
    /// `</react>`, left over from `<react 👍></react>`.
    End,
}

impl Sign {
    fn whole(len: usize, emoji: Option<String>, form: Form) -> Option<Self> {
        Some(Self {
            len,
            emoji,
            form,
            is_whole: true,
        })
    }

    /// `text` ends in it.
    fn begun(text: &str, form: Form) -> Option<Self> {
        Some(Self {
            len: text.len(),
            emoji: None,
            form,
            is_whole: false,
        })
    }
}

/// Whether what has the form of a sign is one where it stands.
enum Stands {
    Yes,
    No,
    /// What comes next decides.
    NotKnown,
}

/// Whether `sign` is one between `before` and `after`. `has_sign` says that another one came before.
fn stands(sign: &Sign, before: &str, after: &str, has_sign: bool, is_open: bool) -> Stands {
    let is_growing = is_open && !sign.is_whole;
    let may_stand = match sign.form {
        Form::Clear => true,
        Form::Bare => is_growing || says_nothing(before.rsplit('\n').next().unwrap_or_default()),
        Form::End => has_sign,
    };
    if !may_stand {
        return Stands::No;
    }
    let block = block_around(before).filter(|_| !says_nothing(before));
    match block {
        None if is_growing => Stands::NotKnown,
        None => Stands::Yes,
        Some(block) if !says_nothing(&before[..block]) => Stands::No,
        // The reply begins with this block.
        Some(_) => match is_said_after_block(after) {
            true => Stands::No,
            false if is_open => Stands::NotKnown,
            false => Stands::Yes,
        },
    }
}

/// Where the block of code begins that is still open at the end of `text`.
fn block_around(text: &str) -> Option<usize> {
    let mut open = None;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if is_fence(line) {
            open = open.is_none().then_some(at);
        }
        at += line.len();
    }
    open
}

/// Whether the block of code that goes on in `text` ends there, with words behind it.
fn is_said_after_block(text: &str) -> bool {
    let mut lines = text.split_inclusive('\n');
    lines.any(is_fence) && !says_nothing(&lines.collect::<String>())
}

/// The next thing in `text` with the form of a sign, and where it begins.
fn next_sign(text: &str, is_open: bool) -> Option<(usize, Sign)> {
    begins(text).find_map(|at| Some((at, sign_at(&text[at..], is_open)?)))
}

fn sign_at(text: &str, is_open: bool) -> Option<Sign> {
    let begin = match named(text, "react") {
        Named::Ends(at) => at,
        Named::MayBecome => return Sign::begun(text, Form::Bare).filter(|_| is_open),
        Named::Other => return end_at(text, is_open),
    };
    let mut at = begin + marks(&text[begin..]);
    let word_at = |at: usize| {
        let word = word(&text[at..]);
        let end = at + word.len();
        (word, end, end + marks(&text[end..]))
    };
    if at > begin {
        let (name, end, next) = word_at(at);
        let is_called = CALLED.iter().any(|one| one.eq_ignore_ascii_case(name));
        if is_called && text[end..next].contains(['=', ':']) {
            at = next;
        }
        let (word, _, next) = word_at(at);
        let named = NAMES.iter().find(|(name, _)| *name == word);
        if let Some(((_, emoji), close)) = named.zip(closes(&text[next..])) {
            return Sign::whole(next + close, Some((*emoji).to_string()), Form::Clear);
        }
        if !word.is_empty() {
            let begins = |name: &str| name.starts_with(&word.to_ascii_lowercase());
            let mut names = CALLED.into_iter().chain(NAMES.map(|(name, _)| name));
            let may_become = is_open && may_close(&text[next..]) && names.any(begins);
            return Sign::begun(text, Form::Bare).filter(|_| may_become);
        }
    }
    let (drawn, rest) = drawn(&text[at..]);
    let has_emoji = !drawn.is_empty();
    let is_as_told = matches!(&text[..begin], "<react" | "&lt;react");
    let end = text.len() - rest.len();
    let Some(close) = closes(rest) else {
        return if may_close(rest) {
            Sign::begun(text, Form::Bare).filter(|_| is_open || has_emoji || is_as_told)
        } else if has_emoji {
            // It never ends. The words after it are for the person.
            Sign::whole(at + drawn.len(), None, Form::Bare)
        } else {
            None
        };
    };
    let len = end + close;
    if has_emoji {
        return Sign::whole(len, emoji::one(drawn), Form::Clear);
    }
    if !is_as_told {
        return None;
    }
    if text[begin..end].contains('/') {
        return Sign::whole(len, None, Form::Bare);
    }
    // `<react>`, with the emoji between it and its end.
    let (drawn, rest) = self::drawn(text[len..].trim_start_matches([' ', '\t']));
    if is_open && rest.is_empty() {
        return Sign::begun(text, Form::Bare);
    }
    if !drawn.is_empty() {
        let begin = text.len() - rest.len();
        match end_at(rest, is_open) {
            Some(end) if end.is_whole => {
                return Sign::whole(begin + end.len, emoji::one(drawn), Form::Clear);
            }
            Some(_) => return Sign::begun(text, Form::Bare),
            None => {}
        }
    }
    Sign::whole(len, None, Form::Bare)
}

/// `</react>` at the start of `text`.
fn end_at(text: &str, is_open: bool) -> Option<Sign> {
    let begin = match named(text, "/react") {
        Named::Ends(at) => at,
        Named::MayBecome => return Sign::begun(text, Form::End).filter(|_| is_open),
        Named::Other => return None,
    };
    let rest = text[begin..].trim_start_matches([' ', '\t']);
    match closes(rest) {
        Some(close) => Sign::whole(text.len() - rest.len() + close, None, Form::End),
        None => Sign::begun(text, Form::End).filter(|_| may_close(rest)),
    }
}

/// How much of the start of `text` may stand between the name of a sign, its emoji and its end.
fn marks(text: &str) -> usize {
    let is_mark = |c: char| {
        matches!(
            c,
            ' ' | '\t' | ':' | '=' | '/' | '\\' | '"' | '\'' | '`' | '\u{201C}' | '\u{201D}'
        )
    };
    let mut rest = text.trim_start_matches(is_mark);
    while let Some(after) = rest.strip_prefix(QUOTE) {
        rest = after.trim_start_matches(is_mark);
    }
    text.len() - rest.len()
}

/// A quote in an answer that was made ready for a web page.
const QUOTE: &str = "&quot;";

/// Whether `text`, in which a sign does not end, can still become its end.
fn may_close(text: &str) -> bool {
    ["&gt;", QUOTE].iter().any(|end| end.starts_with(text))
}

/// The name at the start of `text`.
fn word(text: &str) -> &str {
    let goes_on = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-');
    &text[..text.find(|c| !goes_on(c)).unwrap_or(text.len())]
}

/// The emoji at the start of `text`, one or more, and what comes after them and their marks.
fn drawn(text: &str) -> (&str, &str) {
    let (mut end, mut at) = (0, 0);
    loop {
        let run = emoji::drawn(&text[at..]);
        if run == 0 {
            return (&text[..end], &text[at..]);
        }
        end = at + run;
        at = end + marks(&text[end..]);
    }
}

/// Leaves out of `text`, which ends where a sign stood, and of what comes `after` it all that was
/// there for the sign: marks around it, a block of code with nothing else in it, the space. Answers
/// what is left of `after`, or `None` when that is not known yet.
fn close_gap<'a>(text: &mut String, mut after: &'a str, is_open: bool) -> Option<&'a str> {
    loop {
        let end = text.trim_end_matches('\\').len();
        text.truncate(end);
        let pair = PAIRS.iter().find(|(open, _)| text.ends_with(*open));
        let Some((_, close)) = pair else {
            break;
        };
        match after.strip_prefix(*close) {
            Some(rest) => after = rest,
            None if after.is_empty() && is_open => return None,
            None => break,
        }
        text.pop();
    }
    if let Some(block) = opens_block(text) {
        let next = after.trim_start();
        let line = next.lines().next().unwrap_or_default();
        if line.len() >= 3 && is_fence(line) {
            text.truncate(block);
            after = &next[line.len()..];
        } else if is_open && "```".starts_with(line) {
            return None;
        } else if next.is_empty() {
            text.truncate(block);
        }
    }
    if text.trim().is_empty() {
        text.clear();
    }
    Some(if text.is_empty() || text.ends_with('\n') {
        after.trim_start()
    } else if text.ends_with(char::is_whitespace) {
        after.trim_start_matches([' ', '\t'])
    } else {
        after
    })
}

/// Leaves out of `text` what may stand there for a sign that is not whole yet.
fn hold(text: &mut String) {
    let end = text.trim_end_matches(AROUND).len();
    let end = opens_block(&text[..end]).unwrap_or(end);
    text.truncate(end);
}

#[cfg(test)]
#[path = "reaction_tests.rs"]
mod tests;
