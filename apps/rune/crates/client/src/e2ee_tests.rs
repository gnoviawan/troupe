use ring::signature::KeyPair;

use super::*;
use crate::device::generate_device_key;

pub(super) fn build_mock_host_hello(
    host_id: &str,
    channel_id: &str,
) -> (
    E2eeHelloFrame,
    String,
    impl FnOnce(&E2eeClientFrame) -> (LessSafeKey, LessSafeKey),
) {
    let rng = SystemRandom::new();
    let host_pkcs8 =
        EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).expect("pkcs8");
    let host_pair =
        EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, host_pkcs8.as_ref(), &rng)
            .expect("host pair");
    let host_public_spki = encode_p256_spki(host_pair.public_key().as_ref());

    let host_eph_priv = EphemeralPrivateKey::generate(&ECDH_P256, &rng).expect("eph");
    let host_eph_pub = host_eph_priv.compute_public_key().expect("eph pub");
    let ephemeral_spki = encode_p256_spki(host_eph_pub.as_ref());

    let transcript = e2ee_hello_transcript(host_id, channel_id, &ephemeral_spki);
    let sig = host_pair.sign(&rng, transcript.as_bytes()).expect("sign");

    let hello = E2eeHelloFrame {
        kind: "e2ee_hello".into(),
        version: E2EE_VERSION,
        host_id: host_id.into(),
        channel_id: channel_id.into(),
        host_public_spki: host_public_spki.clone(),
        ephemeral_spki,
        signature: B64.encode(sig.as_ref()),
    };

    let chan = channel_id.to_owned();
    let derive = move |reply: &E2eeClientFrame| {
        let client_raw = decode_p256_spki_raw(&reply.ephemeral_spki).expect("client spki");
        let peer_pub = AgreementPublicKey::new(&ECDH_P256, &client_raw);
        let shared =
            agree_ephemeral(host_eph_priv, &peer_pub, |s| s.to_vec()).expect("agree host");
        let prk = Salt::new(HKDF_SHA256, chan.as_bytes()).extract(&shared);
        let mut c2h = [0u8; 32];
        prk.expand(&[b"troupe-e2ee-c2h-v1"], Aes256KeyLen)
            .and_then(|okm| okm.fill(&mut c2h))
            .unwrap();
        let mut h2c = [0u8; 32];
        prk.expand(&[b"troupe-e2ee-h2c-v1"], Aes256KeyLen)
            .and_then(|okm| okm.fill(&mut h2c))
            .unwrap();
        (
            LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &c2h).unwrap()),
            LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &h2c).unwrap()),
        )
    };

    (hello, host_public_spki, derive)
}

#[test]
fn rune_e2ee_round_trips_ciphertext_rejects_mitm_and_signs_dpop() {
    let (hello, host_spki, derive_host) = build_mock_host_hello("host-rune", "chan-42");
    let (mut client_sess, reply) = accept_e2ee_hello(&hello, &host_spki).expect("accept hello");
    let (host_recv_c2h, host_send_h2c) = derive_host(&reply);

    let secret = r#"{"type":"projects.ensure_repo","ephemeralCloneToken":"ghs_secret_123"}"#;
    let wire = client_sess.seal_text(secret).expect("seal");
    assert!(!wire.contains("ghs_secret_123"));
    assert!(!wire.contains("projects.ensure_repo"));

    let parsed: E2eeEncryptedFrame = serde_json::from_str(&wire).unwrap();
    let mut ct = B64.decode(&parsed.ct).unwrap();
    let opened = host_recv_c2h
        .open_in_place(make_nonce(DIR_CLIENT_TO_HOST, 0), Aad::empty(), &mut ct)
        .expect("host decrypt");
    assert_eq!(std::str::from_utf8(opened).unwrap(), secret);

    let mut host_buf = br#"{"id":"1","ok":true}"#.to_vec();
    host_send_h2c
        .seal_in_place_append_tag(make_nonce(DIR_HOST_TO_CLIENT, 0), Aad::empty(), &mut host_buf)
        .unwrap();
    let host_wire = serde_json::to_string(&E2eeEncryptedFrame {
        kind: "e2ee_msg".into(),
        seq: 0,
        ct: B64.encode(&host_buf),
    })
    .unwrap();
    assert_eq!(
        client_sess.open_text(&host_wire).expect("client decrypt"),
        r#"{"id":"1","ok":true}"#
    );
    assert!(client_sess.open_text(&host_wire).is_err());

    // MITM key mismatch rejected
    let (_, other_spki, _) = build_mock_host_hello("host-other", "chan-99");
    assert!(accept_e2ee_hello(&hello, &other_spki).is_err());

    // DPoP header signs and cryptographically verifies for both relative path and full URL
    let dev = generate_device_key().expect("device key");
    let pub_raw = decode_p256_spki_raw(&dev.public_spki).expect("device spki");
    let verifier = VerifyPublicKey::new(&ECDSA_P256_SHA256_FIXED, &pub_raw);

    for target in ["/v1/grants", "https://connect.usetroupe.dev/v1/grants"] {
        let header = sign_connect_dpop_header(
            &dev,
            "post",
            target,
            1_700_000_000_000,
            "nonce-1234",
        )
        .expect("dpop");
        let (encoded_claims, sig_b64) = header.split_once('.').expect("compact claims.sig");
        let decoded = B64.decode(encoded_claims).unwrap();
        let json_val: serde_json::Value = serde_json::from_slice(&decoded).unwrap();
        assert_eq!(json_val["publicSpki"].as_str(), Some(dev.public_spki.as_str()));
        assert_eq!(json_val["htm"].as_str(), Some("POST"));
        assert_eq!(json_val["htu"].as_str(), Some("/v1/grants"));
        assert_eq!(json_val["iat"].as_u64(), Some(1_700_000_000_000));
        assert_eq!(json_val["jti"].as_str(), Some("nonce-1234"));

        let sig_bytes = B64.decode(sig_b64).unwrap();
        assert_eq!(sig_bytes.len(), 64);
        let transcript = format!("troupe-connect-dpop-v1\n{encoded_claims}");
        verifier
            .verify(transcript.as_bytes(), &sig_bytes)
            .expect("dpop signature verifies");
        let tampered = format!("troupe-connect-dpop-v1\n{encoded_claims}-tampered");
        assert!(verifier.verify(tampered.as_bytes(), &sig_bytes).is_err());
    }
}
