//! `AttachmentImageViewer` (Paper "10.5"): a staged image full screen on the phone. Close at
//! the top left, the name in the middle, Remove at the top right; the footer reads "n of m ·
//! size". Escape, the system back and a tap beside the picture close it.

use rune::{El, col, row, text};
use theme::Tokens;
use theme::icons as i;

use crate::overlay::Close;
use crate::type_::{TEXT_SM, TEXT_SM_MEDIUM};
use crate::{Button, ButtonSize, ButtonVariant};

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
    // `BAR_BUTTON`: 44 px round ghost buttons with the press wash a finger needs.
    let mut remove_button = Button::new("Remove")
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Touch)
        .round()
        .ink(c.destructive)
        .disabled(remove_disabled)
        .build(t)
        .key("viewer-remove")
        .label(format!("Remove {}", item.name));
    if !remove_disabled {
        remove_button = remove_button.on_press(remove);
    }
    let close_button = Button::icon_only(&i::X, "Close preview", ButtonSize::IconLg)
        .variant(ButtonVariant::Ghost)
        .round()
        .glyph(20.0)
        .build(t)
        .key("viewer-close");
    let top = row()
        .key("viewer-bar")
        .w_full()
        .h(56.0)
        .px(8.0)
        .items_center()
        .child(
            row().w(72.0).child(shut.press(close_button)),
        )
        .child(
            row().grow(1.0).min_w(0.0).justify_center().child(
                text(item.name.clone()).font(TEXT_SM_MEDIUM).color(c.foreground).truncate(),
            ),
        )
        .child(row().w(72.0).justify_end().child(remove_button));
    let (w, h) = (window.0 - 16.0, (window.1 - 112.0 - crate::shell::caption_height()).max(44.0));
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
        .child(text(footer_text(item)).font(TEXT_SM).color(c.muted_foreground));
    let body = col()
        .key(format!("{VIEWER}-dialog"))
        .role("dialog")
        .label(item.name.clone())
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(c.overlay)
        .children(crate::shell::caption_band())
        .child(top)
        .child(area)
        .child(foot);
    layer.push(shut.surface(body));
}
