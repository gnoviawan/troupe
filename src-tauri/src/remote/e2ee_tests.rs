use super::{client_accept_hello, HostE2eePending};
use crate::web::auth::identity::HostIdentity;

#[test]
fn e2ee_channel_round_trips_ciphertext_rejects_mitm_and_rejects_replays() {
    let dir = tempfile::tempdir().unwrap();
    let host = HostIdentity::load_or_create(dir.path(), "Mac Studio").unwrap();
    let dir_evil = tempfile::tempdir().unwrap();
    let evil_host = HostIdentity::load_or_create(dir_evil.path(), "MITM").unwrap();

    let (pending, hello) = HostE2eePending::start(&host, "chan-42").unwrap();

    // MITM key mismatch must fail before deriving keys
    assert!(client_accept_hello(&hello, &evil_host.public_spki).is_err());

    // Tampered hello transcript field with matching pinned SPKI must fail signature check
    let mut tampered = hello.clone();
    tampered.channel_id = "chan-tampered".into();
    assert!(client_accept_hello(&tampered, &host.public_spki).is_err());

    let (mut client_cipher, client_reply) =
        client_accept_hello(&hello, &host.public_spki).unwrap();
    let mut host_cipher = pending.complete(&client_reply).unwrap();

    let secret_prompt = r#"{"type":"prompt","text":"super-secret-company-api-architecture"}"#;
    let wire_frame = client_cipher.seal_text(secret_prompt).unwrap();
    assert!(
        !wire_frame.contains("super-secret-company-api-architecture"),
        "plaintext leaked in relay frame: {wire_frame}"
    );

    let opened = host_cipher.open_text(&wire_frame).unwrap();
    assert_eq!(opened, secret_prompt);

    // Replaying the exact same frame must fail due to monotonic sequence check
    assert!(host_cipher.open_text(&wire_frame).is_err());

    // Host -> Client direction uses separate key and sequence space
    let host_event = r#"{"type":"event","event":"acp:delta","payload":{"text":"hello encrypted"}}"#;
    let host_wire = host_cipher.seal_text(host_event).unwrap();
    assert!(!host_wire.contains("hello encrypted"));
    assert_eq!(client_cipher.open_text(&host_wire).unwrap(), host_event);
}

/// The vector that the client's test (`apps/rune/crates/client/src/e2ee_props_tests.rs`) reads too:
/// a label or a byte order that changed on one end only would leave every computer behind the relay
/// out of reach.
#[test]
fn the_host_writes_and_reads_the_same_bytes_as_the_client() {
    let vector: serde_json::Value =
        serde_json::from_str(include_str!("../../../crates/troupe-protocol/fixtures/e2ee-vector.json")).unwrap();
    let hex = vector["sharedSecretHex"].as_str().unwrap();
    let secret: Vec<u8> = (0..32).map(|at| u8::from_str_radix(&hex[at * 2..at * 2 + 2], 16).unwrap()).collect();
    let mut host = super::derive_pair(&secret, vector["channelId"].as_str().unwrap(), true).unwrap();
    let frames = |direction: &str| -> Vec<(String, String)> {
        let text = |entry: &serde_json::Value, name: &str| entry[name].as_str().unwrap().to_owned();
        vector[direction].as_array().unwrap().iter().map(|entry| (text(entry, "text"), text(entry, "frame"))).collect()
    };
    assert_eq!((frames("clientToHost").len(), frames("hostToClient").len()), (3, 3));
    for (text, frame) in frames("clientToHost") {
        assert_eq!(host.open_text(&frame), Ok(text));
    }
    for (text, frame) in frames("hostToClient") {
        assert_eq!(host.seal_text(&text), Ok(frame));
    }
}
