//! Property tests for what a live agent error sends to clients, from 3abe378fe (#1351)
//! (#3012, P1.2y).
//!
//! `client_message` masks secrets in the RPC error's own message and keeps at most 1,000
//! characters; `client_error_data` drops secret-named keys, masks secret text, and sends data
//! whose JSON runs over 4,000 characters as the first 4,000 characters of that JSON plus `…`.
//! Lengths count characters, not bytes, so the text mixes one-, two- and three-byte
//! characters.

use proptest::prelude::*;
use proptest::sample::select;
use serde_json::{json, Value};

use super::{client_error_data, AcpErrorDetail};

/// The message cap, in characters.
const MESSAGE_CAP: usize = 1_000;
/// The data cap, in characters of JSON.
const DATA_CAP: usize = 4_000;

/// Text of `len` characters that nothing masks: `a`, `é`, `日`, spaces and dots.
fn plain(len: std::ops::Range<usize>) -> impl Strategy<Value = String> {
    proptest::collection::vec(select(&['a', 'é', '日', ' ', '.'][..]), len)
        .prop_map(|chars| chars.into_iter().collect())
}

/// A unique secret: `Q` and 15 to 30 digits and capitals. It leaves out lower case and the
/// capitals of `[REDACTED]`, `Authorization` and the other text around a secret. What is sent
/// besides a secret never holds two of these characters in a row (the only digits are single
/// ones), so [`LEAK_WINDOW`] of them in a row appear only if the secret leaked.
fn secret() -> impl Strategy<Value = String> {
    "[0-9BFGHJKLMNPQSUVWXYZ]{15,30}".prop_map(|s| format!("Q{s}"))
}

/// `secret` in a shape the mask covers.
fn carrying(secret: String) -> impl Strategy<Value = String> {
    select(
        &[
            "api_key={}",
            "token: {}",
            "Authorization: Bearer {}",
            "https://me:{}@example.com/x",
            "\"password\": \"{}\"",
        ][..],
    )
    .prop_map(move |shape| shape.replace("{}", &secret))
}

/// The shortest run of a secret's characters that counts as a leak.
const LEAK_WINDOW: usize = 4;

/// Whether `sent` holds any [`LEAK_WINDOW`] characters of `secret` in a row: a leak cut by the
/// cap keeps its start, and a mask that misses part of a value leaves its end or its middle.
fn leaks(sent: &str, secret: &str) -> bool {
    (0..=secret.len() - LEAK_WINDOW).any(|at| sent.contains(&secret[at..at + LEAK_WINDOW]))
}

fn first(text: &str, n: usize) -> String {
    text.chars().take(n).collect()
}

proptest! {
    /// A message with nothing to mask leaves as its first 1,000 characters.
    #[test]
    fn a_plain_message_leaves_as_its_first_thousand_characters(message in plain(0..1_400)) {
        let sent = AcpErrorDetail::from(message.clone()).client_message();
        prop_assert_eq!(sent, first(&message, MESSAGE_CAP));
    }

    /// Only the RPC error's own message leaves, not the text the host appended after it.
    #[test]
    fn only_the_rpc_message_leaves(rpc in plain(0..1_400), tail in plain(1..200)) {
        let message = format!("{rpc}\nagent stderr: {tail}");
        let len = u32::try_from(rpc.len()).expect("short");
        let detail = AcpErrorDetail { rpc_message_len: Some(len), ..AcpErrorDetail::from(message) };
        prop_assert_eq!(detail.client_message(), first(&rpc, MESSAGE_CAP));
    }

    /// No part of a secret leaves in the message, wherever it sits, and the message stays
    /// within 1,000 characters.
    #[test]
    fn no_secret_leaves_in_the_message(
        before in plain(0..1_200),
        (secret, line) in secret().prop_flat_map(|s| (Just(s.clone()), carrying(s))),
        after in plain(0..200),
    ) {
        let sent = AcpErrorDetail::from(format!("{before} {line} {after}")).client_message();
        prop_assert!(sent.chars().count() <= MESSAGE_CAP);
        prop_assert!(!leaks(&sent, &secret), "{:?} in {:?}", secret, sent);
    }

    /// Data with nothing to mask leaves as it is while its JSON is within 4,000 characters,
    /// and as the first 4,000 characters of its JSON plus `…` once it's over.
    #[test]
    fn data_is_sent_whole_or_as_its_first_four_thousand_characters(
        detail in plain(3_900..4_100),
        extra in proptest::option::of(plain(0..40)),
        count in 0..3i64,
    ) {
        let mut data = json!({ "detail": detail, "count": count });
        if let Some(extra) = extra {
            data["hints"] = json!([extra]);
        }
        let text = data.to_string();
        let expected = if text.chars().count() <= DATA_CAP {
            data.clone()
        } else {
            Value::String(format!("{}…", first(&text, DATA_CAP)))
        };
        prop_assert_eq!(client_error_data(&data), expected);
    }

    /// No part of a secret leaves in the data, under a secret-named key or in secret-looking
    /// text after a space, at any size, including a secret that sits on the 4,000-character
    /// cut.
    #[test]
    fn no_secret_leaves_in_the_data(
        pad in plain(0..4_100),
        (secret, line) in secret().prop_flat_map(|s| (Just(s.clone()), carrying(s))),
        key in select(&["apiKey", "x_token", "Authorization", "client_secret", "cookie", "env"][..]),
        keyed in any::<bool>(),
    ) {
        let data = if keyed {
            let mut data = json!({ "detail": pad });
            data[key] = json!(secret.clone());
            data
        } else {
            json!({ "detail": format!("{pad} {line}") })
        };
        let sent = client_error_data(&data);
        // A secret-named key is dropped, not kept with a masked value.
        if let (true, Some(object)) = (keyed, sent.as_object()) {
            prop_assert!(!object.contains_key(key), "{} kept in {:?}", key, object.keys().collect::<Vec<_>>());
        }
        let sent = sent.to_string();
        prop_assert!(!leaks(&sent, &secret), "{:?} in {:?}", secret, sent);
    }

    /// Data over the cap with a secret inside the first 4,000 characters: what is cut is
    /// what was masked. The property above rarely makes data both over the cap and carrying a
    /// secret before the cut.
    #[test]
    fn no_secret_leaves_in_data_over_the_cap(
        head in plain(0..3_900),
        (secret, line) in secret().prop_flat_map(|s| (Just(s.clone()), carrying(s))),
        tail in plain(4_100..4_200),
    ) {
        let sent = client_error_data(&json!({ "detail": format!("{head} {line} {tail}") }));
        prop_assert!(sent.is_string(), "over the cap");
        prop_assert!(!leaks(&sent.to_string(), &secret), "{:?} in {:?}", secret, sent);
    }

    /// A secret right after a letter of a script without spaces, a digit, `_` or an escaped line
    /// break is masked like one after a space (#3209). After a digit or `_`, `-token` is the end of
    /// a word, not a flag.
    #[test]
    fn no_secret_leaves_in_the_data_after_a_letter(
        pad in plain(0..200),
        letter in select(&["é", "日", "1", "_", "\\n"][..]),
        (secret, line) in secret().prop_flat_map(|s| (Just(s.clone()), carrying(s))),
    ) {
        prop_assume!(!(line.starts_with('-') && matches!(letter, "1" | "_")));
        let sent = client_error_data(&json!({ "detail": format!("{pad}{letter}{line}") })).to_string();
        prop_assert!(!leaks(&sent, &secret), "{:?} in {:?}", secret, sent);
    }
}
