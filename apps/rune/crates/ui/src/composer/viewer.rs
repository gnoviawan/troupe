//! `AttachmentImageViewer` (Paper "10.5"): a staged image full screen on the phone. Close at
//! the top left, the name in the middle, Remove at the top right; the footer reads "n of m ·
//! size". Escape, the system back and a tap beside the picture close it.

use rune::{El, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use crate::overlay::Close;
use crate::type_::sans;

/// The viewer's overlay key.
pub const VIEWER: &str = "composer-attachment-viewer";

/// What the viewer shows.
pub struct ViewerItem {
    /// The display-safe name (`attachmentAriaLabel`).
    pub name: String,
    pub image: Option<rune::Image>,
    /// Bytes, when known.
    pub size: Option<usize>,
    /// 1-based place among the staged attachments, and their count.
    pub position: usize,
    pub count: usize,
}

/// The footer: "n of m", then the size when known.
pub fn footer_text(item: &ViewerItem) -> String {
    let mut parts = vec![format!("{} of {}", item.position, item.count)];
    if let Some(size) = item.size {
        parts.push(super::attach::format_size(size));
    }
    parts.join(" · ")
}

/// The viewer over everything. `window` is the window's size in points.
pub fn viewer<S: 'static>(
    t: &'static Tokens,
    item: &ViewerItem,
    window: (f32, f32),
    close: impl Fn(&mut S) + Clone + 'static,
    remove: impl Fn(&mut S) + 'static,
    remove_disabled: bool,
    layer: &mut Vec<El>,
) {
    let c = &t.colors;
    let shut = Close::new(close.clone());
    let bar_button = |key: &str| row().key(key.to_owned()).h(44.0).min_w(44.0).center().radius(22.0).role("button");
    let mut remove_button = bar_button("viewer-remove")
        .px(12.0)
        .label(format!("Remove {}", item.name))
        .focusable(!remove_disabled)
        .child(text("Remove").font(sans(14.0, 500.0, 20.0)).color(c.destructive));
    if remove_disabled {
        remove_button = remove_button.opacity(0.5);
    } else {
        remove_button = remove_button.on_press(remove);
    }
    let top = row()
        .key("viewer-bar")
        .w_full()
        .h(56.0)
        .px(8.0)
        .items_center()
        .child(
            row().w(72.0).child(shut.press(bar_button("viewer-close").w(44.0).label("Close preview").focusable(true).child(icon(&i::X, 20.0).color(c.foreground)))),
        )
        .child(
            row().grow(1.0).min_w(0.0).justify_center().child(
                text(item.name.clone()).font(sans(14.0, 500.0, 20.0)).color(c.foreground).truncate(),
            ),
        )
        .child(row().w(72.0).justify_end().child(remove_button));
    let (w, h) = (window.0 - 16.0, (window.1 - 112.0).max(44.0));
    let picture = super::view::picture(item.image.as_ref(), w.max(44.0), h);
    let area = col()
        .key("viewer-area")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .cursor(rune::Cursor::Default)
        .on_press(close)
        .child(picture.cursor(rune::Cursor::Default).on_press(|_: &mut S| {}));
    let foot = row()
        .key("viewer-footer")
        .w_full()
        .h(56.0)
        .center()
        .child(text(footer_text(item)).font(sans(14.0, 400.0, 20.0)).color(c.muted_foreground));
    let body = col()
        .key(format!("{VIEWER}-dialog"))
        .role("dialog")
        .label(item.name.clone())
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(c.overlay)
        .child(top)
        .child(area)
        .child(foot);
    layer.push(shut.surface(body));
}
