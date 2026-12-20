#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Home-folder hardening: parked-folder listing never follows a link,
//! parking re-checks its paths, MEMORY.md creation never clobbers, and a
//! parked name blocks every member id that could own it.

use super::*;
use crate::crew::model::MemberId;

fn id(raw: &str) -> MemberId {
    MemberId::parse(raw).unwrap()
}

#[cfg(unix)]
#[test]
fn parked_names_do_not_follow_a_let_go_link_or_read_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let homes = CrewHomes::new(dir.path().join("crew"));
    std::fs::create_dir_all(homes.root()).unwrap();
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(outside.join("ana-1700000000000")).unwrap();
    std::os::unix::fs::symlink(&outside, homes.root().join(LET_GO_DIR)).unwrap();
    assert!(homes.parked_names().unwrap().is_empty());

    let file_homes = CrewHomes::new(dir.path().join("file-crew"));
    std::fs::create_dir_all(file_homes.root()).unwrap();
    std::fs::write(file_homes.root().join(LET_GO_DIR), "not a folder").unwrap();
    assert!(file_homes.parked_names().unwrap().is_empty());
}

#[cfg(unix)]
#[test]
fn park_refuses_a_member_folder_that_is_a_link() {
    let dir = tempfile::tempdir().unwrap();
    let homes = CrewHomes::new(dir.path().join("crew"));
    let ana = id("ana");
    homes.ensure(&ana, Some("Private role.")).unwrap();
    let home = homes.home_dir(&ana);
    std::fs::remove_dir_all(&home).unwrap();
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, &home).unwrap();

    let name = "ana-1700000000000";
    assert!(homes.park(&ana, name).is_err());
    assert!(
        std::fs::symlink_metadata(&home).unwrap().is_symlink(),
        "the link was not moved"
    );
    assert!(!homes.parked_dir(name).exists());
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
}

#[cfg(unix)]
#[test]
fn creating_memory_does_not_replace_a_dangling_link() {
    let dir = tempfile::tempdir().unwrap();
    let homes = CrewHomes::new(dir.path().join("crew"));
    let ana = id("ana");
    let home = homes.checked_home(&ana).unwrap();
    let memory = home.join(MEMORY_FILE);
    std::os::unix::fs::symlink(dir.path().join("missing-target"), &memory).unwrap();

    homes.ensure(&ana, None).unwrap();
    assert!(
        std::fs::symlink_metadata(&memory).unwrap().is_symlink(),
        "create_new sees the link itself and never replaces it"
    );
}

#[test]
fn a_parked_name_blocks_every_id_that_could_own_it() {
    let ana = id("ana");
    let ana_2 = id("ana-2");
    for name in ["ana-2-1700000000000", "ana-2-17"] {
        assert!(parked_name_blocks(&ana_2, name), "{name}");
        assert!(parked_name_blocks(&ana, name), "{name}");
    }
    assert!(
        parked_name_blocks(&ana, "ana-17"),
        "a short stamp is a stamp"
    );
    assert!(
        parked_name_blocks(&ana, "ana-old"),
        "a name with no owner blocks its prefix"
    );
    assert!(
        !parked_name_blocks(&ana, "ana-bob-17"),
        "a name that belongs to ana-bob leaves ana free"
    );
    assert!(!parked_name_blocks(&ana, "anabel-17"));
    assert!(!parked_name_blocks(&ana, "ana"));
}
