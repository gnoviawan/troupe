//! Differential property for the category of a setup error's wording (#3012, P1.2v).
//!
//! When the host sends no code, React's `classifySetupError`
//! (`src/renderer/lib/agents/acp-spawn-errors.ts`) reads the category from the wording, in
//! order: a missing command or a damaged npx cache is `spawn`, then `TRANSPORT_PATTERN`,
//! `AUTH_PATTERN`, `TIMEOUT_PATTERN`, else `unknown`. Rune's `setup_category` hand-writes the
//! same order. The category decides what happens next: a transport error evicts the process,
//! an auth error asks to sign in. This property rebuilds React's order from its regexes and
//! runs both on the same plain messages.

use proptest::prelude::*;
use proptest::sample::select;
use regex_lite::Regex;

use super::bin_props_tests::react_bin;
use super::host_error::HostError;
use super::props_tests::react_pattern;
use super::{SetupCategory, setup_category};

/// JavaScript's `\s`: ECMAScript WhiteSpace and LineTerminator.
const JS_SPACE: &str = r"\t\n\x0B\x0C\r \x{a0}\x{1680}\x{2000}-\x{200a}\x{2028}\x{2029}\x{202f}\x{205f}\x{3000}\x{feff}";
/// `.` without the `s` flag: any character but a JavaScript line terminator.
const DOT: &str = r"[^\n\r\x{2028}\x{2029}]";

/// React's `isNpxCommand`: the last `/` or `\` segment, lowercased, is `npx`, `npx.cmd` or
/// `npx.exe`.
fn react_is_npx(command: Option<&str>) -> bool {
    command.is_some_and(|c| {
        let base = c
            .trim()
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or("")
            .to_lowercase();
        matches!(base.as_str(), "npx" | "npx.cmd" | "npx.exe")
    })
}

/// The wording part of `classifySetupError`, rebuilt from React's regexes.
fn react_category(message: &str, command: Option<&str>) -> &'static str {
    let enoent = Regex::new(&format!(
        r"(?i)enoent|no such file|program not found|command not found|spawn{DOT}*fail|failed to spawn"
    ))
    .unwrap();
    let missing_dep = Regex::new(
        r"(?i)missing optional dependency|cannot find module|err_module_not_found|module_not_found",
    )
    .unwrap();
    let transport = Regex::new(&format!(
        r"(?i)destroyed|broken pipe|e?pipe\b|econnreset|econnrefused|disconnected|connection (?:closed|lost|reset|refused|aborted)|connection{DOT}*timed out|stream (?:closed|ended|destroyed|error)|transport|agent thread (?:is no longer running|dropped)"
    ))
    .unwrap();
    let auth = Regex::new(&format!(
        r"(?i)auth|login|sign[{JS_SPACE}-]?in|credential|unauthori[sz]|api[{JS_SPACE}-]?key|not logged in|logged out|\b401\b|\b403\b|forbidden"
    ))
    .unwrap();
    let timeout = Regex::new(r"(?i)timed out|timeout").unwrap();

    let npx_damage = react_is_npx(command)
        && (react_bin(message).is_some()
            || react_pattern().is_match(message)
            || missing_dep.is_match(message));
    if enoent.is_match(message) || npx_damage {
        "spawn"
    } else if transport.is_match(message) {
        "transport"
    } else if auth.is_match(message) {
        "auth"
    } else if timeout.is_match(message) {
        "timeout"
    } else {
        "unknown"
    }
}

fn rune_category(message: &str, command: Option<&str>) -> &'static str {
    match setup_category(&HostError::new(message.to_owned(), None), command) {
        SetupCategory::Spawn => "spawn",
        SetupCategory::Transport => "transport",
        SetupCategory::Auth => "auth",
        SetupCategory::Timeout => "timeout",
        SetupCategory::Other => "unknown",
        SetupCategory::MultiAuth => "multi-auth",
        SetupCategory::Provider => "provider",
    }
}

/// Pieces of setup error wording: each alternative of the four patterns, the npx-damage
/// signals, their near-misses, decoys and separators. No piece starts a message with a host
/// tag or code, so React's code branches don't apply.
fn piece() -> impl Strategy<Value = &'static str> {
    select(
        &[
            // spawn
            "enoent",
            "No such file",
            "program not found",
            "command not found",
            "spawn claude failed",
            "Failed to spawn",
            "spawn",
            "fail",
            // npx damage
            "'claude' is not recognized as an internal or external command",
            "exit status: 127",
            "sh: 1: claude: not found",
            "agent stderr:",
            "missing optional dependency",
            "Cannot find module",
            "npm error path /x/_npx/1a/package.json",
            // transport
            "destroyed",
            "broken pipe",
            "EPIPE",
            "pipes",
            "econnreset",
            "disconnected",
            "connection closed",
            "connection timed out",
            "stream ended",
            "transport",
            "agent thread dropped",
            // auth
            "auth",
            "Login",
            "sign in",
            "sign-in",
            "signin",
            "sign  in",
            "credential",
            "unauthorised",
            "Unauthorized",
            "api key",
            "api-key",
            "apikey",
            "api  key",
            "not logged in",
            "logged out",
            "401",
            "4010",
            "x401",
            "HTTP 403:",
            "forbidden",
            // timeout
            "timed out",
            "Timeout",
            "time out",
            // decoys and separators
            "agent",
            "error:",
            "ok",
            " ",
            "\n",
            "\r\n",
            ".",
            "connection",
        ][..],
    )
}

fn message() -> impl Strategy<Value = String> {
    (
        select(&["setup: ", "agent: ", ""][..]),
        proptest::collection::vec(piece(), 0..5),
    )
        .prop_map(|(head, pieces)| format!("{head}{}", pieces.concat()))
}

fn command() -> impl Strategy<Value = Option<&'static str>> {
    proptest::option::of(select(
        &[
            "npx",
            "NPX.cmd",
            "/usr/bin/npx",
            "C:\\npm\\npx.exe",
            "claude",
            "uvx",
            " npx ",
        ][..],
    ))
}

/// Wording that matches none of the four patterns.
fn decoys() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        select(
            &[
                "agent",
                "error:",
                "ok",
                " ",
                "\n",
                ".",
                "connection",
                "spawn",
                "fail",
            ][..],
        ),
        0..3,
    )
    .prop_map(|pieces| pieces.concat())
}

proptest! {
    /// Rune puts a plain setup error in the same category as React's `classifySetupError`
    /// (spawn, transport, auth, timeout or unknown), in React's order, for any mix of the
    /// four patterns' wording, npx-damage signals, near-misses and commands.
    #[test]
    fn rune_and_react_put_a_setup_error_in_the_same_category(message in message(), command in command()) {
        prop_assert_eq!(rune_category(&message, command), react_category(&message, command), "{:?} with {:?}", message, command);
    }

    /// A command that ends in a path separator: React's `isNpxCommand` reads the empty last
    /// segment and Rune's `base_name` the last non-empty one, so only Rune sees npx (#3191).
    #[test]
    #[ignore = "#3191: Rune treats a command ending in '/' as npx"]
    fn rune_and_react_put_a_setup_error_in_the_same_category_for_a_trailing_separator(
        message in message(),
        command in select(&["/usr/bin/npx/", "npx\\", "C:\\npm\\npx.cmd\\"][..]),
    ) {
        prop_assert_eq!(rune_category(&message, Some(command)), react_category(&message, Some(command)), "{:?} with {:?}", message, command);
    }

    /// One signal among decoys, so no stronger signal masks it: each alternative of the four
    /// patterns is checked on its own.
    #[test]
    fn rune_and_react_agree_on_one_signal_among_decoys(
        before in decoys(),
        signal in piece(),
        after in decoys(),
        command in command(),
    ) {
        let message = format!("{before} {signal} {after}");
        prop_assert_eq!(rune_category(&message, command), react_category(&message, command), "{:?} with {:?}", message, command);
    }
}
