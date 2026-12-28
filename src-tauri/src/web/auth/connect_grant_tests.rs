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
    // The device proved the linked owner's account: full control at once,
    // with no code to compare and nothing to ask for.
    assert_eq!(reply.device.access, troupe_protocol::ws::DeviceAccess::FullControl);
    assert!(device.may_approve(), "a full-control Connect enrollment starts with approval answers on");
    assert!(!reply.changes_requested);
    assert!(!reply.can_request_changes);
    assert_eq!(reply.approval_code, None);
    assert!(reply.routes.is_some());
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
    assert!(!reply3.can_request_changes, "a pending device keeps the pending flow");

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
    use super::{validate_workspace_root, PendingHeadlessRequest};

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
        target_github_login: Some("gnoviawan".into()),
        link_url: None,
        display_name: Some("VPS".into()),
        expires_at_ms: 9_999_999_999_999,
    };
    pending.save(dir2.path()).unwrap();
    assert_eq!(PendingHeadlessRequest::load(dir2.path()), Some(pending));
    PendingHeadlessRequest::clear(dir2.path());
    assert!(PendingHeadlessRequest::load(dir2.path()).is_none());

    // validate_workspace_root accepts safe subdirectories and rejects dangerous roots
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
    // Overlapping state_dir must be rejected (both absolute and relative --state-dir)
    assert!(validate_workspace_root(&dir2.path().to_string_lossy(), dir2.path()).is_err());
    assert!(
        validate_workspace_root(
            &dir2.path().join("workspace").to_string_lossy(),
            dir2.path()
        )
        .is_err()
    );
    let cwd = std::env::current_dir().unwrap();
    let rel_state = std::path::Path::new("rel-troupe-state-overlap-test");
    assert!(
        validate_workspace_root(
            &cwd.join("rel-troupe-state-overlap-test").to_string_lossy(),
            rel_state
        )
        .is_err(),
        "relative state_dir exact match must be rejected"
    );
    assert!(
        validate_workspace_root(
            &cwd.join("rel-troupe-state-overlap-test/projects").to_string_lossy(),
            rel_state
        )
        .is_err(),
        "workspace_root nested under relative state_dir must be rejected"
    );

    // PendingRemoteUnlink redacts host_link_token in Debug output
    let cfg_with_unlink = ConnectConfigFile {
        pending_unlinks: vec![super::PendingRemoteUnlink {
            connect_url: "https://connect.usetroupe.dev".into(),
            host_id: "host-1".into(),
            host_link_token: "thl_pending_secret_999".into(),
        }],
        ..Default::default()
    };
    assert!(!format!("{cfg_with_unlink:?}").contains("thl_pending_secret_999"));
}

#[test]
fn enroll_connect_device_replays_retry_credentials_within_window() {
    use crate::web::auth::devices::approval_code_hash;
    use crate::web::auth::principal::RemoteAuth;
    use crate::web::auth::registry::Credential;
    use crate::web::host_policy::RemotePolicy;

    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    let mut reg = DeviceRegistry::load(dir.path()).unwrap();
    reg.require_approval = true;
    reg.save(dir.path()).unwrap();
    auth.refresh().unwrap();

    let (_pair, device_spki) = generate_test_p256();
    let t0 = 1_700_000_000_000;
    let first = auth
        .enroll_connect_device(
            &device_spki,
            Some("MacBook Web"),
            Some("macos"),
            Access::FullControl,
            t0,
            RemotePolicy::Unrestricted,
        )
        .expect("initial enrollment succeeds");
    assert!(first.created);
    let code1 = first.approval_code.clone().expect("pending 6-digit code");

    // Concurrent / retried enrollment within the 30s retry window returns the exact same credential and code.
    let retry = auth
        .enroll_connect_device(
            &device_spki,
            Some("MacBook Web"),
            Some("macos"),
            Access::FullControl,
            t0 + 5_000,
            RemotePolicy::Unrestricted,
        )
        .expect("retry within window succeeds");
    assert!(!retry.created);
    assert_eq!(retry.device.id, first.device.id);
    assert_eq!(retry.credential, first.credential);
    assert_eq!(retry.approval_code.as_deref(), Some(code1.as_str()));

    // After the retry window, a sequential re-enrollment of a still-Pending device (e.g. a reloaded
    // client) gets a fresh credential and approval code, and retries of that call replay it.
    let later = auth
        .enroll_connect_device(
            &device_spki,
            Some("MacBook Web"),
            Some("macos"),
            Access::FullControl,
            t0 + 35_000,
            RemotePolicy::Unrestricted,
        )
        .expect("sequential re-enrollment outside retry window succeeds");
    assert!(!later.created);
    assert_ne!(later.credential, first.credential);
    let code2 = later.approval_code.clone().expect("fresh pending code");
    let later_retry = auth
        .enroll_connect_device(
            &device_spki,
            Some("MacBook Web"),
            Some("macos"),
            Access::FullControl,
            t0 + 36_000,
            RemotePolicy::Unrestricted,
        )
        .expect("retry of the later enrollment succeeds");
    assert_eq!(later_retry.credential, later.credential);
    assert_eq!(later_retry.approval_code.as_deref(), Some(code2.as_str()));

    let stored = auth.device(&first.device.id).expect("stored device intact");
    assert!(Credential::verify(&later.credential, &stored.credential_hash));
    assert_eq!(
        stored.approval_code_hash.as_deref(),
        Some(approval_code_hash(&code2).as_str())
    );
}

#[test]
fn default_workspace_root_uses_a_valid_home_and_falls_back_otherwise() {
    use super::{default_workspace_root_from, validate_workspace_root};

    let tmp = tempfile::tempdir().unwrap();
    let fallback_base = tmp.path().join("tmp");
    let fallback = fallback_base.join("troupe-user").join("TroupeProjects");
    let home = tmp.path().join("people").join("alice");
    std::fs::create_dir_all(&home).unwrap();

    let chosen = default_workspace_root_from(Some(&home.to_string_lossy()), &fallback_base);
    assert_eq!(std::path::PathBuf::from(&chosen), home.join("TroupeProjects"));
    let state = tmp.path().join("state");
    assert!(validate_workspace_root(&chosen, &state).is_ok());

    for bad_home in [None, Some("/root"), Some("/"), Some("/home"), Some("relative/home")] {
        assert_eq!(
            std::path::PathBuf::from(default_workspace_root_from(bad_home, &fallback_base)),
            fallback,
            "home {bad_home:?} must fall back"
        );
    }
    assert!(validate_workspace_root(&fallback.to_string_lossy(), &state).is_ok());
}

#[test]
fn workspace_root_must_be_a_directory_and_state_dir_symlinks_resolve_like_the_filesystem() {
    use super::validate_workspace_root;

    let tmp = tempfile::tempdir().unwrap();
    let state = tmp.path().join("state");
    let file = tmp.path().join("notes.txt");
    std::fs::write(&file, b"x").unwrap();
    assert!(validate_workspace_root(&file.to_string_lossy(), &state).is_err());
    assert!(validate_workspace_root(&file.join("projects").to_string_lossy(), &state).is_err());
    let missing_child = tmp.path().join("ws").join("projects");
    assert!(validate_workspace_root(&missing_child.to_string_lossy(), &state).is_ok());

    #[cfg(unix)]
    {
        let real_parent = tmp.path().join("real");
        std::fs::create_dir_all(real_parent.join("inner")).unwrap();
        std::fs::create_dir_all(real_parent.join("state")).unwrap();
        let link = tmp.path().join("link");
        std::os::unix::fs::symlink(real_parent.join("inner"), &link).unwrap();
        // `link/../state` is `real/state` on disk, not the lexical `<tmp>/state`.
        let state_via_link = link.join("..").join("state");
        let inside_real_state = real_parent.join("state").join("projects");
        assert!(
            validate_workspace_root(&inside_real_state.to_string_lossy(), &state_via_link).is_err(),
            "workspace inside the real state dir must be rejected"
        );
        let lexical_sibling = tmp.path().join("state").join("projects");
        assert!(validate_workspace_root(&lexical_sibling.to_string_lossy(), &state_via_link).is_ok());
    }
}

#[test]
fn connect_state_files_are_registered_host_secrets() {
    let dir = tempfile::tempdir().unwrap();
    ConnectConfigFile::default().save(dir.path()).unwrap();
    crate::web::host_secrets::protect_auth_dir(dir.path());
    assert!(crate::web::host_secrets::exposed(&dir.path().join("remote/connect.json")));
    assert!(crate::web::host_secrets::exposed(
        &dir.path().join("remote/connect_pending_request.json")
    ));
}

fn sample_pending_request(id: &str) -> super::PendingHeadlessRequest {
    super::PendingHeadlessRequest {
        version: 1,
        connect_url: "https://connect.usetroupe.dev".into(),
        request_id: id.into(),
        code: "123456".into(),
        target_github_login: Some("gnoviawan".into()),
        link_url: None,
        display_name: None,
        expires_at_ms: 9_999_999_999_999,
    }
}

#[test]
fn connect_saves_reconcile_a_visible_replacement_whose_directory_sync_failed() {
    use crate::web::auth::persistence::fail_next_directory_sync;

    let dir = tempfile::tempdir().unwrap();
    let cfg = ConnectConfigFile {
        linked: true,
        display_name: Some("Synced".into()),
        ..Default::default()
    };
    fail_next_directory_sync();
    cfg.save(dir.path()).expect("visible replacement counts as saved");
    let loaded = ConnectConfigFile::load(dir.path()).unwrap().unwrap();
    assert!(loaded.linked);
    assert_eq!(loaded.display_name.as_deref(), Some("Synced"));

    let pending = sample_pending_request("req-sync");
    fail_next_directory_sync();
    pending.save(dir.path()).expect("visible ticket counts as saved");
    assert_eq!(super::PendingHeadlessRequest::load(dir.path()), Some(pending));
}

#[test]
fn pending_request_remove_treats_absent_as_removed_and_reports_other_failures() {
    use super::PendingHeadlessRequest;

    let dir = tempfile::tempdir().unwrap();
    PendingHeadlessRequest::remove(dir.path()).expect("absent state dir counts as removed");
    sample_pending_request("req-1").save(dir.path()).unwrap();
    PendingHeadlessRequest::remove(dir.path()).unwrap();
    PendingHeadlessRequest::remove(dir.path()).expect("absent ticket counts as removed");

    std::fs::create_dir(dir.path().join("remote/connect_pending_request.json")).unwrap();
    assert!(PendingHeadlessRequest::remove(dir.path()).is_err());
}

#[test]
fn enroll_connect_device_delivers_credentials_the_registry_committed_despite_sync_failure() {
    use crate::web::auth::persistence::fail_next_directory_sync;
    use crate::web::auth::principal::RemoteAuth;
    use crate::web::auth::registry::Credential;
    use crate::web::host_policy::RemotePolicy;

    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    let mut reg = DeviceRegistry::load(dir.path()).unwrap();
    reg.require_approval = true;
    reg.save(dir.path()).unwrap();
    auth.refresh().unwrap();

    let (_pair, device_spki) = generate_test_p256();
    let t0 = 1_700_000_000_000;
    fail_next_directory_sync();
    let first = auth
        .enroll_connect_device(&device_spki, None, None, Access::FullControl, t0, RemotePolicy::Unrestricted)
        .expect("committed fresh enrollment is delivered");
    assert!(first.created);
    let stored = auth.device(&first.device.id).expect("row committed");
    assert!(Credential::verify(&first.credential, &stored.credential_hash));

    fail_next_directory_sync();
    let rotated = auth
        .enroll_connect_device(
            &device_spki,
            None,
            None,
            Access::FullControl,
            t0 + 35_000,
            RemotePolicy::Unrestricted,
        )
        .expect("committed rotation is delivered");
    assert_ne!(rotated.credential, first.credential);
    let stored = auth.device(&first.device.id).expect("row intact");
    assert!(Credential::verify(&rotated.credential, &stored.credential_hash));
}

#[test]
fn enroll_connect_device_enforces_the_shared_pending_limit_for_new_rows_only() {
    use crate::web::auth::pairing::{Error as PairingError, MAX_PENDING_DEVICES};
    use crate::web::auth::principal::RemoteAuth;
    use crate::web::auth::registry::{Approval, Device};
    use crate::web::host_policy::RemotePolicy;

    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    let (_pair, existing_spki) = generate_test_p256();
    let mut reg = DeviceRegistry::load(dir.path()).unwrap();
    reg.require_approval = true;
    for i in 0..MAX_PENDING_DEVICES {
        reg.devices.push(Device {
            id: format!("pending-{i}"),
            name: "Pending".into(),
            platform: "web".into(),
            first_seen: 1,
            last_seen: 1,
            access: Access::ViewOnly,
            approval: Approval::Pending,
            public_spki: if i == 0 { existing_spki.clone() } else { format!("spki-{i}") },
            credential_hash: String::new(),
            revoked: false,
            can_approve: None,
            approval_code_hash: None,
            origin: DeviceOrigin::Connect,
            legacy_device_id: None,
        });
    }
    reg.save(dir.path()).unwrap();
    auth.refresh().unwrap();

    let (_pair, fresh_spki) = generate_test_p256();
    let now = 1_700_000_000_000;
    let refused = auth.enroll_connect_device(
        &fresh_spki,
        None,
        None,
        Access::FullControl,
        now,
        RemotePolicy::Unrestricted,
    );
    assert!(matches!(refused, Err(PairingError::PendingLimit)));
    assert_eq!(DeviceRegistry::load(dir.path()).unwrap().devices.len(), MAX_PENDING_DEVICES);

    let retried = auth
        .enroll_connect_device(
            &existing_spki,
            None,
            None,
            Access::FullControl,
            now,
            RemotePolicy::Unrestricted,
        )
        .expect("an existing pending row may still re-enroll");
    assert_eq!(retried.device.id, "pending-0");
}

#[test]
fn a_request_after_an_owner_decision_keeps_its_code_and_waits_for_the_owner() {
    use crate::web::auth::devices::{approval_code_hash, approve_device};
    use crate::web::auth::principal::RemoteAuth;
    use crate::web::auth::registry::Approval;
    use crate::web::host_policy::RemotePolicy;

    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    let (_pair, spki) = generate_test_p256();
    let t0 = 1_700_000_000_000;
    // Signed in while the host let devices view only.
    let first = auth
        .enroll_connect_device(&spki, Some("Pixel 8"), Some("android"), Access::ViewOnly, t0, RemotePolicy::Unrestricted)
        .expect("owner device enrolls");
    assert_eq!(first.device.approval, Approval::Approved);
    assert_eq!(first.device.access, Access::ViewOnly);
    assert!(first.approval_code.is_none());
    // The owner keeps it view-only: it no longer follows the ceiling.
    auth.registry
        .write()
        .set_access(auth.dir(), &first.device.id, Access::ViewOnly)
        .unwrap();
    assert!(auth.with_registry(|registry| registry.ceiling_capped_devices.is_empty()));
    let asked = crate::web::auth::devices::request_device_changes(
        &auth,
        &first.device.id,
        RemotePolicy::Unrestricted,
        Access::FullControl,
        t0 + 1_000,
    )
    .unwrap();
    let code = asked.approval_code.clone();

    // A later sign-in with full control on keeps the code and stays view-only:
    // the owner decided this device's access, so only the owner settles it.
    let later = auth
        .enroll_connect_device(&spki, Some("Pixel 8"), Some("android"), Access::FullControl, t0 + 35_000, RemotePolicy::Unrestricted)
        .unwrap();
    assert_eq!(later.approval_code.as_deref(), Some(code.as_str()));
    assert!(!later.fresh_code);
    assert!(!later.upgraded);
    assert_eq!(later.device.access, Access::ViewOnly);
    let stored = auth.device(&first.device.id).unwrap();
    assert_eq!(stored.approval_code_hash.as_deref(), Some(approval_code_hash(&code).as_str()));

    // Past the reuse window a sign-in renews the code; the stored hash follows it.
    let renewal = auth
        .enroll_connect_device(
            &spki,
            Some("Pixel 8"),
            Some("android"),
            Access::FullControl,
            t0 + crate::web::auth::change_requests::CHANGE_CODE_REUSE_MS + 2_000,
            RemotePolicy::Unrestricted,
        )
        .unwrap();
    assert!(renewal.fresh_code);
    let renewed = renewal.approval_code.clone().expect("renewed code");
    assert_ne!(renewed, code);
    let stored = auth.device(&first.device.id).unwrap();
    assert_eq!(stored.approval_code_hash.as_deref(), Some(approval_code_hash(&renewed).as_str()));

    let approved = approve_device(&auth, &first.device.id, &renewed, Access::FullControl).unwrap();
    assert_eq!(approved.access, troupe_protocol::ws::DeviceAccess::FullControl);
    assert!(!approved.changes_requested);

    let after = auth
        .enroll_connect_device(&spki, None, None, Access::FullControl, t0 + 20 * 60_000, RemotePolicy::Unrestricted)
        .unwrap();
    assert!(after.approval_code.is_none());
    assert_eq!(after.device.access, Access::FullControl);
}

#[test]
fn owner_device_gets_no_request_while_the_host_or_policy_is_view_only() {
    use crate::web::auth::principal::RemoteAuth;
    use crate::web::auth::registry::Approval;
    use crate::web::host_policy::RemotePolicy;

    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    let t0 = 1_700_000_000_000;
    for (ceiling, policy) in [
        (Access::ViewOnly, RemotePolicy::Unrestricted),
        (Access::FullControl, RemotePolicy::ViewOnly),
    ] {
        let (_pair, spki) = generate_test_p256();
        let enrolled = auth.enroll_connect_device(&spki, None, None, ceiling, t0, policy).unwrap();
        assert_eq!(enrolled.device.approval, Approval::Approved);
        assert_eq!(enrolled.device.access, Access::ViewOnly);
        assert!(enrolled.approval_code.is_none());
        assert!(!enrolled.device.changes_requested());
        // It can still ask later (the host answers whether it lets devices make changes).
        assert!(enrolled.device.can_request_changes());
    }
    let (_pair, spki) = generate_test_p256();
    assert!(matches!(
        auth.enroll_connect_device(&spki, None, None, Access::FullControl, t0, RemotePolicy::Off),
        Err(crate::web::auth::pairing::Error::PolicyOff)
    ));
}

#[test]
fn owner_device_gets_full_access_even_when_every_approval_slot_is_taken() {
    use crate::web::auth::pairing::MAX_PENDING_DEVICES;
    use crate::web::auth::principal::RemoteAuth;
    use crate::web::auth::registry::{Approval, Device};
    use crate::web::host_policy::RemotePolicy;

    let dir = tempfile::tempdir().unwrap();
    let mut reg = DeviceRegistry::load(dir.path()).unwrap();
    for i in 0..MAX_PENDING_DEVICES {
        reg.devices.push(Device {
            id: format!("waiting-{i}"),
            name: "Waiting".into(),
            platform: "web".into(),
            first_seen: 1,
            last_seen: 1,
            access: Access::ViewOnly,
            approval: Approval::Approved,
            public_spki: format!("spki-{i}"),
            credential_hash: String::new(),
            revoked: false,
            can_approve: None,
            approval_code_hash: Some("hash".into()),
            origin: DeviceOrigin::Connect,
            legacy_device_id: None,
        });
    }
    reg.save(dir.path()).unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    let (_pair, spki) = generate_test_p256();
    let enrolled = auth
        .enroll_connect_device(&spki, None, None, Access::FullControl, 1_700_000_000_000, RemotePolicy::Unrestricted)
        .expect("an account device needs no approval slot");
    assert_eq!(enrolled.device.approval, Approval::Approved);
    assert_eq!(enrolled.device.access, Access::FullControl);
    assert!(enrolled.approval_code.is_none());
}

struct LinkedHost {
    dir: tempfile::TempDir,
    issuer: EcdsaKeyPair,
    host_id: String,
}

fn linked_host() -> LinkedHost {
    let dir = tempfile::tempdir().unwrap();
    let (issuer, issuer_spki) = generate_test_p256();
    let host_id = Challenge::new(dir.path().to_path_buf(), "ws").unwrap().payload()["hostId"]
        .as_str()
        .unwrap()
        .to_string();
    ConnectConfigFile {
        linked: true,
        connect_url: "https://connect.usetroupe.dev".into(),
        issuer_public_spki: issuer_spki,
        github_user_id: Some(72639723),
        github_login: Some("owner".into()),
        ..Default::default()
    }
    .save(dir.path())
    .unwrap();
    LinkedHost { dir, issuer, host_id }
}

impl LinkedHost {
    fn grant_payload(&self, client: &EcdsaKeyPair, client_spki: &str, github_user_id: u64) -> (Challenge, serde_json::Value) {
        let ch = Challenge::new(self.dir.path().to_path_buf(), "ws").unwrap();
        let nonce = ch.payload()["nonce"].as_str().unwrap().to_string();
        let now_ms = crate::web::auth::challenge::now();
        let grant = mint_grant(
            &self.issuer,
            &AccountEnrollmentGrantClaims {
                version: 1,
                issuer_url: "https://connect.usetroupe.dev".into(),
                github_user_id,
                github_login: "owner".into(),
                host_id: self.host_id.clone(),
                device_public_spki: client_spki.to_string(),
                issued_at_ms: now_ms,
                expires_at_ms: now_ms + 300_000,
            },
        );
        let signature = sign_fixed(client, &transcript(&self.host_id, "ws", &nonce, &grant, client_spki));
        let payload = json!({
            "version": 2,
            "protocolVersion": 1,
            "clientInstanceId": "tab",
            "connectGrant": grant,
            "publicSpki": client_spki,
            "signature": signature,
            "name": "Laptop",
            "platform": "web"
        });
        (ch, payload)
    }

    fn credential_payload(&self, client: &EcdsaKeyPair, client_spki: &str, credential: &str) -> (Challenge, serde_json::Value) {
        let ch = Challenge::new(self.dir.path().to_path_buf(), "ws").unwrap();
        let nonce = ch.payload()["nonce"].as_str().unwrap().to_string();
        let signature = sign_fixed(client, &transcript(&self.host_id, "ws", &nonce, credential, client_spki));
        let payload = json!({
            "version": 2,
            "protocolVersion": 1,
            "clientInstanceId": "tab",
            "credential": credential,
            "publicSpki": client_spki,
            "signature": signature
        });
        (ch, payload)
    }

    /// A Troupe Connect device as #2840 H2 left it: approved, view-only,
    /// and (with `request_code`) holding the request H2 opened at enrollment.
    fn seed_view_only_device(&self, id: &str, spki: &str, credential: &str, request_code: Option<&str>, capped: bool) {
        use crate::web::auth::devices::approval_code_hash;
        use crate::web::auth::registry::{Approval, Credential, Device};
        let mut registry = DeviceRegistry::load(self.dir.path()).unwrap();
        registry.devices.push(Device {
            id: id.into(),
            name: "Laptop".into(),
            platform: "web".into(),
            first_seen: 1,
            last_seen: 1,
            access: Access::ViewOnly,
            approval: Approval::Approved,
            public_spki: spki.into(),
            credential_hash: B64.encode(<sha2::Sha256 as sha2::Digest>::digest(credential.as_bytes())),
            revoked: false,
            can_approve: None,
            approval_code_hash: request_code.map(approval_code_hash),
            origin: DeviceOrigin::Connect,
            legacy_device_id: None,
        });
        if capped {
            registry.ceiling_capped_devices.push(id.into());
        }
        registry.save(self.dir.path()).unwrap();
        let auth = crate::web::auth::principal::RemoteAuth::shared(self.dir.path().to_path_buf()).unwrap();
        auth.refresh().unwrap();
        assert!(Credential::verify(credential, &auth.device(id).unwrap().credential_hash));
    }

    fn stored_access(&self, id: &str) -> Access {
        DeviceRegistry::load(self.dir.path())
            .unwrap()
            .devices
            .into_iter()
            .find(|device| device.id == id)
            .unwrap()
            .access
    }
}

#[test]
fn account_proven_device_gets_full_control_when_remote_writes_are_on() {
    let host = linked_host();
    let (client, spki) = generate_test_p256();
    let (mut ch, payload) = host.grant_payload(&client, &spki, 72639723);
    let (device, reply) = ch.authenticate_with_legacy_token(&payload, None, Access::FullControl).unwrap();
    assert_eq!(device.access, Access::FullControl);
    assert_eq!(reply.device.approval, DeviceApproval::Approved);
    assert_eq!(reply.device.access, troupe_protocol::ws::DeviceAccess::FullControl);
    assert_eq!(reply.approval_code, None, "no code to compare");
    assert!(device.approval_code_hash.is_none());
}

#[test]
fn account_proven_device_stays_view_only_when_remote_writes_are_off() {
    let host = linked_host();
    let (client, spki) = generate_test_p256();
    let (mut ch, payload) = host.grant_payload(&client, &spki, 72639723);
    let (device, reply) = ch.authenticate_with_legacy_token(&payload, None, Access::ViewOnly).unwrap();
    assert_eq!(device.access, Access::ViewOnly);
    assert_eq!(reply.device.access, troupe_protocol::ws::DeviceAccess::ViewOnly);
    assert_eq!(reply.approval_code, None);
}

#[test]
fn require_approval_keeps_the_pending_flow_with_a_code() {
    let host = linked_host();
    let mut registry = DeviceRegistry::load(host.dir.path()).unwrap();
    registry.require_approval = true;
    registry.save(host.dir.path()).unwrap();
    let (client, spki) = generate_test_p256();
    let (mut ch, payload) = host.grant_payload(&client, &spki, 72639723);
    let (device, reply) = ch.authenticate_with_legacy_token(&payload, None, Access::FullControl).unwrap();
    assert_eq!(reply.device.approval, DeviceApproval::Pending);
    assert_eq!(reply.approval_code.as_deref().map(str::len), Some(6));
    assert!(reply.routes.is_none(), "a pending device gets no routes");
    assert_eq!(device.access, Access::FullControl, "the access it will get once approved");
}

#[test]
fn grant_for_another_account_is_refused_before_any_device_row_exists() {
    let host = linked_host();
    let (client, spki) = generate_test_p256();
    let (mut ch, payload) = host.grant_payload(&client, &spki, 999);
    assert_eq!(
        ch.authenticate_with_legacy_token(&payload, None, Access::FullControl).unwrap_err(),
        ChallengeError::InvalidSecret
    );
    assert!(DeviceRegistry::load(host.dir.path()).unwrap().devices.is_empty());
}

#[test]
fn ceiling_capped_device_is_raised_by_a_fresh_owner_grant() {
    let host = linked_host();
    let (client, spki) = generate_test_p256();
    let (mut ch, payload) = host.grant_payload(&client, &spki, 72639723);
    let (device, _) = ch.authenticate_with_legacy_token(&payload, None, Access::ViewOnly).unwrap();
    assert_eq!(device.access, Access::ViewOnly, "remote writes were off");
    assert_eq!(
        DeviceRegistry::load(host.dir.path()).unwrap().ceiling_capped_devices,
        vec![device.id.clone()]
    );

    let (mut ch, payload) = host.grant_payload(&client, &spki, 72639723);
    let (raised, reply) = ch.authenticate_with_legacy_token(&payload, None, Access::FullControl).unwrap();
    assert_eq!(raised.id, device.id);
    assert_eq!(raised.access, Access::FullControl);
    assert_eq!(reply.device.access, troupe_protocol::ws::DeviceAccess::FullControl);
    assert_eq!(reply.approval_code, None);
    assert_eq!(host.stored_access(&device.id), Access::FullControl);
    assert!(DeviceRegistry::load(host.dir.path()).unwrap().ceiling_capped_devices.is_empty());
}

#[test]
fn view_only_device_from_before_the_marker_is_owner_settled() {
    let host = linked_host();
    let (client, spki) = generate_test_p256();
    // A #2840 H2 row with its enrollment request, as a registry written
    // before `ceilingCappedDevices` existed stores it.
    host.seed_view_only_device("h2", &spki, "h2-credential", Some("123456"), false);
    let on_disk = std::fs::read_to_string(host.dir.path().join("remote/devices.json")).unwrap();
    assert!(!on_disk.contains("ceilingCappedDevices"), "{on_disk}");
    let (mut ch, payload) = host.grant_payload(&client, &spki, 72639723);
    let (device, reply) = ch.authenticate_with_legacy_token(&payload, None, Access::FullControl).unwrap();
    assert_eq!(device.access, Access::ViewOnly);
    assert!(reply.changes_requested, "the request still waits for the owner");
    assert_eq!(host.stored_access("h2"), Access::ViewOnly);
}

#[test]
fn stored_credential_never_raises_access_even_after_a_relink() {
    let host = linked_host();
    let (client, spki) = generate_test_p256();
    host.seed_view_only_device("capped", &spki, "capped-credential", None, true);
    let (mut ch, payload) = host.credential_payload(&client, &spki, "capped-credential");
    let (device, reply) = ch.authenticate_with_legacy_token(&payload, None, Access::FullControl).unwrap();
    assert_eq!(device.access, Access::ViewOnly);
    assert_eq!(reply.device.access, troupe_protocol::ws::DeviceAccess::ViewOnly);

    // The owner relinks the host to another account: the old account's grant
    // is refused and the stored credential still raises nothing.
    let mut config = ConnectConfigFile::load_or_default(host.dir.path());
    config.github_user_id = Some(4242);
    config.save(host.dir.path()).unwrap();
    let (mut ch, payload) = host.grant_payload(&client, &spki, 72639723);
    assert_eq!(
        ch.authenticate_with_legacy_token(&payload, None, Access::FullControl).unwrap_err(),
        ChallengeError::InvalidSecret
    );
    let (mut ch, payload) = host.credential_payload(&client, &spki, "capped-credential");
    let (device, _) = ch.authenticate_with_legacy_token(&payload, None, Access::FullControl).unwrap();
    assert_eq!(device.access, Access::ViewOnly);

    // Unlinked: same answer.
    config.linked = false;
    config.save(host.dir.path()).unwrap();
    let (mut ch, payload) = host.credential_payload(&client, &spki, "capped-credential");
    let (device, _) = ch.authenticate_with_legacy_token(&payload, None, Access::FullControl).unwrap();
    assert_eq!(device.access, Access::ViewOnly);
    assert_eq!(host.stored_access("capped"), Access::ViewOnly);
}

#[test]
fn ceiling_capped_device_is_not_raised_while_approval_is_required() {
    let host = linked_host();
    let (client, spki) = generate_test_p256();
    host.seed_view_only_device("gated", &spki, "gated-credential", None, true);
    let mut registry = DeviceRegistry::load(host.dir.path()).unwrap();
    registry.require_approval = true;
    registry.save(host.dir.path()).unwrap();
    let (mut ch, payload) = host.grant_payload(&client, &spki, 72639723);
    let (device, _) = ch.authenticate_with_legacy_token(&payload, None, Access::FullControl).unwrap();
    assert_eq!(device.access, Access::ViewOnly);
    assert_eq!(host.stored_access("gated"), Access::ViewOnly);
}

#[test]
fn revoked_or_rejected_capped_devices_are_refused_not_raised() {
    let host = linked_host();
    for (id, revoke) in [("revoked", true), ("rejected", false)] {
        let (client, spki) = generate_test_p256();
        host.seed_view_only_device(id, &spki, &format!("{id}-credential"), None, true);
        let mut registry = DeviceRegistry::load(host.dir.path()).unwrap();
        let row = registry.devices.iter_mut().find(|device| device.id == id).unwrap();
        if revoke {
            row.revoked = true;
        } else {
            row.approval = crate::web::auth::registry::Approval::Rejected;
        }
        registry.save(host.dir.path()).unwrap();
        let (mut ch, payload) = host.grant_payload(&client, &spki, 72639723);
        assert!(ch.authenticate_with_legacy_token(&payload, None, Access::FullControl).is_err(), "{id}");
        assert_eq!(host.stored_access(id), Access::ViewOnly, "{id}");
    }
}

#[test]
fn owner_set_view_only_device_is_never_upgraded() {
    let host = linked_host();
    let (client, spki) = generate_test_p256();
    host.seed_view_only_device("owner-set", &spki, "owner-set-credential", None, false);
    let (mut ch, payload) = host.credential_payload(&client, &spki, "owner-set-credential");
    let (device, _) = ch.authenticate_with_legacy_token(&payload, None, Access::FullControl).unwrap();
    assert_eq!(device.access, Access::ViewOnly);
    let (mut ch, payload) = host.grant_payload(&client, &spki, 72639723);
    let (device, reply) = ch.authenticate_with_legacy_token(&payload, None, Access::FullControl).unwrap();
    assert_eq!(device.access, Access::ViewOnly);
    assert_eq!(reply.approval_code, None);
    assert_eq!(host.stored_access("owner-set"), Access::ViewOnly);
}

#[test]
fn a_new_connect_device_gets_approving_off_while_another_one_is_turned_off() {
    use crate::web::auth::devices::set_device_can_approve;
    use crate::web::host_policy::RemotePolicy;
    let dir = tempfile::tempdir().unwrap();
    let auth = crate::web::auth::principal::RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    let sign_in = |spki: &str| {
        auth.enroll_connect_device(spki, None, None, Access::FullControl, 1_700_000_000_000, RemotePolicy::Unrestricted)
            .unwrap()
            .device
    };
    let new_key = || generate_test_p256().1;

    let first_key = new_key();
    let first = sign_in(&first_key);
    assert!(first.may_approve() && first.can_approve.is_none(), "no device is off yet");
    set_device_can_approve(&auth, &first.id, false).unwrap();

    let second = sign_in(&new_key());
    assert_eq!(second.access, Access::FullControl);
    assert_eq!(second.can_approve, Some(false), "a new browser profile does not get approving back");
    assert_eq!(sign_in(&first_key).can_approve, Some(false), "the same key keeps its setting");

    // The owner's way back: the host turns each device on again.
    assert!(set_device_can_approve(&auth, &second.id, true).unwrap().can_approve);
    assert_eq!(sign_in(&new_key()).can_approve, Some(false), "the first device is still off");
    // Bound first, so the read lock is gone before the writes below.
    let devices = auth.registry.read().devices.clone();
    for device in devices {
        set_device_can_approve(&auth, &device.id, true).unwrap();
    }
    assert!(sign_in(&new_key()).may_approve(), "no Connect device is off any more");

    // Removing the device that is off does not lift it.
    set_device_can_approve(&auth, &first.id, false).unwrap();
    auth.registry.write().revoke(auth.dir(), &first.id).unwrap();
    assert_eq!(sign_in(&new_key()).can_approve, Some(false));
}
