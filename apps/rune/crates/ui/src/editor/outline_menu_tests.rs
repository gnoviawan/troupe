//! `OutlineDepthMenu` in Rune: the depth trigger opens "Show headings down to", a level sets
//! the depth and keeps the menu open, Collapse all and Expand all show only when they apply,
//! and Hide outline closes the panel.

use model::editor::{Event, Read, sha256_hex};
use rune::{El, Env, Key, KeyEvent, Mods, Runtime};

use super::super::Editors;

const PATH: &str = "/p/guide.md";
const TEXT: &str = "# Guide\n\n## Install\n\n### Linux\n\n## Use\n\n# Next\n";

fn view(s: &Editors, _cx: &mut rune::Cx<Editors>) -> El {
    let t = theme::tokens("termul", true);
    let mut layer = Vec::new();
    let page = super::super::view(s, |e| e, |e| e, t, PATH).unwrap_or_else(rune::el);
    super::layer(s, |e| e, |e| e, t, &mut layer);
    crate::overlay::root(page, layer)
}

fn open() -> Runtime<Editors> {
    let mut e = Editors::default();
    e.open(PATH, None);
    let read = Read { content: TEXT.to_owned(), modified_at: 1.0, content_hash: Some(sha256_hex(TEXT)) };
    e.step(Event::Loaded { path: PATH.to_owned(), result: Ok(read) });
    e.effects.clear();
    let mut rt = Runtime::new(e, view, (1200.0, 900.0), Env::new(true, 1.0));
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

fn menu_open(rt: &Runtime<Editors>) -> bool {
    rt.find(&format!("toc-depth-menu-{PATH}-menu")).is_some()
}

fn row_named(rt: &Runtime<Editors>, name: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.role == "menuitem" && e.label.as_deref() == Some(name))
        .and_then(|e| e.key)
}

#[test]
fn the_depth_trigger_opens_show_headings_down_to_with_six_levels() {
    let mut rt = open();
    assert!(!menu_open(&rt));
    tap(&mut rt, &format!("toc-depth-{PATH}"));
    assert!(menu_open(&rt), "the trigger opens the menu");
    assert_eq!(rt.state.toc_menu.as_deref(), Some(PATH));
    for level in 1..=6 {
        assert!(rt.find(&format!("toc-depth-{PATH}-h{level}")).is_some(), "H{level} segment");
    }
    assert!(row_named(&rt, "Hide outline").is_some());
    // Nothing is collapsed yet: Collapse all, no Expand all.
    assert!(row_named(&rt, "Collapse all").is_some());
    assert!(row_named(&rt, "Expand all").is_none());
}

#[test]
fn a_level_sets_the_depth_and_keeps_the_menu_open() {
    let mut rt = open();
    assert_eq!(rt.state.toc.depth, 3);
    tap(&mut rt, &format!("toc-depth-{PATH}"));
    tap(&mut rt, &format!("toc-depth-{PATH}-h2"));
    assert_eq!(rt.state.toc.depth, 2);
    assert!(menu_open(&rt), "the track does not close the menu");
    assert!(rt.find(&format!("toc-row-{PATH}-3:Linux:0")).is_none(), "H3 rows hide at H1–H2");
    tap(&mut rt, &format!("toc-depth-{PATH}-h6"));
    assert_eq!(rt.state.toc.depth, 6);
    assert!(rt.find(&format!("toc-row-{PATH}-3:Linux:0")).is_some());
}

#[test]
fn collapse_all_then_expand_all_swap_and_each_closes_the_menu() {
    let mut rt = open();
    tap(&mut rt, &format!("toc-depth-{PATH}"));
    let collapse = row_named(&rt, "Collapse all").expect("Collapse all row");
    tap(&mut rt, &collapse);
    assert!(!menu_open(&rt), "a row closes the menu");
    let collapsed: Vec<_> = rt.state.panes[PATH].toc.collapsed.iter().cloned().collect();
    assert_eq!(collapsed, ["1:Guide:0", "2:Install:0"]);
    assert!(rt.find(&format!("toc-row-{PATH}-2:Install:0")).is_none(), "children hide");

    tap(&mut rt, &format!("toc-depth-{PATH}"));
    assert!(row_named(&rt, "Collapse all").is_none(), "everything is collapsed");
    let expand = row_named(&rt, "Expand all").expect("Expand all row");
    tap(&mut rt, &expand);
    assert!(rt.state.panes[PATH].toc.collapsed.is_empty());
    assert!(rt.find(&format!("toc-row-{PATH}-3:Linux:0")).is_some());
}

#[test]
fn hide_outline_closes_the_panel_and_escape_closes_the_menu() {
    let mut rt = open();
    tap(&mut rt, &format!("toc-depth-{PATH}"));
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    rt.frame(0.016);
    rt.frame(0.032);
    assert!(!menu_open(&rt), "Escape closes the menu");
    assert!(rt.state.toc.open);

    tap(&mut rt, &format!("toc-depth-{PATH}"));
    let hide = row_named(&rt, "Hide outline").expect("Hide outline row");
    tap(&mut rt, &hide);
    assert!(!rt.state.toc.open, "Hide outline hides the outline");
    assert!(rt.find(&format!("toc-panel-{PATH}")).is_none());
    assert!(rt.state.toc_menu.is_none());
}
