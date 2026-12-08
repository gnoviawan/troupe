//! The full-window table: Copy takes the table's own source, as the inline Copy does, while
//! the view still resolves reference links the reply defines in another run.

use std::rc::Rc;

use rune::{Cx, El, Env, Runtime, col};

use super::{Download, Hooks, TableDownload, ZoomedTable, prose, table_zoom};

const TABLE: &str = "| Name | Link |\n| --- | --- |\n| a | [docs][r] |\n";
const REPLY: &str = "Intro with [docs][r].\n\n| Name | Link |\n| --- | --- |\n| a | [docs][r] |\n\nAfter.\n\n[r]: https://example.com/\n";

#[derive(Default)]
struct S {
    zoomed: Option<ZoomedTable>,
    downloads: Vec<Download>,
    menu_hook: bool,
    menu: Option<TableDownload>,
    copied: Option<String>,
    streaming: bool,
}

fn view(s: &S, _cx: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let on_menu: Option<super::OnTableDownloadMenu<S>> = if s.menu_hook { Some(Rc::new(|s: &mut S, menu: TableDownload| s.menu = Some(menu))) } else { None };
    let copied = s.copied.clone();
    let hooks = Hooks::<S> {
        on_table_zoom: Rc::new(|s: &mut S, table: ZoomedTable| s.zoomed = Some(table)),
        on_download: Some(Rc::new(|s: &mut S, file: Download, _| s.downloads.push(file))),
        copied: Some(Rc::new(move |key: &str| copied.as_deref() == Some(key))),
        on_copy: Some(Rc::new(|s: &mut S, key: &str, text: String, tx: &mut rune::Tx| {
            tx.copy(text);
            s.copied = Some(key.to_owned());
        })),
        on_table_download_menu: on_menu,
        ..Hooks::default()
    };
    let mut layer = Vec::new();
    if let Some(table) = &s.zoomed {
        table_zoom(t, table, true, &hooks, |s: &mut S| s.zoomed = None, &mut layer);
    }
    col().key("root").w_full().h_full().child(prose(t, "reply", REPLY, s.streaming, &hooks)).children(layer)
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
    press(rt, "copy:table-zoom-action");
    assert_eq!(clipboard.text().as_deref().map(String::as_str), Some(TABLE));
    assert_eq!(rt.state.copied.as_deref(), Some("copy:table-zoom"));
    let label = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("copy:table-zoom-action")).and_then(|e| e.label);
    assert_eq!(label.as_deref(), Some("Copied"));
}

#[test]
fn inline_and_fullscreen_table_copies_have_independent_copied_ticks() {
    let clipboard = rune::clipboard::memory();
    let rt = &mut Runtime::new(S::default(), view, (760.0, 1200.0), Env::new(true, 1.0));
    rt.use_clipboard(&clipboard);
    for _ in 0..30 {
        rt.frame(1.0 / 30.0);
    }
    let inline = "copy:reply-table-1:table-action";
    press(rt, inline);
    assert_eq!(rt.state.copied.as_deref(), Some("copy:reply-table-1:table"));
    assert_eq!(rt.elements().into_iter().find(|e| e.key.as_deref() == Some(inline)).and_then(|e| e.label).as_deref(), Some("Copied"));

    press(rt, "table-fullscreen");
    let fullscreen = "copy:table-zoom-action";
    assert_eq!(rt.elements().into_iter().find(|e| e.key.as_deref() == Some(fullscreen)).and_then(|e| e.label).as_deref(), Some("Copy"));
    press(rt, fullscreen);
    assert_eq!(rt.state.copied.as_deref(), Some("copy:table-zoom"));
    assert_eq!(rt.elements().into_iter().find(|e| e.key.as_deref() == Some(fullscreen)).and_then(|e| e.label).as_deref(), Some("Copied"));
    assert_eq!(clipboard.text().as_deref().map(String::as_str), Some(TABLE));
}

#[test]
fn table_csv_quotes_cells_and_drops_the_separator() {
    let src = "| Name | Note | Pipe |\n| --- | --- | --- |\n| a, one<br>two | say \"hi\" | x \\| y |\n";
    assert_eq!(super::table::table_csv(src), "\u{FEFF}Name,Note,Pipe\n\"a, one\ntwo\",\"say \"\"hi\"\"\",x | y");
    assert_eq!(super::table::table_markdown(src), "| Name | Note | Pipe |\n| --- | --- | --- |\n| a, one<br>two | say \"hi\" | x \\| y |");
}

#[test]
fn table_download_keeps_empty_edge_cells_in_their_columns() {
    let src = "| | Q1 | Q2 |\n| --- | --- | --- |\n| | 2 | |\n";
    assert_eq!(super::table::table_csv(src), "\u{FEFF},Q1,Q2\n,2,");
    assert_eq!(super::table::table_markdown(src), "|  | Q1 | Q2 |\n| --- | --- | --- |\n|  | 2 |  |");
}

#[test]
fn table_download_keeps_empty_single_column_rows() {
    let header = "| |\n| --- |\n| value |\n";
    assert_eq!(super::table::table_csv(header), "\u{FEFF}\nvalue");
    assert_eq!(super::table::table_markdown(header), "|  |\n| --- |\n| value |");
    let body = "| H |\n| --- |\n| |\n| v |\n";
    assert_eq!(super::table::table_csv(body), "\u{FEFF}H\n\nv");
    assert_eq!(super::table::table_markdown(body), "| H |\n| --- |\n|  |\n| v |");
}

/// #2479: `&#10;` is a newline in the cell's text node, which Streamdown's `textContent` keeps
/// inside its cell; it must not end the row and drop the cells after it.
#[test]
fn a_newline_entity_in_a_cell_stays_in_its_cell() {
    let src = "| A | B | C |\n| --- | --- | --- |\n| one&#10;two | x | y |\n";
    assert_eq!(super::table::table_csv(src), "\u{FEFF}A,B,C\n\"one\ntwo\",x,y");
    assert_eq!(super::table::table_markdown(src), "| A | B | C |\n| --- | --- | --- |\n| one<br>two | x | y |");
}

#[test]
fn a_tab_inside_a_cells_code_stays_in_its_cell() {
    let src = "| A | B |\n| --- | --- |\n| `x\ty` | z |\n";
    assert_eq!(super::table::table_csv(src), "\u{FEFF}A,B\nx\ty,z");
    assert_eq!(super::table::table_markdown(src), "| A | B |\n| --- | --- |\n| x\ty | z |");
}

#[test]
fn inline_and_fullscreen_downloads_save_the_table_csv() {
    let rt = &mut Runtime::new(S::default(), view, (760.0, 1200.0), Env::new(true, 1.0));
    for _ in 0..30 {
        rt.frame(1.0 / 30.0);
    }
    press(rt, "reply-table-1-download");
    assert_eq!(rt.state.downloads.len(), 1, "the inline Download starts a download");
    let file = rt.state.downloads[0].clone();
    assert_eq!((file.filename.as_str(), file.mime.as_str()), ("table.csv", "text/csv"));
    assert_eq!(file.contents, "\u{FEFF}Name,Link\na,docs");

    press(rt, "table-fullscreen");
    press(rt, "table-zoom-download");
    assert_eq!(rt.state.downloads.len(), 2, "the fullscreen Download starts one too");
    assert_eq!(rt.state.downloads[1], file);
}

#[test]
fn a_menu_hook_opens_the_format_menu_on_the_button_that_was_pressed() {
    let rt = &mut Runtime::new(S { menu_hook: true, ..S::default() }, view, (760.0, 1200.0), Env::new(true, 1.0));
    for _ in 0..30 {
        rt.frame(1.0 / 30.0);
    }
    press(rt, "reply-table-1-download");
    let menu = rt.state.menu.clone().expect("the Download button opens its format menu");
    assert_eq!(menu.key, "reply-table-1-download");
    assert!(menu.drawn.contains(TABLE.trim_end()), "the menu downloads the table as rendered");
    assert!(menu.drawn.contains("[r]: https://example.com/"), "with the reply's reference definitions");
    assert!(rt.state.downloads.is_empty(), "no format downloads before a menu pick");
}

/// The ink of the glyph inside the button `key`.
fn glyph_ink(rt: &Runtime<S>, key: &str) -> Option<rune::Color> {
    let all = rt.elements();
    let button = all.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} drawn")).path.clone();
    all.into_iter().filter(|e| e.path.starts_with(&button) && e.path != button).find_map(|e| e.text_color)
}

#[test]
fn a_streaming_tables_actions_are_dimmed_and_inert() {
    for menu_hook in [false, true] {
        let clipboard = rune::clipboard::memory();
        let rt = &mut Runtime::new(S { streaming: true, menu_hook, ..S::default() }, view, (760.0, 1200.0), Env::new(true, 1.0));
        rt.use_clipboard(&clipboard);
        for _ in 0..60 {
            rt.frame(1.0 / 30.0);
        }
        let dim = theme::tokens("termul", true).colors.disabled_foreground;
        for key in ["copy:reply-table-1:table-action", "reply-table-1-download", "table-fullscreen"] {
            assert_eq!(glyph_ink(rt, key), Some(dim), "{key} is dimmed while the reply streams");
            press(rt, key);
        }
        assert_eq!(clipboard.text(), None, "Copy does nothing while the reply streams");
        assert_eq!(rt.state.copied, None);
        assert!(rt.state.downloads.is_empty() && rt.state.menu.is_none(), "Download does nothing while the reply streams");
        assert_eq!(rt.state.zoomed, None, "View fullscreen does nothing while the reply streams");
    }
}
