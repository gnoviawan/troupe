//! Differential property for the path a resolver failure names (#3012, P1.2u).
//!
//! React reads it as `RESOLVER_FAILURE_PATTERN.exec(message)?.[1]?.trim().replace(/^"|"$/g, '')`
//! in `formatAcpSpawnError` (`src/renderer/lib/agents/acp-spawn-errors.ts`); Rune's
//! `resolver_named_path` hand-writes it. When the named file isn't the spawned command,
//! both clients keep the resolver's own wording instead of blaming the command.

use proptest::prelude::*;
use proptest::sample::select;
use regex_lite::Regex;

use super::resolver_named_path;

/// JavaScript's `\s`: ECMAScript WhiteSpace and LineTerminator.
const JS_SPACE: [char; 25] = [
    '\t', '\n', '\u{b}', '\u{c}', '\r', ' ', '\u{a0}', '\u{1680}', '\u{2000}', '\u{2001}',
    '\u{2002}', '\u{2003}', '\u{2004}', '\u{2005}', '\u{2006}', '\u{2007}', '\u{2008}', '\u{2009}',
    '\u{200a}', '\u{2028}', '\u{2029}', '\u{202f}', '\u{205f}', '\u{3000}', '\u{feff}',
];

/// React's reading. `/program not found(?: or not executable| on PATH)?: (.+)$/i` has no `m`
/// flag, so `.` is any character but a line terminator and `$` is the end of the message.
/// An empty result reads as no path.
fn react_named_path(message: &str) -> Option<String> {
    let re = Regex::new(
        r"(?i)program not found(?: or not executable| on PATH)?: ([^\n\r\x{2028}\x{2029}]+)$",
    )
    .unwrap();
    let raw = re.captures(message)?.get(1)?.as_str();
    let trimmed = raw.trim_matches(|c| JS_SPACE.contains(&c));
    let unquoted = trimmed.strip_prefix('"').unwrap_or(trimmed);
    let unquoted = unquoted.strip_suffix('"').unwrap_or(unquoted);
    (!unquoted.is_empty()).then(|| unquoted.to_owned())
}

/// Rune's reading, with an empty path read as none (as `formatAcpSpawnError` treats it).
fn rune_named_path(message: &str) -> Option<String> {
    resolver_named_path(message).filter(|p| !p.is_empty())
}

fn message(multiline: bool, quotes: bool) -> impl Strategy<Value = String> {
    let paths: &'static [&'static str] = if quotes {
        &[
            "/usr/bin/claude",
            "\"/q/claude\"",
            "\"\"/q/claude\"\"",
            "\"x",
        ]
    } else {
        &[
            "/usr/bin/claude",
            "C:\\npm\\claude.cmd",
            "\"/q/claude\"",
            "  spaced  ",
            "node",
            " ",
        ]
    };
    let tails: &'static [&'static str] = if multiline {
        &["", " ", "\nagent stderr:\nfoo", "\r\nnext", "\u{2028}x"]
    } else {
        &["", " ", "\t"]
    };
    (
        select(&["", "spawn failed: ", "agent initialize failed: ", "x "][..]),
        select(
            &[
                "program not found",
                "Program Not Found",
                "PROGRAM NOT FOUND",
            ][..],
        ),
        select(
            &[
                "",
                " or not executable",
                " on PATH",
                " on path",
                " ON PATH",
                " or",
            ][..],
        ),
        select(&[": ", ":", ":  "][..]),
        select(paths),
        select(tails),
    )
        .prop_map(|(prefix, head, suffix, sep, path, tail)| {
            format!("{prefix}{head}{suffix}{sep}{path}{tail}")
        })
}

proptest! {
    /// Rune names the same file as React for a one-line resolver failure, whatever the
    /// wording's case, its `or not executable` / `on PATH` part, the separator, the spacing,
    /// one pair of quotes, or a Windows path.
    #[test]
    fn rune_and_react_name_the_same_path_on_one_line(message in message(false, false)) {
        prop_assert_eq!(rune_named_path(&message), react_named_path(&message), "{:?}", message);
    }

    /// A resolver failure followed by more lines, such as the agent's stderr tail. React's `.+$`
    /// can't cross a line break, so it names no path; Rune names the last line (#3188).
    #[test]
    #[ignore = "#3188: Rune reads the last line after the resolver failure"]
    fn rune_and_react_name_the_same_path_before_more_lines(message in message(true, false)) {
        prop_assert_eq!(rune_named_path(&message), react_named_path(&message), "{:?}", message);
    }

    /// A path wrapped in more than one pair of quotes: React strips one pair, Rune all (#3188).
    #[test]
    #[ignore = "#3188: Rune strips every quote, React one pair"]
    fn rune_and_react_unquote_the_path_alike(message in message(false, true)) {
        prop_assert_eq!(rune_named_path(&message), react_named_path(&message), "{:?}", message);
    }
}
