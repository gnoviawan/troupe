use super::{Docs, Draft, Effect, Event, Load, Read, Unavailable, sha256_hex, step};
use troupe_editor::Command;

const PATH: &str = "/p/src/main.rs";

fn read(content: &str, modified_at: f64) -> Read {
    Read { content: content.to_owned(), modified_at, content_hash: Some(sha256_hex(content)) }
}

fn open(docs: &mut Docs, draft: Option<Draft>, disk: Read) {
    let fx = step(docs, Event::Open { path: PATH.into(), draft }, 0.0);
    assert_eq!(fx, [Effect::Read { path: PATH.into() }]);
    step(docs, Event::Loaded { path: PATH.into(), result: Ok(disk) }, 0.0);
}

fn type_text(docs: &mut Docs, text: &str) {
    let doc = docs.docs.get_mut(PATH).unwrap();
    doc.editor.apply(Command::Move { motion: troupe_editor::Motion::DocEnd, extend: false }, 0.0);
    doc.editor.apply(Command::Insert(text.into()), 0.0);
}

#[test]
fn a_save_writes_with_the_hash_it_read_and_marks_the_file_clean() {
    let mut docs = Docs::default();
    open(&mut docs, None, read("fn main() {}\n", 1.0));
    assert!(!docs.docs[PATH].is_dirty());
    type_text(&mut docs, "// x\n");
    assert!(docs.docs[PATH].is_dirty());
    let fx = step(&mut docs, Event::Save { path: PATH.into() }, 5.0);
    let content = "fn main() {}\n// x\n".to_owned();
    assert_eq!(
        fx,
        [Effect::Write { path: PATH.into(), content: content.clone(), expected: Some(sha256_hex("fn main() {}\n")) }]
    );
    assert!(step(&mut docs, Event::Save { path: PATH.into() }, 5.0).is_empty(), "one write at a time");
    let fx = step(&mut docs, Event::Written { path: PATH.into(), content: content.clone(), result: Ok(()) }, 9.0);
    assert!(fx.contains(&Effect::Saved { path: PATH.into(), clean: true, wrote: true }));
    let doc = &docs.docs[PATH];
    assert!(!doc.is_dirty());
    assert_eq!(doc.hash.as_deref(), Some(sha256_hex(&content).as_str()));
}

#[test]
fn a_clean_file_saves_without_writing() {
    let mut docs = Docs::default();
    open(&mut docs, None, read("a", 1.0));
    assert_eq!(step(&mut docs, Event::Save { path: PATH.into() }, 0.0), [Effect::Saved { path: PATH.into(), clean: true, wrote: false }]);
}

#[test]
fn a_refused_save_raises_the_external_change_and_overwrite_drops_the_precondition() {
    let mut docs = Docs::default();
    open(&mut docs, None, read("a", 1.0));
    type_text(&mut docs, "b");
    step(&mut docs, Event::Save { path: PATH.into() }, 0.0);
    let refused = Err(("PRECONDITION_FAILED".to_owned(), "changed".to_owned()));
    let fx = step(&mut docs, Event::Written { path: PATH.into(), content: "ab".into(), result: refused }, 0.0);
    assert!(fx.contains(&Effect::ExternalChange { path: PATH.into() }));
    assert!(docs.docs[PATH].external_conflict && docs.docs[PATH].is_dirty());
    let fx = step(&mut docs, Event::Overwrite { path: PATH.into() }, 0.0);
    assert_eq!(fx, [Effect::Write { path: PATH.into(), content: "ab".into(), expected: None }]);
}

#[test]
fn overwrite_of_a_buffer_put_back_to_the_last_saved_text_writes_nothing_and_the_next_save_is_unchecked() {
    let mut docs = Docs::default();
    open(&mut docs, None, read("a", 1.0));
    type_text(&mut docs, "b");
    step(&mut docs, Event::Save { path: PATH.into() }, 0.0);
    let refused = Err(("PRECONDITION_FAILED".to_owned(), "changed".to_owned()));
    step(&mut docs, Event::Written { path: PATH.into(), content: "ab".into(), result: refused }, 0.0);
    docs.docs.get_mut(PATH).unwrap().editor.apply(Command::Backspace, 0.0);
    assert!(!docs.docs[PATH].is_dirty());
    let fx = step(&mut docs, Event::Overwrite { path: PATH.into() }, 0.0);
    assert_eq!(fx, [Effect::Saved { path: PATH.into(), clean: true, wrote: false }], "a clean buffer is not written");
    assert!(!docs.docs[PATH].external_conflict);
    type_text(&mut docs, "c");
    let fx = step(&mut docs, Event::Save { path: PATH.into() }, 0.0);
    assert_eq!(fx, [Effect::Write { path: PATH.into(), content: "ac".into(), expected: None }], "the user chose to overwrite the disk text");
}

#[test]
fn a_draft_not_older_than_the_disk_file_comes_back_as_an_unsaved_edit() {
    let mut docs = Docs::default();
    open(&mut docs, Some(Draft { content: "draft".into(), saved_at: 10.0 }), read("disk", 5.0));
    let doc = &docs.docs[PATH];
    assert_eq!(doc.editor.text(), "draft");
    assert!(doc.is_dirty() && doc.draft_conflict.is_none());
}

#[test]
fn a_draft_older_than_the_disk_file_shows_the_conflict_and_locks_the_buffer() {
    let mut docs = Docs::default();
    open(&mut docs, Some(Draft { content: "draft".into(), saved_at: 5.0 }), read("disk", 10.0));
    let doc = &docs.docs[PATH];
    assert_eq!(doc.editor.text(), "disk");
    assert!(doc.read_only() && doc.needs_attention() && !doc.is_dirty());
    assert_eq!(doc.draft().map(|d| d.content), Some("draft".to_owned()));
    assert_eq!(step(&mut docs, Event::Save { path: PATH.into() }, 0.0).len(), 1);
    step(&mut docs, Event::ResolveDraft { path: PATH.into(), keep_draft: true }, 0.0);
    let doc = &docs.docs[PATH];
    assert_eq!((doc.editor.text().as_str(), doc.is_dirty(), doc.read_only()), ("draft", true, false));
}

#[test]
fn using_the_disk_version_drops_the_draft() {
    let mut docs = Docs::default();
    open(&mut docs, Some(Draft { content: "draft".into(), saved_at: 5.0 }), read("disk", 10.0));
    step(&mut docs, Event::ResolveDraft { path: PATH.into(), keep_draft: false }, 0.0);
    let doc = &docs.docs[PATH];
    assert_eq!((doc.editor.text().as_str(), doc.needs_attention()), ("disk", false));
}

#[test]
fn a_draft_equal_to_the_disk_text_is_nothing() {
    let mut docs = Docs::default();
    open(&mut docs, Some(Draft { content: "same".into(), saved_at: 1.0 }), read("same", 10.0));
    assert!(!docs.docs[PATH].needs_attention());
}

#[test]
fn a_failed_read_shows_on_the_tab() {
    let mut docs = Docs::default();
    step(&mut docs, Event::Open { path: PATH.into(), draft: None }, 0.0);
    step(&mut docs, Event::Loaded { path: PATH.into(), result: Err(("NOT_FOUND".into(), "gone".into())) }, 0.0);
    assert_eq!(docs.docs[PATH].load, Load::Unavailable(Unavailable::Missing));
}

#[test]
fn a_file_over_the_read_limit_reads_as_too_large() {
    let u = Unavailable::from_refusal("FILE_TOO_LARGE", "file too large (1088890 bytes, max 1048576)");
    assert_eq!(u, Unavailable::TooLarge { size: Some(1_088_890), limit: Some(1_048_576) });
    assert_eq!(u.headline(), "This file is too large to preview");
    assert_eq!(u.detail().as_deref(), Some("1.0 MB, the preview limit is 1.0 MB"));
    assert_eq!(super::format_size(2048), "2.0 KB");
}

#[test]
fn the_hash_matches_the_hosts() {
    assert_eq!(sha256_hex("abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
}

fn written(docs: &mut Docs, content: &str) -> Vec<Effect> {
    step(docs, Event::Written { path: PATH.into(), content: content.into(), result: Ok(()) }, 9.0)
}

#[test]
fn a_save_asked_for_during_a_write_writes_the_newer_text_once_the_first_lands() {
    let mut docs = Docs::default();
    open(&mut docs, None, read("a", 1.0));
    type_text(&mut docs, "b");
    step(&mut docs, Event::Save { path: PATH.into() }, 0.0);
    type_text(&mut docs, "c");
    assert_eq!(step(&mut docs, Event::Save { path: PATH.into() }, 0.0), [], "queued behind the write in flight");
    let fx = written(&mut docs, "ab");
    assert_eq!(fx.last(), Some(&Effect::Write { path: PATH.into(), content: "abc".into(), expected: Some(sha256_hex("ab")) }));
    assert!(!fx.iter().any(|e| matches!(e, Effect::Saved { .. })), "nothing may close before abc is on disk");
    assert_eq!(written(&mut docs, "abc").last(), Some(&Effect::Saved { path: PATH.into(), clean: true, wrote: true }));
}

#[test]
fn a_write_that_lands_under_newer_edits_reports_the_buffer_still_dirty() {
    let mut docs = Docs::default();
    open(&mut docs, None, read("a", 1.0));
    type_text(&mut docs, "b");
    step(&mut docs, Event::Save { path: PATH.into() }, 0.0);
    type_text(&mut docs, "c");
    assert_eq!(written(&mut docs, "ab").last(), Some(&Effect::Saved { path: PATH.into(), clean: false, wrote: true }));
    assert!(docs.docs[PATH].is_dirty());
}

#[test]
fn a_lost_reply_reads_the_file_back_and_counts_the_write_if_it_landed() {
    let mut docs = Docs::default();
    open(&mut docs, None, read("a", 1.0));
    type_text(&mut docs, "b");
    step(&mut docs, Event::Save { path: PATH.into() }, 0.0);
    let lost = Err(("NETWORK_ERROR".to_owned(), "reset".to_owned()));
    let fx = step(&mut docs, Event::Written { path: PATH.into(), content: "ab".into(), result: lost }, 0.0);
    assert_eq!(fx, [Effect::ReadBack { path: PATH.into(), content: "ab".into() }]);
    assert_eq!(step(&mut docs, Event::Save { path: PATH.into() }, 0.0), [], "no second write while the read back runs");
    let fx = step(&mut docs, Event::ReadBack { path: PATH.into(), content: "ab".into(), disk: Some("ab".into()) }, 0.0);
    assert_eq!(fx.last(), Some(&Effect::Saved { path: PATH.into(), clean: true, wrote: true }), "the queued save finds nothing left");
    assert!(!docs.docs[PATH].external_conflict);
}

#[test]
fn a_lost_reply_whose_write_did_not_land_keeps_the_read_hash() {
    let mut docs = Docs::default();
    open(&mut docs, None, read("a", 1.0));
    type_text(&mut docs, "b");
    step(&mut docs, Event::Save { path: PATH.into() }, 0.0);
    let lost = Err(("OUTCOME_UNKNOWN".to_owned(), String::new()));
    step(&mut docs, Event::Written { path: PATH.into(), content: "ab".into(), result: lost }, 0.0);
    let fx = step(&mut docs, Event::ReadBack { path: PATH.into(), content: "ab".into(), disk: Some("a".into()) }, 0.0);
    assert!(fx.iter().any(|e| matches!(e, Effect::SaveFailed { .. })));
    let doc = &docs.docs[PATH];
    assert_eq!((doc.hash.as_deref(), doc.is_dirty(), doc.external_conflict), (Some(sha256_hex("a").as_str()), true, false));
}

#[test]
fn an_unchecked_write_with_a_lost_reply_asks_the_user_again() {
    let mut docs = Docs::default();
    open(&mut docs, None, read("a", 1.0));
    type_text(&mut docs, "b");
    step(&mut docs, Event::Overwrite { path: PATH.into() }, 0.0);
    docs.docs.get_mut(PATH).unwrap().hash = None;
    let lost = Err(("NETWORK_ERROR".to_owned(), String::new()));
    let fx = step(&mut docs, Event::Written { path: PATH.into(), content: "ab".into(), result: lost }, 0.0);
    assert!(fx.iter().any(|e| matches!(e, Effect::SaveFailed { .. })));
    assert!(docs.docs[PATH].external_conflict);
}

#[test]
fn a_save_asked_for_while_the_file_loads_writes_the_restored_draft_with_the_read_hash() {
    let mut docs = Docs::default();
    step(&mut docs, Event::Open { path: PATH.into(), draft: Some(Draft { content: "draft".into(), saved_at: 5.0 }) }, 0.0);
    assert_eq!(step(&mut docs, Event::Save { path: PATH.into() }, 0.0), []);
    let fx = step(&mut docs, Event::Loaded { path: PATH.into(), result: Ok(read("disk", 1.0)) }, 0.0);
    assert_eq!(fx.last(), Some(&Effect::Write { path: PATH.into(), content: "draft".into(), expected: Some(sha256_hex("disk")) }));
}

#[test]
fn a_rename_moves_the_unsaved_buffer_to_the_new_path() {
    let mut docs = Docs::default();
    open(&mut docs, None, read("a", 1.0));
    type_text(&mut docs, "b");
    step(&mut docs, Event::Rename { from: PATH.into(), to: "/p/src/lib.rs".into() }, 0.0);
    let doc = &docs.docs["/p/src/lib.rs"];
    assert_eq!((doc.path.as_str(), doc.editor.text().as_str(), doc.is_dirty()), ("/p/src/lib.rs", "ab", true));
    assert!(!docs.docs.contains_key(PATH));
}

#[test]
fn a_crlf_file_is_written_back_with_crlf_and_reads_clean_after() {
    let mut docs = Docs::default();
    let disk = "# A\r\nb\r\n";
    open(&mut docs, None, read(disk, 1.0));
    assert_eq!(docs.docs[PATH].disk_text(), disk, "an unedited file is the disk bytes");
    type_text(&mut docs, "c\n");
    let content = "# A\r\nb\r\nc\r\n".to_owned();
    let fx = step(&mut docs, Event::Save { path: PATH.into() }, 5.0);
    assert_eq!(fx, [Effect::Write { path: PATH.into(), content: content.clone(), expected: Some(sha256_hex(disk)) }]);
    let fx = step(&mut docs, Event::Written { path: PATH.into(), content: content.clone(), result: Ok(()) }, 9.0);
    assert!(fx.contains(&Effect::Saved { path: PATH.into(), clean: true, wrote: true }));
    assert!(!docs.docs[PATH].is_dirty());
    assert_eq!(docs.docs[PATH].hash.as_deref(), Some(sha256_hex(&content).as_str()));
}

#[test]
fn a_file_with_mixed_line_breaks_is_written_with_lf() {
    let mut docs = Docs::default();
    open(&mut docs, None, read("a\r\nb\n", 1.0));
    assert!(!docs.docs[PATH].crlf);
}

#[test]
fn a_typed_byte_order_mark_in_a_file_without_one_saves_clean() {
    let mut docs = Docs::default();
    open(&mut docs, None, read("a\n", 1.0));
    let doc = docs.docs.get_mut(PATH).unwrap();
    doc.editor.apply(Command::Move { motion: troupe_editor::Motion::DocStart, extend: false }, 0.0);
    doc.editor.apply(Command::Insert("\u{feff}".into()), 0.0);
    let content = "\u{feff}a\n".to_owned();
    let fx = step(&mut docs, Event::Save { path: PATH.into() }, 5.0);
    assert_eq!(fx, [Effect::Write { path: PATH.into(), content: content.clone(), expected: Some(sha256_hex("a\n")) }]);
    step(&mut docs, Event::Written { path: PATH.into(), content, result: Ok(()) }, 9.0);
    assert!(!docs.docs[PATH].is_dirty(), "the typed U+FEFF is text, and the disk holds it");
}

#[test]
fn a_disk_refresh_replaces_a_clean_buffer_and_leaves_a_dirty_or_failed_one() {
    let mut docs = Docs::default();
    open(&mut docs, None, read("a", 1.0));
    step(&mut docs, Event::Refreshed { path: PATH.into(), result: Ok(read("b", 2.0)) }, 0.0);
    assert_eq!((docs.docs[PATH].editor.text().as_str(), docs.docs[PATH].is_dirty()), ("b", false));
    type_text(&mut docs, "!");
    let text = docs.docs[PATH].editor.text();
    step(&mut docs, Event::Refreshed { path: PATH.into(), result: Ok(read("c", 3.0)) }, 0.0);
    assert_eq!(docs.docs[PATH].editor.text(), text, "a dirty buffer stays");
    let mut clean = Docs::default();
    open(&mut clean, None, read("a", 1.0));
    step(&mut clean, Event::Refreshed { path: PATH.into(), result: Err(("NO_SERVER".into(), "gone".into())) }, 0.0);
    assert_eq!(clean.docs[PATH].editor.text(), "a");
    assert!(matches!(clean.docs[PATH].load, Load::Ready));
}

#[test]
fn a_reload_changes_the_version_even_though_the_revision_restarts() {
    let mut docs = Docs::default();
    open(&mut docs, None, read("one\n", 1.0));
    let before = docs.docs[PATH].version();
    step(&mut docs, Event::Reload { path: PATH.into() }, 2.0);
    step(&mut docs, Event::Loaded { path: PATH.into(), result: Ok(read("two\n", 3.0)) }, 3.0);
    assert_eq!(docs.docs[PATH].editor.revision(), before.1);
    assert_ne!(docs.docs[PATH].version(), before);
}

#[test]
fn a_reload_that_fails_keeps_the_unsaved_text() {
    let mut docs = Docs::default();
    open(&mut docs, None, read("a", 1.0));
    type_text(&mut docs, "!");
    docs.docs.get_mut(PATH).expect("open").external_conflict = true;
    let text = docs.docs[PATH].editor.text();
    assert_eq!(step(&mut docs, Event::Reload { path: PATH.into() }, 2.0), [Effect::Read { path: PATH.into() }]);
    let doc = &docs.docs[PATH];
    assert!(doc.is_dirty() && doc.read_only(), "until the read lands nothing is given up, and nothing is typed");
    assert_eq!(doc.draft().map(|d| d.content), Some(text.clone()));

    let fx = step(&mut docs, Event::Loaded { path: PATH.into(), result: Err(("NETWORK_ERROR".into(), "offline".into())) }, 3.0);
    assert!(fx.contains(&Effect::ReloadFailed { path: PATH.into(), message: "offline".into() }));
    let doc = &docs.docs[PATH];
    assert_eq!((doc.editor.text(), doc.is_dirty(), doc.read_only(), doc.external_conflict), (text, true, false, true));

    step(&mut docs, Event::Reload { path: PATH.into() }, 4.0);
    step(&mut docs, Event::Loaded { path: PATH.into(), result: Ok(read("theirs", 5.0)) }, 5.0);
    let doc = &docs.docs[PATH];
    assert_eq!((doc.editor.text().as_str(), doc.is_dirty(), doc.external_conflict), ("theirs", false, false));
}

#[test]
fn a_file_that_never_opened_stays_unavailable_when_a_reload_fails() {
    let mut docs = Docs::default();
    step(&mut docs, Event::Open { path: PATH.into(), draft: None }, 0.0);
    for _ in 0..2 {
        step(&mut docs, Event::Loaded { path: PATH.into(), result: Err(("NOT_FOUND".into(), "gone".into())) }, 1.0);
        assert!(matches!(docs.docs[PATH].load, Load::Unavailable(_)));
        step(&mut docs, Event::Reload { path: PATH.into() }, 2.0);
    }
}

/// A tab closed while its file loaded and opened again has two reads on the wire.
#[test]
fn a_second_read_never_replaces_the_buffer_of_an_open_file() {
    let mut docs = Docs::default();
    let read = || Read { content: "disk".into(), modified_at: 1.0, content_hash: Some(sha256_hex("disk")) };
    let loaded = |result| Event::Loaded { path: "/p/a".into(), result };
    step(&mut docs, Event::Open { path: "/p/a".into(), draft: None }, 0.0);
    step(&mut docs, loaded(Ok(read())), 0.0);
    docs.docs.get_mut("/p/a").expect("open").editor.reset("typed", 0.0);
    step(&mut docs, loaded(Ok(read())), 0.0);
    step(&mut docs, loaded(Err(("READ_ERROR".into(), "gone".into()))), 0.0);
    assert_eq!(docs.docs["/p/a"].editor.text(), "typed");
    assert_eq!(docs.docs["/p/a"].load, Load::Ready);
}

#[test]
fn a_second_read_updates_an_open_file_without_edits() {
    let mut docs = Docs::default();
    open(&mut docs, None, read("older", 1.0));
    step(&mut docs, Event::Loaded { path: PATH.into(), result: Ok(read("newer", 2.0)) }, 0.0);
    assert_eq!(docs.docs[PATH].editor.text(), "newer");
    assert_eq!(docs.docs[PATH].hash, Some(sha256_hex("newer")));
}

#[test]
fn a_read_from_before_a_save_does_not_bring_the_old_text_back() {
    let mut docs = Docs::default();
    open(&mut docs, None, read("old", 1.0));
    type_text(&mut docs, "!");
    step(&mut docs, Event::Save { path: PATH.into() }, 5.0);
    step(&mut docs, Event::Written { path: PATH.into(), content: "old!".into(), result: Ok(()) }, 5.0);
    step(&mut docs, Event::Loaded { path: PATH.into(), result: Ok(read("old", 1.0)) }, 6.0);
    assert_eq!(docs.docs[PATH].editor.text(), "old!");
    assert_eq!(docs.docs[PATH].hash, Some(sha256_hex("old!")));
}

/// Whether the Overwrite landed is unknown, and the file doesn't hold it: the disk may have
/// changed since the user chose, so the next save checks it.
#[test]
fn an_overwrite_whose_reply_was_lost_is_not_repeated_unasked() {
    let mut docs = Docs::default();
    open(&mut docs, None, read("disk", 1.0));
    type_text(&mut docs, "!");
    step(&mut docs, Event::Overwrite { path: PATH.into() }, 0.0);
    let content = || "disk!".to_owned();
    let lost = Err(("NETWORK_ERROR".into(), "gone".into()));
    let fx = step(&mut docs, Event::Written { path: PATH.into(), content: content(), result: lost }, 0.0);
    assert_eq!(fx, [Effect::ReadBack { path: PATH.into(), content: content() }]);
    step(&mut docs, Event::ReadBack { path: PATH.into(), content: content(), disk: Some("theirs".into()) }, 0.0);
    let fx = step(&mut docs, Event::Save { path: PATH.into() }, 0.0);
    assert_eq!(fx, [Effect::Write { path: PATH.into(), content: content(), expected: Some(sha256_hex("disk")) }]);
}

#[test]
fn another_try_after_a_failed_overwrite_still_overwrites() {
    let mut docs = Docs::default();
    open(&mut docs, None, read("disk", 1.0));
    type_text(&mut docs, "!");
    let write = [Effect::Write { path: PATH.into(), content: "disk!".into(), expected: None }];
    assert_eq!(step(&mut docs, Event::Overwrite { path: PATH.into() }, 0.0), write);
    let failed = Err(("WRITE_ERROR".into(), "disk full".into()));
    step(&mut docs, Event::Written { path: PATH.into(), content: "disk!".into(), result: failed }, 0.0);
    assert_eq!(step(&mut docs, Event::Save { path: PATH.into() }, 0.0), write);

    // Once it lands, the next save checks the disk again.
    step(&mut docs, Event::Written { path: PATH.into(), content: "disk!".into(), result: Ok(()) }, 0.0);
    type_text(&mut docs, "!");
    let next = Effect::Write { path: PATH.into(), content: "disk!!".into(), expected: Some(sha256_hex("disk!")) };
    assert_eq!(step(&mut docs, Event::Save { path: PATH.into() }, 0.0), [next]);
}

#[test]
fn a_file_renamed_while_it_loads_is_read_at_its_new_path() {
    let mut docs = Docs::default();
    step(&mut docs, Event::Open { path: "/p/a".into(), draft: None }, 0.0);
    let fx = step(&mut docs, Event::Rename { from: "/p/a".into(), to: "/p/b".into() }, 0.0);
    assert_eq!(fx, [Effect::Read { path: "/p/b".into() }]);
    let read = Read { content: "disk".into(), modified_at: 1.0, content_hash: Some(sha256_hex("disk")) };
    step(&mut docs, Event::Loaded { path: "/p/b".into(), result: Ok(read) }, 0.0);
    let fx = step(&mut docs, Event::Rename { from: "/p/b".into(), to: "/p/c".into() }, 0.0);
    assert_eq!(fx, [], "an open file keeps its buffer");
}

/// The save of an earlier tab of this file lands.
fn earlier_save(docs: &mut Docs, content: &str) -> Vec<Effect> {
    step(docs, Event::Written { path: PATH.into(), content: content.into(), result: Ok(()) }, 9.0)
}

/// A tab with `old` saves `older`, closes before the save lands, and the file is opened again.
fn reopened_during_a_save(docs: &mut Docs) {
    open(docs, None, read("old", 1.0));
    type_text(docs, "er");
    let fx = step(docs, Event::Save { path: PATH.into() }, 2.0);
    assert!(matches!(&fx[..], [Effect::Write { content, .. }] if content == "older"), "{fx:?}");
    step(docs, Event::Close { path: PATH.into() }, 3.0);
}

fn shown(docs: &Docs) -> (String, bool) {
    let doc = &docs.docs[PATH];
    (doc.editor.text(), doc.is_dirty())
}

#[test]
fn a_reopened_file_takes_what_an_earlier_save_put_on_the_disk() {
    for lost_reply in [false, true] {
        let mut docs = Docs::default();
        reopened_during_a_save(&mut docs);
        open(&mut docs, None, read("old", 1.0));
        let fx = if lost_reply {
            let result = Err(("NETWORK_ERROR".to_owned(), "lost".to_owned()));
            step(&mut docs, Event::Written { path: PATH.into(), content: "older".into(), result }, 9.0);
            step(&mut docs, Event::ReadBack { path: PATH.into(), content: "older".into(), disk: Some("older".into()) }, 9.0)
        } else {
            earlier_save(&mut docs, "older")
        };
        assert!(fx.contains(&Effect::Saved { path: PATH.into(), clean: true, wrote: true }), "{fx:?}");
        assert_eq!(shown(&docs), ("older".into(), false));
        assert_eq!(docs.docs[PATH].hash.as_deref(), Some(sha256_hex("older").as_str()), "the next save checks against it");
    }
}

#[test]
fn a_file_reopened_and_still_loading_takes_the_earlier_save_over_an_old_read_only() {
    for (disk, shows) in [("old", "older"), ("older", "older"), ("newer", "newer")] {
        let mut docs = Docs::default();
        reopened_during_a_save(&mut docs);
        step(&mut docs, Event::Open { path: PATH.into(), draft: None }, 4.0);
        earlier_save(&mut docs, "older");
        step(&mut docs, Event::Loaded { path: PATH.into(), result: Ok(read(disk, 1.0)) }, 5.0);
        assert_eq!(shown(&docs), (shows.into(), false), "the read said {disk}");
    }
}

#[test]
fn an_earlier_save_leaves_what_the_reopened_file_has_of_its_own() {
    // Read after another program changed the file again.
    let mut docs = Docs::default();
    reopened_during_a_save(&mut docs);
    open(&mut docs, None, read("newer", 5.0));
    earlier_save(&mut docs, "older");
    assert_eq!(shown(&docs), ("newer".into(), false));
    assert_eq!(docs.docs[PATH].hash.as_deref(), Some(sha256_hex("newer").as_str()));

    let mut docs = Docs::default();
    reopened_during_a_save(&mut docs);
    open(&mut docs, None, read("old", 1.0));
    type_text(&mut docs, "est");
    earlier_save(&mut docs, "older");
    assert_eq!(shown(&docs), ("oldest".into(), true));

    let mut docs = Docs::default();
    reopened_during_a_save(&mut docs);
    open(&mut docs, Some(Draft { content: "draft".into(), saved_at: 0.5 }), read("old", 1.0));
    let fx = earlier_save(&mut docs, "older");
    assert!(!fx.contains(&Effect::Saved { path: PATH.into(), clean: true, wrote: true }), "a clean save drops the kept draft: {fx:?}");
    assert!(docs.docs[PATH].draft_conflict.is_some());
}

#[test]
fn an_earlier_save_does_not_close_a_loading_file_that_has_a_draft_to_save() {
    let mut docs = Docs::default();
    reopened_during_a_save(&mut docs);
    let draft = Draft { content: "draft".into(), saved_at: 5.0 };
    step(&mut docs, Event::Open { path: PATH.into(), draft: Some(draft) }, 6.0);
    // Save & Close, before the file is read.
    assert!(step(&mut docs, Event::Save { path: PATH.into() }, 6.0).is_empty());
    let fx = earlier_save(&mut docs, "older");
    assert!(!fx.iter().any(|e| matches!(e, Effect::Saved { .. })), "the draft is not saved yet: {fx:?}");
    let fx = step(&mut docs, Event::Loaded { path: PATH.into(), result: Ok(read("old", 1.0)) }, 7.0);
    assert!(fx.iter().any(|e| matches!(e, Effect::Write { content, .. } if content == "draft")), "{fx:?}");
}

#[test]
fn a_newer_read_after_the_earlier_save_was_taken_still_counts() {
    let mut docs = Docs::default();
    reopened_during_a_save(&mut docs);
    step(&mut docs, Event::Open { path: PATH.into(), draft: None }, 4.0);
    earlier_save(&mut docs, "older");
    step(&mut docs, Event::Loaded { path: PATH.into(), result: Ok(read("old", 1.0)) }, 900.0);
    // A second read, from after another program changed the file.
    step(&mut docs, Event::Loaded { path: PATH.into(), result: Ok(read("newest", 12.0)) }, 901.0);
    assert_eq!(shown(&docs), ("newest".into(), false));
}
