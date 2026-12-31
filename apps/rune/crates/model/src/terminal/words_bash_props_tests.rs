//! A completion the command editor inserts, read back by bash itself (#3012, from #1892, #3645): the
//! whole word is one argument, and it is the candidate.

use std::io::Write;
use std::process::{Command, Stdio};

use proptest::prelude::*;
use proptest::sample::select;

use super::parse_output;

/// A part of the typed word: how it is quoted, and its text.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Style {
    Bare,
    Single,
    Double,
    AnsiC,
    /// `$'...'` with every character as an octal or hex escape.
    Codes,
    Locale,
}

const STYLES: [Style; 6] = [Style::Bare, Style::Single, Style::Double, Style::AnsiC, Style::Codes, Style::Locale];

impl Style {
    fn ends(self) -> (&'static str, &'static str) {
        match self {
            Style::Bare => ("", ""),
            Style::Single => ("'", "'"),
            Style::Double => ("\"", "\""),
            Style::AnsiC | Style::Codes => ("$'", "'"),
            Style::Locale => ("$\"", "\""),
        }
    }

    /// `text` as a careful user types it in this quoting; `None` when it has no spelling there.
    fn body(self, text: &str) -> Option<String> {
        let mut out = String::new();
        for ch in text.chars() {
            match self {
                Style::Bare if ch.is_alphanumeric() || "/._-,:@%+".contains(ch) => out.push(ch),
                Style::Bare => out.extend(['\\', ch]),
                Style::Single if ch == '\'' => return None,
                Style::Single => out.push(ch),
                Style::Double | Style::Locale if ch == '!' => return None,
                Style::Double | Style::Locale if "\"\\$`".contains(ch) => out.extend(['\\', ch]),
                Style::Double | Style::Locale => out.push(ch),
                Style::AnsiC if "'\\".contains(ch) => out.extend(['\\', ch]),
                Style::AnsiC => out.push(ch),
                Style::Codes if (ch as u32).is_multiple_of(2) => ch.to_string().bytes().for_each(|b| out.push_str(&format!("\\{b:o}"))),
                Style::Codes => ch.to_string().bytes().for_each(|b| out.push_str(&format!("\\x{b:x}"))),
            }
        }
        Some(out)
    }
}

/// Characters, and what the shell would make something of when it is left bare.
const SYNTAX: [&str; 14] = ["a=~", "b:~/", "{a,b}", "{0..7}", "~", "#a", "=a", "$a", "$(a)", "`a`", "!a", "a'b", "\\40", "[a]"];

fn a_piece() -> impl Strategy<Value = String> {
    let a_char = prop_oneof![
        4 => select("abn07Fx".chars().collect::<Vec<_>>()),
        4 => select(" '\"\\$`&;|<>()*?[]!{},~#=^%@:+-./".chars().collect::<Vec<_>>()),
        1 => select("é日😀\u{a0}\u{3000}".chars().collect::<Vec<_>>()),
    ];
    prop_oneof![3 => a_char.prop_map(String::from), 1 => select(SYNTAX.to_vec()).prop_map(str::to_owned)]
}

/// A file's name as the host sends it, and the part of it that is typed, in pieces. The last
/// piece's quote is still open, or closed.
#[derive(Clone, Debug)]
struct Case {
    candidate: String,
    typed: Vec<(Style, String)>,
    open: bool,
    /// The word starts with `~/`, which the shell expands.
    home: bool,
    /// The cursor stops inside the next character: after the backslash that escapes it, or after
    /// a `$` that is typed as it is.
    half: bool,
}

fn a_case() -> impl Strategy<Value = Case> {
    let text = prop::collection::vec(a_piece(), 1..7).prop_map(|pieces| pieces.concat().chars().collect::<Vec<char>>());
    let pieces = prop::collection::vec((select(STYLES.to_vec()), 0..5usize), 0..4);
    (text, pieces, any::<bool>(), prop::bool::weighted(0.2), prop::bool::weighted(0.15), prop::bool::weighted(0.3), prop::bool::weighted(0.2)).prop_map(|(chars, pieces, open, dir, home, half, any_case)| {
        let mut rest = chars.iter().copied();
        let typed = pieces.into_iter().map(|(style, len)| (style, rest.by_ref().take(len).collect())).collect();
        let name = chars.iter().collect::<String>();
        let candidate = format!("{}{name}{}", if home { "~/" } else { "" }, if dir { "/" } else { "" });
        // Readline can match in any case: the name on disk is then not what was typed.
        let candidate = if any_case { candidate.to_uppercase() } else { candidate };
        Case { candidate, typed, open, home, half }
    })
}

impl Case {
    /// The typed word, and the quote left open at its end.
    fn typed(&self) -> Option<(String, &'static str)> {
        let mut word = String::from(if self.home { "~/" } else { "" });
        let mut left = "";
        for (at, (style, text)) in self.typed.iter().enumerate() {
            let (open, close) = style.ends();
            word.push_str(open);
            word.push_str(&style.body(text)?);
            if at + 1 == self.typed.len() && self.open {
                left = close;
            } else {
                word.push_str(close);
            }
        }
        let done: usize = self.typed.iter().map(|(_, text)| text.chars().count()).sum();
        let next = self.candidate.chars().nth(done + if self.home { 2 } else { 0 });
        match (self.half, next, left) {
            (true, Some('$'), "" | "\"") => word.push('$'),
            // Between words, a backslash can stand before any character.
            (true, Some(_), "") => word.push('\\'),
            _ => {}
        }
        Some((word, left))
    }
}

/// The arguments bash reads in `words`, or what it says when it can't. It has no `PATH`, may not
/// redirect (`-r`), and expands history and file names as an interactive one does, so a character
/// that was left bare shows.
fn bash_reads(words: &str) -> Result<Vec<String>, String> {
    let dir = std::env::temp_dir().join("troupe-words-props");
    std::fs::create_dir_all(&dir).expect("an empty folder");
    let mut bash = Command::new("/bin/bash")
        .args(["--noprofile", "--norc", "-r"])
        .env_clear()
        .env("PATH", "")
        .env("HOME", "/home/me")
        .env("LC_ALL", "C.UTF-8")
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("bash");
    let script = format!("set -o history -o histexpand\nshopt -s failglob\nset -- none\nset -- {words}\nprintf '%s\\0' \"$@\"\n");
    bash.stdin.take().expect("its input").write_all(script.as_bytes()).expect("the script");
    let out = bash.wait_with_output().expect("bash ends");
    if !out.stderr.is_empty() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    Ok(text.split_terminator('\0').map(str::to_owned).collect())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 2048, ..ProptestConfig::default() })]

    #[test]
    fn bash_reads_a_completed_word_as_the_candidate(case in a_case()) {
        let Some((typed, left)) = case.typed() else { return Ok(()) };
        let draft = format!("cat {typed}");
        let cursor = draft.encode_utf16().count();
        let hex: String = case.candidate.bytes().map(|b| format!("{b:02x}")).collect();
        let rows = parse_output(&draft, cursor, &hex);
        prop_assert_eq!(rows.len(), 1);
        prop_assert_eq!((rows[0].from, rows[0].to), (4, cursor), "the whole word is replaced");
        let insert = rows[0].insert.as_ref().unwrap_or(&rows[0].text);
        // A folder keeps the quote open for the rest of the path.
        let close = if case.candidate.ends_with('/') { left } else { "" };
        let read = case.candidate.strip_prefix("~/").filter(|_| case.home).map_or(case.candidate.clone(), |rest| format!("/home/me/{rest}"));
        prop_assert_eq!(bash_reads(&format!("{insert}{close}")), Ok(vec![read]), "typed {}, inserted {}", typed, insert);
    }
}

/// A `~` the user typed after `=` means their home folder, as bash expands it there.
#[test]
fn a_home_folder_typed_after_an_equals_sign_stays_one() {
    for typed in ["if=~/Do", "IF=~/do"] {
        let draft = format!("dd {typed}");
        let rows = parse_output(&draft, draft.len(), "69663d7e2f446f6373");
        assert_eq!(rows[0].text, "if=~/Docs");
        let insert = rows[0].insert.as_ref().unwrap_or(&rows[0].text);
        assert_eq!(bash_reads(insert), Ok(vec!["if=/home/me/Docs".to_owned()]), "{typed}");
    }
}

/// One the user quoted is part of a file's name, also when the word is spelled anew because the
/// name differs in case.
#[test]
fn a_quoted_tilde_after_an_equals_sign_is_part_of_the_name() {
    let draft = "cat A'=~'";
    let rows = parse_output(draft, draft.len(), "613d7e");
    assert_eq!(rows[0].text, "a=~");
    assert_eq!(bash_reads(rows[0].insert.as_ref().expect("a spelling")), Ok(vec!["a=~".to_owned()]));
}
