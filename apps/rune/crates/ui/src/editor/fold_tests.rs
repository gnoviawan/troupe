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
        e.key(path, &KeyEvent {
            key: Key::Down,
            mods: Mods::default(),
        });
    });
    rt.frame(0.016);
    assert!(
        rt.state.panes[path].closed.is_empty(),
        "the caret inside the fold opens it"
    );
    assert!(shows(&rt, "Hello"));
}
