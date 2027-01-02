use std::fs;
use std::path::{Path, PathBuf};

use super::{ensure_links, remove_links, OPTIONAL_DIRS, SHARED_DIRS, SHARED_FILES};

struct Homes {
    _root: tempfile::TempDir,
    shared: PathBuf,
    account: PathBuf,
}

fn homes() -> Homes {
    let root = tempfile::tempdir().unwrap();
    let shared = root.path().join("shared");
    let account = root.path().join("account");
    fs::create_dir_all(&shared).unwrap();
    fs::create_dir_all(&account).unwrap();
    Homes {
        _root: root,
        shared,
        account,
    }
}

fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

fn write(path: &Path, contents: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

#[test]
fn skills_and_rules_are_created_in_the_shared_home() {
    let h = homes();
    assert_eq!(ensure_links(&h.shared, &h.account).unwrap(), 0);
    for name in ["skills", "rules"] {
        assert!(h.shared.join(name).is_dir(), "{name}");
        assert!(is_link(&h.account.join(name)), "{name}");
    }
}

#[test]
fn the_agents_dir_is_shared_when_it_exists() {
    let h = homes();
    ensure_links(&h.shared, &h.account).unwrap();
    assert!(!h.account.join("agents").exists());
    write(&h.shared.join("agents/reviewer.toml"), "name = 'r'");
    assert_eq!(ensure_links(&h.shared, &h.account).unwrap(), 0);
    assert!(is_link(&h.account.join("agents")));
    assert!(h.account.join("agents/reviewer.toml").is_file());
    remove_links(&h.account);
    assert!(!is_link(&h.account.join("agents")));
    assert!(h.shared.join("agents/reviewer.toml").is_file());
}

#[cfg(unix)]
#[test]
fn override_instructions_and_hooks_are_shared() {
    let h = homes();
    for name in ["AGENTS.override.md", "hooks.json"] {
        write(&h.shared.join(name), "{}");
    }
    assert_eq!(ensure_links(&h.shared, &h.account).unwrap(), 0);
    for name in ["AGENTS.override.md", "hooks.json"] {
        assert_eq!(
            fs::read_link(h.account.join(name)).unwrap(),
            h.shared.join(name)
        );
    }
    remove_links(&h.account);
    assert!(!is_link(&h.account.join("hooks.json")));
    assert!(h.shared.join("hooks.json").is_file());
}

#[test]
fn auth_and_sqlite_files_are_never_shared() {
    let h = homes();
    let private = [
        "auth.json",
        "state_5.sqlite",
        "state_5.sqlite-wal",
        "logs_2.sqlite",
        "memories_1.sqlite",
        "installation_id",
    ];
    for name in private {
        write(&h.shared.join(name), "private");
    }
    ensure_links(&h.shared, &h.account).unwrap();
    for name in private {
        assert!(
            fs::symlink_metadata(h.account.join(name)).is_err(),
            "{name}"
        );
    }
    for name in SHARED_DIRS.iter().chain(OPTIONAL_DIRS).chain(SHARED_FILES) {
        assert!(!name.contains("sqlite") && !name.contains("auth"), "{name}");
    }
}

#[cfg(unix)]
mod skills {
    use super::*;

    fn age(path: &Path) {
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(old)
            .unwrap();
    }

    fn old(path: &Path, contents: &str) {
        write(path, contents);
        age(path);
    }

    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap()
    }

    fn leftovers(account: &Path) -> Vec<PathBuf> {
        fs::read_dir(account)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                let name = path.file_name().unwrap().to_string_lossy();
                name.starts_with("skills.")
            })
            .collect()
    }

    #[test]
    fn a_private_skills_dir_with_only_system_skills_becomes_a_link() {
        let h = homes();
        old(&h.shared.join("skills/.system/a/SKILL.md"), "new");
        old(&h.account.join("skills/.system/a/SKILL.md"), "old");
        assert_eq!(ensure_links(&h.shared, &h.account).unwrap(), 0);
        assert!(is_link(&h.account.join("skills")));
        assert_eq!(read(&h.shared.join("skills/.system/a/SKILL.md")), "new");
        let names: Vec<_> = fs::read_dir(h.shared.join("skills/.system/a"))
            .unwrap()
            .collect();
        assert_eq!(names.len(), 1, "no backup copies of system skills");
        assert!(leftovers(&h.account).is_empty());
    }

    #[test]
    fn user_skills_move_into_the_shared_dir() {
        use std::os::unix::fs::PermissionsExt;
        let h = homes();
        old(&h.account.join("skills/.system/a/SKILL.md"), "system");
        old(&h.account.join("skills/mine/SKILL.md"), "mine");
        let script = h.account.join("skills/mine/run.sh");
        old(&script, "#!/bin/sh\n");
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        let outside = h.account.parent().unwrap().join("outside");
        write(&outside.join("SKILL.md"), "outside");
        std::os::unix::fs::symlink(&outside, h.account.join("skills/linked")).unwrap();

        assert_eq!(ensure_links(&h.shared, &h.account).unwrap(), 0);
        assert!(is_link(&h.account.join("skills")));
        assert_eq!(read(&h.shared.join("skills/mine/SKILL.md")), "mine");
        let mode = fs::metadata(h.shared.join("skills/mine/run.sh"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o755);
        assert_eq!(
            fs::read_link(h.shared.join("skills/linked")).unwrap(),
            outside
        );
        assert_eq!(read(&outside.join("SKILL.md")), "outside");
        assert!(leftovers(&h.account).is_empty());
    }

    #[test]
    fn a_clashing_user_skill_is_kept_beside_the_link() {
        let h = homes();
        write(&h.shared.join("skills/same/SKILL.md"), "same");
        old(&h.account.join("skills/same/SKILL.md"), "same");
        write(&h.shared.join("skills/clash/SKILL.md"), "shared");
        old(&h.account.join("skills/clash/SKILL.md"), "private");
        old(&h.account.join("skills/clash/extra.md"), "extra");

        assert_eq!(ensure_links(&h.shared, &h.account).unwrap(), 0);
        assert!(is_link(&h.account.join("skills")));
        assert_eq!(read(&h.shared.join("skills/clash/SKILL.md")), "shared");
        assert!(!h.shared.join("skills/clash/extra.md").exists());
        let kept = leftovers(&h.account);
        assert_eq!(kept.len(), 1);
        assert_eq!(read(&kept[0].join("clash/SKILL.md")), "private");
        assert_eq!(read(&kept[0].join("clash/extra.md")), "extra");
        assert!(!kept[0].join("same").exists());
    }

    #[test]
    fn a_recently_changed_user_skill_waits() {
        let h = homes();
        write(&h.account.join("skills/mine/SKILL.md"), "mine");
        assert_eq!(ensure_links(&h.shared, &h.account).unwrap(), 1);
        assert!(!is_link(&h.account.join("skills")));
        assert_eq!(read(&h.account.join("skills/mine/SKILL.md")), "mine");
    }

    #[test]
    fn a_relative_link_keeps_its_target() {
        let h = homes();
        let root = h.account.parent().unwrap();
        write(&root.join("repo/skill/SKILL.md"), "repo");
        let account = root.join("accounts/one");
        fs::create_dir_all(account.join("skills")).unwrap();
        std::os::unix::fs::symlink("../../../repo/skill", account.join("skills/linked")).unwrap();
        assert_eq!(ensure_links(&h.shared, &account).unwrap(), 0);
        assert_eq!(read(&h.shared.join("skills/linked/SKILL.md")), "repo");
    }

    #[test]
    fn an_interrupted_migration_finishes() {
        let h = homes();
        old(&h.account.join("skills.migrating/mine/SKILL.md"), "mine");
        assert_eq!(ensure_links(&h.shared, &h.account).unwrap(), 0);
        assert_eq!(read(&h.shared.join("skills/mine/SKILL.md")), "mine");
        assert!(leftovers(&h.account).is_empty());
    }

    #[test]
    fn other_private_dirs_stay_private() {
        let h = homes();
        old(&h.account.join("rules/default.rules"), "rule");
        assert_eq!(ensure_links(&h.shared, &h.account).unwrap(), 1);
        assert!(!is_link(&h.account.join("rules")));
    }
}
