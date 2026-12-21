//! Type: each named style of `ui::type_` on a sentence from the product, with what it renders in.
//! One paragraph wraps so the line height shows, and a column of numbers checks the figures.

use rune::{El, TextStyle, col, row, text};
use ui::type_::{MONO_XS, TEXT_BASE, TEXT_SM, TEXT_XS};

use super::{caption, cell};
use crate::Ctx;

const STYLES: [(&str, TextStyle, &str); 4] = [
    ("TEXT_BASE", TEXT_BASE, "Add a health check to the API server"),
    ("TEXT_SM", TEXT_SM, "Fields, buttons and dialog copy"),
    ("TEXT_XS", TEXT_XS, "Rows and menu items: Rename, Duplicate, Delete chat"),
    ("MONO_XS", MONO_XS, "src/server/routes.ts  +24 −3"),
];

const PARAGRAPH: &str = "Added GET /healthz returning 200 with the uptime in seconds, and the server now logs the port it listens on at startup. Tests pass on Linux and macOS; Windows runs in CI.";

pub fn section(c: &Ctx) -> El {
    let t = c.t;
    let k = &t.colors;
    let mut list = col().w_full().gap(20.0);
    for (name, style, sentence) in STYLES {
        let spec = format!("{name} · {} px / {} px · {}", style.size, style.line_height, style.weight);
        list = list.child(
            col()
                .w_full()
                .gap(4.0)
                .child(text(sentence).font(style).color(k.foreground).wrap())
                .child(text(spec).font(MONO_XS).color(k.muted_foreground)),
        );
    }
    let figures = col()
        .gap(2.0)
        .children(["1,284", "  907", "12.40", "  3.05"].map(|n| text(n).font(MONO_XS).color(k.foreground)));
    col()
        .w_full()
        .gap(28.0)
        .child(list)
        .child(cell(t, "TEXT_SM wrapping", col().max_w(520.0).child(text(PARAGRAPH).font(TEXT_SM).color(k.foreground).wrap())))
        .child(cell(t, "figures", row().gap(24.0).child(figures)))
        .child(caption(t, "Text never goes below 12 px. Components that need another size write it in place; the kitchen sink lists only the named styles."))
}
