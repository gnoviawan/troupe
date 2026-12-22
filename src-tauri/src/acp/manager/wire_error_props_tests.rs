//! Property test for the error string a prompt, load or resume reply carries (#3012, P1.3aa),
//! from 275fc4de3 (#1827): `acp_err_wire_string` used to stringify an agent error with its
//! `Display`, which appends the raw JSON-RPC `data`, so whatever an agent put there reached
//! clients. It now carries the error's own message, redacted and capped, behind the tag its
//! code or provider classification earns.
//!
//! Errors are generated with codes that earn each tag (auth required, resource not found,
//! internal and other codes), messages that are empty, short or longer than the cap, sometimes
//! with provider wording or a bearer token in them, and `data` that holds a sentinel string
//! (and sometimes an `errorKind` or HTTP status that drives classification). Messages are
//! drawn from characters no redaction pattern matches, so the oracle can name the exact
//! client message: the error's own message (its code when empty), with a bearer token masked
//! as `[redacted]`, cut to 1000 characters.

use agent_client_protocol::Error;
use proptest::prelude::*;
use serde_json::{json, Value};

use super::reopen::{acp_err_wire_string, ACP_AUTH_REQUIRED_PREFIX, ACP_RESOURCE_NOT_FOUND_PREFIX};
use crate::acp::events::AcpErrorDetail;
use crate::acp::provider_errors::classify_provider_error;

/// In every generated `data`, never in a message.
const DATA_SENTINEL: &str = "zqxdatasentinel";
/// The value of the bearer token a message may carry; redaction must mask it.
const TOKEN_VALUE: &str = "Zq9tokenvalue77";
const MAX_CHARS: usize = 1000;

fn code() -> impl Strategy<Value = i32> {
    prop_oneof![
        Just(-32000),
        Just(-32002),
        Just(-32603),
        Just(-32602),
        Just(-32601),
        any::<i32>(),
    ]
}

/// Text no redaction pattern matches: no `:`, `=`, `-`, `_`, `.`, `/` or `@`, only two capitals,
/// and no `b` or `B`, so it never spells `basic` or `bearer` in front of a token. `é` and `日`
/// take two and three bytes, so a cap by bytes and a cap by characters differ.
fn plain(max: usize) -> impl Strategy<Value = String> {
    proptest::string::string_regex(&format!("[ac-z0-9 ,!?ACé日]{{0,{max}}}")).expect("pattern")
}

fn message() -> impl Strategy<Value = String> {
    let fragment = prop_oneof![
        Just(""),
        Just(" rate limit "),
        Just(" session limit "),
        Just(" API Error: 429 "),
        Just(" status 400 "),
        Just(" too many requests "),
    ];
    prop_oneof![
        1 => Just(String::new()),
        6 => (plain(80), fragment, plain(80)).prop_map(|(a, f, b)| format!("{a}{f}{b}")),
        2 => plain(1300),
    ]
}

fn data() -> impl Strategy<Value = Option<Value>> {
    let extra = prop_oneof![
        Just(json!({})),
        Just(json!({ "errorKind": "rate_limit" })),
        Just(json!({ "errorKind": "invalid_request" })),
        Just(json!({ "status": 429 })),
        Just(json!({ "error": { "statusCode": "400" } })),
        Just(json!({ "status": 401 })),
    ];
    let placed = prop_oneof![
        Just(json!(DATA_SENTINEL)),
        Just(json!({ "detail": DATA_SENTINEL })),
        Just(json!({ "error": { "message": format!("upstream said {DATA_SENTINEL}") } })),
        Just(json!([1, { "uri": format!("file:///{DATA_SENTINEL}") }])),
    ];
    proptest::option::weighted(
        0.9,
        (extra, placed).prop_map(|(extra, placed)| match (extra, &placed) {
            (Value::Object(mut map), Value::Object(_) | Value::Array(_)) => {
                map.insert("payload".into(), placed);
                Value::Object(map)
            }
            (_, _) => placed,
        }),
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn a_reply_carries_the_own_message_behind_its_tag_and_never_the_data(
        code in code(),
        message in message(),
        token in any::<bool>(),
        data in data(),
    ) {
        // The bearer pattern masks the token and keeps the rest of the message.
        let (message, redacted) = if token {
            (format!("{message} Bearer {TOKEN_VALUE} rest"), format!("{message} Bearer [redacted] rest"))
        } else {
            (message.clone(), message)
        };
        let mut error = Error::new(code, message.clone());
        if let Some(data) = data.clone() {
            error = error.data(data);
        }
        let detail = AcpErrorDetail::from(&error);
        let wire = acp_err_wire_string(error);

        prop_assert!(!wire.contains(DATA_SENTINEL), "the data leaked: {wire:?}");
        prop_assert!(!wire.contains(TOKEN_VALUE), "the token leaked: {wire:?}");

        let tag = match code {
            -32000 => Some(ACP_AUTH_REQUIRED_PREFIX),
            -32002 => Some(ACP_RESOURCE_NOT_FOUND_PREFIX),
            _ => classify_provider_error(&detail).map(|kind| kind.prefix()),
        };
        let client = match tag {
            Some(tag) => wire.strip_prefix(tag).and_then(|rest| rest.strip_prefix(": ")),
            None => Some(wire.as_str()),
        };
        prop_assert!(client.is_some(), "tag {tag:?} missing from {wire:?}");
        let client = client.unwrap_or_default();
        prop_assert!(client.chars().count() <= MAX_CHARS, "{} chars", client.chars().count());

        let own = if message.is_empty() { code.to_string() } else { redacted };
        let want: String = own.chars().take(MAX_CHARS).collect();
        prop_assert_eq!(client, want.as_str());
    }
}
