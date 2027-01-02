use super::*;

#[test]
fn parse_opencode_major_accepts_plain_and_prefixed_v2() {
    assert_eq!(parse_opencode_major("2.0.25"), Some(2));
    assert_eq!(parse_opencode_major("v2.0.25"), Some(2));
    assert_eq!(parse_opencode_major("opencode 2.0.25\n"), Some(2));
    assert!(is_opencode_v2("2.0.25"));
    assert!(is_opencode_v2("v2.0.25"));
}

#[test]
fn parse_opencode_major_rejects_v1_and_empty() {
    assert_eq!(parse_opencode_major("1.18.30"), Some(1));
    assert!(!is_opencode_v2("1.18.30"));
    assert!(!is_opencode_v2("v1.18.35"));
    assert_eq!(parse_opencode_major(""), None);
    assert_eq!(parse_opencode_major("   \n"), None);
    assert_eq!(parse_opencode_major("opencode"), None);
    assert!(!is_opencode_v2(""));
}

#[test]
fn the_full_version_is_read() {
    assert_eq!(
        parse_opencode_version("opencode v2.7.0\n").as_deref(),
        Some("2.7.0")
    );
    assert_eq!(
        parse_opencode_version("1.18.30").as_deref(),
        Some("1.18.30")
    );
    assert_eq!(
        parse_opencode_version("opencode v2.8.0-beta.1").as_deref(),
        Some("2.8.0-beta.1")
    );
    assert_eq!(parse_opencode_version("opencode local"), None);
    assert_eq!(parse_opencode_version("2.0<script>"), None);
}

#[test]
fn only_a_known_version_before_2_is_old() {
    assert!(is_before_v2("1.18.30"));
    assert!(is_before_v2("0.15.0"));
    assert!(!is_before_v2("2.0.25"));
    assert!(!is_before_v2("3.0.0"));
    assert!(!is_before_v2(""));
}

#[cfg(unix)]
fn fake(dir: &Path, folder: &str, prints: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let folder = dir.join(folder);
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("opencode");
    std::fs::write(&path, format!("#!/bin/sh\necho '{prints}'\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[cfg(unix)]
fn path_of(programs: &[&Path]) -> String {
    let dirs = programs.iter().map(|program| program.parent().unwrap());
    std::env::join_paths(dirs).unwrap().into_string().unwrap()
}

#[cfg(unix)]
#[test]
fn the_probe_looks_past_a_1x_first_match() {
    let dir = tempfile::tempdir().unwrap();
    let old = fake(dir.path(), "a", "1.18.30");
    let new = fake(dir.path(), "b", "opencode v2.7.0");
    let read = |path: &Path| {
        let script = std::fs::read_to_string(path).unwrap();
        Ok(script.split('\'').nth(1).unwrap().to_string())
    };
    let found = first_v2(candidates_in(&path_of(&[&old, &new]), None), read);
    assert_eq!(
        found,
        Some(ExternalOpenCode {
            path: new,
            version: "2.7.0".to_string()
        })
    );
}

#[cfg(unix)]
#[test]
fn candidates_are_distinct_and_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let first = fake(dir.path(), "a", "1.0.0");
    let link = dir.path().join("link");
    std::fs::create_dir_all(&link).unwrap();
    std::os::unix::fs::symlink(&first, link.join("opencode")).unwrap();
    let linked = link.join("opencode");
    assert_eq!(
        candidates_in(&path_of(&[&first, &linked, &first]), None),
        vec![first]
    );

    let many: Vec<PathBuf> = (0..6)
        .map(|n| fake(dir.path(), &format!("d{n}"), "1.0.0"))
        .collect();
    let home = fake(dir.path(), "home/.opencode/bin", "opencode v2.7.0");
    let refs: Vec<&Path> = many.iter().map(PathBuf::as_path).collect();
    let found = candidates_in(&path_of(&refs), Some(dir.path().join("home")));
    assert_eq!(found.len(), MAX_PATH_CANDIDATES + 1);
    assert_eq!(found.last(), Some(&home));
}
