use super::answer_token::{AnswerAuthority, TokenError, ANSWER_TOKEN_TTL_MS};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine as _};

fn mint(authority: &AnswerAuthority, now: u64) -> String {
    authority
        .mint_at("host-1", "perm-1", "device-1", Some("allow"), Some("reject"), now)
        .unwrap()
}

#[test]
fn a_valid_token_round_trips_and_expires() {
    let dir = tempfile::tempdir().unwrap();
    let authority = AnswerAuthority::new(dir.path().to_path_buf());
    let token = mint(&authority, 1_000);
    let claims = authority.verify_at(&token, 1_001).unwrap();
    assert_eq!(claims.host_id, "host-1");
    assert_eq!(claims.request_id, "perm-1");
    assert_eq!(claims.device_id, "device-1");
    assert_eq!(claims.allow_option_id.as_deref(), Some("allow"));
    assert_eq!(claims.reject_option_id.as_deref(), Some("reject"));
    assert_eq!(claims.expires_at, 1_000 + ANSWER_TOKEN_TTL_MS);
    assert_eq!(
        authority.verify_at(&token, claims.expires_at).unwrap_err(),
        TokenError::Expired
    );
}

#[test]
fn a_modified_or_wrong_host_secret_token_is_invalid() {
    let dir = tempfile::tempdir().unwrap();
    let authority = AnswerAuthority::new(dir.path().to_path_buf());
    let token = mint(&authority, 1_000);
    let mut tampered = token.clone();
    tampered.push('x');
    assert_eq!(
        authority.verify_at(&tampered, 1_001).unwrap_err(),
        TokenError::Invalid
    );

    let other_dir = tempfile::tempdir().unwrap();
    let other = AnswerAuthority::new(other_dir.path().to_path_buf());
    assert_eq!(
        other.verify_at(&token, 1_001).unwrap_err(),
        TokenError::Invalid
    );
}

#[test]
fn changing_the_bound_device_invalidates_the_token() {
    let dir = tempfile::tempdir().unwrap();
    let authority = AnswerAuthority::new(dir.path().to_path_buf());
    let token = mint(&authority, 1_000);
    let parts: Vec<&str> = token.split('.').collect();
    assert_eq!(parts.len(), 3);
    let payload = String::from_utf8(B64.decode(parts[1]).unwrap()).unwrap();
    let wrong_device = payload.replace("device-1", "device-2");
    assert_ne!(wrong_device, payload);
    let tampered = format!("{}.{}.{}", parts[0], B64.encode(wrong_device), parts[2]);
    assert_eq!(
        authority.verify_at(&tampered, 1_001).unwrap_err(),
        TokenError::Invalid
    );
}

#[test]
fn a_spent_token_cannot_be_replayed_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let authority = AnswerAuthority::new(dir.path().to_path_buf());
    let token = mint(&authority, 1_000);
    let expires = authority.verify_at(&token, 1_001).unwrap().expires_at;
    authority.consume(&token, expires, 1_001).unwrap();
    assert_eq!(
        authority.consume(&token, expires, 1_002).unwrap_err(),
        TokenError::Replay
    );

    let stored = std::fs::read_to_string(dir.path().join("remote/push-answer.json")).unwrap();
    assert!(!stored.contains(&token), "only token fingerprints are stored");
    assert!(!stored.contains("perm-1"), "claims are not stored");

    let reopened = AnswerAuthority::new(dir.path().to_path_buf());
    assert_eq!(
        reopened.consume(&token, expires, 1_003).unwrap_err(),
        TokenError::Replay
    );
}

#[cfg(unix)]
#[test]
fn a_post_rename_sync_failure_still_cannot_replay_the_token() {
    let dir = tempfile::tempdir().unwrap();
    let authority = AnswerAuthority::new(dir.path().to_path_buf());
    let token = mint(&authority, 1_000);
    let expires = authority.verify_at(&token, 1_001).unwrap().expires_at;
    crate::web::auth::persistence::fail_next_directory_sync();
    authority.consume(&token, expires, 1_001).unwrap();
    assert_eq!(
        authority.consume(&token, expires, 1_002).unwrap_err(),
        TokenError::Replay
    );
}

#[cfg(unix)]
#[test]
fn the_authority_file_is_owner_only() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let authority = AnswerAuthority::new(dir.path().to_path_buf());
    mint(&authority, 1_000);
    let mode = std::fs::metadata(dir.path().join("remote/push-answer.json"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
}
