//! Property tests for the secret mask on agent stderr and live `agent_error` data, from
//! 3abe378fe (#1351) (#3012, P1.4k).
//!
//! `redact_line` masks what an agent prints before it leaves the host: in a stderr tail, in
//! a diagnostics bundle, and in the message and data of a live `agent_error`. Each secret
//! here is unique (`Q` and 15 to 30 letters and digits), so a test can tell whether any of it
//! survived.

use proptest::prelude::*;
use proptest::sample::select;

use super::redact_line;

const MASK: &str = "[redacted]";

/// Words with no secret in them and no key, token, cookie or credential name.
fn words() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        select(
            &[
                "agent", "exited", "with", "code", "1", "at", "line", "42", "(see", "log)", "->",
                "ok,", "done.",
            ][..],
        ),
        0..5,
    )
    .prop_map(|w| w.join(" "))
}

fn secret() -> impl Strategy<Value = String> {
    "[A-Za-z0-9]{15,30}".prop_map(|s| format!("Q{s}"))
}

/// A line that carries `secret` in one of the shapes the mask covers.
fn carrying(secret: String) -> impl Strategy<Value = String> {
    let named = (
        select(
            &[
                "api_key",
                "API-KEY",
                "apiKey",
                "token",
                "x_auth_token",
                "secret",
                "client_secret",
                "password",
                "passwd",
                "Authorization",
                "credential",
                "max_tokens",
            ][..],
        ),
        select(&["=", ": ", " = ", ":"][..]),
        select(&["", "\"", "'"][..]),
        any::<bool>(),
    );
    let s = secret.clone();
    prop_oneof![
        named.prop_map(move |(name, sep, quote, json)| {
            if json {
                format!("{{\"{name}\": \"{s}\"}}")
            } else {
                format!("{name}{sep}{quote}{s}{quote}")
            }
        }),
        {
            let s = secret.clone();
            select(&["Bearer", "bearer", "Basic"][..])
                .prop_map(move |scheme| format!("{scheme} {s}"))
        },
        {
            let s = secret.clone();
            select(&["https", "postgres", "git+ssh"][..])
                .prop_map(move |scheme| format!("{scheme}://me:{s}@example.com/x"))
        },
        {
            let s = secret.clone();
            select(&["Cookie: a=", "set-cookie: sid=", "cookie=x; y="][..])
                .prop_map(move |head| format!("{head}{s}; Path=/"))
        },
        {
            let s = secret.clone();
            select(&["--password", "--api-key", "-token", "--client-secret"][..])
                .prop_map(move |flag| format!("{flag} {s}"))
        },
        {
            let s = secret.clone();
            select(&["-u ", "--user ", "--user="][..])
                .prop_map(move |flag| format!("curl {flag}me:{s}"))
        },
        {
            // Token shapes need a long body (a `ghp_` token has 36 characters after it).
            let s = format!("{secret}{secret}");
            select(&["sk-", "ghp_", "github_pat_", "xoxb-", "sk_live_"][..])
                .prop_map(move |prefix| format!("{prefix}{s}"))
        },
    ]
}

proptest! {
    /// From 3abe378fe (#1351): a secret an agent prints never leaves the host, whatever shape
    /// carries it and whatever text is around it. The mask marks where it was.
    #[test]
    fn no_secret_survives_the_mask(
        (before, line, after, secret) in (words(), secret(), words())
            .prop_flat_map(|(before, secret, after)| (Just(before), carrying(secret.clone()), Just(after), Just(secret))),
    ) {
        let text = format!("{before} {line} {after}");
        let out = redact_line(&text);
        prop_assert!(!out.contains(&secret), "{:?} -> {:?}", text, out);
        prop_assert!(out.contains(MASK), "{:?} -> {:?}", text, out);
    }

    /// From 3abe378fe (#1351): a count of tokens is not a token. `max_tokens=4096` and its
    /// other spellings pass through unchanged.
    #[test]
    fn a_token_count_is_not_masked(
        before in words(),
        name in select(&["max_tokens", "maxTokens", "MAX_OUTPUT_TOKENS", "input_tokens", "tokens"][..]),
        sep in select(&["=", ": ", " = ", ":"][..]),
        quote in select(&["", "\"", "'"][..]),
        count in 0u32..2_000_000,
        after in words(),
    ) {
        let text = format!("{before} {quote}{name}{quote}{sep}{count} {after}");
        prop_assert_eq!(redact_line(&text), text);
    }

    /// Text with no secret in it is unchanged, and masking again reveals nothing: no secret
    /// comes back and the mask stays.
    #[test]
    fn plain_text_is_unchanged_and_masking_again_reveals_nothing(
        plain in words(),
        (mixed, secret) in (words(), secret(), words())
            .prop_flat_map(|(before, secret, after)| (Just(before), carrying(secret.clone()), Just(after), Just(secret)))
            .prop_map(|(before, line, after, secret)| (format!("{before} {line} {after}"), secret)),
    ) {
        prop_assert_eq!(redact_line(&plain), plain.clone());
        let twice = redact_line(&redact_line(&mixed));
        prop_assert!(!twice.contains(&secret) && twice.contains(MASK), "{:?} -> {:?}", mixed, twice);
    }

    /// Masking twice changes nothing more. It does today: a second pass over
    /// `{"api_key": [redacted]}` takes `[redacted]}` as an unquoted value and drops the `}`.
    #[test]
    #[ignore = "#3116: masking masked JSON eats the closing brace"]
    fn masking_twice_changes_nothing(
        mixed in (words(), secret(), words())
            .prop_flat_map(|(before, secret, after)| (Just(before), carrying(secret), Just(after)))
            .prop_map(|(before, line, after)| format!("{before} {line} {after}")),
    ) {
        let once = redact_line(&mixed);
        prop_assert_eq!(redact_line(&once), once);
    }
}
