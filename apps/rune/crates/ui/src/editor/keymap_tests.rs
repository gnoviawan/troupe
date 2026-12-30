//! The `defaultKeymap` editing bindings the buffer runs (`keys.rs`), sent as the window sends
//! them: Mod-/, Mod-[ and Mod-], Shift-Mod-k, Shift-Mod-\, Alt-Up and Alt-Down (with Shift to
//! copy), Alt-l and Shift-Alt-a.

use model::editor::{Draft, Event, Read, sha256_hex};
use rune::{Key, KeyEvent, Mods};
use troupe_editor::{Command, Selection};

use super::{Editors, Outcome};

fn loaded(path: &str, text: &str, caret: usize) -> Editors {
    let mut e = Editors::default();
    e.open(path, None);
    let read = Read { content: text.to_owned(), modified_at: 1.0, content_hash: Some(sha256_hex(text)) };
    e.step(Event::Loaded { path: path.into(), result: Ok(read) });
    e.effects.clear();
    e.apply(path, Command::Select(Selection::caret(caret)));
    e
}

fn mods(shift: bool, cmd: bool, alt: bool) -> Mods {
    Mods { shift, cmd, ctrl: cmd, alt, ..Mods::default() }
}

fn press(e: &mut Editors, path: &str, key: Key, mods: Mods) -> Outcome {
    e.key(path, &KeyEvent { key, mods })
}

fn text(e: &Editors, path: &str) -> String {
    e.docs.docs[path].editor.text()
}

#[test]
fn mod_slash_toggles_the_line_comment_of_the_files_language() {
    for (path, want) in [("/p/a.rs", "// let a"), ("/p/a.py", "# let a"), ("/p/a.yml", "# let a"), ("/p/a.css", "/* let a */")] {
        let mut e = loaded(path, "let a", 2);
        assert_eq!(press(&mut e, path, Key::Command('/'), mods(false, true, false)), Outcome::Handled);
        assert_eq!(text(&e, path), want, "{path}");
        press(&mut e, path, Key::Command('/'), mods(false, true, false));
        assert_eq!(text(&e, path), "let a", "{path} toggles back");
    }
}

#[test]
fn mod_slash_does_nothing_where_react_has_no_comment_syntax() {
    for path in ["/p/a.json", "/p/a.toml", "/p/a.go", "/p/a.sh", "/p/a.xml", "/p/notes.txt"] {
        let mut e = loaded(path, "x", 1);
        press(&mut e, path, Key::Command('/'), mods(false, true, false));
        assert_eq!(text(&e, path), "x", "{path}");
    }
}

#[test]
fn mod_brackets_indent_less_and_more_like_tab() {
    let path = "/p/a.rs";
    let mut e = loaded(path, "a\nb", 0);
    press(&mut e, path, Key::Command(']'), mods(false, true, false));
    assert_eq!(text(&e, path), "  a\nb");
    press(&mut e, path, Key::Command('['), mods(false, true, false));
    assert_eq!(text(&e, path), "a\nb");
}

#[test]
fn shift_mod_k_deletes_the_line() {
    let path = "/p/a.rs";
    let mut e = loaded(path, "one\ntwo\nthree", 5);
    press(&mut e, path, Key::Command('k'), mods(true, true, false));
    assert_eq!(text(&e, path), "one\nthree");
    // Without Shift it is not a buffer key.
    assert_eq!(press(&mut e, path, Key::Command('k'), mods(false, true, false)), Outcome::Ignored);
}

#[test]
fn shift_mod_backslash_jumps_to_the_matching_bracket() {
    let path = "/p/a.rs";
    let mut e = loaded(path, "f(a)", 1);
    press(&mut e, path, Key::Command('\\'), mods(true, true, false));
    assert_eq!(e.docs.docs[path].editor.selection(), Selection::caret(4));
    assert!(!e.docs.docs[path].editor.can_undo(), "a move is not an edit");
}

#[test]
fn alt_arrows_move_the_lines_and_shift_alt_arrows_copy_them() {
    let path = "/p/a.rs";
    let mut e = loaded(path, "a\nb\nc", 2);
    press(&mut e, path, Key::Up, mods(false, false, true));
    assert_eq!(text(&e, path), "b\na\nc");
    press(&mut e, path, Key::Down, mods(false, false, true));
    assert_eq!(text(&e, path), "a\nb\nc");
    press(&mut e, path, Key::Down, mods(true, false, true));
    assert_eq!(text(&e, path), "a\nb\nb\nc");
    press(&mut e, path, Key::Up, mods(true, false, true));
    assert_eq!(text(&e, path), "a\nb\nb\nb\nc");
    // Plain arrows still move the caret.
    press(&mut e, path, Key::Up, Mods::default());
    assert_eq!(text(&e, path), "a\nb\nb\nb\nc");
}

#[test]
#[cfg(not(target_os = "macos"))]
fn alt_l_selects_the_line_and_shift_alt_a_toggles_a_block_comment() {
    let path = "/p/a.rs";
    let mut e = loaded(path, "ab\ncd", 4);
    assert_eq!(press(&mut e, path, Key::Text("l".into()), mods(false, false, true)), Outcome::Handled);
    assert_eq!(e.docs.docs[path].editor.selection(), Selection { anchor: 3, head: 5 });
    press(&mut e, path, Key::Text("A".into()), mods(true, false, true));
    assert_eq!(text(&e, path), "ab\n/* cd */");
    // Alt alone with another letter still goes on to the window.
    assert_eq!(press(&mut e, path, Key::Text("x".into()), mods(false, false, true)), Outcome::Ignored);
}

#[test]
fn a_locked_buffer_still_selects_and_jumps_but_does_not_edit() {
    let path = "/p/a.rs";
    let mut e = Editors::default();
    e.open(path, Some(Draft { content: "draft".into(), saved_at: 1.0 }));
    let read = Read { content: "f(a)\nb".into(), modified_at: 9.0, content_hash: None };
    e.step(Event::Loaded { path: path.into(), result: Ok(read) });
    assert!(e.docs.docs[path].read_only(), "a newer disk file locks the draft");
    e.apply(path, Command::Select(Selection::caret(1)));
    press(&mut e, path, Key::Command('\\'), mods(true, true, false));
    assert_eq!(e.docs.docs[path].editor.selection(), Selection::caret(4));
    press(&mut e, path, Key::Command('k'), mods(true, true, false));
    press(&mut e, path, Key::Command('/'), mods(false, true, false));
    assert_eq!(text(&e, path), "f(a)\nb");
}

#[test]
fn mod_alt_backslash_auto_indents_the_selected_lines_by_their_brackets() {
    let path = "/p/a.rs";
    let mut e = loaded(path, "fn f() {\nlet a = 1;\n}\n", 0);
    press(&mut e, path, Key::Command('a'), mods(false, true, false));
    assert_eq!(press(&mut e, path, Key::Command('\\'), mods(false, true, true)), Outcome::Handled);
    assert_eq!(text(&e, path), "fn f() {\n  let a = 1;\n}\n");
    // A language with no brace blocks keeps its text.
    let path = "/p/a.py";
    let mut e = loaded(path, "a:\nb\n", 0);
    press(&mut e, path, Key::Command('a'), mods(false, true, false));
    press(&mut e, path, Key::Command('\\'), mods(false, true, true));
    assert_eq!(text(&e, path), "a:\nb\n");
}

#[test]
fn mod_enter_opens_a_blank_line_below_and_enter_still_splits_the_line() {
    let path = "/p/a.rs";
    let mut e = loaded(path, "  ab\nc", 3);
    assert_eq!(press(&mut e, path, Key::Enter, mods(false, true, false)), Outcome::Handled);
    assert_eq!(text(&e, path), "  ab\n  \nc", "below the line, whatever the column");
    let mut e = loaded(path, "  ab", 3);
    press(&mut e, path, Key::Enter, Mods::default());
    assert_eq!(text(&e, path), "  a\n  b", "Enter splits the line and keeps its indent");
}
