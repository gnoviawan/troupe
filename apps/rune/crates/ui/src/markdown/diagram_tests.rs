//! A reply's Mermaid diagram: Zoom in, Zoom out and Reset view step its view within `PanZoom`'s
//! bounds, a drag pans it, Download saves `diagram.mmd`, and View fullscreen opens it full
//! window with its own view.

use std::rc::Rc;

use rune::{Cx, El, Env, Runtime, col};

use super::{DiagramView, DiagramViews, Download, Hooks, ZoomedTable, prose, table_zoom};

const REPLY: &str = "The flow:\n\n```mermaid\ngraph TD\n  A --> B\n```\n";
/// The diagram card's key: the reply's second segment, its first fence.
const CARD: &str = "reply-seg1-0";

#[derive(Default)]
struct S {
    views: DiagramViews,
    zoomed: Option<ZoomedTable>,
    downloads: Vec<Download>,
}

fn view(s: &S, _cx: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let hooks = Hooks::<S> {
        on_table_zoom: Rc::new(|s: &mut S, table: ZoomedTable| s.zoomed = Some(table)),
        on_download: Some(Rc::new(|s: &mut S, file: Download, _| s.downloads.push(file))),
        diagram_views: Some(s.views.clone()),
        ..Hooks::default()
    };
    let mut layer = Vec::new();
    if let Some(table) = &s.zoomed {
        table_zoom(t, table, true, &hooks, |s: &mut S| s.zoomed = None, &mut layer);
    }
    col().key("root").w_full().h_full().child(prose(t, "reply", REPLY, false, &hooks)).children(layer)
}

fn center(rt: &Runtime<S>, key: &str) -> (f32, f32) {
    let e = rt.elements().into_iter().filter(|e| !e.exiting).find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} drawn"));
    (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0)
}

fn settle(rt: &mut Runtime<S>) {
    for _ in 0..30 {
        rt.frame(1.0 / 30.0);
    }
}

fn press(rt: &mut Runtime<S>, key: &str) {
    let (x, y) = center(rt, key);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn shown(rt: &Runtime<S>, key: &str) -> DiagramView {
    rt.state.views.borrow().get(key).copied().unwrap_or_default()
}

fn disabled(rt: &Runtime<S>, key: &str) -> bool {
    rt.elements().into_iter().filter(|e| !e.exiting).find(|e| e.key.as_deref() == Some(key)).is_some_and(|e| !e.focusable)
}

fn runtime() -> Runtime<S> {
    let mut rt = Runtime::new(S::default(), view, (760.0, 900.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

#[test]
fn zoom_steps_within_the_bounds_and_reset_view_returns() {
    let mut rt = runtime();
    assert!(disabled(&rt, &format!("diagram-reset-{CARD}")), "nothing to reset at first");
    press(&mut rt, &format!("diagram-zoom-in-{CARD}"));
    press(&mut rt, &format!("diagram-zoom-in-{CARD}"));
    assert_eq!(shown(&rt, CARD).zoom, 1.2);
    for _ in 0..30 {
        if disabled(&rt, &format!("diagram-zoom-in-{CARD}")) {
            break;
        }
        press(&mut rt, &format!("diagram-zoom-in-{CARD}"));
    }
    assert_eq!(shown(&rt, CARD).zoom, super::MAX_ZOOM, "Zoom in stops at 3");
    press(&mut rt, &format!("diagram-reset-{CARD}"));
    assert!(shown(&rt, CARD).is_reset(), "Reset view goes back to zoom 1");
    for _ in 0..10 {
        if disabled(&rt, &format!("diagram-zoom-out-{CARD}")) {
            break;
        }
        press(&mut rt, &format!("diagram-zoom-out-{CARD}"));
    }
    assert_eq!(shown(&rt, CARD).zoom, super::MIN_ZOOM, "Zoom out stops at 0.5");
}

#[test]
fn a_drag_pans_the_diagram() {
    let mut rt = runtime();
    let (x, y) = center(&rt, &format!("diagram-viewport-{CARD}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    for n in 1..=6 {
        rt.pointer_move(x + 5.0 * n as f32, y + 2.0 * n as f32);
        rt.frame(1.0 / 60.0);
    }
    rt.pointer_up(x + 30.0, y + 12.0);
    settle(&mut rt);
    assert_eq!(shown(&rt, CARD).pan, (30.0, 12.0), "the diagram follows the pointer");
    assert!(!disabled(&rt, &format!("diagram-reset-{CARD}")), "a pan can be reset");
}

#[test]
fn download_saves_the_source_and_fullscreen_opens_the_diagram() {
    let mut rt = runtime();
    press(&mut rt, &format!("diagram-download-{CARD}"));
    let file = rt.state.downloads.last().expect("a download");
    assert_eq!((file.filename.as_str(), file.contents.as_str()), ("diagram.mmd", "graph TD\n  A --> B"));
    press(&mut rt, &format!("diagram-zoom-in-{CARD}"));
    press(&mut rt, &format!("diagram-fullscreen-{CARD}"));
    let zoomed = rt.state.zoomed.clone().expect("the full-window view");
    assert!(zoomed.diagram && zoomed.src == "graph TD\n  A --> B");
    assert!(rt.elements().into_iter().any(|e| e.label.as_deref() == Some("Diagram") && e.role == "dialog"));
    let full = super::diagram::DIAGRAM_ZOOM_VIEW;
    assert!(shown(&rt, full).is_reset(), "the full window opens at zoom 1");
    press(&mut rt, &format!("diagram-zoom-in-{full}"));
    assert_eq!(shown(&rt, full).zoom, 1.1, "its own zoom");
    assert_eq!(shown(&rt, CARD).zoom, 1.1, "the card keeps its own");
    press(&mut rt, "table-zoom-exit");
    assert!(rt.state.zoomed.is_none(), "Exit fullscreen closes it");
}

