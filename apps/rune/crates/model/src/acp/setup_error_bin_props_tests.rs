//! Differential property for the binary a damaged npx cache entry could not find
//! (#3012, P1.2t).
//!
//! React's `npxDamagedCacheBin` (`src/renderer/lib/agents/acp-spawn-errors.ts`) reads it with
//! three regexes: `CMD_NOT_RECOGNIZED_PATTERN` (Windows `cmd`), then, after an exit status of
//! 127 or inside the agent's stderr tail, `SH_NOT_FOUND_PATTERN` (POSIX shells). Rune's
//! `npx_damaged_bin` hand-writes the same reading. This property rebuilds React's function from
//! its regexes and runs both on the same messages.

use proptest::prelude::*;
use proptest::sample::select;
use regex_lite::Regex;

use super::npx_damaged_bin;

/// JavaScript's `\s`: ECMAScript WhiteSpace and LineTerminator.
const JS_SPACE: &str = r"\t\n\x0B\x0C\r \x{a0}\x{1680}\x{2000}-\x{200a}\x{2028}\x{2029}\x{202f}\x{205f}\x{3000}\x{feff}";

const STDERR_TAIL_MARKER: &str = "\nagent stderr:\n";

/// `npxDamagedCacheBin`, rebuilt from React's regexes with JavaScript's `\s` spelled out.
/// In `SH_NOT_FOUND_PATTERN` (`/m`), `(?:^|[\s/])` needs `^` only at the start, because
/// every line terminator is in `\s`.
pub(super) fn react_bin(message: &str) -> Option<String> {
    let cmd = Regex::new(&format!(
        r"(?i)'([^'{JS_SPACE}\\/]+)' is not recognized as an internal or external command"
    ))
    .unwrap();
    let sh = Regex::new(&format!(
        r#"(?:^|[{JS_SPACE}/])(?:sh|bash|dash):[{JS_SPACE}]+(?:(?:line[{JS_SPACE}]+)?[0-9]+:[{JS_SPACE}]+)?([^{JS_SPACE}:'"]+):[{JS_SPACE}]*(?:command )?not found\b"#
    ))
    .unwrap();
    let exited = Regex::new(&format!(r"exit status:[{JS_SPACE}]*127\b")).unwrap();

    if let Some(bin) = cmd.captures(message).map(|c| c[1].to_owned())
        && bin != "."
        && bin != ".."
    {
        return Some(bin);
    }
    if exited.is_match(message)
        && let Some(bin) = sh.captures(message).map(|c| c[1].to_owned())
    {
        return Some(bin);
    }
    let at = message.find(STDERR_TAIL_MARKER)?;
    sh.captures(&message[at + STDERR_TAIL_MARKER.len()..])
        .map(|c| c[1].to_owned())
}

const BINS: [&str; 8] = [
    "claude-code-acp",
    "gemini",
    "npx-bin",
    ".",
    "..",
    "a b",
    "x/y",
    "Q",
];
const NO_DOT_BINS: [&str; 6] = ["claude-code-acp", "gemini", "npx-bin", "a b", "x/y", "Q"];

/// Lines an npx failure may carry, valid and near-valid. `windows_dots` allows `.` and `..`
/// as the binary of a Windows line (#3181).
fn line(windows_dots: bool) -> BoxedStrategy<String> {
    let windows_bins: &'static [&'static str] = if windows_dots { &BINS } else { &NO_DOT_BINS };
    prop_oneof![
        (
            select(windows_bins),
            select(
                &[
                    "is not recognized as an internal or external command",
                    "IS NOT RECOGNIZED AS AN INTERNAL OR EXTERNAL COMMAND",
                    "is not recognized",
                ][..]
            ),
        )
            .prop_map(|(b, tail)| format!("'{b}' {tail}")),
        select(
            &[
                "exit status: 127",
                "exit status:127",
                "exit status: 1270",
                "exit status: 12",
                "exit status:  127 ",
                "Exit Status: 127",
            ][..]
        )
        .prop_map(str::to_owned),
        (
            select(
                &[
                    "sh",
                    "/bin/sh",
                    "bash",
                    "dash",
                    "xsh",
                    " sh",
                    "/usr/bin/bash"
                ][..]
            ),
            select(&[" ", "  ", "\t", ""][..]),
            select(&["", "1: ", "line 3: ", "12:", "line: "][..]),
            select(&BINS[..]),
            select(
                &[
                    ": not found",
                    ": command not found",
                    ":not found",
                    ": not foundx",
                    ": not found_",
                    ": not found.",
                    ": Not Found",
                ][..]
            ),
        )
            .prop_map(|(shell, gap, number, b, tail)| format!("{shell}:{gap}{number}{b}{tail}")),
        Just("agent stderr:".to_owned()),
        select(&["npm error code 127", "spawn failed", "agent exited"][..]).prop_map(str::to_owned),
    ]
    .boxed()
}

/// Up to 7 lines, each followed by a separator: a newline, a space, CRLF or the stderr-tail
/// marker, so real lines sit before and after decoys.
fn message(windows_dots: bool) -> impl Strategy<Value = String> {
    proptest::collection::vec(
        (
            line(windows_dots),
            select(&["\n", " ", "\n\n", "\r\n", STDERR_TAIL_MARKER][..]),
        ),
        0..7,
    )
    .prop_map(|parts| {
        parts
            .into_iter()
            .map(|(l, sep)| format!("{l}{sep}"))
            .collect()
    })
}

proptest! {
    /// Rune reads the same missing binary as React's `npxDamagedCacheBin`, or none when
    /// React reads none, on any mix of Windows and POSIX not-found lines, exit statuses and
    /// stderr tails, valid or near-valid, in any order.
    #[test]
    fn rune_and_react_read_the_same_missing_binary(message in message(false)) {
        prop_assert_eq!(npx_damaged_bin(&message), react_bin(&message), "{:?}", message);
    }

    /// The same with `.` or `..` on a Windows line. React stops at the first Windows match
    /// and drops it; Rune skips it and reads a later one (#3181).
    #[test]
    #[ignore = "#3181: Rune skips a '.' Windows match and reads a later one"]
    fn rune_and_react_read_the_same_missing_binary_after_a_dot(message in message(true)) {
        prop_assert_eq!(npx_damaged_bin(&message), react_bin(&message), "{:?}", message);
    }

    /// When two shells report a missing binary, the earliest line wins, whichever shell
    /// wrote it, as React's regex does. `bash:` and `dash:` end in `sh:`, so an order by
    /// shell name instead of by position would read the wrong line.
    #[test]
    fn the_earliest_shell_line_names_the_binary(
        first in select(&["sh", "bash", "dash", "/bin/sh", "/usr/bin/bash"][..]),
        second in select(&["sh", "bash", "dash", "/bin/sh"][..]),
        context in select(&["exit status: 127\n", "spawn failed\nagent stderr:\n"][..]),
    ) {
        let message = format!("{context}{first}: one-bin: not found\n{second}: 1: two-bin: not found\n");
        prop_assert_eq!(npx_damaged_bin(&message), react_bin(&message), "{:?}", message);
        prop_assert_eq!(npx_damaged_bin(&message), Some("one-bin".to_owned()));
    }
}
