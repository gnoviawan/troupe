//! Texts in which each letter has two bytes (UTF-16), as some programs of Windows write them. The host
//! tells a text from other files by its first bytes and the app reads all of it, so both ask here.

/// How the two bytes of a letter make its number.
pub type Pair = fn([u8; 2]) -> u16;

/// How much of a text without a mark is looked at, in bytes.
const LOOKED_AT: usize = 1024;

/// Which way round the bytes of each letter stand, and the text without the mark that says so. Without
/// one only a text that is mostly of one alphabet is found, because anything can be read as Chinese.
/// None for every other file.
#[must_use]
pub fn wide(bytes: &[u8]) -> Option<(Pair, &[u8])> {
    let (little, big): (Pair, Pair) = (u16::from_le_bytes, u16::from_be_bytes);
    match bytes {
        [0xff, 0xfe, text @ ..] => Some((little, text)),
        [0xfe, 0xff, text @ ..] => Some((big, text)),
        text => [little, big].into_iter().find(|pair| is_text(text, *pair)).map(|pair| (pair, text)),
    }
}

fn is_text(bytes: &[u8], pair: Pair) -> bool {
    let start = &bytes[..bytes.len().min(LOOKED_AT)];
    let units: Vec<u16> = start.chunks_exact(2).map(|two| pair([two[0], two[1]])).collect();
    let mut alphabets: Vec<u8> = units.iter().map(|unit| unit.to_be_bytes()[0]).collect();
    alphabets.sort_unstable();
    let Some(most) = alphabets.get(alphabets.len() / 2).filter(|_| units.len() > 1) else { return false };
    let of_most = alphabets.iter().filter(|one| *one == most).count();
    // Spaces, line ends and digits are of the first one in every language.
    if alphabets[0] != 0 || of_most * 2 <= units.len() {
        return false;
    }
    let is_letter = |c: char| !c.is_control() || matches!(c, '\t' | '\r' | '\n');
    let letters: Vec<Option<char>> = char::decode_utf16(units).map(Result::ok).collect();
    // The last may be the first half of a letter that goes on behind the end.
    let (last, before) = letters.split_last().unwrap_or((&None, &[]));
    before.iter().all(|c| c.is_some_and(is_letter)) && last.is_none_or(is_letter)
}

#[cfg(test)]
#[path = "letters_tests.rs"]
mod tests;
