//! Whether a text is one emoji, and nothing else. The rule is closed: what Unicode 17 lists as an
//! emoji, without the flags, the keys with a digit, and the letters and signs in a frame. So the host
//! and every app answer alike, whatever fonts and libraries they have.
//!
//! An emoji may have a skin tone and the sign that asks for its picture, and a few may be joined to
//! one. Whether the joined ones exist as one picture is not asked.

use std::ops::RangeInclusive;

/// Joins several emoji to one picture.
const JOINER: char = '\u{200D}';
/// Asks for the picture of what can also be drawn as a letter.
const AS_PICTURE: char = '\u{FE0F}';
/// Asks for the letter.
const AS_LETTER: char = '\u{FE0E}';
const SKIN: RangeInclusive<char> = '\u{1F3FB}'..='\u{1F3FF}';
/// The longest that exists, a family, has four.
const MOST_JOINED: usize = 4;

/// The one emoji that `text` is. `None` for anything else. An old symbol such as a heart comes back
/// with the sign that asks for its picture, so one written without it is the same.
#[must_use]
pub fn one(text: &str) -> Option<String> {
    let mut emoji = String::new();
    let mut chars = text.chars().peekable();
    for _ in 0..MOST_JOINED {
        let picture = chars.next().filter(|c| is_picture(*c))?;
        emoji.push(picture);
        let is_asked_for = chars.next_if_eq(&AS_PICTURE).is_some();
        if let Some(skin) = chars.next_if(|c| SKIN.contains(c)) {
            emoji.push(skin);
            chars.next_if_eq(&AS_PICTURE);
        } else if is_asked_for || is_in(SYMBOLS, picture) {
            emoji.push(AS_PICTURE);
        }
        match chars.next() {
            None => return Some(emoji),
            Some(JOINER) => emoji.push(JOINER),
            Some(_) => return None,
        }
    }
    None
}

/// How much at the start of `text` is drawn as emoji, in bytes. Flags count here too, and nothing that
/// is a letter or a digit.
pub(crate) fn drawn(text: &str) -> usize {
    let is_flag = |c: char| {
        matches!(c, '\u{1F38C}' | '\u{1F3C1}' | '\u{1F3F3}'..='\u{1F3F4}' | '\u{1F6A9}'
            | '\u{1F1E6}'..='\u{1F1FF}' | '\u{E0020}'..='\u{E007F}')
    };
    let is_sign = |c: char| matches!(c, JOINER | AS_PICTURE | AS_LETTER) || SKIN.contains(&c);
    let is_drawn = |c: char| is_picture(c) || is_sign(c) || is_flag(c);
    text.find(|c| !is_drawn(c)).unwrap_or(text.len())
}

fn is_picture(c: char) -> bool {
    [PICTURES, SYMBOLS, OLD_PICTURES]
        .iter()
        .any(|ranges| is_in(ranges, c))
}

fn is_in(ranges: &[RangeInclusive<char>], c: char) -> bool {
    ranges.iter().any(|range| range.contains(&c))
}

const PICTURES: &[RangeInclusive<char>] = &[
    '\u{1F004}'..='\u{1F004}',
    '\u{1F0CF}'..='\u{1F0CF}',
    '\u{1F191}'..='\u{1F19A}',
    '\u{1F300}'..='\u{1F321}',
    '\u{1F324}'..='\u{1F38B}',
    '\u{1F38D}'..='\u{1F393}',
    '\u{1F396}'..='\u{1F397}',
    '\u{1F399}'..='\u{1F39B}',
    '\u{1F39E}'..='\u{1F3C0}',
    '\u{1F3C2}'..='\u{1F3F0}',
    '\u{1F3F5}'..='\u{1F3F5}',
    '\u{1F3F7}'..='\u{1F3FA}',
    '\u{1F400}'..='\u{1F4FD}',
    '\u{1F4FF}'..='\u{1F53D}',
    '\u{1F549}'..='\u{1F54E}',
    '\u{1F550}'..='\u{1F567}',
    '\u{1F56F}'..='\u{1F570}',
    '\u{1F573}'..='\u{1F57A}',
    '\u{1F587}'..='\u{1F587}',
    '\u{1F58A}'..='\u{1F58D}',
    '\u{1F590}'..='\u{1F590}',
    '\u{1F595}'..='\u{1F596}',
    '\u{1F5A4}'..='\u{1F5A5}',
    '\u{1F5A8}'..='\u{1F5A8}',
    '\u{1F5B1}'..='\u{1F5B2}',
    '\u{1F5BC}'..='\u{1F5BC}',
    '\u{1F5C2}'..='\u{1F5C4}',
    '\u{1F5D1}'..='\u{1F5D3}',
    '\u{1F5DC}'..='\u{1F5DE}',
    '\u{1F5E1}'..='\u{1F5E1}',
    '\u{1F5E3}'..='\u{1F5E3}',
    '\u{1F5E8}'..='\u{1F5E8}',
    '\u{1F5EF}'..='\u{1F5EF}',
    '\u{1F5F3}'..='\u{1F5F3}',
    '\u{1F5FA}'..='\u{1F64F}',
    '\u{1F680}'..='\u{1F6A8}',
    '\u{1F6AA}'..='\u{1F6C5}',
    '\u{1F6CB}'..='\u{1F6D2}',
    '\u{1F6D5}'..='\u{1F6D8}',
    '\u{1F6DC}'..='\u{1F6E5}',
    '\u{1F6E9}'..='\u{1F6E9}',
    '\u{1F6EB}'..='\u{1F6EC}',
    '\u{1F6F0}'..='\u{1F6F0}',
    '\u{1F6F3}'..='\u{1F6FC}',
    '\u{1F7E0}'..='\u{1F7EB}',
    '\u{1F7F0}'..='\u{1F7F0}',
    '\u{1F90C}'..='\u{1F93A}',
    '\u{1F93C}'..='\u{1F945}',
    '\u{1F947}'..='\u{1F9FF}',
    '\u{1FA70}'..='\u{1FA7C}',
    '\u{1FA80}'..='\u{1FA8A}',
    '\u{1FA8E}'..='\u{1FAC6}',
    '\u{1FAC8}'..='\u{1FAC8}',
    '\u{1FACD}'..='\u{1FADC}',
    '\u{1FADF}'..='\u{1FAEA}',
    '\u{1FAEF}'..='\u{1FAF8}',
];

/// Those of before 2010 that are pictures by themselves.
const OLD_PICTURES: &[RangeInclusive<char>] = &[
    '\u{231A}'..='\u{231B}',
    '\u{23E9}'..='\u{23EC}',
    '\u{23F0}'..='\u{23F0}',
    '\u{23F3}'..='\u{23F3}',
    '\u{25FD}'..='\u{25FE}',
    '\u{2614}'..='\u{2615}',
    '\u{2648}'..='\u{2653}',
    '\u{267F}'..='\u{267F}',
    '\u{2693}'..='\u{2693}',
    '\u{26A1}'..='\u{26A1}',
    '\u{26AA}'..='\u{26AB}',
    '\u{26BD}'..='\u{26BE}',
    '\u{26C4}'..='\u{26C5}',
    '\u{26CE}'..='\u{26CE}',
    '\u{26D4}'..='\u{26D4}',
    '\u{26EA}'..='\u{26EA}',
    '\u{26F2}'..='\u{26F3}',
    '\u{26F5}'..='\u{26F5}',
    '\u{26FA}'..='\u{26FA}',
    '\u{26FD}'..='\u{26FD}',
    '\u{2705}'..='\u{2705}',
    '\u{270A}'..='\u{270B}',
    '\u{2728}'..='\u{2728}',
    '\u{274C}'..='\u{274C}',
    '\u{274E}'..='\u{274E}',
    '\u{2753}'..='\u{2755}',
    '\u{2757}'..='\u{2757}',
    '\u{2795}'..='\u{2797}',
    '\u{27B0}'..='\u{27B0}',
    '\u{27BF}'..='\u{27BF}',
    '\u{2B1B}'..='\u{2B1C}',
    '\u{2B50}'..='\u{2B50}',
    '\u{2B55}'..='\u{2B55}',
];

/// Those that are letters unless [`AS_PICTURE`] follows.
const SYMBOLS: &[RangeInclusive<char>] = &[
    '\u{203C}'..='\u{203C}',
    '\u{2049}'..='\u{2049}',
    '\u{2194}'..='\u{2199}',
    '\u{21A9}'..='\u{21AA}',
    '\u{2328}'..='\u{2328}',
    '\u{23CF}'..='\u{23CF}',
    '\u{23ED}'..='\u{23EF}',
    '\u{23F1}'..='\u{23F2}',
    '\u{23F8}'..='\u{23FA}',
    '\u{25AA}'..='\u{25AB}',
    '\u{25B6}'..='\u{25B6}',
    '\u{25C0}'..='\u{25C0}',
    '\u{25FB}'..='\u{25FC}',
    '\u{2600}'..='\u{2604}',
    '\u{260E}'..='\u{260E}',
    '\u{2611}'..='\u{2611}',
    '\u{2618}'..='\u{2618}',
    '\u{261D}'..='\u{261D}',
    '\u{2620}'..='\u{2620}',
    '\u{2622}'..='\u{2623}',
    '\u{2626}'..='\u{2626}',
    '\u{262A}'..='\u{262A}',
    '\u{262E}'..='\u{262F}',
    '\u{2638}'..='\u{263A}',
    '\u{2640}'..='\u{2640}',
    '\u{2642}'..='\u{2642}',
    '\u{265F}'..='\u{2660}',
    '\u{2663}'..='\u{2663}',
    '\u{2665}'..='\u{2666}',
    '\u{2668}'..='\u{2668}',
    '\u{267B}'..='\u{267B}',
    '\u{267E}'..='\u{267E}',
    '\u{2692}'..='\u{2692}',
    '\u{2694}'..='\u{2697}',
    '\u{2699}'..='\u{2699}',
    '\u{269B}'..='\u{269C}',
    '\u{26A0}'..='\u{26A0}',
    '\u{26A7}'..='\u{26A7}',
    '\u{26B0}'..='\u{26B1}',
    '\u{26C8}'..='\u{26C8}',
    '\u{26CF}'..='\u{26CF}',
    '\u{26D1}'..='\u{26D1}',
    '\u{26D3}'..='\u{26D3}',
    '\u{26E9}'..='\u{26E9}',
    '\u{26F0}'..='\u{26F1}',
    '\u{26F4}'..='\u{26F4}',
    '\u{26F7}'..='\u{26F9}',
    '\u{2702}'..='\u{2702}',
    '\u{2708}'..='\u{2709}',
    '\u{270C}'..='\u{270D}',
    '\u{270F}'..='\u{270F}',
    '\u{2712}'..='\u{2712}',
    '\u{2714}'..='\u{2714}',
    '\u{2716}'..='\u{2716}',
    '\u{271D}'..='\u{271D}',
    '\u{2721}'..='\u{2721}',
    '\u{2733}'..='\u{2734}',
    '\u{2744}'..='\u{2744}',
    '\u{2747}'..='\u{2747}',
    '\u{2763}'..='\u{2764}',
    '\u{27A1}'..='\u{27A1}',
    '\u{2934}'..='\u{2935}',
    '\u{2B05}'..='\u{2B07}',
    '\u{3030}'..='\u{3030}',
    '\u{303D}'..='\u{303D}',
    '\u{3297}'..='\u{3297}',
    '\u{3299}'..='\u{3299}',
];

#[cfg(test)]
#[path = "emoji_tests.rs"]
mod tests;
