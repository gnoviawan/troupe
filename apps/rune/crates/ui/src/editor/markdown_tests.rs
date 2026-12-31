//! The Markdown editor keeps a file's bytes: 20 fixture files (repository docs and edge cases:
//! CRLF, a byte order mark, no final newline, trailing spaces and tabs, mermaid, setext
//! headings, raw HTML, nested lists, unclosed fences, an empty file) are opened in the document
//! view, walked block by block with the caret so every block is drawn as source and rendered
//! again, and saved. Each save must write nothing, and the buffer as the disk would hold it must
//! equal the input byte for byte. Adding a heading must write exactly that line in front.

use std::path::{Path, PathBuf};

use model::editor::{Effect, Event, Read, sha256_hex};
use rune::{El, Env, Key, KeyEvent, Mods, Runtime};

use super::Editors;

fn fixtures() -> Vec<(PathBuf, Vec<u8>)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/editor/fixtures/markdown");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .expect("fixture folder")
        .map(|e| e.expect("fixture entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "md"))
        .map(|p| {
            let bytes = std::fs::read(&p).expect("fixture bytes");
            (p, bytes)
        })
        .collect();
    files.sort();
    files
}

fn view(s: &Editors, _cx: &mut rune::Cx<Editors>) -> El {
    let t = theme::tokens("termul", true);
    let path = s.docs.docs.keys().next().cloned().unwrap_or_default();
    super::view(s, |e| e, |e| e, t, &path).unwrap_or_else(rune::el)
}

/// The document view with the app's Mermaid views, as the shell gives it.
fn view_with_diagrams(s: &Editors, _cx: &mut rune::Cx<Editors>) -> El {
    let t = theme::tokens("termul", true);
    let path = s.docs.docs.keys().next().cloned().unwrap_or_default();
    let pane = |_: &Editors, _: &str| rune::el();
    let host = super::PreviewHost { diagrams: Some(diagram_hooks()), ..super::PreviewHost::new(&pane) };
    super::view_with(s, |e| e, |e| e, t, &path, &host).unwrap_or_else(rune::el)
}

/// The phone shell's document view, where `EditorToolbar` hides the stats line.
fn view_phone(s: &Editors, _cx: &mut rune::Cx<Editors>) -> El {
    let t = theme::tokens("termul", true);
    let path = s.docs.docs.keys().next().cloned().unwrap_or_default();
    let pane = |_: &Editors, _: &str| rune::el();
    let host = super::PreviewHost { phone: true, ..super::PreviewHost::new(&pane) };
    super::view_with(s, |e| e, |e| e, t, &path, &host).unwrap_or_else(rune::el)
}

fn diagram_hooks() -> crate::markdown::DiagramHooks<Editors> {
    use std::rc::Rc;
    crate::markdown::DiagramHooks {
        view: Rc::new(|_: &str| model::diagram_view::PanZoom::default()),
        act: Rc::new(|_: &mut Editors, _: &str, _: model::diagram_view::Action, _: &mut rune::Tx| {}),
        open: Rc::new(|_: &mut Editors, _: crate::markdown::ZoomedDiagram| {}),
        viewport: Rc::new(|_: &mut Editors, _: [f32; 2]| {}),
    }
}

/// `path` opened with `disk` read from the host, in a headless window.
fn open(path: &str, disk: &str) -> Runtime<Editors> {
    let mut e = Editors::default();
    e.open(path, None);
    let read = Read { content: disk.to_owned(), modified_at: 1.0, content_hash: Some(sha256_hex(disk)) };
    e.step(Event::Loaded { path: path.to_owned(), result: Ok(read) });
    e.effects.clear();
    e.focused = Some(path.to_owned());
    let mut rt = Runtime::new(e, view, (1000.0, 2400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

/// [`open`], with the app's Mermaid views in the document view.
fn open_with_diagrams(path: &str, disk: &str) -> Runtime<Editors> {
    let mut e = Editors::default();
    e.open(path, None);
    let read = Read { content: disk.to_owned(), modified_at: 1.0, content_hash: Some(sha256_hex(disk)) };
    e.step(Event::Loaded { path: path.to_owned(), result: Ok(read) });
    e.effects.clear();
    e.focused = Some(path.to_owned());
    let mut rt = Runtime::new(e, view_with_diagrams, (1000.0, 2400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

fn key(rt: &mut Runtime<Editors>, path: &str, key: Key, mods: Mods) {
    rt.update(|e, _| {
        e.key(path, &KeyEvent { key, mods });
    });
    rt.frame(0.016);
}

fn ctrl(c: char) -> (Key, Mods) {
    (Key::Command(c), Mods { cmd: true, ..Mods::default() })
}

/// Whether a block of the document is drawn rendered.
fn rendered_blocks(rt: &Runtime<Editors>) -> usize {
    rt.elements().iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("markdown-block-"))).count()
}

#[test]
fn twenty_fixtures_open_walk_and_save_byte_for_byte() {
    let files = fixtures();
    assert_eq!(files.len(), 20, "the plan's 20 fixture files");
    for (file, bytes) in files {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let disk = String::from_utf8(bytes.clone()).expect("fixtures are UTF-8");
        let path = format!("/p/docs/{name}");
        let mut rt = open(&path, &disk);
        assert!(rt.state.previewing(&path), "{name} opens as a document");
        let blocks = {
            let e = &rt.state;
            e.panes[&path].blocks(&e.docs.docs[&path]).len()
        };
        for i in 0..blocks {
            rt.update(|e, _| e.edit_block(&path, i));
            rt.frame(0.016);
        }
        // Every line, by the caret: each block in turn is drawn as source.
        let lines = rt.state.docs.docs[&path].editor.len_lines();
        key(&mut rt, &path, Key::Home, Mods { ctrl: true, ..Mods::default() });
        for _ in 0..lines {
            key(&mut rt, &path, Key::Down, Mods::default());
        }
        rt.update(|e, _| e.focused = None);
        rt.frame(0.016);
        assert_eq!(rendered_blocks(&rt), blocks, "{name}: every block draws rendered once the editor is left");
        let (k, m) = ctrl('s');
        key(&mut rt, &path, k, m);
        let doc = &rt.state.docs.docs[&path];
        assert_eq!(rt.state.effects, [Effect::Saved { path: path.clone(), clean: true, wrote: false }], "{name}: nothing to write");
        assert_eq!(doc.disk_text().as_bytes(), bytes.as_slice(), "{name}: the buffer is the file's bytes");
    }
}

#[test]
fn a_heading_added_in_the_document_is_the_only_change_written() {
    for (file, bytes) in fixtures() {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let disk = String::from_utf8(bytes.clone()).expect("fixtures are UTF-8");
        let path = format!("/p/docs/{name}");
        let mut rt = open(&path, &disk);
        rt.update(|e, _| e.edit_block(&path, 0));
        rt.frame(0.016);
        for c in "# Added".chars() {
            key(&mut rt, &path, Key::Text(c.to_string()), Mods::default());
        }
        key(&mut rt, &path, Key::Enter, Mods::default());
        let (k, m) = ctrl('s');
        key(&mut rt, &path, k, m);
        let crlf = rt.state.docs.docs[&path].crlf;
        let bom = if disk.starts_with('\u{feff}') { "\u{feff}" } else { "" };
        let rest = disk.strip_prefix('\u{feff}').unwrap_or(&disk);
        // The heading goes in front of the first block's first line (after front matter or
        // leading blank lines).
        let first = rt.state.panes[&path].blocks(&rt.state.docs.docs[&path]).first().map_or(0, |b| b.lines.start);
        let line_starts: Vec<usize> = std::iter::once(0).chain(rest.match_indices('\n').map(|(i, _)| i + 1)).collect();
        let at = line_starts.get(first).copied().unwrap_or(rest.len());
        let added = if crlf { "# Added\r\n" } else { "# Added\n" };
        let want = format!("{bom}{}{added}{}", &rest[..at], &rest[at..]);
        let wrote = rt.state.effects.iter().find_map(|fx| match fx {
            Effect::Write { content, expected, .. } => Some((content.clone(), expected.clone())),
            _ => None,
        });
        assert_eq!(wrote, Some((want, Some(sha256_hex(&disk)))), "{name}: only the heading line is new");
    }
}

#[test]
fn the_caret_block_draws_as_source_and_a_mermaid_fence_as_a_diagram_elsewhere() {
    let disk = "# Flow\n\n```mermaid\ngraph TD\n  A-->B\n```\n\nAfter.\n";
    let path = "/p/flow.md";
    let mut rt = open(path, disk);
    rt.update(|e, _| e.edit_block(path, 2));
    rt.frame(0.016);
    assert_eq!(rendered_blocks(&rt), 2, "the heading and the diagram render; the caret's paragraph is source");
    assert!(rt.find("markdown-source-2").is_some(), "the caret's block is drawn as source");
    rt.update(|e, _| e.set_preview(path, false));
    rt.frame(0.016);
    assert_eq!(rendered_blocks(&rt), 0, "Source shows the code editor");
    assert!(rt.find("editor-lines-/p/flow.md").is_some());
}

#[test]
fn a_mermaid_fence_in_the_document_view_has_the_chat_zoom_toolbar() {
    let path = "/p/flow.md";
    let disk = "```mermaid\ngraph TD\n  A-->B\n```\n";
    let mut rt = open_with_diagrams(path, disk);
    rt.update(|e, _| e.focused = None);
    rt.frame(0.016);
    let shown = keys(&rt);
    assert!(shown.iter().any(|k| k.starts_with("diagram-zoom-in-")), "Zoom in on the document's diagram");
    assert!(shown.iter().any(|k| k.starts_with("diagram-zoom-out-")), "Zoom out");
    assert!(shown.iter().any(|k| k.starts_with("diagram-reset-")), "Reset view");
    assert!(!shown.iter().any(|k| k.starts_with("diagram-fullscreen-")), "React's editor preview has no fullscreen");
}

#[test]
fn the_document_toolbar_shows_word_count_and_read_time_on_desktop() {
    let path = "/p/docs/guide.md";
    let rt = open(path, "# Hello world\n");
    let key = format!("editor-doc-stats-{path}");
    let stats = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key.as_str())).expect("the stats line is drawn");
    assert_eq!(stats.text.as_deref(), Some("2 words · 1 min read"), "the label is React's format");
}

#[test]
fn the_document_toolbar_has_no_stats_line_on_a_phone() {
    let path = "/p/docs/guide.md";
    let mut e = Editors::default();
    e.open(path, None);
    let disk = "# Hello world\n";
    let read = Read { content: disk.to_owned(), modified_at: 1.0, content_hash: Some(sha256_hex(disk)) };
    e.step(Event::Loaded { path: path.to_owned(), result: Ok(read) });
    e.effects.clear();
    let mut rt = Runtime::new(e, view_phone, (390.0, 844.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    assert!(rt.find(&format!("editor-doc-stats-{path}")).is_none(), "EditorToolbar hides it on the mobile shell");
}

#[test]
fn an_svg_preview_uses_the_files_own_size() {
    assert_eq!(super::svg_points(r#"<svg width="32" height="16"></svg>"#), (32.0, 16.0));
    assert_eq!(super::svg_points(r#"<svg width="32px" height="16px"></svg>"#), (32.0, 16.0));
    assert_eq!(super::svg_points(r#"<svg viewBox="0 0 40 20"></svg>"#), (40.0, 20.0));
    assert_eq!(super::svg_points(r#"<svg viewBox="0,0,24,24"></svg>"#), (24.0, 24.0));
    assert_eq!(super::svg_points(r#"<svg viewBox="0, 0, 32, 16"></svg>"#), (32.0, 16.0));
    assert_eq!(super::svg_points("<svg></svg>"), (300.0, 150.0));
    assert_eq!(
        super::svg_points(r#"<svg viewBox="0 0 24 24"><rect width="10" height="10"/></svg>"#),
        (24.0, 24.0)
    );
    assert_eq!(
        super::svg_points(r#"<svg stroke-width="2" viewBox="0 0 32 16"></svg>"#),
        (32.0, 16.0)
    );
    assert_eq!(
        super::svg_points(r#"<svg width="100%" height="100%" viewBox="0 0 40 20"></svg>"#),
        (40.0, 20.0)
    );
    assert_eq!(super::svg_points(r#"<svg viewBox="0 0 8000 8000"></svg>"#), (300.0, 150.0));
    assert_eq!(super::svg_points(r#"<svg width="10€" height="10"></svg>"#), (300.0, 10.0));
}

#[test]
fn only_markdown_files_have_the_document_view() {
    assert!(super::is_svg("/p/logo.svg"));
    assert!(super::is_svg("/p/LOGO.SVG"));
    assert!(!super::is_svg("/p/.svg"));
    assert!(!super::is_svg("/p/main.rs"));
    assert!(super::is_markdown("/p/README.md"));
    assert!(super::is_markdown("/p/NOTES.MD"));
    assert!(!super::is_markdown("/p/.md"));
    assert!(!super::is_markdown("/p/main.rs"));
    let mut e = Editors::default();
    e.open("/p/main.rs", None);
    e.set_preview("/p/main.rs", true);
    assert!(!e.previewing("/p/main.rs"));
}

#[test]
fn a_reloaded_file_is_split_again() {
    let path = "/p/reload.md";
    let mut rt = open(path, "# One\nTwo\n");
    let first = rt.state.panes[path].blocks(&rt.state.docs.docs[path]);
    rt.update(|e, _| {
        e.step(Event::Reload { path: path.into() });
        let read = Read { content: "One\nTwo\nX\n".into(), modified_at: 2.0, content_hash: None };
        e.step(Event::Loaded { path: path.into(), result: Ok(read) });
    });
    let e = &rt.state;
    assert_eq!(first.len(), 2, "a heading and a paragraph");
    assert_eq!(e.panes[path].blocks(&e.docs.docs[path]).len(), 1, "same revision 0 and length, new text: one paragraph");
}

fn keys(rt: &Runtime<Editors>) -> Vec<String> {
    rt.elements().iter().filter(|e| !e.exiting).filter_map(|e| e.key.clone()).collect()
}

fn html_view(s: &Editors, _cx: &mut rune::Cx<Editors>, phone: bool) -> El {
    let t = theme::tokens("termul", true);
    let path = s.docs.docs.keys().next().cloned().unwrap_or_default();
    let pane = |_: &Editors, p: &str| rune::el().key(format!("app-preview-{p}"));
    let host = super::PreviewHost { phone, ..super::PreviewHost::new(&pane) };
    super::view_with(s, |e| e, |e| e, t, &path, &host).unwrap_or_else(rune::el)
}

fn open_html(phone: bool) -> Runtime<Editors> {
    let path = "/p/site/index.html";
    let mut e = Editors::default();
    e.open(path, None);
    let read = Read { content: "<p>hi</p>".into(), modified_at: 1.0, content_hash: Some(sha256_hex("<p>hi</p>")) };
    e.step(Event::Loaded { path: path.to_owned(), result: Ok(read) });
    e.effects.clear();
    let view: fn(&Editors, &mut rune::Cx<Editors>) -> El = if phone { |s, cx| html_view(s, cx, true) } else { |s, cx| html_view(s, cx, false) };
    let mut rt = Runtime::new(e, view, (1000.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

#[test]
fn an_html_file_opens_split_with_source_beside_the_preview_and_switches_modes() {
    let path = "/p/site/index.html";
    let mut rt = open_html(false);
    let shown = keys(&rt);
    let mode = |i: usize| format!("editor-view-mode-{path}/{i}");
    assert!(shown.contains(&mode(2)), "Preview, Split and Source");
    assert!(shown.contains(&format!("editor-split-{path}")));
    assert!(shown.contains(&super::surface_key(path)), "the source half");
    assert!(shown.contains(&format!("app-preview-{path}")), "the app's preview half");
    rt.update(|e, _| e.set_html_mode(path, super::HtmlMode::Preview));
    rt.frame(0.032);
    let shown = keys(&rt);
    assert!(shown.contains(&format!("app-preview-{path}")));
    assert!(!shown.contains(&super::surface_key(path)), "no source in Preview");
    rt.update(|e, _| e.set_html_mode(path, super::HtmlMode::Source));
    rt.frame(0.048);
    let shown = keys(&rt);
    assert!(shown.contains(&super::surface_key(path)));
    assert!(!shown.contains(&format!("app-preview-{path}")), "no preview in Source");
}

#[test]
fn a_phone_shows_a_split_html_file_as_its_preview_without_the_split_segment() {
    let path = "/p/site/index.html";
    let rt = open_html(true);
    let shown = keys(&rt);
    assert!(shown.contains(&format!("editor-view-mode-{path}/1")));
    assert!(!shown.contains(&format!("editor-view-mode-{path}/2")), "Preview and Source only");
    assert!(shown.contains(&format!("app-preview-{path}")));
    assert!(!shown.contains(&super::surface_key(path)));
    assert_eq!(rt.state.html_mode(path), Some(super::HtmlMode::Split), "the file keeps its split for a wider window");
}

#[test]
fn a_markdown_preview_asks_the_apps_store_for_its_images_by_file() {
    use std::cell::RefCell;
    use std::rc::Rc;
    let asked: Rc<RefCell<Vec<(String, String)>>> = Rc::default();
    let path = "/p/docs/guide.md";
    let mut e = Editors::default();
    let log = asked.clone();
    e.images = Some(Rc::new(move |file: &str, src: &str| {
        log.borrow_mut().push((file.to_owned(), src.to_owned()));
        None
    }));
    e.open(path, None);
    let disk = "# Guide\n\n![Turntable](assets/turntable.png)\n";
    let read = Read { content: disk.into(), modified_at: 1.0, content_hash: Some(sha256_hex(disk)) };
    e.step(Event::Loaded { path: path.to_owned(), result: Ok(read) });
    let mut rt = Runtime::new(e, view, (1000.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    assert!(asked.borrow().contains(&(path.to_owned(), "assets/turntable.png".to_owned())));
    let broken = rt.elements().iter().any(|e| e.label.as_deref() == Some("Turntable"));
    assert!(broken, "without a picture the image shows its alt text");
}

fn tap(rt: &mut Runtime<Editors>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    rt.frame(0.032);
}

#[test]
fn a_phone_editor_shows_save_and_pressing_it_writes_the_dirty_buffer() {
    let path = "/p/site/index.html";
    let mut rt = open_html(true);
    assert!(rt.find(&format!("editor-save-{path}")).is_some(), "phone Save button");
    assert!(rt.state.effects.is_empty(), "clean: the button is disabled");
    rt.update(|e, _| {
        e.focused = Some(path.to_owned());
        e.key(path, &KeyEvent { key: Key::Text("x".into()), mods: Mods::default() });
    });
    rt.frame(0.016);
    tap(&mut rt, &format!("editor-save-{path}"));
    assert!(matches!(rt.state.effects.first(), Some(Effect::Write { path: p, .. }) if p == path));
}

#[test]
fn a_markdown_file_has_an_outline_panel_whose_rows_jump_and_whose_toggle_hides_it() {
    let path = "/p/outline.md";
    let mut rt = open(path, "# Guide\n\n## Install\n\nText\n");
    assert!(rt.find(&format!("toc-panel-{path}")).is_some(), "wide pane outline");
    assert!(rt.find(&format!("editor-outline-toggle-{path}")).is_some(), "toolbar outline toggle");
    assert!(rt.find(&format!("toc-row-{path}-2:Install:0")).is_some(), "nested heading row");
    tap(&mut rt, &format!("toc-row-{path}-2:Install:0"));
    assert_eq!(rt.state.docs.docs[path].editor.line_col(), (3, 1));
    assert_eq!(rt.state.focused.as_deref(), Some(path));
    tap(&mut rt, &format!("editor-outline-toggle-{path}"));
    assert!(rt.find(&format!("toc-panel-{path}")).is_none(), "toggle hides the panel");
    assert!(!rt.state.toc.open);
}

#[test]
fn the_outline_footer_top_is_a_focusable_button_that_returns_to_the_first_line() {
    let path = "/p/top.md";
    // The footer shows once the document scrolls (`progress?.canScroll`), so the text is long.
    let text = format!("# Guide\n\n## Install\n\n{}", "Text\n\n".repeat(400));
    let mut rt = open(path, &text);
    tap(&mut rt, &format!("toc-row-{path}-2:Install:0"));
    assert_eq!(rt.state.docs.docs[path].editor.line_col(), (3, 1));
    let top = rt
        .elements()
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(&format!("toc-top-{path}")))
        .cloned()
        .expect("outline footer Top button");
    assert_eq!(top.role, "button");
    assert_eq!(top.label.as_deref(), Some("Scroll to top"));
    assert!(top.focusable, "Top takes keyboard focus");
    tap(&mut rt, &format!("toc-top-{path}"));
    assert_eq!(rt.state.docs.docs[path].editor.line_col(), (1, 1));
}

#[test]
fn a_read_only_buffer_keeps_the_phone_save_button_disabled() {
    let path = "/p/site/index.html";
    let mut rt = open_html(true);
    rt.update(|e, _| {
        e.focused = Some(path.to_owned());
        e.key(path, &KeyEvent { key: Key::Text("x".into()), mods: Mods::default() });
        let doc = e.docs.docs.get_mut(path).unwrap();
        assert!(doc.is_dirty());
        doc.draft_conflict = Some(model::editor::Draft { content: "draft".into(), saved_at: 0.0 });
        assert!(doc.read_only());
    });
    rt.frame(0.016);
    let save = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(&format!("editor-save-{path}"))).expect("phone Save");
    assert!(!save.focusable, "a disabled Save takes no focus");
    tap(&mut rt, &format!("editor-save-{path}"));
    assert!(rt.state.effects.iter().all(|e| !matches!(e, Effect::Write { .. })), "a read-only buffer is not written");
}

fn row_info(rt: &Runtime<Editors>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn focused_key(rt: &Runtime<Editors>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key)
}

fn press(rt: &mut Runtime<Editors>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    rt.frame(0.016);
    rt.frame(0.032);
}

#[test]
fn a_focused_outline_parent_collapses_with_left_and_expands_with_right() {
    let path = "/p/keys.md";
    let mut rt = open(path, "# Guide\n\n## Install\n\nText\n");
    let parent = format!("toc-row-{path}-1:Guide:0");
    let child = format!("toc-row-{path}-2:Install:0");
    let focus = parent.clone();
    rt.update(move |_, tx| tx.focus(focus, true));
    rt.frame(0.016);
    assert_eq!(focused_key(&rt).as_deref(), Some(parent.as_str()));
    assert_eq!(row_info(&rt, &parent).expect("parent row").expanded, Some(true));

    press(&mut rt, Key::Left);
    assert!(row_info(&rt, &child).is_none(), "Left hides the children");
    assert_eq!(row_info(&rt, &parent).expect("parent row").expanded, Some(false));
    assert_eq!(focused_key(&rt).as_deref(), Some(parent.as_str()), "focus stays on the parent");
    press(&mut rt, Key::Left);
    assert!(row_info(&rt, &child).is_none(), "Left on a collapsed parent does nothing");

    press(&mut rt, Key::Right);
    assert!(row_info(&rt, &child).is_some(), "Right shows the children again");
    assert_eq!(row_info(&rt, &parent).expect("parent row").expanded, Some(true));
    press(&mut rt, Key::Right);
    assert_eq!(row_info(&rt, &parent).expect("parent row").expanded, Some(true), "Right on an open parent does nothing");
    assert_eq!(rt.state.docs.docs[path].editor.line_col(), (1, 1), "disclosure keys never jump");
}

#[test]
fn outline_arrows_move_focus_and_a_leaf_ignores_left_and_right() {
    let path = "/p/leaf.md";
    let mut rt = open(path, "# Guide\n\n## Install\n\nText\n");
    let parent = format!("toc-row-{path}-1:Guide:0");
    let child = format!("toc-row-{path}-2:Install:0");
    let focus = parent.clone();
    rt.update(move |_, tx| tx.focus(focus, true));
    rt.frame(0.016);
    press(&mut rt, Key::Down);
    assert_eq!(focused_key(&rt).as_deref(), Some(child.as_str()), "Down moves to the next heading");
    assert_eq!(row_info(&rt, &child).expect("leaf row").expanded, None, "a leaf has no aria-expanded");
    press(&mut rt, Key::Left);
    press(&mut rt, Key::Right);
    assert_eq!(focused_key(&rt).as_deref(), Some(child.as_str()));
    assert!(row_info(&rt, &child).is_some());
    assert_eq!(row_info(&rt, &parent).expect("parent row").expanded, Some(true), "a leaf's arrows leave its parent open");
    press(&mut rt, Key::Up);
    assert_eq!(focused_key(&rt).as_deref(), Some(parent.as_str()), "Up moves back");
}

#[test]
fn an_svg_opens_as_a_preview_and_source_shows_the_markup() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10"/></svg>"#;
    let path = "/p/logo.svg";
    let mut rt = open(path, svg);
    assert!(rt.state.previewing(path));
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("svg-preview")), "preview draws the image");
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("svg-checker")), "the drawing sits on the checkerboard");
    rt.update(|e, _| e.set_preview(path, false));
    rt.frame(0.02);
    assert!(!rt.state.previewing(path));
    assert!(rt.elements().iter().filter(|e| !e.exiting).all(|e| e.key.as_deref() != Some("svg-preview")));
    assert!(rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("editor-surface-"))), "source shows the editor");
}

#[test]
fn each_diagrams_controls_are_keyed_by_its_ordinal_not_its_line() {
    let path = "/p/two.md";
    let disk = "```mermaid\ngraph TD\n  A-->B\n```\n\n# Mid\n\n```mermaid\ngraph TD\n  C-->D\n```\n";
    let mut rt = open_with_diagrams(path, disk);
    rt.update(|e, _| e.focused = None);
    rt.frame(0.016);
    let shown = keys(&rt);
    let zoom_in = |ordinal: usize| format!("diagram-zoom-in-editor-diagram-{path}-{ordinal}-0");
    assert!(shown.iter().any(|k| *k == zoom_in(0)), "the first diagram's controls: {shown:?}");
    assert!(shown.iter().any(|k| *k == zoom_in(1)), "the second diagram's controls: {shown:?}");
}

#[test]
fn closing_a_file_drops_the_diagram_views_it_kept() {
    let mut e = Editors::default();
    let mut kept = model::diagram_view::PanZoom::default();
    kept.apply(model::diagram_view::Action::ZoomIn);
    e.diagram_views.insert("editor-diagram-/p/a.md-0-0".into(), kept);
    e.diagram_views.insert("editor-diagram-/p/b.md-0-0".into(), kept);
    e.diagram_views.insert("editor-diagram-/p/a.md-notes.md-0-0".into(), kept);
    e.open("/p/a.md", None);
    e.close("/p/a.md");
    assert!(!e.diagram_views.contains_key("editor-diagram-/p/a.md-0-0"), "the closed file's diagram view goes");
    assert!(e.diagram_views.contains_key("editor-diagram-/p/b.md-0-0"), "another file's view stays");
    assert!(
        e.diagram_views.contains_key("editor-diagram-/p/a.md-notes.md-0-0"),
        "a file whose name starts with the closed file's name keeps its views"
    );
}

#[test]
fn a_link_press_in_the_document_view_reaches_the_apps_link_hook() {
    use std::cell::RefCell;
    use std::rc::Rc;

    use crate::markdown::{LinkTarget, OnLink, classify};

    let seen: Rc<RefCell<Vec<LinkTarget>>> = Rc::default();
    let sink = seen.clone();
    let on_link: OnLink<Editors> = Rc::new(move |_, target, _| sink.borrow_mut().push(target));
    let hooks = super::markdown::hooks::<Editors>("/p/a.md", None, Some(&on_link));
    (hooks.on_link)(&mut Editors::default(), classify("https://example.com"), &mut rune::Tx::default());
    assert_eq!(*seen.borrow(), [LinkTarget::Url("https://example.com".into())]);
    // No hook given: a press does nothing and does not panic.
    let inert = super::markdown::hooks::<Editors>("/p/a.md", None, None);
    (inert.on_link)(&mut Editors::default(), classify("https://example.com"), &mut rune::Tx::default());
    assert_eq!(seen.borrow().len(), 1);
}

#[test]
fn the_document_view_hands_its_confirm_the_href_as_written() {
    use crate::markdown::{LinkTarget, link_target};

    let on_link: crate::markdown::OnLink<Editors> = std::rc::Rc::new(|_, _, _| {});
    assert!(super::markdown::hooks::<Editors>("/p/a.md", None, Some(&on_link)).href_as_written);
    assert!(!super::markdown::hooks::<Editors>("/p/a.md", None, None).href_as_written);
    // `createExternalLinkClickExtension` confirms the pressed href, query and fragment kept.
    assert_eq!(link_target("./report.html?view=print#section", true), LinkTarget::Url("./report.html?view=print#section".into()));
    assert_eq!(link_target("file:///tmp/a.md", true), LinkTarget::Url("file:///tmp/a.md".into()));
    assert_eq!(link_target("#intro", true), LinkTarget::Fragment("intro".into()), "a fragment stays inside the document");
    assert_eq!(link_target("mailto:123@example.com", true), LinkTarget::Url("mailto:123@example.com".into()), "classify would call it a file");
    // Chat keeps classifying: a relative link names a file.
    assert_eq!(link_target("./report.html?view=print", false), LinkTarget::File("./report.html".into()));
}

/// The tooltip of segment `i` of `path`'s view-mode track.
fn mode_help(rt: &Runtime<Editors>, path: &str, i: usize) -> Option<String> {
    let key = format!("editor-view-mode-{path}/{i}");
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key.as_str())).and_then(|e| e.help)
}

#[test]
fn the_view_mode_buttons_carry_reacts_titles() {
    // `EditorToolbar.tsx` VIEW_MODE_SEGMENTS: Markdown has Preview and Source.
    let md = open("/p/m.md", "# a\n");
    assert_eq!(mode_help(&md, "/p/m.md", 0).as_deref(), Some("Switch to preview mode"));
    assert_eq!(mode_help(&md, "/p/m.md", 1).as_deref(), Some("Switch to source mode"));
    // HTML adds Split between them.
    let html = open_html(false);
    let path = "/p/site/index.html";
    assert_eq!(mode_help(&html, path, 0).as_deref(), Some("Switch to preview mode"));
    assert_eq!(mode_help(&html, path, 1).as_deref(), Some("Show source and preview side by side"));
    assert_eq!(mode_help(&html, path, 2).as_deref(), Some("Switch to source mode"));
    // A source file's only mode is Source.
    let rs = open("/p/main.rs", "fn main() {}\n");
    assert_eq!(mode_help(&rs, "/p/main.rs", 0).as_deref(), Some("Switch to source mode"));
}

/// Where the heading `line` (from 0) stands, from the top of the document's viewport.
fn stands_at(rt: &Runtime<Editors>, path: &str, line: usize) -> (f32, f32) {
    let found = rt.elements();
    let rect = |key: &str| found.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key}")).rect;
    let view = rect(&super::view::surface_key(path));
    (rect(&super::view::caret_key(path, line))[1] - view[1], view[3])
}

#[test]
fn an_outline_click_shows_the_heading_with_its_section() {
    let path = "/p/long.md";
    let filler = "Text\n\n".repeat(200);
    let mut rt = open(path, &format!("# Guide\n\n{filler}## Install\n\n{filler}"));
    let install = 402;
    for preview in [true, false] {
        rt.update(|e, _| e.set_preview(path, preview));
        rt.frame(0.05);
        tap(&mut rt, &format!("toc-top-{path}"));
        rt.frame(0.1);
        tap(&mut rt, &format!("toc-row-{path}-2:Install:0"));
        for n in 0..40 {
            rt.frame(0.2 + f64::from(n) * 0.05);
        }
        let (at, height) = stands_at(&rt, path, install);
        if preview {
            assert!(at.abs() < 40.0, "on top of the document: {at}");
        } else {
            assert!((at - height / 2.0).abs() < 60.0, "in the middle of the source: {at} of {height}");
        }
    }
}

/// The rows far from the screen aren't drawn, and going there has to scroll all the same.
#[test]
fn the_keyboard_find_and_go_to_line_show_where_they_went() {
    let path = "/p/long.rs";
    let mut rt = open(path, &format!("{}needle\n{}", "let x = 1;\n".repeat(700), "let x = 1;\n".repeat(700)));
    let shows = |rt: &mut Runtime<Editors>, at: f64, line: usize| {
        for n in 0..10 {
            rt.frame(at + f64::from(n) * 0.05);
        }
        let (y, height) = stands_at(rt, path, line);
        assert!(y >= 0.0 && y <= height, "line {line} at {y} of {height}");
    };
    let key = |key: Key, mods: Mods| KeyEvent { key, mods };
    rt.update(|_, tx| tx.focus(super::view::surface_key(path), false));
    rt.frame(0.1);
    rt.key(key(Key::End, Mods { ctrl: true, cmd: true, ..Mods::default() }));
    shows(&mut rt, 1.0, 1400);
    rt.update(|e, tx| {
        e.key(path, &key(Key::Command('f'), Mods { cmd: true, ..Mods::default() }));
        *e.field(path, super::Field::Query) = rune::TextEdit::new("needle".to_owned());
        tx.focus(super::view::field_key(path, super::Field::Query), false);
    });
    rt.frame(2.0);
    rt.key(key(Key::Enter, Mods::default()));
    shows(&mut rt, 3.0, 700);
    rt.update(|e, tx| {
        e.key(path, &key(Key::Command('g'), Mods { ctrl: true, cmd: !cfg!(target_os = "macos"), ..Mods::default() }));
        e.field(path, super::Field::GoTo).text = "3".into();
        tx.focus(super::view::field_key(path, super::Field::GoTo), false);
    });
    rt.frame(4.0);
    rt.key(key(Key::Enter, Mods::default()));
    shows(&mut rt, 5.0, 2);
}

/// The outline marks where the reader is. After a click on a heading that is the clicked one, not the one before it.
#[test]
fn a_clicked_outline_heading_is_the_marked_one_at_once() {
    let path = "/p/marks.md";
    let mut rt = open(path, "# Guide\n\n## Install\n\nText\n\n## Usage\n\nText\n\n## Limits\n");
    let rows = ["1:Guide:0", "2:Install:0", "2:Usage:0", "2:Limits:0"];
    let marked = |rt: &Runtime<Editors>| -> Vec<&str> {
        rows.into_iter().filter(|row| row_info(rt, &format!("toc-row-{path}-{row}")).is_some_and(|e| e.item_selected)).collect()
    };
    for preview in [true, false] {
        rt.update(|e, _| e.set_preview(path, preview));
        rt.frame(0.05);
        rt.frame(0.1);
        for row in ["2:Usage:0", "1:Guide:0", "2:Limits:0", "2:Install:0"] {
            let (x, y) = rt.find(&format!("toc-row-{path}-{row}")).unwrap_or_else(|| panic!("no row {row}"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.016);
            assert_eq!(marked(&rt), [row], "document view {preview}: the next frame marks the clicked row");
        }
    }
}
