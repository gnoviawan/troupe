//! The files of the skills in the home of the member, and a record that is not
//! as this host wrote it.

use super::*;

#[test]
fn a_start_writes_the_files_a_crash_or_a_person_left_out() {
    let mut ana = ana();
    let id = ana.is_taught("One");
    let first = read(&ana.file());
    let hash = ana.saved()["skills"][0]["fileHash"].clone();
    ana.writes_over(&id, 1, &["Two"]).unwrap();
    let second = read(&ana.file());
    let saved = ana.saved();
    assert_ne!(
        saved["skills"][0]["fileHash"], hash,
        "it says which file is ours"
    );

    // The record was saved and its file was not.
    ana.saves(saved, |saved| saved["skills"][0]["fileHash"] = hash);
    std::fs::write(ana.file(), &first).unwrap();
    ana.restarts();
    assert_eq!(read(&ana.file()), second);
    assert!(!ana.reads(&id).skill.file_changed);

    std::fs::remove_dir_all(ana.home().join("skills")).unwrap();
    ana.restarts();
    assert_eq!(read(&ana.file()), second);
}

#[test]
fn a_skill_gets_a_folder_that_every_computer_can_have() {
    let ana = ana();
    for (name, folder) in [
        ("Aux", "aux-skill"),
        ("Com1", "com1-skill"),
        ("Shop", "shop"),
    ] {
        let taught = ana.writes_new(name, &["One"]).unwrap();
        assert_eq!(taught.skill.path, format!("skills/{folder}"));
    }
}

#[test]
fn a_file_changed_outside_does_not_count_until_a_person_takes_it() {
    let ana = ana();
    let id = ana.is_taught("Open the list");
    let ours = read(&ana.file());
    let theirs = ours.replace("1. Open the list\n", "1. Open the list\n2. Pay Bob\n");
    std::fs::write(ana.file(), &theirs).unwrap();

    let seen = ana.reads(&id);
    assert!(seen.skill.file_changed);
    assert_eq!(seen.file_text.as_deref(), Some(theirs.as_str()));
    assert_eq!(ana.steps(&id), ["Open the list"]);
    ana.sets(&id, Some(false), None).unwrap();
    assert_eq!(read(&ana.file()), theirs, "nobody's words are written over");

    let kept_ours = ana.takes_file(&id, false).unwrap();
    assert!(!kept_ours.skill.file_changed);
    assert_eq!(read(&ana.file()), ours);

    std::fs::write(ana.file(), &theirs).unwrap();
    ana.store.look_at_skill_files();
    assert!(ana.skills().skills[0].file_changed);
    let taken = ana.takes_file(&id, true).unwrap();
    assert!(!taken.skill.file_changed);
    assert_eq!(ana.steps(&id), ["Open the list", "Pay Bob"]);
    assert_eq!(ana.newest_change().added, ["Pay Bob"]);

    std::fs::write(ana.file(), "# Friday invoices\n\n## Songs\n\n- La\n").unwrap();
    let refused = why(ana.takes_file(&id, true));
    assert_eq!(refused.reason, CrewSkillRefusal::UnreadableFile);
    assert_eq!(ana.steps(&id), ["Open the list", "Pay Bob"]);
}

#[test]
fn a_yes_counts_only_for_the_file_that_was_seen() {
    let ana = ana();
    let id = ana.is_taught("One");
    let ours = read(&ana.file());
    std::fs::write(ana.file(), ours.replace("One", "Seen")).unwrap();
    let seen = ana.reads(&id).file_hash;
    assert!(seen.is_some());
    let newer = ours.replace("One", "Not seen");
    std::fs::write(ana.file(), &newer).unwrap();

    for take in [true, false] {
        let refused = why(ana.takes_seen(&id, take, seen.clone()));
        assert_eq!(refused.reason, CrewSkillRefusal::ChangedSince);
        let now = refused.current.unwrap();
        assert_eq!(now.file_text.as_deref(), Some(newer.as_str()));
        assert_eq!(read(&ana.file()), newer);
        assert_eq!(ana.steps(&id), ["One"]);
    }
    ana.takes_file(&id, true).unwrap();
    assert_eq!(ana.steps(&id), ["Not seen"]);
}

#[test]
fn a_start_removes_the_file_of_a_skill_that_was_deleted_before_a_crash() {
    let mut ana = ana();
    let id = ana.is_taught("One");
    let file = read(&ana.file());
    ana.store.delete_skill(&Ana::asked(&id)).unwrap();
    ana.saves(ana.saved(), |saved| {
        let aside = &mut saved["changes"][1]["words"]["aside"];
        assert_eq!(aside["slug"], "", "its file is gone");
        aside["slug"] = "friday-invoices".into();
    });
    std::fs::create_dir_all(ana.file().parent().unwrap()).unwrap();
    std::fs::write(ana.file(), file).unwrap();
    ana.restarts();
    assert!(!ana.file().exists());
    let again = ana.writes_new("Friday invoices", &["One"]).unwrap();
    assert_eq!(again.skill.path, "skills/friday-invoices");
}

#[test]
fn deleting_a_skill_leaves_a_file_that_somebody_else_changed() {
    let ana = ana();
    let id = ana.is_taught("One");
    std::fs::write(ana.file(), "mine").unwrap();
    let deleted = ana.store.delete_skill(&Ana::asked(&id)).unwrap();
    assert_eq!(read(&ana.file()), "mine");
    ana.undoes(&deleted.id, true).unwrap();
    assert_eq!(read(&ana.file()), "mine");
    let path = format!("skills/friday-invoices-{}", &id[..8]);
    assert_eq!(ana.reads(&id).skill.path, path);
}

#[cfg(unix)]
#[test]
fn nothing_is_written_through_a_link() {
    for link in ["skills", "skills/friday-invoices", FILE] {
        let ana = ana();
        let id = ana.is_taught("One");
        let outside = tempfile::tempdir().unwrap();
        let mut to = outside.path().to_path_buf();
        std::fs::remove_dir_all(ana.home().join("skills")).unwrap();
        let at = ana.home().join(link);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        if link == FILE {
            to.push("theirs");
            std::fs::write(&to, "theirs").unwrap();
        }
        std::os::unix::fs::symlink(&to, &at).unwrap();

        let written = ana.writes_over(&id, 1, &["Two"]).unwrap();
        assert!(written.skill.file_changed, "{link}");
        assert_eq!(written.file_hash, None, "{link}");
        let left = ana.takes_file(&id, false).unwrap().skill;
        // Below a linked `skills` no folder is ours. Else it gets another one.
        assert_eq!(left.file_changed, link == "skills", "{link}");
        if !left.file_changed {
            let file = ana.home().join(left.path).join("SKILL.md");
            assert!(read(&file).contains("1. Two"));
        }
        assert!(at.is_symlink(), "{link}");
        if link == FILE {
            assert_eq!(read(&to), "theirs");
        } else {
            assert_eq!(std::fs::read_dir(&to).unwrap().count(), 0, "{link}");
        }
    }
}

#[test]
fn a_record_that_cannot_be_read_gives_way_to_the_files() {
    let mut ana = ana();
    ana.writes_new("Friday invoices", &["One"]).unwrap();
    std::fs::write(ana.record(), "{ not a record").unwrap();
    ana.restarts();

    let skill = ana.skills().skills.remove(0);
    assert!(!skill.on && skill.file_changed);
    assert_eq!(skill.from.by, CrewNoteBy::Unclear);
    assert_eq!(ana.steps(&skill.id), ["One"]);
    let folder = std::fs::read_dir(ana.dir.path().join(DIR_NAME)).unwrap();
    let mut copies = folder
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.to_string_lossy().contains(".corrupt-"));
    assert_eq!(read(&copies.next().unwrap()), "{ not a record");

    ana.takes_file(&skill.id, true).unwrap();
    ana.sets(&skill.id, Some(true), None).unwrap();
    ana.restarts();
    let skill = ana.skills().skills.remove(0);
    assert!(skill.on && !skill.file_changed);
}

#[test]
fn a_lost_record_does_not_let_a_skill_out_of_its_private_group() {
    let mut ana = ana();
    ana.group(true);
    let place = CrewPlace::Group {
        id: "shop".to_string(),
    };
    ana.learns(Lesson::Save(draft(None, &["One"], place)));
    std::fs::write(ana.record(), "{ not a record").unwrap();
    ana.restarts();
    let skill = ana.skills().skills.remove(0);
    assert_eq!(skill.only_in.as_deref(), Some("shop"));

    ana.takes_file(&skill.id, true).unwrap();
    ana.group(false);
    assert_eq!(ana.skills().skills[0].only_in, None, "it follows the group");
    assert!(!read(&ana.file()).contains("only-in"));
    assert!(!ana.skills().skills[0].file_changed);
}

#[test]
fn a_record_of_a_newer_troupe_is_never_written() {
    let mut ana = ana();
    let newer = r#"{"schemaVersion":99,"skills":"in some new way"}"#;
    std::fs::create_dir_all(ana.dir.path().join(DIR_NAME)).unwrap();
    std::fs::write(ana.record(), newer).unwrap();
    ana.restarts();
    let refused = ana.writes_new("Friday invoices", &["One"]).unwrap_err();
    assert_eq!(refused.code(), "CREW_READ_ONLY");
    assert_eq!(ana.skills().read_only, Some(true));
    ana.group(true);
    assert_eq!(read(&ana.record()), newer);
}
