//! Front matter editing: the properties panel adds, changes and removes keys,
//! and a nested value stays read-only.

use model::editor::{Event, Read, sha256_hex};
use rune::{El, Env, Runtime};

use super::Editors;
use super::frontmatter::{self, Value};

fn view(s: &Editors, _cx: &mut rune::Cx<Editors>) -> El {
    let t = theme::tokens("termul", true);
    let path = s.docs.docs.keys().next().cloned().unwrap_or_default();
    super::view(s, |e| e, |e| e, t, &path).unwrap_or_else(rune::el)
}

fn open(disk: &str) -> Runtime<Editors> {
    let path = "/p/docs/meta.md";
    let mut e = Editors::default();
    e.open(path, None);
    let read = Read { content: disk.to_owned(), modified_at: 1.0, content_hash: Some(sha256_hex(disk)) };
    e.step(Event::Loaded { path: path.to_owned(), result: Ok(read) });
    e.effects.clear();
    e.focused = Some(path.to_owned());
    let mut rt = Runtime::new(e, view, (1000.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

fn tap(rt: &mut Runtime<Editors>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    rt.frame(0.032);
}

fn shows(rt: &Runtime<Editors>, text: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(text))
}

const DOC: &str = "---\ntitle: Doc\nstatus: draft\ncontext:\n  - alpha\n  - beta\nmetadata:\n  path: /very/long\n---\n\n# Meta\n";

#[test]
fn parse_keeps_scalars_lists_and_nested_values() {
    let entries = frontmatter::parse(DOC);
    assert_eq!(entries[0].key, "title");
    assert_eq!(entries[0].value, Value::Scalar("Doc".into()));
    assert_eq!(entries[2].value, Value::List(vec!["alpha".into(), "beta".into()]));
    assert!(matches!(entries[3].value, Value::Nested { .. }));
    assert_eq!(frontmatter::parse_scalar("007"), "007");
    assert_eq!(frontmatter::parse_scalar(" true "), "true");
    assert_eq!(frontmatter::parse_scalar("12"), "12");
}

#[test]
fn the_panel_rejects_an_empty_or_duplicate_key_and_removes_a_property() {
    let path = "/p/docs/meta.md";
    let mut rt = open(DOC);
    assert!(shows(&rt, "Properties"));
    assert!(shows(&rt, "Doc"));
    tap(&mut rt, &format!("fm-add-{path}"));
    tap(&mut rt, &format!("fm-commit-{path}"));
    assert!(shows(&rt, "Key cannot be empty"));
    rt.update(|e, _| {
        e.fm.get_mut(path).expect("file").key = rune::TextEdit::new("title");
    });
    rt.frame(0.016);
    tap(&mut rt, &format!("fm-commit-{path}"));
    assert!(shows(&rt, "Key already exists"));
    tap(&mut rt, &format!("fm-remove-{path}-status"));
    let text = rt.state.docs.docs[path].editor.text();
    assert!(!text.contains("status:"), "{text}");
    assert!(text.contains("title: Doc"), "{text}");
    tap(&mut rt, &format!("fm-item-{path}-context-0"));
    let text = rt.state.docs.docs[path].editor.text();
    assert!(!text.contains("alpha"), "{text}");
    assert!(text.contains("beta"), "{text}");
}

#[test]
fn a_scalar_commits_when_the_field_loses_focus() {
    let path = "/p/docs/meta.md";
    let mut rt = open(DOC);
    rt.update(|e, _| {
        e.fm.get_mut(path).unwrap().drafts.get_mut("title").unwrap().text = "Readable Doc".into();
    });
    rt.frame(0.016);
    rt.update(|e, _| {
        e.frontmatter_blur(Some(&format!("fm-value-{path}-title")));
    });
    assert!(rt.state.docs.docs[path].editor.text().contains("title: Doc"), "focus keeps the draft");
    rt.update(|e, _| {
        e.frontmatter_blur(None);
    });
    rt.frame(0.016);
    assert!(rt.state.docs.docs[path].editor.text().contains("title: Readable Doc"));
}
