//! A reply's Mermaid diagram: the zoom box steps and resets its view, a drag pans it, and View
//! fullscreen opens it full-window, where Exit fullscreen closes it.

use std::collections::HashMap;
use std::rc::Rc;

use model::diagram_view::{Action, PanZoom};
use rune::{Cx, El, Env, Runtime, col};

use super::{DIAGRAM_ZOOM, DiagramHooks, Hooks, ZoomedDiagram, diagram_zoom, prose};

const REPLY: &str = "A flow:\n\n```mermaid\ngraph TD\n  A[Start] --> B[End]\n```\n";

#[derive(Default)]
struct S {
    views: HashMap<String, PanZoom>,
    zoomed: Option<ZoomedDiagram>,
    saved: Vec<(String, String)>,
    menu_hook: bool,
    menu: Option<super::MermaidDownload>,
}

fn hooks(s: &S) -> Hooks<S> {
    let views = s.views.clone();
    Hooks {
        diagrams: Some(DiagramHooks {
            view: Rc::new(move |key: &str| views.get(key).copied().unwrap_or_default()),
            act: Rc::new(|s: &mut S, key: &str, action: Action, _tx: &mut rune::Tx| {
                if key == DIAGRAM_ZOOM {
                    if let Some(z) = s.zoomed.as_mut() {
                        z.view.apply(action);
                    }
                } else {
                    s.views.entry(key.to_owned()).or_default().apply(action);
                }
            }),
            open: Rc::new(|s: &mut S, z: ZoomedDiagram| s.zoomed = Some(z)),
            viewport: Rc::new(|s: &mut S, size: [f32; 2]| {
                if let Some(z) = s.zoomed.as_mut()
                    && z.viewport != Some(size)
                {
                    z.viewport = Some(size);
                }
            }),
        }),
        on_download: Some(Rc::new(|s: &mut S, file: super::Download, _tx: &mut rune::Tx| s.saved.push((file.filename, file.contents)))),
        on_mermaid_download_menu: s.menu_hook.then(|| -> super::OnMermaidDownloadMenu<S> { Rc::new(|s: &mut S, menu: super::MermaidDownload| s.menu = Some(menu)) }),
        ..Hooks::default()
    }
}

fn view(s: &S, _cx: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let hooks = hooks(s);
    let mut layer = Vec::new();
    if let Some(z) = &s.zoomed {
        diagram_zoom(t, z, &hooks, |s: &mut S| s.zoomed = None, &mut layer);
    }
    col().key("root").w_full().h_full().child(prose(t, "reply", REPLY, false, &hooks)).children(layer)
}

fn settle(rt: &mut Runtime<S>) {
    for _ in 0..30 {
        rt.frame(1.0 / 30.0);
    }
}

fn find(rt: &Runtime<S>, prefix: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with(prefix))).unwrap_or_else(|| panic!("{prefix} drawn"))
}

fn press(rt: &mut Runtime<S>, prefix: &str) {
    let e = find(rt, prefix);
    let (x, y) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn runtime() -> Runtime<S> {
    let mut rt = Runtime::new(S::default(), view, (760.0, 1200.0), Env::new(true, 1.0));
    for _ in 0..60 {
        rt.frame(1.0 / 30.0);
    }
    rt
}

fn only_view(rt: &Runtime<S>) -> PanZoom {
    assert_eq!(rt.state.views.len(), 1, "one diagram keeps a view: {:?}", rt.state.views.keys());
    *rt.state.views.values().next().expect("view")
}

#[test]
fn the_zoom_box_steps_and_resets_the_view() {
    let rt = &mut runtime();
    for label in ["diagram-zoom-in-", "diagram-zoom-out-", "diagram-reset-"] {
        let e = find(rt, label);
        assert!(e.rect[2] >= 28.0 && e.rect[3] >= 28.0, "{label} is a 28-point button: {:?}", e.rect);
    }
    press(rt, "diagram-zoom-in-");
    press(rt, "diagram-zoom-in-");
    assert_eq!(only_view(rt).zoom, 1.2);
    press(rt, "diagram-zoom-out-");
    assert_eq!(only_view(rt).zoom, 1.1);
    press(rt, "diagram-reset-");
    assert_eq!(only_view(rt), PanZoom::default(), "Reset goes back to the fit, centred");
}

#[test]
fn a_drag_on_the_diagram_pans_it() {
    let rt = &mut runtime();
    let stage = find(rt, "diagram-stage-");
    let (x, y) = (stage.rect[0] + stage.rect[2] / 2.0, stage.rect[1] + 20.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    for step in 1..=5 {
        rt.pointer_move(x + 8.0 * step as f32, y + 4.0 * step as f32);
        rt.frame(1.0 / 30.0);
    }
    rt.pointer_up(x + 40.0, y + 20.0);
    settle(rt);
    let v = only_view(rt);
    assert_eq!(v.pan, [40.0, 20.0], "the diagram follows the hand");
    assert!(!v.panning(), "the press let go");
}

#[test]
fn view_fullscreen_opens_the_diagram_full_window() {
    let rt = &mut runtime();
    press(rt, "diagram-fullscreen-");
    let z = rt.state.zoomed.clone().expect("the full-window view opens");
    assert!(z.source.contains("A[Start] --> B[End]"), "with the diagram's source: {}", z.source);
    settle(rt);
    assert!(rt.state.zoomed.as_ref().and_then(|z| z.viewport).is_some(), "its stage measured the room");
    find(rt, "diagram-zoom-dialog");
    press(rt, "diagram-zoom-exit");
    assert!(rt.state.zoomed.is_none(), "Exit fullscreen closes it");
}

#[test]
fn the_full_window_download_saves_the_diagram_source() {
    let rt = &mut runtime();
    press(rt, "diagram-fullscreen-");
    settle(rt);
    press(rt, "diagram-zoom-download");
    assert_eq!(rt.state.saved.len(), 1, "one save: {:?}", rt.state.saved);
    let (name, contents) = &rt.state.saved[0];
    assert_eq!(name, "file.mermaid");
    assert!(contents.contains("A[Start] --> B[End]"), "the diagram's source: {contents}");
}

#[test]
fn without_diagram_hooks_the_card_stays_still() {
    fn still(_: &(), _cx: &mut Cx<()>) -> El {
        prose(theme::tokens("termul", true), "reply", REPLY, false, &Hooks::<()>::default())
    }
    let rt = &mut Runtime::new((), still, (760.0, 1200.0), Env::new(true, 1.0));
    for _ in 0..30 {
        rt.frame(1.0 / 30.0);
    }
    assert!(!rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("diagram-"))), "no stage and no View fullscreen");
}

#[test]
fn the_inline_download_opens_the_format_menu_when_the_app_has_one() {
    // The hook is on before the first frame: a memoized card keeps the handlers its build
    // captured, so turning it on later would leave the direct download wired.
    let mut rt = Runtime::new(S { menu_hook: true, ..S::default() }, view, (760.0, 1200.0), Env::new(true, 1.0));
    for _ in 0..60 {
        rt.frame(1.0 / 30.0);
    }
    press(&mut rt, "code-download-reply-seg1-0");
    let menu = rt.state.menu.clone().expect("the download opens its format menu");
    assert_eq!(menu.key, "code-download-reply-seg1-0");
    assert!(menu.source.contains("graph TD"), "the menu carries the diagram source");
    assert!(rt.state.saved.is_empty(), "nothing downloads before a format is picked");
}

#[test]
fn the_full_window_download_opens_the_format_menu_when_the_app_has_one() {
    let mut rt = runtime();
    rt.state.menu_hook = true;
    press(&mut rt, "diagram-fullscreen");
    press(&mut rt, "diagram-zoom-download");
    let menu = rt.state.menu.clone().expect("the full-window download opens its format menu");
    assert_eq!(menu.key, "diagram-zoom-download");
    assert!(rt.state.saved.is_empty(), "nothing downloads before a format is picked");
}

#[test]
fn diagram_svg_is_a_self_contained_document() {
    let t = theme::tokens("termul", true);
    let svg = super::diagram_svg(t, "graph TD\n  A[Start] --> B[End]\n").expect("a flowchart renders");
    assert!(svg.starts_with("<svg"), "a document, not a fragment: {}", &svg[..svg.len().min(80)]);
    assert!(svg.contains("width=\"") && svg.contains("height=\""), "the root declares its drawing size");
    // React exports mermaid's light default: no dark card behind the drawing, and dark ink so
    // the labels read on the light page the file lands on.
    assert!(!svg.contains("width=\"100%\" height=\"100%\""), "no full-size backdrop is painted: {}", &svg[..svg.len().min(120)]);
    let label = svg.lines().find(|line| line.contains(">Start</text>")).expect("the label is drawn");
    let fill = label.split("fill=\"#").nth(1).expect("the label names its ink");
    let channel = |at: usize| u8::from_str_radix(&fill[at..at + 2], 16).expect("a hex fill");
    assert!([channel(0), channel(2), channel(4)].iter().all(|c| *c < 0x80), "the label is dark ink for a light page: {label}");
    assert!(super::diagram_svg(t, "this is not a diagram").is_none(), "an unknown diagram type renders nothing");
}

