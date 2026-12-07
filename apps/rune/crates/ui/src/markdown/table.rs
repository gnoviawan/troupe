//! `ChatMarkdownTable`: a GFM table in a hairline card whose toolbar holds Copy, Download and
//! View fullscreen, and the full-window view that opens from it.

use rune::{El, col, row};
use theme::Tokens;
use theme::icons as i;

use super::rendered::{CELL_BREAK, CELL_ROW, CELL_SPLIT, rendered_table_text};
use super::{Download, Hooks, TableDownload, markdown};
use crate::overlay::Close;
use crate::{IconActionButton, IconActionSize, icon_action_group};

/// The overlay key of the full-window table.
pub const TABLE_ZOOM: &str = "table-zoom";

/// The full-window table's Copy tick key. Every zoomed table shares it, so the app clears it
/// when a table opens full window.
pub const TABLE_ZOOM_COPY: &str = "copy:table-zoom";

/// The table a full-window view shows: `src` is the table's own text (what Copy takes, as the
/// inline Copy does); `drawn` is what renders, with the reply's reference definitions before it.
/// A Mermaid diagram opens in the same view (`diagram`): `src` is its source, `drawn` its fence.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ZoomedTable {
    pub src: String,
    pub drawn: String,
    pub diagram: bool,
}

/// The rendered rows and cells of the table (`Re` over the DOM table): Markdown syntax stripped,
/// as the table shows it.
fn rows(src: &str) -> Vec<Vec<String>> {
    rendered_table_text(src)
        .text
        .lines()
        .filter_map(|line| line.strip_prefix(CELL_ROW))
        .map(|line| line.split(CELL_SPLIT).map(|cell| cell.replace(CELL_BREAK, "\n").trim().to_owned()).collect())
        .collect()
}

/// The table as CSV (`tableDataToCSV`), with the BOM the browser download adds for Excel
/// (`\uFEFF`).
pub fn table_csv(src: &str) -> String {
    let mut out = String::from("\u{FEFF}");
    for (row, cells) in rows(src).iter().enumerate() {
        if row > 0 {
            out.push('\n');
        }
        for (n, cell) in cells.iter().enumerate() {
            if n > 0 {
                out.push(',');
            }
            if cell.contains(',') || cell.contains('"') || cell.contains('\n') || cell.contains('\r') {
                out.push('"');
                out.push_str(&cell.replace('"', "\"\""));
                out.push('"');
            } else {
                out.push_str(cell);
            }
        }
    }
    out
}

/// One cell in a generated Markdown table (`dt`).
fn markdown_cell(cell: &str) -> String {
    let mut out = String::new();
    for c in cell.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '|' => out.push_str("\\|"),
            '\n' => out.push_str("<br>"),
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
    out
}

/// The table as generated Markdown (`tableDataToMarkdown`): the rendered header and rows,
/// escaped so their text stays in its cells.
pub fn table_markdown(src: &str) -> String {
    let rows = rows(src);
    let Some(headers) = rows.first() else { return String::new() };
    let mut out = format!("| {} |\n| {} |", headers.iter().map(|c| markdown_cell(c)).collect::<Vec<_>>().join(" | "), vec!["---"; headers.len()].join(" | "));
    for row in rows.iter().skip(1) {
        let mut cells: Vec<String> = row.iter().map(|c| markdown_cell(c)).collect();
        cells.resize(headers.len(), String::new());
        out.push_str(&format!("\n| {} |", cells.join(" | ")));
    }
    out
}

/// The table Download action: its format menu where the app has one, otherwise the CSV
/// download Streamdown's menu offers first.
fn download_button<S: 'static>(t: &'static Tokens, size: IconActionSize, drawn: &str, hooks: &Hooks<S>, key: &str, disabled: bool) -> El {
    let trigger = format!("{key}-download");
    let button = IconActionButton::new(&i::DOWNLOAD, "Download table").size(size).disabled(disabled).build(t).key(trigger.clone());
    if disabled {
        return button;
    }
    if let Some(open) = hooks.on_table_download_menu.clone() {
        let menu = TableDownload { key: trigger, drawn: drawn.to_owned() };
        return button.on_press(move |s: &mut S| open(s, menu.clone()));
    }
    let Some(save) = hooks.on_download.clone() else { return button };
    let file = Download {
        filename: "table.csv".to_owned(),
        contents: table_csv(drawn),
        mime: "text/csv".to_owned(),
        title: "Save table".to_owned(),
        error: "Failed to download table".to_owned(),
    };
    button.on_press_tx(move |s: &mut S, tx: &mut rune::Tx| save(s, file.clone(), tx))
}

/// The table's card: `my-1 rounded-md border border-border/40`, the toolbar band, then the
/// table on `background`. `src` is the table's own text (Copy); `drawn` is what renders here and
/// in the full view, with the reply's reference definitions before it.
pub(super) fn framed<S: 'static>(t: &'static Tokens, src: &str, drawn: &str, live: super::Live, hooks: &Hooks<S>, key: &str) -> El {
    let streaming = live.parse;
    let disabled = live.fade;
    let c = &t.colors;
    let edge = c.border.alpha(0.4);
    let zoom = hooks.on_table_zoom.clone();
    let zoomed = ZoomedTable { src: src.to_owned(), drawn: drawn.to_owned(), diagram: false };
    let fullscreen = IconActionButton::new(&i::MAXIMIZE2, "View fullscreen").size(IconActionSize::Sm).disabled(disabled).build(t).key("table-fullscreen");
    // A streaming table's actions are dimmed and inert (`disabled={isAnimating}`).
    let fullscreen = if disabled { fullscreen } else { fullscreen.on_press(move |s: &mut S| zoom(s, zoomed.clone())) };
    let buttons = vec![
        super::copy_button(t, IconActionSize::Sm, &format!("copy:{key}:table"), src.to_owned(), hooks, disabled),
        download_button(t, IconActionSize::Sm, drawn, hooks, key, disabled),
        fullscreen,
    ];
    col()
        .w_full()
        .my(4.0)
        .radius(6.0)
        .clip_rounded(6.0)
        .border(1.0, edge)
        .child(
            row()
                .key("table-toolbar")
                .w_full()
                .justify_end()
                .px(4.0)
                .py(2.0)
                .border_sides([0.0, 0.0, 1.0, 0.0], edge)
                .child(icon_action_group(t, true, buttons)),
        )
        .child(
            col()
                .role("region")
                .label("Markdown table")
                .w_full()
                .fill(c.background)
                .child(super::stream_reveal(t, markdown(t, drawn.to_owned(), streaming, hooks), live).render(&super::markdown_style(t))),
        )
}

/// The full-window table (`TableFullscreen`) for `table`, pushed into `layer` when `open`.
/// Copy takes the table's own source; the view draws it with the reply's definitions.
/// `close` runs on Escape and on Exit fullscreen.
pub fn table_zoom<S: 'static>(
    t: &'static Tokens,
    table: &ZoomedTable,
    open: bool,
    hooks: &Hooks<S>,
    close: impl Fn(&mut S) + Clone + 'static,
    layer: &mut Vec<El>,
) {
    if !open {
        return;
    }
    let c = &t.colors;
    let shut = Close::new(close);
    if table.diagram {
        layer.push(shut.modal(super::diagram::zoomed(t, table, hooks, &shut)));
        return;
    }
    let buttons = vec![
        super::copy_button(t, IconActionSize::Default, TABLE_ZOOM_COPY, table.src.clone(), hooks, false),
        download_button(t, IconActionSize::Default, &table.drawn, hooks, "table-zoom", false),
        shut.press(IconActionButton::new(&i::X, "Exit fullscreen").build(t).key("table-zoom-exit")),
    ];
    let body = col()
        .key(format!("{TABLE_ZOOM}-dialog"))
        .role("dialog")
        .label("Table")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(c.background)
        .child(row().w_full().justify_end().padding(16.0).child(icon_action_group(t, false, buttons)))
        .child(
            col()
                .key("table-zoom-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .px(16.0)
                .pb(16.0)
                .scroll(rune::ScrollSpec { stick_bottom: false })
                .child(
                    col()
                        .w_full()
                        .border(1.0, c.border)
                        .child(markdown(t, table.drawn.clone(), false, hooks).render(&super::markdown_style(t))),
                ),
        );
    layer.push(shut.modal(body));
}
