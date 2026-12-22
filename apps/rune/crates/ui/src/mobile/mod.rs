//! The phone shell's parts (`components/mobile/`), at the metrics the web client paints at
//! 390x844 with a coarse pointer: the 56 px header and its 44 px icon buttons, the drawer's
//! section headers and rows, and the 44 px rows of a bottom sheet. Builders return elements
//! without handlers; the app adds keys and presses.

use rune::{El, Icon, Shadow, col, icon, row, text};
use theme::Tokens;

use crate::type_::{TEXT_BASE, TEXT_BASE_MEDIUM, TEXT_SM, TEXT_TOUCH_MEDIUM};

/// Height of the phone header.
pub const HEADER: f32 = 52.0;
/// The phone's touch floor (`size-11`).
pub const TOUCH: f32 = 44.0;
/// What a tap adds over the 6 % hover wash, in `foreground`: a touch has no hover, so this is
/// the feedback a tap shows (`active:bg-foreground/10`).
pub const PRESS: f32 = 0.10;

/// A ghost icon button in the header or the drawer: the 44 px `icon-lg` square, a 16 px glyph.
pub fn icon_button(t: &Tokens, glyph: &'static Icon, label: &str) -> El {
    crate::Button::icon_only(glyph, label, crate::ButtonSize::IconLg).variant(crate::ButtonVariant::Ghost).ink(t.colors.foreground).build(t)
}

/// The header's title block: the chat's title over the project line with its chevron, which opens
/// the project sheet.
pub fn header_title(t: &Tokens, title: &str, subtitle: El) -> El {
    col()
        .grow(1.0)
        .min_w(0.0)
        .justify_center()
        .child(
            text(title.to_owned())
                .font(TEXT_TOUCH_MEDIUM)
                .color(t.colors.foreground)
                .single_line()
                .truncate(),
        )
        .child(subtitle)
}

/// The project line under the header title (`text-sm leading-[18px] text-muted-foreground`)
/// with its 12 px chevron.
pub fn header_subtitle(t: &Tokens, line: &str, label: &str) -> El {
    let c = &t.colors;
    let chevron = theme::icons::named("ChevronDown").expect("bundled icon");
    row()
        .role("button")
        .label(label.to_owned())
        .gap(4.0)
        .items_center()
        .min_w(0.0)
        .child(
            text(line.to_owned())
                .font(TEXT_SM)
                .color(c.muted_foreground)
                .single_line()
                .truncate(),
        )
        .child(icon(chevron, 12.0).color(c.muted_foreground))
}

/// The muted card a sheet's rows sit on. Its ring is outside the part that clips the rows.
pub fn sheet_card(t: &Tokens, content: El) -> El {
    let c = &t.colors;
    let ring = Shadow { spread: 0.5, color: c.popover_edge, ..Shadow::default() };
    row().w_full().radius(12.0).fill(c.muted).box_shadow(ring).child(content.w_full().clip_rounded(12.0))
}

/// A drawer section header ("Today", "Quick chats"): 16/500 muted on a 36 px row, with an
/// optional action.
pub fn section(t: &Tokens, title: &str, action: Option<El>) -> El {
    let mut e = row()
        .w_full()
        .h(36.0)
        .pl(24.0)
        .pr(8.0)
        .items_center()
        .justify_between()
        .child(
            text(title.to_owned())
                .font(TEXT_BASE_MEDIUM)
                .color(t.colors.muted_foreground)
                .role("heading"),
        );
    if let Some(a) = action {
        e = e.child(a);
    }
    e
}

/// A bottom sheet's row: a 16 px glyph and 16 px text, 44 px tall; destructive rows are red.
pub fn sheet_row(t: &Tokens, glyph: &'static Icon, label: &str, destructive: bool) -> El {
    let ink = if destructive { t.colors.destructive } else { t.colors.foreground };
    sheet_row_icon(t, icon(glyph, 16.0).color(ink).a11y_hidden(), label, destructive)
}

/// `sheet_row` with a custom glyph element (an `IconSwap` for a Copied tick).
pub fn sheet_row_icon(t: &Tokens, glyph: El, label: &str, destructive: bool) -> El {
    let c = &t.colors;
    let ink = if destructive {
        c.destructive
    } else {
        c.foreground
    };
    row()
        .role("button")
        .label(label.to_owned())
        .w_full()
        .min_h(TOUCH)
        .px(8.0)
        .gap(12.0)
        .items_center()
        .radius(8.0)
        .hover(c.foreground.alpha(0.06))
        .press(c.foreground.alpha(PRESS))
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(glyph)
        .child(
            text(label.to_owned())
                .font(TEXT_BASE)
                .color(ink)
                .grow(1.0)
                .truncate(),
        )
}

/// A sheet's centred subtitle under its title (`text-sm text-muted-foreground`).
pub fn sheet_subtitle(t: &Tokens, line: &str) -> El {
    row().w_full().justify_center().pb(8.0).child(
        text(line.to_owned())
            .font(TEXT_SM)
            .color(t.colors.muted_foreground),
    )
}

#[cfg(test)]
mod tests;
