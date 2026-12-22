//! What the sheet's views are made of: a row, the card that groups rows, a hint, a message and
//! the search field.

use crate::overlay::FieldMenu as _;
use rune::{El, TextEdit, Tx, col, icon, row, text, text_input};
use theme::Tokens;
use theme::icons as i;

use super::EditAccess;
use crate::base::field_edge;
use crate::mobile::sheet_card;
use crate::type_::{TEXT_BASE, TEXT_TOUCH, TEXT_TOUCH_MEDIUM};

/// What a row ends with (`SheetRow`'s `accessory`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Accessory {
    None,
    Check(bool),
    Chevron,
}

/// `SheetRow`: an optional 18 px icon, a 15 px title over a 13 px subtitle, a muted value or a
/// chevron, and an optional trailing control beside the pressable part. A picked choice takes
/// the 10 % fill across the whole row, aside included, with no tick (Paper "2.6e"/"2.6k").
pub(super) struct Row {
    pub(super) key: String,
    pub(super) icon: Option<El>,
    pub(super) title: El,
    pub(super) label: String,
    pub(super) subtitle: Option<String>,
    pub(super) value: Option<El>,
    pub(super) accessory: Accessory,
    pub(super) disabled: bool,
    pub(super) tall: bool,
}

impl Row {
    pub(super) fn new(t: &Tokens, key: String, title: impl Into<String>) -> Row {
        let title = title.into();
        Row {
            key,
            icon: None,
            title: title_text(t, &title),
            label: title,
            subtitle: None,
            value: None,
            accessory: Accessory::None,
            disabled: false,
            tall: false,
        }
    }

    pub(super) fn build<S: 'static>(self, t: &Tokens, press: Option<impl Fn(&mut S, &mut Tx) + Clone + 'static>, aside: Option<El>) -> El {
        let c = &t.colors;
        let picked = matches!(self.accessory, Accessory::Check(true));
        let mut lines = col().grow(1.0).min_w(0.0).child(self.title);
        if let Some(sub) = self.subtitle.filter(|s| !s.is_empty()) {
            lines = lines.child(text(sub).font(TEXT_TOUCH).color(if picked { c.foreground } else { c.muted_foreground }).wrap());
        }
        let mut main = row()
            .key(self.key)
            .label(self.label)
            .min_h(if self.tall { 60.0 } else { 48.0 })
            .py(8.0)
            .pl(14.0)
            .pr(if aside.is_some() { 4.0 } else { 10.0 })
            .gap(12.0)
            .items_center();
        if let Some(glyph) = self.icon {
            main = main.child(glyph);
        }
        main = main.child(lines);
        if let Some(value) = self.value {
            main = main.child(value);
        }
        match self.accessory {
            Accessory::Check(on) => main = main.checked(on),
            Accessory::Chevron => main = main.child(icon(&i::CHEVRON_RIGHT, 16.0).color(c.muted_foreground).a11y_hidden()),
            Accessory::None => {}
        }
        if let Some(press) = press {
            main = main.role("button").disabled(self.disabled);
            if !self.disabled {
                // A sheet row: the popover's 6 % hover, 10 % under a press, the focus ring.
                main = main
                    .hover(c.foreground.alpha(0.06))
                    .press(c.foreground.alpha(0.1))
                    .focusable(true)
                    .focus_ring(2.0, -2.0, c.focus_ring)
                    .on_press(press);
            }
        }
        if self.disabled {
            main = main.opacity(0.6);
        }
        let out = match aside {
            Some(aside) => row().w_full().items_center().child(main.grow(1.0).min_w(0.0)).child(aside),
            None => main.w_full(),
        };
        if picked { out.fill(c.foreground.alpha(0.10)) } else { out }
    }
}

pub(super) fn title_text(t: &Tokens, words: &str) -> El {
    text(words.to_owned()).font(TEXT_TOUCH).color(t.colors.foreground).single_line().truncate()
}

pub(super) fn value_text(words: impl Into<String>, ink: rune::Color) -> El {
    text(words.into()).font(TEXT_TOUCH).color(ink).single_line()
}

/// `SheetGroup`: a rounded muted card with an optional label above it, rows split by hairlines.
pub(super) fn group(t: &Tokens, label: Option<String>, rows: Vec<El>) -> El {
    let c = &t.colors;
    let mut list = col();
    for (n, r) in rows.into_iter().enumerate() {
        if n > 0 {
            list = list.child(row().w_full().h(0.5).fill(c.popover_edge));
        }
        list = list.child(r);
    }
    let card = sheet_card(t, list);
    match label {
        Some(label) => col()
            .w_full()
            .gap(6.0)
            .child(row().px(14.0).child(text(label).font(TEXT_TOUCH_MEDIUM).color(c.muted_foreground).role("heading")))
            .child(card),
        None => card,
    }
}

pub(super) fn hint(t: &Tokens, words: String) -> El {
    row().w_full().px(12.0).child(text(words).font(TEXT_TOUCH).color(t.colors.muted_foreground).wrap().grow(1.0).min_w(0.0))
}

pub(super) fn message(t: &Tokens, title: &str, detail: Option<&str>) -> El {
    let c = &t.colors;
    let mut e = col()
        .role("status")
        .w_full()
        .items_center()
        .gap(4.0)
        .px(16.0)
        .py(20.0)
        .child(text(title.to_owned()).font(TEXT_TOUCH).color(c.foreground).wrap());
    if let Some(d) = detail.filter(|d| !d.is_empty()) {
        e = e.child(text(d.to_owned()).font(TEXT_TOUCH).color(c.muted_foreground).wrap());
    }
    e
}

/// `SheetSearchField`: a 44 px field with a search glyph.
pub(super) fn search_field<S: 'static>(
    t: &Tokens,
    key: &str,
    edit: &TextEdit,
    placeholder: &str,
    label: &str,
    access: EditAccess<S>,
    on_change: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    let c = &t.colors;
    let input = text_input(edit, TEXT_BASE)
        .key(key.to_owned())
        .label(label.to_owned())
        .placeholder(placeholder.to_owned(), c.muted_foreground)
        .color(c.foreground)
        .w_full()
        .on_edit_menu(rune::edit_access(move |s: &mut S| access(s)))
        .on_input_change(on_change);
    let field = row()
        .w_full()
        .h(44.0)
        .px(12.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .fill(c.card)
        .child(icon(&i::SEARCH, 16.0).color(c.muted_foreground).a11y_hidden())
        .child(col().grow(1.0).min_w(0.0).child(input));
    field_edge(t, field)
}
