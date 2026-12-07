#[cfg(unix)]
#[test]
fn remote_dir_is_owner_only_and_writable_dirs_are_rejected() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let remote = super::remote(dir.path()).unwrap();
    assert_eq!(
        std::fs::metadata(&remote).unwrap().permissions().mode() & 0o777,
        0o700
    );

    std::fs::set_permissions(&remote, std::fs::Permissions::from_mode(0o770)).unwrap();
    assert!(matches!(super::remote(dir.path()), Err(super::Error::UnsafePath)));

    let state = tempfile::tempdir().unwrap();
    std::fs::set_permissions(state.path(), std::fs::Permissions::from_mode(0o775)).unwrap();
    assert!(matches!(super::remote(state.path()), Err(super::Error::UnsafePath)));
}

#[test]
#[cfg(unix)]
fn remote_race_winner_validation_rejects_symlink() {
    let dir = tempfile::tempdir().unwrap();
    let target = tempfile::tempdir().unwrap();
    let remote = dir.path().join("remote");
    std::os::unix::fs::symlink(target.path(), &remote).unwrap();

    assert!(matches!(super::validate_dir(&remote), Err(super::Error::UnsafePath)));
}
