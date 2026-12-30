//! The code gutter folds a block the way CodeMirror's `foldGutter` does: the marker hides
//! the lines after the opener, the placeholder reads "folded code", and moving the caret
//! into the fold opens it.

use model::editor::{Event, Read, sha256_hex};
use rune::{El, Env, Key, KeyEvent, Mods, Runtime};

use super::Editors;

fn view(s: &Editors, _cx: &mut rune::Cx<Editors>) -> El {
    let t = theme::tokens("termul", true);
    let path = s.docs.docs.keys().next().cloned().unwrap_or_default();
    super::view(s, |e| e, |e| e, t, &path).unwrap_or_else(rune::el)
}

fn open(path: &str, disk: &str) -> Runtime<Editors> {
    let mut e = Editors::default();
    e.open(path, None);
    let read = Read {
        content: disk.to_owned(),
        modified_at: 1.0,
        content_hash: Some(sha256_hex(disk)),
    };
    e.step(Event::Loaded {
        path: path.to_owned(),
        result: Ok(read),
    });
    e.effects.clear();
    e.focused = Some(path.to_owned());
    let mut rt = Runtime::new(e, view, (1000.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

fn tap(rt: &mut Runtime<Editors>, key: &str) {
    let (x, y) = rt.find(key).expect(key);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    rt.frame(0.032);
}

fn shows(rt: &Runtime<Editors>, text: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.contains(text)))
}

const SRC: &str = "export function greet(name: string): string {\n  return `Hello, ${name}!`\n}\n";

#[test]
fn the_gutter_folds_the_block_and_the_placeholder_opens_it() {
    let path = "/p/src/app.ts";
    let mut rt = open(path, SRC);
    let marker = format!("editor-fold-{path}-0");
    let folded = format!("editor-folded-{path}-0");
    assert!(
        rt.find(&marker).is_some(),
        "the brace line has a fold marker"
    );
    assert!(shows(&rt, "Hello"), "the body is on screen");
    tap(&mut rt, &marker);
    assert!(rt.state.panes[path].closed.contains(&0));
    assert!(
        rt.find(&folded).is_some(),
        "a folded block shows the placeholder"
    );
    assert!(!shows(&rt, "Hello"), "the body is hidden");
    tap(&mut rt, &folded);
    assert!(rt.state.panes[path].closed.is_empty());
    assert!(shows(&rt, "Hello"), "the placeholder opens the block");
}

#[test]
fn moving_the_caret_into_a_fold_opens_it() {
    let path = "/p/src/app.ts";
    let mut rt = open(path, SRC);
    tap(&mut rt, &format!("editor-fold-{path}-0"));
    assert!(!shows(&rt, "Hello"));
    rt.update(|e, _| {
        e.key(
            path,
            &KeyEvent {
                key: Key::Down,
                mods: Mods::default(),
            },
        );
    });
    rt.frame(0.016);
    assert!(
        rt.state.panes[path].closed.is_empty(),
        "the caret inside the fold opens it"
    );
    assert!(shows(&rt, "Hello"));
}

const TWO: &str = "fn a() {\n  x\n}\nfn b() {\n  y\n}\n";

fn loaded(path: &str, text: &str) -> Editors {
    let mut e = Editors::default();
    e.open(path, None);
    e.step(Event::Loaded {
        path: path.to_owned(),
        result: Ok(Read {
            content: text.to_owned(),
            modified_at: 1.0,
            content_hash: Some(sha256_hex(text)),
        }),
    });
    e.effects.clear();
    e
}

#[test]
fn replace_next_moves_a_fold_below_the_edit() {
    let path = "/p/src/app.ts";
    let mut e = loaded(path, TWO);
    e.toggle_fold(path, 3);
    assert!(e.panes[path].closed.contains(&3));
    let at = e.docs.docs[path].editor.text().find('x').unwrap();
    e.apply(
        path,
        troupe_editor::Command::Select(troupe_editor::Selection {
            anchor: at,
            head: at + 1,
        }),
    );
    e.open_find(path, true);
    e.panes
        .get_mut(path)
        .unwrap()
        .find
        .as_mut()
        .unwrap()
        .replace = rune::TextEdit::new("x\n");
    e.replace_next(path);
    assert_eq!(
        e.panes[path].closed.iter().copied().collect::<Vec<_>>(),
        vec![4]
    );
}

#[test]
fn replace_all_drops_folds_when_matches_sit_on_several_lines() {
    let path = "/p/src/app.ts";
    let mut e = loaded(path, TWO);
    e.toggle_fold(path, 3);
    e.open_find(path, true);
    let bar = e.panes.get_mut(path).unwrap().find.as_mut().unwrap();
    bar.query = rune::TextEdit::new("fn");
    bar.replace = rune::TextEdit::new("fn\n");
    e.replace_all(path);
    assert!(e.panes[path].closed.is_empty());
}

#[test]
fn undo_moves_a_fold_that_a_newline_above_it_pushed_down() {
    let path = "/p/src/app.ts";
    let mut e = loaded(path, "top\nfn a() {\n  if ok {\n    x\n  }\n}\n");
    e.toggle_fold(path, 1);
    assert!(e.panes[path].closed.contains(&1));
    let at = e.docs.docs[path].editor.rope().line_to_char(1);
    e.apply(
        path,
        troupe_editor::Command::Select(troupe_editor::Selection::caret(at)),
    );
    e.apply(path, troupe_editor::Command::Insert("\n".into()));
    assert!(
        e.panes[path].closed.contains(&2),
        "{:?}",
        e.panes[path].closed
    );
    let end = e.docs.docs[path].editor.rope().len_chars();
    e.apply(
        path,
        troupe_editor::Command::Select(troupe_editor::Selection::caret(end)),
    );
    e.apply(path, troupe_editor::Command::Undo);
    assert_eq!(
        e.panes[path].closed.iter().copied().collect::<Vec<_>>(),
        vec![1]
    );
}

#[test]
fn replace_next_opens_a_fold_when_it_only_selects_the_match() {
    let path = "/p/src/app.ts";
    let mut e = loaded(path, "fn b() {\n  zz\n}\n");
    e.toggle_fold(path, 0);
    e.open_find(path, true);
    e.panes.get_mut(path).unwrap().find.as_mut().unwrap().query = rune::TextEdit::new("zz");
    e.replace_next(path);
    assert!(
        e.panes[path].closed.is_empty(),
        "the selected match was inside the fold"
    );
}

#[test]
fn a_reload_drops_folds() {
    let path = "/p/src/app.ts";
    let mut e = loaded(path, TWO);
    e.toggle_fold(path, 3);
    e.step(Event::Reload {
        path: path.to_owned(),
    });
    e.step(Event::Loaded {
        path: path.to_owned(),
        result: Ok(Read {
            content: TWO.to_owned(),
            modified_at: 2.0,
            content_hash: Some(sha256_hex(TWO)),
        }),
    });
    assert!(e.panes[path].closed.is_empty());
}

#[test]
fn an_earlier_tabs_save_that_replaces_the_text_opens_the_folds() {
    let path = "/p/src/app.ts";
    let read = || Event::Loaded {
        path: path.to_owned(),
        result: Ok(Read {
            content: TWO.to_owned(),
            modified_at: 1.0,
            content_hash: Some(sha256_hex(TWO)),
        }),
    };
    let mut e = loaded(path, TWO);
    e.apply(path, troupe_editor::Command::Insert("// new\n".into()));
    let saved = e.docs.docs[path].editor.text();
    e.save(path);
    e.step(Event::Close {
        path: path.to_owned(),
    });
    e.open(path, None);
    e.step(read());
    e.toggle_fold(path, 3);
    assert!(e.panes[path].closed.contains(&3));
    e.step(Event::Written {
        path: path.to_owned(),
        content: saved.clone(),
        result: Ok(()),
    });
    assert_eq!(e.docs.docs[path].editor.text(), saved);
    assert!(
        e.panes[path].closed.is_empty(),
        "line 3 is another line now"
    );
}
