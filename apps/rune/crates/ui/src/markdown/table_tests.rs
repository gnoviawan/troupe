//! The full-window table: Copy takes the table's own source, as the inline Copy does, while
//! the view still resolves reference links the reply defines in another run.

use std::rc::Rc;

use rune::{Cx, El, Env, Runtime, col};

use super::{Hooks, ZoomedTable, prose, table_zoom};

const TABLE: &str = "| Name | Link |\n| --- | --- |\n| a | [docs][r] |\n";
const REPLY: &str = "Intro with [docs][r].\n\n| Name | Link |\n| --- | --- |\n| a | [docs][r] |\n\nAfter.\n\n[r]: https://example.com/\n";

#[derive(Default)]
struct S {
    zoomed: Option<ZoomedTable>,
}

fn view(s: &S, _cx: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let hooks = Hooks::<S> { on_table_zoom: Rc::new(|s: &mut S, table: ZoomedTable| s.zoomed = Some(table)), ..Hooks::default() };
    let mut layer = Vec::new();
    if let Some(table) = &s.zoomed {
        table_zoom(t, table, true, &hooks, |s: &mut S| s.zoomed = None, &mut layer);
    }
    col().key("root").w_full().h_full().child(prose(t, "reply", REPLY, false, &hooks)).children(layer)
}

fn press(rt: &mut Runtime<S>, key: &str) {
    let e = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} drawn"));
    let (x, y) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..30 {
        rt.frame(1.0 / 30.0);
    }
}

#[test]
fn fullscreen_copy_takes_the_table_source_and_the_view_resolves_references() {
    let clipboard = rune::clipboard::memory();
    let rt = &mut Runtime::new(S::default(), view, (760.0, 1200.0), Env::new(true, 1.0));
    rt.use_clipboard(&clipboard);
    for _ in 0..60 {
        rt.frame(1.0 / 30.0);
    }
    press(rt, "table-fullscreen");
    let zoomed = rt.state.zoomed.clone().expect("the fullscreen view opens");
    assert_eq!(zoomed.src, TABLE);
    let dialog = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("table-zoom-dialog")).expect("dialog drawn").path;
    let texts: Vec<String> = rt.elements().into_iter().filter(|e| e.path.starts_with(&dialog)).filter_map(|e| e.text).collect();
    assert!(!texts.iter().any(|t| t.contains("[docs]")), "the reference resolves in the full view: {texts:?}");
    press(rt, "table-zoom-copy");
    assert_eq!(clipboard.text().as_deref().map(String::as_str), Some(TABLE));
}
