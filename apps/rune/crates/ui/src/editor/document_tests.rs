//! The document view's page: the space between two blocks, what a block of prose is, and the
//! boxed and full-width columns.

use model::editor::{Event, Read, markdown as md, sha256_hex};
use rune::{El, Env, Key, KeyEvent, Mods, Runtime};

use super::document::{Flow, Page, flow, gap};
use super::{Editors, PreviewHost};

const PATH: &str = "/p/docs/page.md";

fn flows(src: &str) -> Vec<Flow> {
    let mut e = Editors::default();
    e.open(PATH, None);
    e.step(Event::Loaded { path: PATH.to_owned(), result: Ok(read(src)) });
    let rope = e.docs.docs[PATH].editor.rope();
    md::blocks(rope).iter().map(|block| flow(block, &md::source(rope, block))).collect()
}

fn read(text: &str) -> Read {
    Read { content: text.to_owned(), modified_at: 1.0, content_hash: Some(sha256_hex(text)) }
}

#[test]
fn a_block_of_prose_is_told_apart_by_its_first_lines() {
    let one = |src: &str| {
        let all = flows(src);
        assert_eq!(all.len(), 1, "{src:?} is one block");
        all[0]
    };
    assert_eq!(one("plain words\nover two lines\n"), Flow::Text);
    assert_eq!(one("**bold** start\n"), Flow::Text);
    assert_eq!(one("-5 degrees\n"), Flow::Text);
    assert_eq!(one("2026 was a year\n"), Flow::Text);
    assert_eq!(one("a | b, no table\nmore\n"), Flow::Text);
    assert_eq!(one("- a\n- b\n"), Flow::List);
    assert_eq!(one("* a\n"), Flow::List);
    assert_eq!(one("12. a\n"), Flow::List);
    assert_eq!(one("3) a\n"), Flow::List);
    assert_eq!(one("- [ ] a\n"), Flow::List);
    assert_eq!(one("> said\n"), Flow::Quote);
    assert_eq!(one("***\n"), Flow::Rule);
    assert_eq!(one("- - -\n"), Flow::Rule);
    assert_eq!(one("| a | b |\n|---|:-:|\n| 1 | 2 |\n"), Flow::Table);
    assert_eq!(one("a | b\n--- | ---\n"), Flow::Table);
    assert_eq!(one("   | a | b |\n   |---|---|\n"), Flow::Table);
    for indent in ["    ", "\t", "  \t"] {
        assert_eq!(one(&format!("{indent}| a | b |\n{indent}|---|---|\n")), Flow::Frame, "{indent:?} makes it code");
    }
    assert_eq!(one("Title\n=====\n"), Flow::Heading(1));
    assert_eq!(one("Part\n---\n"), Flow::Heading(2));
    assert_eq!(one("```rs\nfn a() {}\n```\n"), Flow::Frame);
    assert_eq!(one("### Third\n"), Flow::Heading(3));
}

#[test]
fn a_heading_sits_nearer_its_own_text_than_the_text_before_it() {
    for level in 1..=6 {
        let heading = Flow::Heading(level);
        for text in [Flow::Text, Flow::List, Flow::Quote] {
            assert!(gap(Some(Flow::Text), heading) > 2.0 * gap(Some(heading), text), "h{level} before {text:?}");
        }
    }
    assert!(gap(Some(Flow::Text), Flow::Heading(2)) > gap(Some(Flow::Text), Flow::Heading(3)));
    assert_eq!(gap(None, Flow::Heading(1)), 0.0, "the page's own padding is above its first block");
}

#[test]
fn items_split_by_a_blank_line_stay_one_list() {
    assert_eq!(gap(Some(Flow::List), Flow::List), 6.0);
    assert!(gap(Some(Flow::List), Flow::Text) > 6.0);
}

#[test]
fn no_two_neighbours_touch() {
    let all = [Flow::Properties, Flow::Heading(1), Flow::Heading(2), Flow::Heading(3), Flow::Heading(6), Flow::Frame, Flow::Table, Flow::Rule, Flow::Quote, Flow::List, Flow::Text];
    for prev in all {
        for next in all {
            assert!(gap(Some(prev), next) >= 4.0, "{prev:?} then {next:?}");
        }
    }
}

#[test]
fn the_boxed_column_holds_its_measure_and_the_full_one_fills_the_pane() {
    let boxed = Page::new(1400.0, false, false);
    assert_eq!(boxed.text_width(1400.0), 720.0);
    assert_eq!(boxed.text_width(700.0), 604.0, "a pane under the measure keeps the side padding");
    let full = Page::new(1400.0, false, true);
    assert_eq!(full.text_width(1400.0), 1320.0);
    for full_width in [false, true] {
        let narrow = Page::new(400.0, false, full_width);
        assert!(narrow.narrow);
        assert_eq!(narrow.text_width(400.0), 368.0);
    }
    assert!(Page::new(0.0, true, false).narrow, "before the first layout a phone is narrow");
    assert_eq!(Page::new(844.0, true, false), Page::new(844.0, true, true), "a phone on its side fills the pane");
}

/// The editors and the setting the app keeps for them.
#[derive(Default)]
struct App {
    editors: Editors,
    full: bool,
}

fn view(s: &App, _cx: &mut rune::Cx<App>) -> El {
    let t = theme::tokens("termul", true);
    let pane = |_: &App, _: &str| rune::el();
    let host = PreviewHost { full_width: s.full, on_full_width: Some(|s: &mut App, full| s.full = full), ..PreviewHost::new(&pane) };
    super::view_with(s, |s| &s.editors, |s| &mut s.editors, t, PATH, &host).unwrap_or_else(rune::el)
}

fn open(text: &str) -> Runtime<App> {
    let mut app = App::default();
    app.editors.open(PATH, None);
    app.editors.step(Event::Loaded { path: PATH.to_owned(), result: Ok(read(text)) });
    let mut rt = Runtime::new(app, view, (1400.0, 900.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<App>) {
    for _ in 0..4 {
        rt.frame(0.016);
    }
}

fn tap(rt: &mut Runtime<App>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

#[test]
fn the_toolbar_switches_the_column_and_the_source_wraps_to_it() {
    let mut rt = open("# One\n\nwords\n");
    let toggle = format!("editor-full-width-{PATH}");
    let boxed = rt.state.editors.panes[PATH].columns;
    tap(&mut rt, &toggle);
    assert!(rt.state.full);
    let full = rt.state.editors.panes[PATH].columns;
    assert!(full > boxed + 40, "the source block wraps to the wider column: {boxed} then {full}");
    tap(&mut rt, &toggle);
    assert!(!rt.state.full);
    assert_eq!(rt.state.editors.panes[PATH].columns, boxed);
}

#[test]
fn the_source_view_leaves_the_toggle_in_place_and_inert() {
    let mut rt = open("# One\n");
    let toggle = format!("editor-full-width-{PATH}");
    let before = rt.find(&toggle).expect("in the preview");
    rt.update(|s, _| s.editors.set_preview(PATH, false));
    settle(&mut rt);
    assert_eq!(rt.find(&toggle), Some(before));
    tap(&mut rt, &toggle);
    assert!(!rt.state.full);
}

fn text(rt: &Runtime<App>) -> String {
    rt.state.editors.docs.docs[PATH].editor.text()
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    settle(rt);
}

fn focus(rt: &mut Runtime<App>, key: &str) {
    let to = key.to_owned();
    rt.update(move |_, tx| tx.focus(to, true));
    settle(rt);
    assert!(rt.elements().iter().any(|e| e.focused && e.key.as_deref() == Some(key)), "{key} has focus");
}

#[test]
fn keys_on_a_focused_control_never_edit_the_document() {
    let src = "---\ntitle: Doc\n---\n\nwords\n\n```rs\nfn a() {}\n```\n";
    let mut rt = open(src);
    let copy = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.key).find(|k| k.starts_with("copy:") && k.ends_with("-action"));
    for control in [copy.expect("a Copy button on the fence"), format!("fm-toggle-{PATH}")] {
        focus(&mut rt, &control);
        for key in [Key::Text("x".into()), Key::Delete, Key::Backspace, Key::Enter] {
            press(&mut rt, key);
            assert_eq!(text(&rt), src, "{control}");
        }
    }
    assert!(rt.state.editors.fm[PATH].open, "Enter still opens the properties");
    focus(&mut rt, &super::surface_key(PATH));
    press(&mut rt, Key::Text("x".into()));
    assert_ne!(text(&rt), src, "the document itself still types");
}

#[test]
fn copy_on_a_code_block_copies_and_leaves_the_block_rendered() {
    let mut rt = open("words\n\n```rs\nfn a() {}\n```\n");
    assert_eq!(rt.state.editors.focused, None);
    let copy = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.key).find(|k| k.starts_with("copy:") && k.ends_with("-action"));
    tap(&mut rt, &copy.expect("a Copy button on the fence"));
    assert_eq!(rt.state.editors.focused, None, "the press did not put the caret in the block");
}

#[test]
fn a_document_heading_is_smaller_in_a_narrow_column() {
    let height = |width: f32| {
        let mut rt = open("# Title\n");
        rt.set_viewport((width, 900.0), 1.0);
        rt.invalidate();
        settle(&mut rt);
        let title = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Title")).expect("the heading");
        title.rect[3]
    };
    assert_eq!((height(1000.0), height(390.0)), (36.0, 32.0));
}
