//! `UnsupportedFileView`: Show in File Manager shows only when the app offers a reveal hook and
//! the file is not missing (`isTauriContext() && reason !== 'missing'`); Copy Path always does.

use model::editor::Event;
use rune::{El, Env, Runtime};

use super::{Editors, PreviewHost};

const PATH: &str = "/p/blob.bin";

fn reveal(s: &mut Editors, path: &str) {
    s.focused = Some(format!("revealed:{path}"));
}

fn view(s: &Editors, _cx: &mut rune::Cx<Editors>) -> El {
    let t = theme::tokens("termul", true);
    let host = PreviewHost { phone: false, html: &|_, _| rune::el(), diagrams: None, on_link: None, reveal: Some(reveal) };
    super::view_with(s, |e| e, |e| e, t, PATH, &host).unwrap_or_else(rune::el)
}

fn view_without(s: &Editors, _cx: &mut rune::Cx<Editors>) -> El {
    let t = theme::tokens("termul", true);
    super::view(s, |e| e, |e| e, t, PATH).unwrap_or_else(rune::el)
}

fn refused(code: &str, view: fn(&Editors, &mut rune::Cx<Editors>) -> El) -> Runtime<Editors> {
    let mut e = Editors::default();
    e.open(PATH, None);
    e.step(Event::Loaded { path: PATH.to_owned(), result: Err((code.to_owned(), "(5 MB, limit 1 MB)".to_owned())) });
    let mut rt = Runtime::new(e, view, (900.0, 600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

fn has(rt: &Runtime<Editors>, key: &str) -> bool {
    rt.find(key).is_some()
}

#[test]
fn show_in_file_manager_shows_for_a_file_that_exists_and_runs_the_hook() {
    for code in ["BINARY_FILE", "FILE_TOO_LARGE", "IO_ERROR"] {
        let mut rt = refused(code, view);
        assert!(has(&rt, "editor-reveal"), "{code}: shown");
        assert!(has(&rt, "editor-copy-path"));
        let (x, y) = rt.find("editor-reveal").expect("the button");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.032);
        assert_eq!(rt.state.focused.as_deref(), Some("revealed:/p/blob.bin"), "{code}: the press reveals the file");
    }
}

#[test]
fn a_missing_file_has_no_show_in_file_manager() {
    let rt = refused("NOT_FOUND", view);
    assert!(!has(&rt, "editor-reveal"), "reason 'missing' hides it");
    assert!(has(&rt, "editor-copy-path"), "Copy Path stays");
}

#[test]
fn without_a_hook_there_is_no_show_in_file_manager() {
    let rt = refused("BINARY_FILE", view_without);
    assert!(!has(&rt, "editor-reveal"), "the web, or a remote host");
    assert!(has(&rt, "editor-copy-path"));
}
