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
