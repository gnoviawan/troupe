use model::editor::{Draft, Effect, Event, Read, sha256_hex};
use rune::{Ime, Key, KeyEvent, Mods};

use super::{EditorSlot, Editors, Outcome};

const PATH: &str = "/p/main.rs";

fn loaded(text: &str, draft: Option<Draft>, disk_time: f64) -> Editors {
    let mut e = Editors::default();
    e.open(PATH, draft);
    let read = Read { content: text.to_owned(), modified_at: disk_time, content_hash: Some(sha256_hex(text)) };
    e.step(Event::Loaded { path: PATH.into(), result: Ok(read) });
    e.effects.clear();
    e
}

fn key(key: Key, mods: Mods) -> KeyEvent {
    KeyEvent { key, mods }
}

fn ctrl(c: char) -> KeyEvent {
    key(Key::Command(c), Mods { cmd: true, ..Mods::default() })
}

fn text(e: &Editors) -> String {
    e.docs.docs[PATH].editor.text()
}

#[test]
fn typing_edits_and_ctrl_s_writes_with_the_read_hash() {
    let mut e = loaded("fn a() {}\n", None, 1.0);
    assert_eq!(e.key(PATH, &key(Key::End, Mods::default())), Outcome::Handled);
    e.key(PATH, &key(Key::Text("!".into()), Mods::default()));
    assert_eq!(text(&e), "fn a() {}!\n");
    assert_eq!(e.key(PATH, &ctrl('s')), Outcome::Handled);
    assert_eq!(
        e.effects,
        [Effect::Write { path: PATH.into(), content: "fn a() {}!\n".into(), expected: Some(sha256_hex("fn a() {}\n")) }]
    );
}

#[test]
fn ctrl_f_seeds_find_with_the_selection_and_enter_steps_through_matches() {
    let mut e = loaded("total total total", None, 1.0);
    e.key(PATH, &key(Key::Right, Mods { shift: true, ctrl: true, ..Mods::default() }));
    e.key(PATH, &ctrl('f'));
    let bar = e.panes[PATH].find.as_ref().expect("find opens");
    assert_eq!(bar.query.text, "total");
    e.find_step(PATH, true);
    assert_eq!(e.docs.docs[PATH].editor.selection().range(), 6..11);
    e.key(PATH, &key(Key::Escape, Mods::default()));
    assert!(e.panes[PATH].find.is_none());
}

#[test]
fn find_opens_again_with_the_last_query() {
    let mut e = loaded("one\ntwo one", None, 1.0);
    e.key(PATH, &ctrl('f'));
    *e.field(PATH, super::Field::Query) = rune::TextEdit::new("two".to_owned());
    e.panes.get_mut(PATH).and_then(|p| p.find.as_mut()).expect("find").whole_word = true;
    e.close_find(PATH);
    e.docs.docs.get_mut(PATH).expect("the file").editor.apply(troupe_editor::Command::Select(troupe_editor::Selection::caret(1)), 0.0);
    e.key(PATH, &ctrl('f'));
    e.follow_find();
    let bar = e.panes[PATH].find.as_ref().expect("find opens");
    assert_eq!((bar.query.text.as_str(), bar.whole_word), ("two", true));
    assert_eq!(e.docs.docs[PATH].editor.selection().range(), 1..1, "nothing is selected yet");

    e.close_find(PATH);
    e.key(PATH, &ctrl('a'));
    e.key(PATH, &ctrl('f'));
    let bar = e.panes[PATH].find.as_ref().expect("find opens");
    assert_eq!((bar.query.text.as_str(), bar.whole_word), ("one\\ntwo one", true), "the selection comes first");
}

#[test]
fn copy_and_paste_go_through_the_window() {
    let mut e = loaded("hello", None, 1.0);
    e.key(PATH, &ctrl('a'));
    assert_eq!(e.key(PATH, &ctrl('c')), Outcome::Copy("hello".into()));
    assert_eq!(e.key(PATH, &ctrl('v')), Outcome::Paste);
    assert_eq!(e.key(PATH, &ctrl('x')), Outcome::Copy("hello".into()));
    assert_eq!(text(&e), "");
}

#[test]
fn a_draft_conflict_locks_the_buffer() {
    let mut e = loaded("disk", Some(Draft { content: "draft".into(), saved_at: 1.0 }), 0.0);
    assert_eq!(text(&e), "draft", "a draft newer than the disk applies");
    let mut e2 = Editors::default();
    e2.open(PATH, Some(Draft { content: "draft".into(), saved_at: 1.0 }));
    e2.step(Event::Loaded { path: PATH.into(), result: Ok(Read { content: "disk".into(), modified_at: 9.0, content_hash: None }) });
    e2.key(PATH, &key(Key::Text("x".into()), Mods::default()));
    assert_eq!(e2.docs.docs[PATH].editor.text(), "disk");
    e = e2;
    e.step(Event::ResolveDraft { path: PATH.into(), keep_draft: true });
    e.key(PATH, &key(Key::Text("x".into()), Mods::default()));
    assert_eq!(text(&e), "xdraft");
}

#[test]
fn an_input_method_commit_types_into_the_focused_editor() {
    let mut e = loaded("", None, 1.0);
    assert!(!e.ime(&Ime::Commit("日本".into())), "no editor has the keyboard");
    e.focused = Some(PATH.into());
    e.ime(&Ime::Preedit("にほん".into(), None, Vec::new()));
    assert_eq!(e.panes[PATH].preedit.as_deref(), Some("にほん"));
    e.ime(&Ime::Commit("日本".into()));
    assert_eq!((text(&e).as_str(), e.panes[PATH].preedit.as_deref()), ("日本", None));
}

#[test]
fn go_to_line_moves_the_caret_and_closes() {
    let mut e = loaded("a\nb\nc\n", None, 1.0);
    // Ctrl, which sets `cmd` too off macOS.
    e.key(PATH, &key(Key::Command('g'), Mods { ctrl: true, cmd: !cfg!(target_os = "macos"), ..Mods::default() }));
    e.field(PATH, super::Field::GoTo).text = "3".into();
    assert!(e.go_to_line(PATH));
    assert_eq!(e.docs.docs[PATH].editor.line_col(), (3, 1));
    assert!(e.panes[PATH].goto.is_none());
}

#[test]
fn ctrl_h_in_the_find_field_opens_replace_and_moves_there() {
    let mut e = loaded("total total", None, 1.0);
    assert_eq!(e.key(PATH, &ctrl('f')), Outcome::Focus(super::Field::Query));
    assert_eq!(e.field_chord(PATH, &ctrl('h')), Outcome::Focus(super::Field::Replace));
    assert!(e.panes[PATH].find.as_ref().expect("find stays open").replacing);
    assert_eq!(e.field_chord(PATH, &key(Key::Text("x".into()), Mods::default())), Outcome::Ignored);
}

#[test]
fn find_as_you_type_selects_the_first_match_after_the_caret() {
    let mut e = loaded("pub fn total() {}\nfn totals() {}\n// end", None, 1.0);
    e.key(PATH, &key(Key::End, Mods { ctrl: true, ..Mods::default() }));
    e.key(PATH, &ctrl('f'));
    for typed in ["t", "to", "tot", "tota", "total"] {
        *e.field(PATH, super::Field::Query) = rune::TextEdit::new(typed.to_owned());
        e.follow_find();
    }
    let sel = e.docs.docs[PATH].editor.selection();
    assert_eq!((sel.anchor, sel.head), (7, 12));
}

#[test]
fn row_byte_offsets_come_from_one_pass_over_the_line() {
    assert_eq!(super::view::row_bytes("abcdef", &[0, 2, 4]), [0, 2, 4, 6]);
    assert_eq!(super::view::row_bytes("añbç", &[0, 2]), [0, 3, 6]);
    assert_eq!(super::view::row_bytes("", &[0]), [0, 0]);
}

#[test]
fn a_two_megabyte_line_wraps_in_linear_time() {
    let line = "x".repeat(2_000_000);
    let started = std::time::Instant::now();
    let starts = troupe_editor::wrap::rows(line.chars(), 80);
    let bytes = super::view::row_bytes(&line, &starts);
    assert_eq!((starts.len(), bytes.len()), (25_000, 25_001));
    assert!(started.elapsed().as_secs_f64() < 2.0, "took {:?}", started.elapsed());
}

#[test]
fn a_renamed_file_keeps_its_unsaved_edits_and_focus() {
    let mut e = loaded("fn a() {}\n", None, 1.0);
    e.focused = Some(PATH.into());
    e.key(PATH, &key(Key::Text("x".into()), Mods::default()));
    e.rename(PATH, "/p/lib.rs");
    let doc = &e.docs.docs["/p/lib.rs"];
    assert_eq!((doc.editor.text().as_str(), doc.is_dirty()), ("xfn a() {}\n", true));
    assert!(e.panes.contains_key("/p/lib.rs") && !e.panes.contains_key(PATH));
    assert_eq!(e.focused.as_deref(), Some("/p/lib.rs"));
}

#[test]
fn a_line_asked_for_before_the_file_loads_takes_the_caret_once_it_does() {
    let mut e = Editors::default();
    e.reveal_line(PATH, 3);
    e.open(PATH, None);
    assert_eq!(e.lines.get(PATH), Some(&3), "still loading");
    let text = "a\nb\nc\n";
    let read = Read { content: text.to_owned(), modified_at: 1.0, content_hash: Some(sha256_hex(text)) };
    e.step(Event::Loaded { path: PATH.into(), result: Ok(read) });
    assert_eq!(e.docs.docs[PATH].editor.line_col(), (3, 1));
    assert!(e.lines.is_empty() && e.panes[PATH].reveal);
    let mut ready = loaded("x\ny\n", None, 1.0);
    ready.reveal_line(PATH, 2);
    assert_eq!(ready.docs.docs[PATH].editor.line_col(), (2, 1), "a loaded file moves at once");
}

#[test]
fn the_close_slot_names_saving_reloading_and_the_saved_check() {
    let mut fresh = Editors::default();
    fresh.open(PATH, None);
    assert_eq!(fresh.editor_slot(PATH), EditorSlot::Idle, "the first read is not a reload");
    let mut e = loaded("fn a() {}\n", None, 1.0);
    e.now = 5_000.0;
    e.step(Event::Reload { path: PATH.into() });
    assert_eq!(e.editor_slot(PATH), EditorSlot::Reloading);
    e.step(Event::Loaded {
        path: PATH.into(),
        result: Ok(Read { content: "fn a() {}\n".into(), modified_at: 2.0, content_hash: Some(sha256_hex("fn a() {}\n")) }),
    });
    assert_eq!(e.editor_slot(PATH), EditorSlot::Idle);
    e.step(Event::Save { path: PATH.into() });
    assert_eq!(e.editor_slot(PATH), EditorSlot::Idle, "a clean file does not flash saved");
    e.key(PATH, &key(Key::End, Mods::default()));
    e.key(PATH, &key(Key::Text("!".into()), Mods::default()));
    e.effects.clear();
    e.step(Event::Save { path: PATH.into() });
    assert_eq!(e.editor_slot(PATH), EditorSlot::Saving);
    let content = e.docs.docs[PATH].editor.text();
    e.step(Event::Written { path: PATH.into(), content, result: Ok(()) });
    assert_eq!(e.editor_slot(PATH), EditorSlot::Saved);
    e.now = 6_400.0;
    assert!(!e.expire_saved_flash(), "100 ms short of 1500");
    e.now = 6_500.0;
    assert!(e.expire_saved_flash());
    assert_eq!(e.editor_slot(PATH), EditorSlot::Idle);
}

/// AltGr text (`@` on a German layout, `ą` on a Polish one) reaches the web editor as an input
/// method commit (the page's `altGrTextBridge` keeps its Ctrl+Alt keydown from Rune), and Mod-Alt
/// chords keep CodeMirror's bindings: Mod-Alt-g is go to line, Mod-Alt-f replace on macOS, and
/// the window's Ctrl+Alt+B and Ctrl+Shift+Alt+N pass through.
#[test]
fn altgr_text_types_and_mod_alt_chords_keep_their_bindings() {
    let mut e = loaded("ab", None, 1.0);
    e.focused = Some(PATH.into());
    assert_eq!(e.key(PATH, &key(Key::End, Mods::default())), Outcome::Handled);
    assert!(e.ime(&Ime::Commit("@".into())));
    assert!(e.ime(&Ime::Commit("ą".into())));
    assert_eq!(text(&e), "ab@ą");

    let mod_alt = Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), alt: true, ..Mods::default() };
    assert_eq!(e.key(PATH, &key(Key::Command('g'), mod_alt)), Outcome::Focus(super::Field::GoTo));
    assert_eq!(e.key(PATH, &key(Key::Escape, Mods::default())), Outcome::Handled);
    let find = if cfg!(target_os = "macos") { super::Field::Replace } else { super::Field::Query };
    assert_eq!(e.key(PATH, &key(Key::Command('f'), mod_alt)), Outcome::Focus(find));
    assert_eq!(e.key(PATH, &key(Key::Command('b'), mod_alt)), Outcome::Ignored);
    assert_eq!(e.key(PATH, &key(Key::Command('n'), Mods { shift: true, ..mod_alt })), Outcome::Ignored);
    assert_eq!(text(&e), "ab@ą");
}

#[test]
fn a_press_inside_a_character_goes_to_its_start() {
    // The middle of a skin-toned thumb and of a family.
    let mut e = loaded("a👍🏽b👨\u{200d}👩\u{200d}👧", None, 1.0);
    e.press(PATH, 2, false);
    assert_eq!(e.docs.docs[PATH].editor.selection().range(), 1..1);
    e.press(PATH, 7, true);
    assert_eq!(e.docs.docs[PATH].editor.selection().range(), 1..4);
    e.press(PATH, 3, false);
    e.key(PATH, &key(Key::Delete, Mods::default()));
    assert_eq!(text(&e), "a👍🏽👨\u{200d}👩\u{200d}👧");
}

#[test]
fn a_word_is_what_the_language_of_the_file_says() {
    let words = |path: &str| {
        let mut e = Editors::default();
        e.open(path, None);
        e.step(Event::Loaded { path: path.into(), result: Ok(Read { content: "border-radius".into(), modified_at: 1.0, content_hash: None }) });
        e.key(path, &key(Key::End, Mods::default()));
        e.apply(path, troupe_editor::Command::Move { motion: troupe_editor::Motion::WordLeft, extend: false });
        let head = e.docs.docs[path].editor.selection().head;
        e.key(path, &ctrl('f'));
        (head, e.panes[path].find.as_ref().expect("find").query().words)
    };
    assert_eq!((words("/p/a.css"), words("/p/a.rs")), ((0, "-"), (7, "")));
}
