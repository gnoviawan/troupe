//! Answers whether a message may hold a credential, so a draft that does is
//! never shown. A detector, not a redactor: a miss would put a secret on every
//! watching device, a false positive only costs the preview. Ordinary prose
//! ("the Basic plan") and ordinary links must still pass.

use crate::names::word_parts;

/// How well-known credentials start.
pub const TOKEN_PREFIXES: [&str; 22] = [
    "sk-", "sk_", "pk_", "rk_", "ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_", "xox", "glpat-", "AKIA", "ASIA",
    "AIza", "eyJ", "SG.", "ya29.", "npm_", "hf_", "whsec_", "shpat_",
];

/// Whether `text` may hold a password, a key or something like it.
#[must_use]
pub fn contains_secret(text: &str) -> bool {
    text.contains("-----BEGIN") || url_with_credentials(text) || token_like(text) || labelled(text)
}

/// Whether a field of this name holds a credential.
#[must_use]
pub fn names_secret(name: &str) -> bool {
    label("", name).is_some()
}

/// `scheme://user:password@host`, also when the password holds `/`, `?` or
/// `#`, and a bot id and token in a path.
fn url_with_credentials(text: &str) -> bool {
    text.match_indices("://").any(|(at, mark)| {
        let rest = &text[at + mark.len()..];
        let url = rest.split(|c: char| c.is_whitespace() || matches!(c, '"' | '<' | '>')).next().unwrap_or(rest);
        let authority = url.split(['/', '?', '#']).next().unwrap_or(url);
        if authority.contains('@') { return true; }
        let bot = url.split('/').filter_map(|segment| segment.strip_prefix("bot")?.split_once(':'))
            .any(|(id, key)| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) && !key.is_empty());
        // `u:p/ss@host`: what follows the colon is no port, or `u` is no host.
        bot || authority.split_once(':').is_some_and(|(host, port)| {
            url.contains('@')
                && (!port.bytes().all(|b| b.is_ascii_digit()) || !(host.contains('.') || host == "localhost"))
        })
    })
}

/// A run of characters that looks random or has a known token prefix.
fn token_like(text: &str) -> bool {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '/' | '.' | '~'))).any(|run| {
        let in_url = run.starts_with("//");
        let run = run.trim_matches(|c: char| !c.is_ascii_alphanumeric());
        run.split('/').any(|piece| piece.len() >= 12 && TOKEN_PREFIXES.iter().any(|prefix| piece.starts_with(prefix)))
            || run.split(['/', '+', '.', '~']).any(random)
            // Base64 with separators in it. Links and file names have dots.
            || (!in_url && run.len() >= 24 && run.contains(['/', '+']) && !run.contains('.')
                && run.bytes().any(|b| b.is_ascii_digit()) && humps(run) >= 3)
    })
}

/// Whether `piece` looks random. A slug such as `reset-your-account-2024` or
/// `iphone15-vs-galaxy24` does not.
fn random(piece: &str) -> bool {
    if piece.len() < 20 { return false; }
    let (mut mixed_chunks, mut random_chunks) = (0, 0);
    for chunk in piece.split(['-', '_']) {
        let is_mixed = mixed(chunk);
        let name = chunk.trim_end_matches(|c: char| c.is_ascii_digit());
        let named_number = chunk.len() < 16 && name.len() >= 3 && chunk.len() - name.len() <= 4 && name.bytes().all(|b| b.is_ascii_alphabetic());
        if is_mixed { mixed_chunks += 1; }
        if (is_mixed && !named_number) || (chunk.len() >= 6 && humps(chunk) >= 2) {
            if is_mixed && chunk.len() >= 16 { return true; }
            random_chunks += 1;
        }
    }
    random_chunks >= 2 || mixed_chunks >= 3
}

/// Letters and digits in one word, but not an amount or a time (`10am`).
fn mixed(chunk: &str) -> bool {
    let unit = chunk.trim_start_matches(|c: char| c.is_ascii_digit());
    let amount = chunk.len() - unit.len() <= 4 && unit.len() <= 3
        && unit.len() < chunk.len() && unit.bytes().all(|b| b.is_ascii_alphabetic());
    chunk.len() >= 4 && !amount
        && chunk.bytes().any(|b| b.is_ascii_digit()) && chunk.bytes().any(|b| b.is_ascii_alphabetic())
}

fn mixed_word(word: &str) -> bool {
    word.split(|c: char| !c.is_ascii_alphanumeric()).any(mixed)
}

/// How often a lowercase letter is followed by an uppercase one.
fn humps(text: &str) -> usize {
    text.as_bytes().windows(2).filter(|pair| pair[0].is_ascii_lowercase() && pair[1].is_ascii_uppercase()).count()
}

#[derive(Clone, Copy)]
enum Piece<'a> {
    Word(&'a str),
    /// `:`, `=` or a table bar: what follows belongs to what came before.
    Assign(char),
    Break,
}

/// The words of `text` without quotes, brackets and Markdown marks.
fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut pieces = Vec::new();
    let mut start: Option<usize> = None;
    for (at, c) in text.char_indices() {
        let mark = match c {
            ':' | '=' | '|' | '：' => Some(Piece::Assign(c)),
            ',' | ';' | '?' | '&' | '\n' => Some(Piece::Break),
            _ => None,
        };
        let dropped = c.is_whitespace() || matches!(c,
            '*' | '`' | '"' | '\'' | '\\' | '“' | '”' | '‘' | '’' | '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>');
        if mark.is_some() || dropped {
            if let Some(from) = start.take() { pieces.push(Piece::Word(&text[from..at])); }
            pieces.extend(mark);
        } else if start.is_none() {
            start = Some(at);
        }
    }
    if let Some(from) = start { pieces.push(Piece::Word(&text[from..])); }
    pieces
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Label {
    /// Anything after it is taken for the secret.
    Password,
    /// Also an ordinary word, so "token is …" needs a secret-looking value.
    Secret,
    /// Followed by digits.
    Code,
    /// Mostly an ordinary word: only `key=…` or a secret-looking value counts.
    Weak,
}

/// What `word` names, given the word before it ("API key").
fn label(before: &str, word: &str) -> Option<Label> {
    let parts = word_parts(word);
    let has = |names: &[&str]| parts.iter().any(|part| names.contains(&part.as_str()));
    let holds = |names: &[&str]| parts.iter().any(|part| names.iter().any(|name| part.contains(name)));
    let before = word_parts(before);
    let after = |names: &[&str]| parts.iter().chain(&before).any(|part| names.contains(&part.as_str()));
    let last = parts.iter().rev().find(|part| !part.bytes().all(|b| b.is_ascii_digit())).map(String::as_str);
    if holds(&["password", "passwd", "passphrase", "passcode", "apikey", "secretkey", "accesskey"]) || has(&["pwd"])
        || (last == Some("key") && (parts.len() > 1 || after(&[
            "api", "access", "secret", "private", "license", "encryption", "ssh", "signing", "account",
            "product", "activation", "master", "recovery",
        ])))
    {
        return Some(Label::Password);
    }
    if has(&["token", "secret", "secrets", "credential", "credentials", "jwt", "authorization", "authtoken", "accesstoken"]) {
        return Some(Label::Secret);
    }
    if has(&["pin", "otp", "cvv", "cvc"])
        || (last == Some("code") && after(&[
            "verification", "security", "access", "login", "time", "auth", "authentication", "fa", "backup",
            "recovery", "reset", "door", "gate", "entry",
        ]))
    {
        return Some(Label::Code);
    }
    has(&["key", "auth", "pass", "session", "sessionid", "signature", "sig", "cookie", "cookies"]).then_some(Label::Weak)
}

/// A credential given after its name (`password: …`, `API key is …`,
/// `--token …`) or after an auth scheme (`Bearer …`).
fn labelled(text: &str) -> bool {
    let pieces = pieces(text);
    let mut before = "";
    for (at, piece) in pieces.iter().enumerate() {
        let Piece::Word(word) = *piece else { before = ""; continue; };
        let rest = &pieces[at + 1..];
        if follows_scheme(word, rest) { return true; }
        if let Some(label) = label(before, word) {
            let flag = word.starts_with("--") && matches!(rest.first(), Some(Piece::Word(value)) if !value.starts_with("--"));
            if flag || (!ends_sentence(word) && gives_value(label, rest)) { return true; }
        }
        before = word;
    }
    false
}

fn ends_sentence(word: &str) -> bool {
    word.ends_with(['.', '!'])
}

fn plain(word: &str) -> String {
    word.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()
}

fn follows_scheme(word: &str, rest: &[Piece<'_>]) -> bool {
    let scheme = plain(word);
    if scheme != "bearer" && scheme != "basic" { return false; }
    let value = rest.iter().take(2).find_map(|piece| match *piece { Piece::Word(word) => Some(word), _ => None });
    let Some(value) = value else { return false; };
    if scheme == "basic" { return value.len() >= 8 && (mixed_word(value) || humps(value) >= 2); }
    const PROSE: [&str; 13] = [
        "of", "token", "tokens", "auth", "authentication", "authorization", "scheme", "header", "and", "or", "is", "in", "bonds",
    ];
    value.len() >= 16 || value.bytes().any(|b| b.is_ascii_digit())
        || (word.contains('B') && !PROSE.contains(&plain(value).as_str()))
}

/// Whether the words after a label give its value.
fn gives_value(label: Label, rest: &[Piece<'_>]) -> bool {
    let mut gap: Vec<String> = Vec::new();
    for (at, piece) in rest.iter().enumerate() {
        match *piece {
            Piece::Break => return false,
            Piece::Assign(mark) => return assigned(label, Some(mark), &gap, &rest[at + 1..]),
            Piece::Word(word) => {
                let text = plain(word);
                let near = gap.len() < 4 && matches!(label, Label::Password | Label::Secret) && mixed_word(word);
                let code = gap.is_empty() && label == Label::Code && is_code(word);
                let spoken = matches!(text.as_str(), "is" | "are") && assigned(label, None, &gap, &rest[at + 1..]);
                if near || code || spoken { return true; }
                if ends_sentence(word) || gap.len() >= 6 { return false; }
                gap.push(text);
            }
        }
    }
    false
}

fn is_code(word: &str) -> bool {
    plain(word).len() >= 4 && word.bytes().any(|b| b.is_ascii_digit())
}

/// What a password "is" in prose that gives none away.
const STATES: [&str; 47] = [
    "a", "an", "the", "not", "no", "too", "very", "still", "already", "always", "never", "being", "required",
    "needed", "optional", "wrong", "incorrect", "invalid", "correct", "missing", "empty", "expired", "expiring",
    "safe", "secure", "strong", "weak", "stored", "sent", "set", "reset", "changed", "updated", "hidden",
    "encrypted", "managed", "valid", "active", "working", "ready", "different", "case", "at", "in", "on", "only", "your",
];

/// `gap` is what stands between the label and `mark` (`None` for "is"), and
/// `rest` what follows it.
fn assigned(label: Label, mark: Option<char>, gap: &[String], rest: &[Piece<'_>]) -> bool {
    let link = |word: &str| matches!(word, "http" | "https");
    // The colon of a link is no assignment.
    if gap.last().is_some_and(|word| link(word)) { return false; }
    let value = rest.iter().find_map(|piece| match *piece {
        Piece::Word(word) if word.chars().any(char::is_alphanumeric) => Some(word),
        _ => None,
    });
    let Some(value) = value else { return false; };
    if link(&plain(value)) || value.starts_with("//") { return false; }
    let named = gap.first().is_none_or(|word| matches!(word.as_str(), "for" | "to" | "on" | "at" | "of" | "in" | "from" | "and"));
    match label {
        Label::Password if mark.is_none() => !STATES.contains(&plain(value).as_str()) && (named || mixed_word(value)),
        Label::Secret if mark.is_none() => mixed_word(value),
        Label::Password | Label::Secret => named || mixed_word(value),
        Label::Code => gap.len() <= 3 && is_code(value),
        Label::Weak => gap.is_empty() && mark.is_some_and(|mark| mark == '=' || (value.len() >= 6 && mixed_word(value))),
    }
}

#[cfg(test)]
#[path = "secrets_tests.rs"]
mod tests;
