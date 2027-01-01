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
    text.contains("-----BEGIN") || url_with_credentials(text) || token_like(text) || labelled(text) || on_the_next_line(text)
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
    /// "Sandi" is a password in Indonesian, and the name of many people.
    Name,
}

/// What `word` names, given the word before it ("API key").
fn label(before: &str, word: &str) -> Option<Label> {
    let mut parts = word_parts(word);
    if let Some(own) = indonesian(&word_parts(before), &mut parts, word) { return Some(own); }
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

/// The same for the Indonesian names, where what it is for comes last: "kunci API", "kode masuk".
fn indonesian(before: &[String], parts: &mut [String], word: &str) -> Option<Label> {
    for part in parts.iter_mut() {
        // "Its password" is one word: "sandinya".
        if let Some(bare) = part.strip_suffix("nya") { *part = bare.to_owned(); }
    }
    let all: Vec<&str> = before.iter().chain(parts.iter()).map(String::as_str).collect();
    let is_after = |first: &[&str], last: &[&str]| all.windows(2).any(|two| first.contains(&two[0]) && last.contains(&two[1]));
    let is = |names: &[&str]| parts.iter().any(|part| names.contains(&part.as_str()));
    let label = if is(&["katasandi"])
        || is_after(&["kata", "frasa", "kode"], &["sandi"])
        || is_after(&["kunci"], &["api", "akses", "rahasia", "privat", "pribadi", "enkripsi", "lisensi", "aktivasi", "akun", "pemulihan"])
    {
        Label::Password
    } else if is(&["sandi"]) {
        if word.starts_with('S') && !word.starts_with("SA") { Label::Name } else { Label::Password }
    } else if is_after(&["kode"], &[
        "verifikasi", "keamanan", "akses", "masuk", "login", "autentikasi", "otentikasi", "cadangan", "pemulihan",
        "reset", "rahasia", "pintu", "gerbang",
    ]) {
        Label::Code
    } else if is(&["kredensial"]) {
        Label::Secret
    } else if is(&["kunci"]) && !is_after(&["kata"], &["kunci"]) {
        // "Kata kunci" is what somebody searches for.
        Label::Weak
    } else {
        return None;
    };
    Some(label)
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

/// A name that ends one line, and its value on the next one that has words.
fn on_the_next_line(text: &str) -> bool {
    let mut lines = text.lines().filter(|line| line.contains(char::is_alphanumeric)).peekable();
    while let Some(line) = lines.next() {
        let Some(next) = lines.peek() else { return false; };
        if is_label_of(line, next) { return true; }
    }
    false
}

fn is_label_of(line: &str, next: &str) -> bool {
    let has_words = |word: &&str| word.contains(char::is_alphanumeric);
    let all = pieces(line).into_iter().map(|piece| match piece { Piece::Word(word) => Some(word), _ => None });
    // One with a ":" is read by `labelled`, and what has a "," is a sentence.
    let Some(words) = all.collect::<Option<Vec<&str>>>() else { return false; };
    let words: Vec<&str> = words.into_iter().filter(has_words).collect();
    if words.last().is_none_or(|word| ends_sentence(word)) { return false; }
    let named = (words.len().saturating_sub(3)..words.len())
        .find_map(|at| label(at.checked_sub(1).map_or("", |before| words[before]), words[at]));
    let is_mark = |mark: &str| mark.chars().all(|c| c.is_ascii_digit() || matches!(c, '-' | '*' | '+' | '•' | '#' | '.' | ')'));
    let is_item = next.trim().split_once(' ').is_some_and(|(mark, _)| is_mark(mark));
    let pieces = pieces(next);
    let mut below = pieces.iter().filter_map(|piece| match piece { Piece::Word(word) => Some(*word), _ => None }).filter(has_words);
    let Some(value) = below.next() else { return false; };
    match named {
        Some(Label::Password) => {
            let is_alone = words.len() <= 4 && !is_item && !is_greeting(value) && below.next().is_none();
            mixed_word(value) || (is_alone && !STATES.contains(&plain(value).as_str()))
        }
        Some(Label::Secret | Label::Name) => mixed_word(value),
        Some(Label::Code) => is_code(value),
        Some(Label::Weak) | None => false,
    }
}

/// Whether `word` is written as an ordinary one that begins a line: "Thanks", "Hello!".
fn is_greeting(word: &str) -> bool {
    let mut letters = word.trim_matches(|c: char| !c.is_alphanumeric()).chars();
    letters.next().is_some_and(char::is_uppercase) && letters.all(char::is_lowercase)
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
                let is_next = gap.iter().all(|word| OWNERS.contains(&word.as_str()));
                let code = is_next && label == Label::Code && is_code(word);
                let spoken = matches!(text.as_str(), "is" | "are" | "adalah" | "ialah" | "yaitu" | "yakni") && assigned(label, None, &gap, &rest[at + 1..]);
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
const STATES: [&str; 67] = [
    "a", "an", "the", "not", "no", "too", "very", "still", "already", "always", "never", "being", "required",
    "needed", "optional", "wrong", "incorrect", "invalid", "correct", "missing", "empty", "expired", "expiring",
    "safe", "secure", "strong", "weak", "stored", "sent", "set", "reset", "changed", "updated", "hidden",
    "encrypted", "managed", "valid", "active", "working", "ready", "different", "case", "at", "in", "on", "only", "your",
    "wajib", "salah", "benar", "rahasia", "kosong", "kuat", "lemah", "aman", "tidak", "bukan", "belum", "sudah",
    "yang", "hal", "bagian", "cara", "data", "kunci", "kombinasi", "minimal",
];

/// Whose it is, or for what, right after the name of it: "kata sandi WiFi".
const OWNERS: [&str; 13] = [
    "wifi", "wi-fi", "akun", "email", "admin", "baru", "lama", "sementara", "anda", "kamu", "saya", "toko", "aplikasi",
];

/// `gap` is what stands between the label and `mark` (`None` for "is"), and
/// `rest` what follows it.
fn assigned(label: Label, mark: Option<char>, gap: &[String], rest: &[Piece<'_>]) -> bool {
    let link = |word: &str| matches!(word, "http" | "https");
    // The colon of a link is no assignment.
    if gap.last().is_some_and(|word| link(word)) { return false; }
    let value = rest.iter().enumerate().find_map(|(at, piece)| match *piece {
        Piece::Word(word) if word.chars().any(char::is_alphanumeric) => Some((at, word)),
        _ => None,
    });
    let Some((at, value)) = value else { return false; };
    if link(&plain(value)) || value.starts_with("//") { return false; }
    let owned = gap.first().is_some_and(|word| OWNERS.contains(&word.as_str()));
    let named = owned || gap.first().is_none_or(|word| matches!(word.as_str(),
        "for" | "to" | "on" | "at" | "of" | "in" | "from" | "and" | "untuk" | "di" | "dari" | "pada" | "dan"));
    match label {
        Label::Password if mark.is_none() => !STATES.contains(&plain(value).as_str()) && (named || mixed_word(value)),
        Label::Secret if mark.is_none() => mixed_word(value),
        Label::Password | Label::Secret => named || mixed_word(value),
        // "Sandi: kopisusu" is one, "Sandi: sudah bayar" is what he says, and "Sandi: 081234567890" is how
        // to reach him.
        Label::Name => mixed_word(value)
            || (mark.is_some() && value.chars().any(char::is_alphabetic)
                && (owned || (gap.is_empty() && !matches!(rest.get(at + 1), Some(Piece::Word(_)))))),
        Label::Code => gap.len() <= 3 && is_code(value),
        Label::Weak => gap.is_empty() && mark.is_some_and(|mark| mark == '=' || (value.len() >= 6 && mixed_word(value))),
    }
}

#[cfg(test)]
#[path = "secrets_tests.rs"]
mod tests;
