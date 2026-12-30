//! Property test for verifying an update's minisign signature (#3012, P1.3al), from 4553e3cd7
//! (#1558): release manifests carry `tauri signer sign` output, the minisign `.sig` text wrapped
//! in base64. `verify_signature` passed that wrapped text straight to the minisign decoder, so
//! every real manifest failed to verify. `decode_signature` now accepts both the plain text and
//! the base64 wrapping, and whichever form arrives must still pass `PublicKey::verify`.
//!
//! The fixture is the minisign documentation's test vector (the key, and a prehashed signature
//! of `test`), as in `src-tauri/src/server_update/tests.rs`. Each case checks:
//! - the signature verifies in both forms, with any whitespace around it, through
//!   `verify_signature` and `verify_signature_file`;
//! - a message with any one byte changed, added or removed never verifies;
//! - a signature with any one byte of its plain text changed never verifies, in either form;
//! - random text never verifies, and never panics.

use std::fs;

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;
use minisign_verify::PublicKey;
use proptest::prelude::*;

use crate::signature::{verify_signature, verify_signature_file};

const PUBKEY_B64: &str = "RWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3";
const SIGNATURE_TEXT: &str = "untrusted comment: signature from minisign secret key\nRUQf6LRCGA9i559r3g7V1qNyJDApGip8MfqcadIgT9CuhV3EMhHoN1mGTkUidF/z7SrlQgXdy8ofjb7bNJJylDOocrCo8KLzZwo=\ntrusted comment: timestamp:1633700835\tfile:test\tprehashed\nwLMDjy9FLAuxZ3q4NlEvkgtyhrr0gtTu6KC4KBJdITbbOeAi1zBIYo0v4iTgt8jJpIidRJnp94ABQkJAgAooBQ==";
const MESSAGE: &[u8] = b"test";

fn key() -> PublicKey {
    PublicKey::from_base64(PUBKEY_B64).expect("the docs public key parses")
}

/// The signature as a manifest may carry it: plain or base64-wrapped, with whitespace around.
fn form(wrapped: bool, lead: &str, trail: &str) -> String {
    let text = if wrapped {
        BASE64_STANDARD.encode(SIGNATURE_TEXT)
    } else {
        SIGNATURE_TEXT.to_owned()
    };
    format!("{lead}{text}{trail}")
}

fn padding() -> impl Strategy<Value = String> {
    proptest::string::string_regex("[ \t\r\n]{0,4}").expect("pattern")
}

/// Verify `message` with `signature` both in memory and from a file, and require the two to agree.
fn verifies(message: &[u8], signature: &str) -> Result<bool, TestCaseError> {
    let in_memory = verify_signature(message, signature, &key()).is_ok();
    let dir = tempfile::tempdir().expect("a temp dir");
    let path = dir.path().join("archive");
    fs::write(&path, message).expect("the archive");
    let from_file = verify_signature_file(&path, signature, &key()).is_ok();
    prop_assert_eq!(
        in_memory,
        from_file,
        "memory and file disagree for {:?}",
        signature
    );
    Ok(in_memory)
}

/// `message` with one byte changed, inserted or removed.
fn tampered(message: &[u8], at: prop::sample::Index, byte: u8, how: u8) -> Vec<u8> {
    let mut out = message.to_vec();
    match how % 3 {
        0 => {
            let i = at.index(out.len());
            out[i] ^= byte.max(1);
        }
        1 => out.insert(at.index(out.len() + 1), byte),
        _ => {
            out.remove(at.index(out.len()));
        }
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn the_signature_verifies_in_either_form(
        wrapped in any::<bool>(),
        lead in padding(),
        trail in padding(),
    ) {
        prop_assert!(verifies(MESSAGE, &form(wrapped, &lead, &trail))?);
    }

    #[test]
    fn a_changed_message_never_verifies(
        wrapped in any::<bool>(),
        at in any::<prop::sample::Index>(),
        byte in any::<u8>(),
        how in any::<u8>(),
    ) {
        let message = tampered(MESSAGE, at, byte, how);
        prop_assert!(!verifies(&message, &form(wrapped, "", ""))?, "{:?}", message);
    }

    #[test]
    fn a_changed_signature_never_verifies(
        wrapped in any::<bool>(),
        at in any::<prop::sample::Index>(),
        byte in any::<u8>(),
    ) {
        // Change one byte of the plain text, keeping it valid UTF-8 and keeping the line breaks
        // (a change to the untrusted comment is allowed: nothing signs it).
        let mut text = SIGNATURE_TEXT.as_bytes().to_vec();
        let first_newline = SIGNATURE_TEXT.find('\n').expect("a comment line");
        let i = first_newline + 1 + at.index(text.len() - first_newline - 1);
        prop_assume!(text[i] != b'\n');
        let replacement = b'!' + byte % (b'~' - b'!');
        prop_assume!(replacement != text[i]);
        text[i] = replacement;
        let text = String::from_utf8(text).expect("ascii");
        let signature = if wrapped { BASE64_STANDARD.encode(&text) } else { text };
        prop_assert!(!verifies(MESSAGE, &signature)?, "{:?}", signature);
    }

    #[test]
    fn random_text_never_verifies(text in "\\PC{0,200}") {
        prop_assert!(!verifies(MESSAGE, &text)?);
        prop_assert!(!verifies(MESSAGE, &BASE64_STANDARD.encode(&text))?);
    }
}
