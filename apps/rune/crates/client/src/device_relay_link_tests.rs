use super::*;

// The Rust host's `pairing_url` fixture: this SPKI's fingerprint is `XNJS-wzokyQ2-vjM0QQJgQ`.
const SPKI: &str = "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEaxfR8uEsQkf4vOblY6RA8ncDfYEt6zOg9KE5RdiYwpZP40Li_hp_m47n60p8D54WK84zV2sxXs7LtkBoN79R9Q";

fn fragment(key: &str) -> String {
    format!(
        "#pair=code&host=host-id&key={key}&spki={SPKI}&relay=https%3A%2F%2Fconnect.usetroupe.dev"
    )
}

#[test]
fn reads_the_relay_fields_of_a_matching_link() {
    let frag = fragment("XNJS-wzokyQ2-vjM0QQJgQ");
    let pairing = crate::device::pairing_from_fragment(&frag)
        .unwrap()
        .unwrap();
    assert_eq!(
        from_fragment(&frag, &pairing),
        Some(RelayLink {
            public_spki: SPKI.to_owned(),
            relay: "https://connect.usetroupe.dev".to_owned(),
        })
    );
}

#[test]
fn refuses_a_key_that_fails_the_fingerprint() {
    let frag = fragment("AAAAAAAAAAAAAAAAAAAAAA");
    let pairing = crate::device::pairing_from_fragment(&frag)
        .unwrap()
        .unwrap();
    assert_eq!(from_fragment(&frag, &pairing), None);
}

#[test]
fn a_direct_link_has_no_relay_fields() {
    let frag = "#pair=code&host=host-id&key=XNJS-wzokyQ2-vjM0QQJgQ";
    let pairing = crate::device::pairing_from_fragment(frag).unwrap().unwrap();
    assert_eq!(from_fragment(frag, &pairing), None);
}

fn relay_challenge() -> troupe_protocol::ws::AuthChallenge {
    troupe_protocol::ws::AuthChallenge {
        version: 2,
        host_id: "host-id".into(),
        public_spki: SPKI.into(),
        nonce: "nonce".into(),
        expires_at: u64::MAX,
        carrier: "ws".into(),
    }
}

fn relay_device() -> crate::device::DeviceAuth {
    let frag = fragment("XNJS-wzokyQ2-vjM0QQJgQ");
    let pairing = crate::device::pairing_from_fragment(&frag)
        .unwrap()
        .unwrap();
    crate::device::DeviceAuth::with_relay_pairing(
        std::sync::Arc::new(crate::device::MemoryDeviceStore::default()),
        pairing,
    )
}

/// #2844 review: a plain socket's challenge is self-asserted, so the relay pairing
/// code must not answer it, even with the right host key echoed back.
#[test]
fn a_relay_pairing_code_is_never_sent_outside_the_relay_route_factory() {
    let device = relay_device();
    assert!(matches!(
        device.payload(&relay_challenge(), None, false),
        Err(crate::device::DeviceAuthError::CredentialRequired)
    ));
    assert!(matches!(
        device.payload(&relay_challenge(), Some("shared-token"), true),
        Err(crate::device::DeviceAuthError::CredentialRequired)
    ));
    let general = device.route_payload_factory("tab".into(), "install".into());
    assert!(general(&relay_challenge()).is_err());

    let relay = device.relay_route_payload_factory("tab".into(), "install".into());
    let payload = relay(&relay_challenge()).expect("the relay route may redeem the code");
    assert_eq!(payload["pairingCode"], "code");
}

/// #2844 review: while a relay pairing code is held it is the only enrollment
/// method. A signed-in owner's Connect grant does not enroll a direct route in
/// parallel (its credential could replace the one the relay code mints), and the
/// relay route redeems the code, not the grant.
#[test]
fn a_held_relay_code_is_the_only_enrollment_method() {
    let device = relay_device();
    device.set_connect_grant("host-id", Some("grant".into()));
    let general = device.route_payload_factory("tab".into(), "install".into());
    assert!(general(&relay_challenge()).is_err());

    let relay = device.relay_route_payload_factory("tab".into(), "install".into());
    let payload = relay(&relay_challenge()).unwrap();
    assert_eq!(payload["pairingCode"], "code");
    assert!(payload.get("connectGrant").is_none());
}
