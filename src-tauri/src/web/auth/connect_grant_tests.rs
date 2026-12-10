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

    // HTTP carrier must refuse connectGrant before touching the device registry
    let mut http_ch = Challenge::new(dir.path().to_path_buf(), "http").unwrap();
    let http_nonce = http_ch.payload()["nonce"].as_str().unwrap().to_string();
    let (client3_pair, client3_spki) = generate_test_p256();
    let claims4 = AccountEnrollmentGrantClaims {
        device_public_spki: client3_spki.clone(),
        ..claims3.clone()
    };
    let grant4 = mint_grant(&issuer_pair, &claims4);
    let http_sig = sign_fixed(
        &client3_pair,
        &transcript(&host_id, "http", &http_nonce, &grant4, &client3_spki),
    );
    assert_eq!(
        http_ch
            .authenticate_with_legacy_token(
                &json!({
                    "version": 2,
                    "protocolVersion": 1,
                    "clientInstanceId": "http-1",
                    "connectGrant": grant4,
                    "publicSpki": client3_spki,
                    "signature": http_sig
                }),
                None,
                Access::FullControl,
            )
            .unwrap_err(),
        ChallengeError::InvalidSecret
    );

    // Approved FullControl device re-presenting connectGrant under ViewOnly ceiling preserves durable FullControl
    remote_auth
        .approve(&reply3.device.id, Access::FullControl)
        .unwrap();
    let mut ch4 = Challenge::new(dir.path().to_path_buf(), "ws").unwrap();
    let nonce4 = ch4.payload()["nonce"].as_str().unwrap().to_string();
    let grant5 = mint_grant(&issuer_pair, &claims3);
    let sig5 = sign_fixed(
        &client2_pair,
        &transcript(&host_id, "ws", &nonce4, &grant5, &client2_spki),
    );
    let (re_device, _) = ch4
        .authenticate_with_legacy_token(
            &json!({
                "version": 2,
                "protocolVersion": 1,
                "clientInstanceId": "tab-4",
                "connectGrant": grant5,
                "publicSpki": client2_spki,
                "signature": sig5
            }),
            None,
            Access::ViewOnly,
        )
        .unwrap();
    assert_eq!(re_device.access, Access::FullControl);
}

#[test]
fn fallible_load_pending_request_and_workspace_root_validation_enforce_boundaries() {
    use super::{default_workspace_root, validate_workspace_root, PendingHeadlessRequest};

    let dir = tempfile::tempdir().unwrap();
    assert!(ConnectConfigFile::load(dir.path()).unwrap().is_none());

    // Corrupt connect.json must return Err from ConnectConfigFile::load (fail-closed)
    let cfg = ConnectConfigFile::default();
    cfg.save(dir.path()).unwrap();
    assert!(ConnectConfigFile::load(dir.path()).unwrap().is_some());
    std::fs::write(dir.path().join("remote/connect.json"), b"{corrupt").unwrap();
    assert!(ConnectConfigFile::load(dir.path()).is_err());

    // PendingHeadlessRequest round-trips and clears cleanly
    let dir2 = tempfile::tempdir().unwrap();
    let pending = PendingHeadlessRequest {
        version: 1,
        connect_url: "https://connect.usetroupe.dev".into(),
        request_id: "req-99".into(),
        code: "123456".into(),
        target_github_login: "gnoviawan".into(),
        display_name: Some("VPS".into()),
        expires_at_ms: 9_999_999_999_999,
    };
    pending.save(dir2.path()).unwrap();
    assert_eq!(PendingHeadlessRequest::load(dir2.path()), Some(pending));
    PendingHeadlessRequest::clear(dir2.path());
    assert!(PendingHeadlessRequest::load(dir2.path()).is_none());

    // validate_workspace_root accepts safe subdirectories and rejects dangerous roots
    assert!(validate_workspace_root(&default_workspace_root(), dir2.path()).is_ok());
    let valid_ws = dir2.path().parent().unwrap().join("troupe-test-ws/projects");
    assert!(validate_workspace_root(&valid_ws.to_string_lossy(), dir2.path()).is_ok());

    for bad in [
        "",
        "relative/workspace",
        "/",
        "/etc",
        "/etc/troupe",
        "/var/log",
        "/usr/local",
        "/root",
        "/root/projects",
        "/home",
        "/Users",
    ] {
        assert!(
            validate_workspace_root(bad, dir2.path()).is_err(),
            "workspace_root {bad:?} must be rejected"
        );
    }
    if let Ok(home) = std::env::var("HOME") {
        if !home.trim().is_empty() {
            assert!(validate_workspace_root(&home, dir2.path()).is_err());
            assert!(
                validate_workspace_root(&format!("{}/.ssh/repos", home.trim_end_matches('/')), dir2.path())
                    .is_err()
            );
        }
    }
    // Overlapping state_dir must be rejected
    assert!(validate_workspace_root(&dir2.path().to_string_lossy(), dir2.path()).is_err());
    assert!(
        validate_workspace_root(
            &dir2.path().join("workspace").to_string_lossy(),
            dir2.path()
        )
        .is_err()
    );
}
