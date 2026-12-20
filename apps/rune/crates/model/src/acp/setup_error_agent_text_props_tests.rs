//! Differential property for the user-facing text of an agent error (#3012, P1.2u).
//!
//! React's `formatAcpAgentError` (`src/renderer/lib/agents/acp-spawn-errors.ts`) rewrites a
//! rate limit and a mid-turn stream drop into short copy and passes anything else through.
//! Rune's `agent_error_text` hand-writes the same two checks. This property rebuilds React's
//! function from `RATE_LIMIT_PATTERN` and `STREAM_INTERRUPT_PATTERN` and runs both on the same
//! messages.

use proptest::prelude::*;
use proptest::sample::select;
use regex_lite::Regex;

use super::{RATE_LIMIT_MESSAGE, STREAM_INTERRUPT_MESSAGE, agent_error_text};

/// JavaScript's `\s`: ECMAScript WhiteSpace and LineTerminator.
const JS_SPACE: &str = r"\t\n\x0B\x0C\r \x{a0}\x{1680}\x{2000}-\x{200a}\x{2028}\x{2029}\x{202f}\x{205f}\x{3000}\x{feff}";

/// `formatAcpAgentError`, rebuilt from React's regexes. JavaScript's `\s` is spelled out,
/// `\b` is ASCII (no `u` flag), and `.` is any character but a line terminator.
fn react_text(message: &str) -> String {
    let rate = Regex::new(&format!(
        r"(?i)ENHANCE_YOUR_CALM|enhance[{JS_SPACE}_-]?your[{JS_SPACE}_-]?calm|rate[{JS_SPACE}_-]?limit|too many requests|\b429\b"
    ))
    .unwrap();
    let stream = Regex::new(
        r"(?i)RetriableError|NGHTTP2_|destroyed|stream (?:closed|ended|destroyed|error)|broken pipe|e?pipe\b|econnreset|econnrefused|disconnected|connection (?:closed|lost|reset|refused|aborted)|connection[^\n\r\x{2028}\x{2029}]*timed out|agent thread (?:is no longer running|dropped)",
    )
    .unwrap();
    if rate.is_match(message) {
        RATE_LIMIT_MESSAGE.to_owned()
    } else if stream.is_match(message) {
        STREAM_INTERRUPT_MESSAGE.to_owned()
    } else {
        message.to_owned()
    }
}

/// Pieces of agent error text: each alternative of both patterns and its near-misses.
fn piece() -> impl Strategy<Value = &'static str> {
    select(
        &[
            // rate limit
            "rate limit",
            "rate-limit",
            "Rate_Limit",
            "ratelimit",
            "rate  limit",
            "rate\tlimit",
            "rate.limit",
            "too many requests",
            "too  many requests",
            "429",
            "HTTP 429:",
            "4290",
            "x429",
            "429_",
            "(429)",
            "enhance your calm",
            "ENHANCE_YOUR_CALM",
            "enhance-your_calm",
            "enhanceyourcalm",
            "enhance your  calm",
            // stream drops
            "RetriableError",
            "retriableerror",
            "NGHTTP2_PROTOCOL",
            "nghttp2",
            "destroyed",
            "Destroyed",
            "stream closed",
            "stream  closed",
            "Stream Ended",
            "stream destroyed",
            "stream error",
            "streamclosed",
            "broken pipe",
            "EPIPE",
            "pipe",
            "pipes",
            "pipe_",
            "xpipe",
            "pipe:",
            "econnreset",
            "ECONNREFUSED",
            "disconnected",
            "connection closed",
            "connection lost",
            "connection reset",
            "connection refused",
            "connection aborted",
            "connection  closed",
            "connection timed out",
            "connection to host timed out",
            "agent thread dropped",
            "agent thread is no longer running",
            "agent thread died",
            "transport",
            // decoys and separators
            "ok",
            "error:",
            " ",
            "\n",
            "\r\n",
            "\t",
            ".",
            "timed out",
            "connection",
        ][..],
    )
}

fn message() -> impl Strategy<Value = String> {
    proptest::collection::vec(piece(), 0..6).prop_map(|pieces| pieces.concat())
}

proptest! {
    /// Rune shows the same text as React's `formatAcpAgentError` for any mix of rate-limit
    /// and stream-drop wording, near-misses and decoys: the rate-limit copy, the
    /// stream-interrupt copy, or the message unchanged.
    #[test]
    fn rune_and_react_show_the_same_agent_error_text(message in message()) {
        prop_assert_eq!(agent_error_text(&message), react_text(&message), "{:?}", message);
    }

    /// `connection.*timed out` holds within one line only: JavaScript's `.` stops at a line
    /// terminator. The general property rarely puts the two words around a line break with
    /// nothing else to match.
    #[test]
    fn a_connection_timeout_counts_only_on_one_line(
        before in select(&["", "agent: ", "error\n"][..]),
        between in select(&["", " ", " to host ", "\n", "\r", "\r\n", "\u{2028}", "\u{2029}", " \n "][..]),
        after in select(&["", " after 30s", "\nretrying"][..]),
    ) {
        let message = format!("{before}connection{between}timed out{after}");
        prop_assert_eq!(agent_error_text(&message), react_text(&message), "{:?}", message);
    }
}
