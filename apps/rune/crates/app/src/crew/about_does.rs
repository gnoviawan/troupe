//! What a teammate does, in the few words that stand after the job: the first sentence of what is
//! written under "What Leo does".

/// More than any line has room for.
const LONGEST: usize = 200;
/// Short forms whose dot ends no sentence.
const TITLES: [&str; 6] = ["mr", "mrs", "ms", "dr", "prof", "st"];

/// "Inbox · keeps the shop inbox clean", or the half of it that there is.
pub(super) fn job_line(name: &str, job: &str, role: &str) -> String {
    let does = first_sentence(role);
    if job.is_empty() || does.is_empty() || does.eq_ignore_ascii_case(job) {
        return if job.is_empty() { does } else { job.to_owned() };
    }
    format!("{job} · {}", inside_a_line(name, &does))
}

/// The first sentence of `role` without its marks and its last dot.
fn first_sentence(role: &str) -> String {
    let mut words = String::new();
    for line in role.lines().map(str::trim) {
        let blank = !line.chars().any(char::is_alphanumeric);
        if words.is_empty() && (blank || line.starts_with('#')) {
            continue;
        }
        let (item, text) = unlisted(line);
        // The next paragraph, heading or item of a list says something else.
        if !words.is_empty() && (blank || item || line.starts_with('#')) {
            break;
        }
        if !words.is_empty() {
            words.push(' ');
        }
        words.extend(text.chars().filter(|c| !matches!(*c, '*' | '`')));
        if words.chars().count() > LONGEST || end(&words).is_some() {
            break;
        }
    }
    let sentence = &words[..end(&words).unwrap_or(words.len())];
    let sentence: String = sentence.chars().take(LONGEST).collect();
    sentence.trim().trim_end_matches(['.', '。', ':', ';', ',']).to_owned()
}

/// Whether `line` is an item of a list or a quote, and its words without that mark.
fn unlisted(line: &str) -> (bool, &str) {
    for mark in ["- ", "* ", "+ ", "• ", "> "] {
        if let Some(text) = line.strip_prefix(mark) {
            return (true, text.trim_start());
        }
    }
    let number = line.trim_start_matches(|c: char| c.is_ascii_digit());
    let item = number.len() < line.len();
    match number.strip_prefix(". ").or_else(|| number.strip_prefix(") ")) {
        Some(text) if item => (true, text.trim_start()),
        _ => (false, line),
    }
}

/// Where the first sentence of `words` ends, when another one follows it. "e.g. a refund" and
/// "Mr. Budi" go on.
fn end(words: &str) -> Option<usize> {
    for (at, mark) in words.char_indices().filter(|(_, c)| matches!(*c, '.' | '!' | '?' | '。' | '！' | '？')) {
        let after = at + mark.len_utf8();
        let rest = &words[after..];
        if !mark.is_ascii() {
            return Some(after);
        }
        let rest = rest.trim_start_matches(['"', '\'', ')', '\u{201d}', '\u{2019}']);
        if !rest.starts_with(char::is_whitespace) {
            continue;
        }
        let last = words[..at].rsplit(char::is_whitespace).next().unwrap_or_default();
        let starts = rest.chars().find(|c| c.is_alphanumeric()).is_some_and(|c| c.is_alphabetic() && !c.is_lowercase());
        if starts && !TITLES.contains(&last.to_lowercase().as_str()) {
            return Some(after);
        }
    }
    None
}

/// `does` as it goes on after a dot in the middle of a line: a small letter first, unless the word is
/// a name.
fn inside_a_line(name: &str, does: &str) -> String {
    let first = does.split(|c: char| !c.is_alphanumeric()).next().unwrap_or_default();
    let named = first == "I" || first == name || first.chars().skip(1).any(char::is_uppercase);
    let mut letters = does.chars();
    match letters.next() {
        Some(letter) if !named => letter.to_lowercase().chain(letters).collect(),
        _ => does.to_owned(),
    }
}

#[cfg(test)]
#[path = "about_does_tests.rs"]
mod tests;
