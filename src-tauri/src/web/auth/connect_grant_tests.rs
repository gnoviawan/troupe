use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use ring::{
    rand::SystemRandom,
    signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING},
};
use serde_json::json;
use troupe_protocol::ws::{AccountEnrollmentGrantClaims, DeviceApproval};

use super::{verify_connect_grant_claims, ConnectConfigFile};
use crate::web::auth::challenge::{transcript, Challenge, Error as ChallengeError};
use crate::web::auth::registry::{Access, DeviceOrigin, DeviceRegistry};

fn generate_test_p256() -> (EcdsaKeyPair, String) {
    let rng = SystemRandom::new();
    let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
    let pair =
        EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng).unwrap();
    let mut spki = vec![
        0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08,
        0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
    ];
    spki.extend_from_slice(pair.public_key().as_ref());
    (pair, B64.encode(spki))
}

fn sign_fixed(pair: &EcdsaKeyPair, msg: &str) -> String {
    let sig = pair
        .sign(&SystemRandom::new(), msg.as_bytes())
        .expect("sign");
    B64.encode(sig.as_ref())
}

fn mint_grant(issuer: &EcdsaKeyPair, claims: &AccountEnrollmentGrantClaims) -> String {
    let encoded = B64.encode(serde_json::to_vec(claims).unwrap());
    let sig = sign_fixed(issuer, &format!("troupe-connect-grant-v1\n{encoded}"));
    format!("{encoded}.{sig}")
}

#[test]
fn connect_grant_enrolls_device_honors_require_approval_and_blocks_revoked_keys() {
    let dir = tempfile::tempdir().unwrap();
    let (issuer_pair, issuer_spki) = generate_test_p256();
    let (client_pair, client_spki) = generate_test_p256();

    let mut ch = Challenge::new(dir.path().to_path_buf(), "ws").unwrap();
    let challenge_val = ch.payload();
    let host_id = challenge_val["hostId"].as_str().unwrap().to_string();
    let nonce = challenge_val["nonce"].as_str().unwrap().to_string();

    let cfg = ConnectConfigFile {
        linked: true,
        connect_url: "https://connect.usetroupe.dev".into(),
        issuer_public_spki: issuer_spki,
        github_user_id: Some(72639723),
        github_login: Some("gnoviawan".into()),
        host_link_token: Some("thl_secret_123".into()),
        ..Default::default()
    };
    cfg.save(dir.path()).unwrap();
    assert!(!format!("{cfg:?}").contains("thl_secret_123"));

    let now_ms = crate::web::auth::challenge::now();
    let claims = AccountEnrollmentGrantClaims {
        version: 1,
        issuer_url: "https://connect.usetroupe.dev".into(),
        github_user_id: 72639723,
        github_login: "gnoviawan".into(),
        host_id: host_id.clone(),
        device_public_spki: client_spki.clone(),
        issued_at_ms: now_ms,
        expires_at_ms: now_ms + 300_000,
    };
    let grant = mint_grant(&issuer_pair, &claims);
    let verified =
        verify_connect_grant_claims(&cfg, &host_id, &client_spki, &grant, now_ms).unwrap();
    assert_eq!(verified.github_login, "gnoviawan");

    // Wrong github_user_id must fail
    let wrong_user_grant = mint_grant(
        &issuer_pair,
        &AccountEnrollmentGrantClaims {
            github_user_id: 999,
            ..claims.clone()
        },
    );
    assert_eq!(
        verify_connect_grant_claims(&cfg, &host_id, &client_spki, &wrong_user_grant, now_ms),
        Err(ChallengeError::InvalidSecret)
    );

    // Authenticate through Challenge::authenticate_with_legacy_token
    let sig = sign_fixed(
        &client_pair,
        &transcript(&host_id, "ws", &nonce, &grant, &client_spki),
    );
    let payload = json!({
        "version": 2,
        "protocolVersion": 1,
        "clientInstanceId": "tab-1",
        "connectGrant": grant,
        "publicSpki": client_spki,
        "signature": sig,
        "name": "iPhone Safari",
        "platform": "ios"
    });
    let (device, reply) = ch
        .authenticate_with_legacy_token(&payload, None, Access::FullControl)
        .unwrap();
    assert_eq!(device.origin, DeviceOrigin::Connect);
    assert_eq!(reply.device.approval, DeviceApproval::Approved);
    assert!(reply.credential.is_some());

    // Revoke that device and assert a fresh connectGrant for the same key is rejected
    let remote_auth = ch.remote_auth();
    remote_auth.revoke(&device.id).unwrap();

    let mut ch2 = Challenge::new(dir.path().to_path_buf(), "ws").unwrap();
    let nonce2 = ch2.payload()["nonce"].as_str().unwrap().to_string();
    let grant2 = mint_grant(&issuer_pair, &claims);
    let sig2 = sign_fixed(
        &client_pair,
        &transcript(&host_id, "ws", &nonce2, &grant2, &client_spki),
    );
    let payload2 = json!({
        "version": 2,
        "protocolVersion": 1,
        "clientInstanceId": "tab-2",
        "connectGrant": grant2,
        "publicSpki": client_spki,
        "signature": sig2
    });
    assert!(ch2
        .authenticate_with_legacy_token(&payload2, None, Access::FullControl)
        .is_err());

    // Turn on require_approval and assert a new device key enters Pending with a 6-digit code
    let mut reg = DeviceRegistry::load(dir.path()).unwrap();
    reg.require_approval = true;
    reg.save(dir.path()).unwrap();

    let (client2_pair, client2_spki) = generate_test_p256();
    let mut ch3 = Challenge::new(dir.path().to_path_buf(), "ws").unwrap();
    let nonce3 = ch3.payload()["nonce"].as_str().unwrap().to_string();
    let claims3 = AccountEnrollmentGrantClaims {
        device_public_spki: client2_spki.clone(),
        ..claims
    };
    let grant3 = mint_grant(&issuer_pair, &claims3);
    let sig3 = sign_fixed(
        &client2_pair,
        &transcript(&host_id, "ws", &nonce3, &grant3, &client2_spki),
    );
    let (_, reply3) = ch3
        .authenticate_with_legacy_token(
            &json!({
                "version": 2,
                "protocolVersion": 1,
                "clientInstanceId": "tab-3",
                "connectGrant": grant3,
                "publicSpki": client2_spki,
                "signature": sig3
            }),
            None,
            Access::FullControl,
        )
        .unwrap();
    assert_eq!(reply3.device.approval, DeviceApproval::Pending);
    assert_eq!(reply3.approval_code.as_deref().map(str::len), Some(6));
}
