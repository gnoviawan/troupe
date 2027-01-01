//! What stands in words: links, addresses, accounts and amounts. Each part of a
//! text is looked at a fixed number of times, however it is written.

use std::ops::Range;

use super::forms::{
    account, clean, cut, digits, iban_length, is_clear_phone, is_date, is_mobile, is_short_date,
    phone, places, without_quotes, Place,
};
use crate::crew::check::{amounts, Address, Amount, Link};
use crate::crew::tool_name::{holds, word_parts};

/// Longer ones without a space are looked at in pieces.
const LONGEST_WORD: usize = 4096;
/// How far before a number the word is looked for that names it, in bytes and
/// in words.
const NEAR: usize = 48;
const NEAR_WORDS: usize = 6;
/// How many words after a number may name it.
const NEXT_WORDS: usize = 5;
/// The digits that a number has at least which only words around it name.
const LONG: usize = 8;
/// The digits of an account at BRI without the last, which stands for itself:
/// "0021-01-012345-50-1".
const BEFORE_LAST: usize = 14;

/// Words for a bank account.
const ACCOUNT_WORDS: [&str; 4] = ["iban", "norek", "rek", "rekening"];
/// Banks. Their name before a number makes it an account.
const BANKS: [&str; 18] = [
    "bca", "bni", "bri", "bsi", "btn", "cimb", "citibank", "danamon", "dbs", "hsbc", "jago",
    "mandiri", "maybank", "ocbc", "permata", "seabank", "uob", "bjb",
];
/// "account" is also what somebody signs in to. So nothing may stand between it
/// and the number but these.
const ANY_ACCOUNT: [&str; 2] = ["account", "acct"];
const BETWEEN: [&str; 6] = ["is", "no", "nomor", "nr", "number", "num"];
/// What a number is that is no account, although a bank stands before it.
const OTHER_NUMBERS: [&str; 24] = [
    "amount", "call", "code", "date", "faktur", "hp", "invoice", "kode", "nik", "nominal", "npwp",
    "order", "pesanan", "phone", "pin", "resi", "sebesar", "tanggal", "tel", "telp", "total",
    "tracking", "wa", "whatsapp",
];

/// With one of these before it a bank after a number is where that goes: "Pay
/// 35000000 to BCA".
const LEADS: [&str; 7] = ["dari", "from", "ke", "lewat", "through", "to", "via"];

#[derive(Default)]
pub(in crate::crew::check) struct Words {
    pub(in crate::crew::check) links: Vec<Link>,
    /// Mail addresses and phone numbers.
    pub(in crate::crew::check) people: Vec<Address>,
    pub(in crate::crew::check) accounts: Vec<Address>,
    pub(in crate::crew::check) amounts: Vec<Amount>,
}

pub(in crate::crew::check) fn read(text: &str) -> Words {
    let mut words = Words::default();
    let text = without_styles(&clean(text));
    let text = words.take_marks(without_quotes(&text).into_owned());
    let text = words.take_places(&text);
    let text = words.take_ibans(&text);
    words.read_numbers(&text);
    words.amounts = amounts::read(&text);
    words
}

impl Words {
    /// `text` as a person sees it: the words of its links, without their
    /// targets and without HTML.
    fn take_marks(&mut self, text: String) -> String {
        if !["<", "](", "&nbsp;"]
            .iter()
            .any(|mark| text.contains(*mark))
        {
            return text;
        }
        let mut seen = Seen::default();
        let mut tag_ends = Ahead::new(&text, '>');
        let mut next_tag = Ahead::new(&text, '<');
        let mut target_ends = Ahead::new(&text, ')');
        let mut at = 0;
        while let Some(sign) = text[at..].chars().next() {
            let after = at + sign.len_utf8();
            match sign {
                '<' => {
                    let next = next_tag.next_at(after);
                    let end = tag_ends.next_at(after);
                    let end = end.filter(|end| next.is_none_or(|next| next > *end));
                    let tag = end.and_then(|end| Some((end, Tag::read(&text[after..end])?)));
                    if let Some((end, tag)) = tag {
                        self.take_tag(tag, &mut seen);
                        at = end + 1;
                        continue;
                    }
                }
                '[' => seen.brackets.push(seen.text.len()),
                ']' => {
                    let begin = seen.brackets.pop();
                    let has_target = begin.is_some() && text[after..].starts_with('(');
                    let end = if has_target {
                        target_ends.next_at(after)
                    } else {
                        None
                    };
                    if let (Some(begin), Some(end)) = (begin, end) {
                        // One that began inside the brackets ends with them.
                        self.end_anchor(&mut seen, begin + 1);
                        let words = seen.text.split_off(begin);
                        let words = self.take_link(&text[after + 1..end], &words[1..]);
                        seen.text.push_str(&words);
                        // One bracket around a link is enough. More would have
                        // the same words read again and again.
                        let outer = seen.brackets.len().saturating_sub(1);
                        seen.brackets.drain(..outer);
                        at = end + 1;
                        continue;
                    }
                }
                '&' if text[after..].starts_with("nbsp;") => {
                    seen.text.push(' ');
                    at = after + "nbsp;".len();
                    continue;
                }
                _ => {}
            }
            seen.text.push(sign);
            at = after;
        }
        self.end_anchor(&mut seen, 0);
        seen.text
    }

    fn take_tag(&mut self, tag: Tag<'_>, seen: &mut Seen) {
        match tag {
            Tag::Whole { target, words } => {
                let words = self.take_link(target, words);
                seen.text.push_str(&words);
            }
            Tag::Begins(target) => {
                self.end_anchor(seen, 0);
                seen.anchor = Some((target, seen.text.len()));
            }
            Tag::Ends => self.end_anchor(seen, 0),
            Tag::Other(gap) => seen.text.push_str(gap),
        }
    }

    /// Ends an `<a>` that began at `first` or later.
    fn end_anchor(&mut self, seen: &mut Seen, first: usize) {
        let Some((target, begin)) = seen.anchor.take_if(|(_, begin)| *begin >= first) else {
            return;
        };
        let inside = seen.brackets.partition_point(|bracket| *bracket < begin);
        seen.brackets.truncate(inside);
        let words = seen.text.split_off(begin);
        let words = self.take_link(&target, &words);
        seen.text.push_str(&words);
    }

    /// Notes the link to `target`. Answers what is left of its words, without
    /// the sites in them, and with the target when that is no web address.
    fn take_link(&mut self, target: &str, words: &str) -> String {
        let places = places(&target[..cut(target, LONGEST_WORD)]).into_iter();
        let mut links = places.filter_map(|place| match place {
            Place::Link { link, site, .. } => Some((link, site)),
            Place::Person(_) | Place::Id => None,
        });
        let Some((mut link, goes_to)) = links.next() else {
            return format!("{words} {target} ");
        };
        let mut left = String::with_capacity(words.len());
        let mut shown: Vec<(String, String)> = Vec::new();
        for word in pieces(words) {
            let before = shown.len();
            shown.extend(places_in(word).into_iter().filter_map(|place| match place {
                Place::Link { site, whole, .. } => Some((site, whole)),
                Place::Person(_) | Place::Id => None,
            }));
            left.push_str(if shown.len() > before { " " } else { word });
        }
        let is_shown = shown.iter().any(|(site, _)| *site == goes_to);
        if link.says.is_none() && !is_shown {
            link.says = shown.into_iter().next().map(|(_, whole)| whole);
        }
        self.links.push(link);
        self.links.extend(links.map(|(link, _)| link));
        left
    }

    /// Takes the addresses out of `text`, so that no number in one is read as
    /// something else.
    fn take_places(&mut self, text: &str) -> String {
        let mut left = String::with_capacity(text.len());
        for word in pieces(text) {
            let places = places_in(word);
            if places.is_empty() {
                left.push_str(word);
                continue;
            }
            left.push_str(if word.ends_with('\n') { "\n" } else { " " });
            for place in places {
                match place {
                    Place::Person(person) => self.people.push(person),
                    Place::Link { link, .. } => self.links.push(link),
                    Place::Id => {}
                }
            }
        }
        left
    }

    fn take_ibans(&mut self, text: &str) -> String {
        let bytes = text.as_bytes();
        let begins = |at: usize| {
            bytes[at].is_ascii_uppercase() && (at == 0 || !bytes[at - 1].is_ascii_alphanumeric())
        };
        let mut left = String::with_capacity(text.len());
        let (mut at, mut copied) = (0, 0);
        while at < bytes.len() {
            let length = if begins(at) {
                iban_length(&text[at..])
            } else {
                None
            };
            let Some(length) = length else {
                at += 1;
                continue;
            };
            left.push_str(&text[copied..at]);
            left.push(' ');
            self.accounts.extend(account(&text[at..at + length]));
            at += length;
            copied = at;
        }
        left.push_str(&text[copied..]);
        left
    }

    fn read_numbers(&mut self, text: &str) {
        let all = numbers(text);
        for (at, number) in all.iter().enumerate() {
            let next = all.get(at + 1);
            let has_plus = text[..number.start].ends_with('+');
            let begin = number.start - usize::from(has_plus);
            let shown = &text[begin..number.end];
            let digits = digits(shown);
            if digits.len() < 6 || is_date(shown) {
                continue;
            }
            let is_phone = is_clear_phone(has_plus, &digits);
            let before = near(&text[..number.start]);
            let is_account = match named_by(before) {
                Some(Name::Bank) => !has_plus && !is_money(before, shown),
                Some(Name::Account) => !is_phone && digits.len() >= LONG,
                Some(Name::Other) => false,
                None => {
                    let can_be = digits.len() >= LONG
                        && !is_mobile(shown)
                        && !is_short_date(shown)
                        && !is_money(before, shown);
                    let is_long = |next: &Range<usize>| count_digits(&text[next.clone()]) >= LONG;
                    let after = &text[number.end..next.map_or(text.len(), |next| next.start)];
                    can_be && is_named_after(after, next.is_some_and(is_long))
                }
            };
            if is_account {
                self.accounts.extend(account(shown));
            } else if is_phone {
                self.people.extend(phone(shown));
            }
        }
    }
}

/// What a person sees of a text so far.
#[derive(Default)]
struct Seen {
    text: String,
    /// Where in `text` a "[" stands that is still open.
    brackets: Vec<usize>,
    /// The target of an open `<a>`, and where in `text` its words begin.
    anchor: Option<(String, usize)>,
}

/// Finds the next `sign`. It goes through the text once, if it is asked from
/// front to back.
struct Ahead<'a> {
    text: &'a str,
    sign: char,
    at: Option<usize>,
}

impl<'a> Ahead<'a> {
    fn new(text: &'a str, sign: char) -> Self {
        let at = text.find(sign);
        Self { text, sign, at }
    }

    fn next_at(&mut self, start: usize) -> Option<usize> {
        if self.at.is_some_and(|at| at < start) {
            self.at = self.text[start..].find(self.sign).map(|at| start + at);
        }
        self.at
    }
}

/// What stands between "<" and ">".
enum Tag<'a> {
    /// `<https://shop.example|our shop>`
    Whole {
        target: &'a str,
        words: &'a str,
    },
    /// `<a href="https://shop.example">`
    Begins(String),
    Ends,
    /// Any other, and what a person sees in its place.
    Other(&'static str),
}

impl<'a> Tag<'a> {
    /// `None` when it is no tag but words, as in "Sari <sari@shop.example>".
    fn read(inside: &'a str) -> Option<Self> {
        if let Some((target, words)) = inside.split_once('|') {
            let is_target = ["://", "mailto:", "tel:"]
                .iter()
                .any(|kind| target.contains(*kind));
            if is_target && !target.contains(' ') {
                return Some(Tag::Whole { target, words });
            }
        }
        let (name, is_end) = match inside.strip_prefix('/') {
            Some(name) => (name, true),
            None => (inside, false),
        };
        let length = name
            .find(|c: char| !c.is_ascii_alphanumeric())
            .unwrap_or(name.len());
        let (name, rest) = name.split_at(length);
        let is_plain = matches!(rest.trim(), "" | "/");
        let has_attributes = rest.starts_with(' ') || rest.starts_with('\n');
        let is_tag = name.starts_with(|c: char| c.is_ascii_alphabetic())
            && (is_plain || (has_attributes && rest.contains('=')));
        if !is_tag {
            return None;
        }
        Some(match name.to_ascii_lowercase().as_str() {
            "a" if is_end => Tag::Ends,
            "a" => href(rest).map_or(Tag::Other(""), Tag::Begins),
            "b" | "code" | "em" | "font" | "i" | "mark" | "small" | "span" | "strong" | "u" => {
                Tag::Other("")
            }
            "td" | "th" => Tag::Other(" "),
            _ => Tag::Other("\n"),
        })
    }
}

fn href(attributes: &str) -> Option<String> {
    let lower = attributes.to_ascii_lowercase();
    let value = lower.match_indices("href").find_map(|(at, name)| {
        // Not "data-href".
        let is_whole = attributes[..at].ends_with([' ', '\n', '"', '\'']);
        let value = attributes[at + name.len()..]
            .trim_start()
            .strip_prefix('=')?;
        is_whole.then(|| value.trim_start())
    })?;
    let target = match value.chars().next()? {
        quote @ ('"' | '\'') => value[1..].split(quote).next()?,
        _ => value.split_whitespace().next()?,
    };
    // A browser passes over a break in it.
    Some(target.replace('\n', ""))
}

/// `text` without what a mail says of its looks: "td.total" is no site there.
fn without_styles(text: &str) -> String {
    let mut left = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("<style") {
        let Some((style, next)) = after.split_once("</style>") else {
            break;
        };
        left.push_str(before);
        if !style.contains('{') {
            left.push_str(style);
        }
        rest = next;
    }
    left.push_str(rest);
    left
}

/// The words of `text`, each with the sign that ends it.
pub(super) fn pieces(text: &str) -> impl Iterator<Item = &str> {
    let ends_word = |c: char| c.is_whitespace() || matches!(c, ',' | ';' | '<' | '>');
    text.split_inclusive(ends_word).flat_map(|word| {
        let mut rest = word;
        std::iter::from_fn(move || {
            let (piece, after) = rest.split_at(cut(rest, LONGEST_WORD));
            rest = after;
            (!piece.is_empty()).then_some(piece)
        })
    })
}

fn places_in(word: &str) -> Vec<Place> {
    let may_have_one = word.contains(['.', '@']) || word.contains("://");
    if may_have_one {
        places(word)
    } else {
        Vec::new()
    }
}

/// Where the numbers of `text` stand, each with the gaps in it: "8877 001 223"
/// is one.
fn numbers(text: &str) -> Vec<Range<usize>> {
    let bytes = text.as_bytes();
    let count =
        |from: usize, is: fn(&u8) -> bool| bytes[from..].iter().take_while(|byte| is(byte)).count();
    let is_digit: fn(&u8) -> bool = u8::is_ascii_digit;
    let is_gap: fn(&u8) -> bool = |byte| matches!(*byte, b' ' | b'-' | b'.');
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(first) = bytes[at..].iter().position(u8::is_ascii_digit) {
        let start = at + first;
        // The group of digits that was read last.
        let mut group = start..start + count(start, is_digit);
        // The dots of "1.500.000" say that it is an amount.
        let is_dotted = group.len() > 3 || bytes[start] == b'0';
        loop {
            let gap = count(group.end, is_gap);
            let begin = group.end + gap;
            let next = begin..begin + count(begin, is_digit);
            let joins = if bytes[group.end..begin].contains(&b'.') {
                gap == 1 && is_dotted
            } else {
                // A whole number, or an amount, stands for itself.
                let is_amount = matches!(bytes.get(next.end), Some(b'.' | b','))
                    && bytes.get(next.end + 1).is_some_and(u8::is_ascii_digit);
                let is_last = next.len() == 1
                    && bytes[group.end..begin] == *b"-"
                    && count_digits(&text[start..group.end]) == BEFORE_LAST;
                (1..=2).contains(&gap)
                    && group.len() < 8
                    && ((2..8).contains(&next.len()) || is_last)
                    && !is_amount
            };
            if next.is_empty() || !joins {
                break;
            }
            group = next;
        }
        found.push(start..group.end);
        at = group.end;
    }
    found
}

/// The end of `text`, without a word that is cut in two.
fn near(text: &str) -> &str {
    let mut from = text.len().saturating_sub(NEAR);
    while !text.is_char_boundary(from) {
        from += 1;
    }
    let end = &text[from..];
    if from == 0 {
        return end;
    }
    let first = end.find(|c: char| !c.is_alphanumeric());
    first.map_or("", |first| &end[first..])
}

/// The begin of `text`, without a word that is cut in two.
fn begin(text: &str) -> &str {
    let begin = &text[..cut(text, NEAR)];
    if begin.len() == text.len() {
        return begin;
    }
    let last = begin.rfind(|c: char| !c.is_alphanumeric());
    last.map_or("", |last| &begin[..last])
}

fn count_digits(text: &str) -> usize {
    text.bytes().filter(u8::is_ascii_digit).count()
}

/// What the words before a number name it.
enum Name {
    Bank,
    Account,
    /// The word next to it says that it is something else.
    Other,
}

fn named_by(before: &str) -> Option<Name> {
    let words = word_parts(last_sentence(before));
    let mut is_next_to = true;
    for word in words.iter().rev().take(NEAR_WORDS) {
        let is = |words: &[&str]| words.contains(&word.as_str());
        let is_number = word.len() > 3 && word.bytes().all(|b| b.is_ascii_digit());
        if is_number || is(&OTHER_NUMBERS) {
            return (is_next_to && !is_number).then_some(Name::Other);
        }
        if is(&ACCOUNT_WORDS) || is(&BANKS) {
            return Some(Name::Bank);
        }
        if is_next_to && holds(&ANY_ACCOUNT, word) {
            return Some(Name::Account);
        }
        is_next_to &= is(&BETWEEN);
    }
    None
}

/// Whether the words after a number name it: "5210334887 (BCA a.n. Arunika)".
/// Those that lead on to the next long number are the name of that one.
fn is_named_after(after: &str, has_next: bool) -> bool {
    let near = begin(after);
    let said = first_sentence(near);
    let words = word_parts(said);
    let is = |names: &[&str], word: &String| names.contains(&word.as_str());
    let is_name = |word: &String| is(&ACCOUNT_WORDS, word) || is(&BANKS, word);
    let Some(at) = words.iter().take(NEXT_WORDS).position(is_name) else {
        return false;
    };
    let is_other = |word: &String| is(&LEADS, word) || is(&OTHER_NUMBERS, word);
    let is_between = |word: &String| is_name(word) || is(&ANY_ACCOUNT, word) || is(&BETWEEN, word);
    let leads_on = has_next && said.len() == after.len() && words[at..].iter().all(is_between);
    !leads_on && !words[..at].iter().any(is_other)
}

/// What stands before the first end of a sentence, as [`last_sentence`] knows
/// it. Right behind a number a dot ends one too.
fn first_sentence(text: &str) -> &str {
    let mut ends = text.match_indices(['.', '!', '?']).filter(|(at, sign)| {
        let word = text[..*at].rsplit(|c: char| !c.is_alphanumeric()).next();
        let is_long = *at == 0 || word.is_some_and(|word| word.len() > 3);
        is_long && text[at + sign.len()..].starts_with(char::is_whitespace)
    });
    ends.next().map_or(text, |(at, _)| &text[..at])
}

/// What follows the last sentence that ended. A dot after a short word, as in
/// "No. Rek. 8877001223", ends none.
fn last_sentence(text: &str) -> &str {
    let mut begin = 0;
    for (at, sign) in text.match_indices(['.', '!', '?']) {
        let after = at + sign.len();
        let word = text[..at].rsplit(|c: char| !c.is_alphanumeric()).next();
        let is_long = word.is_some_and(|word| word.len() > 3);
        if is_long && text[after..].starts_with(char::is_whitespace) {
            begin = after;
        }
    }
    &text[begin..]
}

/// Whether the word before `number` is a currency: "BCA, Rp 3500000".
fn is_money(before: &str, number: &str) -> bool {
    let currency = before.split_whitespace().next_back().unwrap_or_default();
    let read = amounts::read(&format!("{currency} {number}"));
    let of_number = |amount: &Amount| digits(&amount.shown) == digits(number);
    read.iter()
        .any(|amount| amount.is_money && of_number(amount))
}
