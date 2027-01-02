//! Every centred dialog, in one shell: `card` at a 16 px radius with 24 px of padding, a 16/24
//! title over a 14/20 line, the buttons at the end, and a 60 % blurred scrim. [`Dialog`] is a
//! form or detail, [`DialogKind::Alert`] the same without the ✕, [`ConfirmDialog`] a yes or no,
//! and [`super::Modal`] another name for `Dialog`. React still draws these as three looks.
//!
//! `ConfirmDialog` has `default` and `danger` variants, never `destructive`; a danger confirm
//! opens on Cancel so a stray Return destroys nothing. A finger on a phone's width gets the
//! phone's card with 44 px buttons.

use crate::glass::Float as _;
use rune::{El, Shadow, col, row, text};
use theme::Tokens;

use super::{Close, above_card, centred_layer, scrim_animated, window_height};
use crate::ThinBar as _;
use crate::paint::{pad, shadows};
use crate::type_::{TEXT_SM, sans};
use crate::{Button, ButtonSize, ButtonVariant};

/// Every dialog's title, 16/24.
const DIALOG_TITLE: rune::TextStyle = sans(16.0, 600.0, 24.0);
/// How far the wash under a dialog dims the window.
const SCRIM: f32 = 0.6;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DialogKind {
    /// A form or detail, with a ✕ in the corner.
    #[default]
    Dialog,
    /// A question its buttons answer (`alertdialog`): no ✕.
    Alert,
}

/// `Dialog::new("rename", "Rename session").description(..).child(body).footer(buttons)
/// .open(..).on_close(..).build(t, &mut layer)`. The panel is keyed `{key}-dialog`.
pub struct Dialog {
    key: String,
    kind: DialogKind,
    title: String,
    title_icon: Option<El>,
    header: Option<El>,
    eyebrow: Option<El>,
    description: Option<String>,
    body: Vec<El>,
    footer: Vec<El>,
    stacked: bool,
    open: bool,
    width: f32,
    max_h: Option<f32>,
    typed: bool,
    close: Option<Close>,
}

impl Dialog {
    pub fn new(key: impl Into<String>, title: impl Into<String>) -> Dialog {
        Dialog {
            key: key.into(),
            kind: DialogKind::Dialog,
            title: title.into(),
            title_icon: None,
            header: None,
            eyebrow: None,
            description: None,
            body: Vec::new(),
            footer: Vec::new(),
            stacked: false,
            open: false,
            width: 512.0,
            max_h: None,
            typed: false,
            close: None,
        }
    }
    pub fn kind(mut self, kind: DialogKind) -> Self {
        self.kind = kind;
        self
    }
    /// A glyph before the title, as `DialogTitle`'s flex row carries (the bug report's).
    pub fn title_icon(mut self, icon: El) -> Self {
        self.title_icon = Some(icon);
        self
    }
    /// The caller's own header in place of the title, the description and the ✕, on the popover
    /// fill so a settings card inside it stands out. The title still names the dialog to
    /// assistive tech, and the footer must offer the way out.
    pub fn header(mut self, header: El) -> Self {
        self.header = Some(header);
        self
    }
    /// A line above the title (a step line such as "Step 1 of 3"). It keeps clear of the ✕.
    pub fn eyebrow(mut self, e: El) -> Self {
        self.eyebrow = Some(e);
        self
    }
    pub fn description(mut self, d: impl Into<String>) -> Self {
        self.description = Some(d.into());
        self
    }
    pub fn child(mut self, e: El) -> Self {
        self.body.push(e);
        self
    }
    /// A footer button, right-aligned in order (Cancel, then the action).
    pub fn footer(mut self, e: El) -> Self {
        self.footer.push(e);
        self
    }
    /// The dialog of a phone: each button over the whole width, the action over Cancel. When the
    /// screen is too low for it, the body scrolls between the header and the buttons.
    pub fn stacked(mut self, on: bool) -> Self {
        self.stacked = on;
        self
    }
    /// The widest the panel grows (`max-w-lg`, 512, by default).
    pub fn width(mut self, w: f32) -> Self {
        self.width = w;
        self
    }
    /// The window's height, so the content of a panel taller than the window (less 16 px each side)
    /// scrolls instead of running off screen. Unset, the overlay root's last laid-out height is used.
    pub fn max_height(mut self, window_h: f32) -> Self {
        self.max_h = Some(window_h);
        self
    }
    pub fn open(mut self, o: bool) -> Self {
        self.open = o;
        self
    }
    /// The form holds something the user typed ([`super::typed`]): a press outside does nothing,
    /// so a slip of the pointer loses no work. Escape, the ✕ and Cancel still close it.
    pub fn keep_typed(mut self, typed: bool) -> Self {
        self.typed = typed;
        self
    }
    /// Escape, a press outside and the ✕ call `f`.
    pub fn on_close<S: 'static>(mut self, f: impl Fn(&mut S) + Clone + 'static) -> Self {
        self.close = Some(Close::new(f));
        self
    }

    pub fn build(self, t: &Tokens, layer: &mut Vec<El>) {
        let (Some(close), true) = (self.close, self.open) else { return };
        let c = &t.colors;
        let alert = self.kind == DialogKind::Alert;
        let role = if alert { "alertdialog" } else { "dialog" };
        let title = text(self.title.clone()).key("title").role("heading").font(DIALOG_TITLE).color(c.foreground).wrap();
        // The title clears the ✕ in the corner.
        let clear = if alert { 0.0 } else { 32.0 };
        let title = if let Some(glyph) = self.title_icon {
            row().key("title-row").items_center().gap(8.0).child(glyph).child(title)
        } else {
            title
        };
        let mut header = col().key("header").w_full().gap(6.0);
        if let Some(eyebrow) = self.eyebrow {
            header = header.child(row().key("eyebrow").w_full().pr(clear).child(eyebrow));
        }
        header = header.child(row().key("heading").w_full().pr(clear).child(title));
        if let Some(d) = &self.description {
            header = header.child(text(d.clone()).key("description").font(TEXT_SM).color(c.muted_foreground).wrap());
        }
        let own_header = self.header.is_some();
        let header = self.header.unwrap_or(header);
        let fit = self.max_h.or_else(window_height);
        // A Rune border takes no room: 24 px of padding plus the 1 px border.
        let below = if self.footer.is_empty() { 25.0 } else { 16.0 };
        let (above, content) = if self.stacked {
            let body = pad(col(), [16.0, 25.0, below, 25.0]).children(self.body);
            (Some(pad(col(), [25.0, 25.0, 0.0, 25.0]).key("above").w_full().child(header)), body)
        } else {
            (None, pad(col(), [25.0, 25.0, below, 25.0]).child(header).children(self.body))
        };
        let content = content.key("content").gap(16.0);
        let mut panel = col()
            .key(format!("{}-dialog", self.key))
            .role(role)
            .label(self.title)
            .description(self.description.unwrap_or_default())
            .w_full()
            .max_w(self.width)
            .radius(16.0)
            .float_fill(t, if own_header { c.popover } else { c.card })
            .border(1.0, c.border)
            .children(above)
            .child(scrolled(t, content));
        if let Some(h) = fit {
            panel = panel.max_h((h - above_card(self.width) - 16.0).max(0.0));
        }
        if !self.footer.is_empty() {
            let footer = if self.stacked {
                col().children(self.footer.into_iter().rev().map(|button| button.w_full().radius(10.0)))
            } else {
                row().justify_end().children(self.footer)
            };
            panel = panel.child(pad(footer, [0.0, 25.0, 25.0, 25.0]).key("footer").w_full().gap(8.0));
        }
        if !alert && !own_header {
            // A 28 px ghost ✕, its 16 px glyph 17 in from the top and the right edge. Its hit box
            // is 40 with a mouse and 44 for a finger ([`super::close_button`]).
            let button = close.press(super::close_button(t, "Close", 28.0));
            panel = panel.child(row().key("corner").absolute(0.0, 11.0).w_full().pr(11.0).justify_end().child(button));
        }
        let panel = close.surface_outside(shadows(panel, &t.shadows.elevation_lg), !self.typed);
        layer.push(scrim_animated(t, format!("{}-scrim", self.key), c.overlay.alpha(SCRIM)).backdrop_blur(4.0));
        layer.push(centred_layer(t, format!("{}-layer", self.key), panel, self.width));
    }
}

/// A dialog's content, which scrolls when the card meets the window's height: the buttons under
/// it stay on screen. The scroll is inside the card because Rune's modal stack makes everything
/// around the top modal inert, a scrolling layer too.
fn scrolled(t: &Tokens, content: El) -> El {
    content.w_full().shrink().min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false }).thin_bar(t)
}

/// A finger on a window as narrow as a phone's, where a confirm takes the phone's card.
fn on_phone() -> bool {
    crate::pointer::coarse() && rune::memo::layout_size("overlay-root").is_some_and(|[w, _]| w > 0.0 && w <= crate::shell::PHONE_MAX_WIDTH)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConfirmVariant {
    #[default]
    Default,
    Danger,
}

/// `ConfirmDialog::new("close-all", "Close 3 terminals?", "Running processes stop.")
/// .variant(ConfirmVariant::Danger).confirm_label("Close terminals").open(..)
/// .on_cancel(..).on_confirm(..).build(t, &mut layer)`. The card is keyed `{key}-dialog`.
pub struct ConfirmDialog {
    key: String,
    title: String,
    message: String,
    confirm_label: String,
    cancel_label: String,
    variant: ConfirmVariant,
    loading: bool,
    loading_label: String,
    open: bool,
    cancel: Option<Close>,
    confirm: Option<Close>,
    secondary: Option<(String, Close)>,
    extra: Option<El>,
    phone: bool,
    safe_focus: bool,
    max_h: Option<f32>,
}

impl ConfirmDialog {
    pub fn new(key: impl Into<String>, title: impl Into<String>, message: impl Into<String>) -> ConfirmDialog {
        ConfirmDialog {
            key: key.into(),
            title: title.into(),
            message: message.into(),
            confirm_label: "Confirm".into(),
            cancel_label: "Cancel".into(),
            variant: ConfirmVariant::Default,
            loading: false,
            loading_label: "Working…".into(),
            open: false,
            cancel: None,
            confirm: None,
            secondary: None,
            extra: None,
            phone: false,
            safe_focus: false,
            max_h: None,
        }
    }
    /// A third action between Cancel and the confirm (`secondaryAction`): a ghost button in
    /// destructive ink, such as "Discard".
    pub fn secondary<S: 'static>(mut self, label: impl Into<String>, f: impl Fn(&mut S) + Clone + 'static) -> Self {
        self.secondary = Some((label.into(), Close::new(f)));
        self
    }
    /// A row under the message (`ConfirmDialog`'s children), such as a "Don't ask again" box.
    pub fn extra(mut self, el: El) -> Self {
        self.extra = Some(el);
        self
    }
    /// The phone shell's alert (`alert-dialog` on the mobile shell, Wonder "P6 Phone Stop
    /// Confirm"): a 16-radius card 32 points in from the sides, the title over the message, and
    /// Cancel and the confirm side by side as 44-point buttons (a third action stacks them, the
    /// confirm on top). A finger on a phone's width turns it on by itself.
    pub fn phone(mut self, on: bool) -> Self {
        self.phone = on;
        self
    }
    /// Focus starts on Cancel, for a question that can appear while the user types.
    pub fn focus_cancel(mut self) -> Self {
        self.safe_focus = true;
        self
    }
    /// As [`Dialog::max_height`].
    pub fn max_height(mut self, window_h: f32) -> Self {
        self.max_h = Some(window_h);
        self
    }
    pub fn variant(mut self, v: ConfirmVariant) -> Self {
        self.variant = v;
        self
    }
    pub fn confirm_label(mut self, l: impl Into<String>) -> Self {
        self.confirm_label = l.into();
        self
    }
    pub fn cancel_label(mut self, l: impl Into<String>) -> Self {
        self.cancel_label = l.into();
        self
    }
    /// What the confirm reads while the action runs, such as "Deleting…".
    pub fn loading_label(mut self, l: impl Into<String>) -> Self {
        self.loading_label = l.into();
        self
    }
    /// The action is running: the buttons are disabled and the confirm reads its
    /// [`loading_label`](Self::loading_label).
    pub fn loading(mut self, l: bool) -> Self {
        self.loading = l;
        self
    }
    pub fn open(mut self, o: bool) -> Self {
        self.open = o;
        self
    }
    /// Cancel, Escape and a press outside call `f`.
    pub fn on_cancel<S: 'static>(mut self, f: impl Fn(&mut S) + Clone + 'static) -> Self {
        self.cancel = Some(Close::new(f));
        self
    }
    pub fn on_confirm<S: 'static>(mut self, f: impl Fn(&mut S) + Clone + 'static) -> Self {
        self.confirm = Some(Close::new(f));
        self
    }

    pub fn build(mut self, t: &Tokens, layer: &mut Vec<El>) {
        if self.open && (self.phone || on_phone()) {
            let (Some(cancel), Some(confirm)) = (self.cancel.take(), self.confirm.take()) else { return };
            return self.build_phone(t, cancel, confirm, layer);
        }
        let (Some(cancel), Some(confirm), true) = (self.cancel, self.confirm, self.open) else { return };
        let c = &t.colors;
        let danger = self.variant == ConfirmVariant::Danger;
        let disabled = self.loading;
        let mut cancel_button = Button::new(self.cancel_label).variant(ButtonVariant::Outline).size(ButtonSize::Sm).disabled(disabled).build(t).key("cancel");
        let confirm_variant = if danger { ButtonVariant::Destructive } else { ButtonVariant::Default };
        let label = if self.loading { self.loading_label } else { self.confirm_label };
        let mut confirm_button = Button::new(label).variant(confirm_variant).size(ButtonSize::Sm).disabled(disabled).build(t).key("confirm");
        if !disabled {
            cancel_button = cancel.press(cancel_button);
            confirm_button = confirm.press(confirm_button);
            if danger || self.safe_focus {
                cancel_button = cancel_button.autofocus();
            } else {
                confirm_button = confirm_button.autofocus();
            }
        }
        let secondary_button = self.secondary.map(|(label, action)| {
            let button = Button::new(label).variant(ButtonVariant::Ghost).size(ButtonSize::Sm).ink(c.destructive).disabled(disabled).build(t).key("secondary");
            if disabled { button } else { action.press(button) }
        });
        Dialog {
            kind: DialogKind::Alert,
            description: Some(self.message),
            body: self.extra.into_iter().collect(),
            footer: [Some(cancel_button), secondary_button, Some(confirm_button)].into_iter().flatten().collect(),
            open: true,
            width: 400.0,
            max_h: self.max_h,
            close: Some(cancel),
            ..Dialog::new(self.key, self.title)
        }
        .build(t, layer);
    }

    /// [`ConfirmDialog::phone`]'s card.
    fn build_phone(self, t: &Tokens, cancel: Close, confirm: Close, layer: &mut Vec<El>) {
        let c = &t.colors;
        let danger = self.variant == ConfirmVariant::Danger;
        let disabled = self.loading;
        let button = |label: String, key: &'static str, fill: rune::Color, ink: rune::Color, ring: bool| {
            let b = row().key(key).role("button").label(label.clone()).grow(1.0).h(44.0).center().radius(10.0).fill(fill).focusable(!disabled).child(text(label).font(sans(15.0, 500.0, 22.5)).color(ink).single_line());
            if ring { shadows(b, &[Shadow { spread: 0.5, color: c.popover_edge, ..Shadow::default() }]) } else { b }
        };
        let mut cancel_button = button(self.cancel_label, "cancel", c.muted, c.foreground, true);
        let label = if self.loading { self.loading_label } else { self.confirm_label };
        let (fill, ink) = if danger { (c.destructive_fill, c.destructive_foreground) } else { (c.primary_fill, c.primary_foreground) };
        let mut confirm_button = button(label, "confirm", fill, ink, false);
        if !disabled {
            cancel_button = cancel.press(cancel_button).autofocus();
            confirm_button = confirm.press(confirm_button);
        } else {
            cancel_button = cancel_button.opacity(0.5);
            confirm_button = confirm_button.opacity(0.5);
        }
        let secondary_button = self.secondary.map(|(label, action)| {
            let b = button(label, "secondary", rune::Color::TRANSPARENT, c.destructive, false);
            if disabled { b.opacity(0.5) } else { action.press(b) }
        });
        let footer = match secondary_button {
            // Three labels do not fit side by side: one over the other, the confirm on top.
            Some(secondary) => col().gap(8.0).items_stretch().children([confirm_button, secondary, cancel_button].map(|b| b.grow(0.0).min_h(44.0).w_full())),
            None => row().gap(8.0).child(cancel_button).child(confirm_button),
        };
        let words = col()
            .gap(6.0)
            .child(text(self.title.clone()).key("title").font(sans(17.0, 500.0, 25.5)).color(c.foreground).wrap())
            .child(text(self.message.clone()).key("message").font(sans(15.0, 400.0, 22.5)).color(c.muted_foreground).wrap())
            .children(self.extra.map(|extra| extra.mt(8.0)));
        let card = col()
            .key(format!("{}-dialog", self.key))
            .role("alertdialog")
            .label(self.title)
            .description(self.message)
            .w_full()
            .radius(16.0)
            .float_fill(t, c.popover)
            .child(scrolled(t, pad(words.key("content"), [20.0, 20.0, 16.0, 20.0])))
            .child(pad(col(), [0.0, 20.0, 20.0, 20.0]).w_full().child(footer.key("footer").w_full()));
        let card = match self.max_h.or_else(window_height) {
            Some(h) => card.max_h((h - above_card(f32::MAX) - 16.0).max(0.0)),
            None => card,
        };
        let card = shadows(card, &[Shadow { spread: 0.5, color: c.popover_edge, ..Shadow::default() }, Shadow { y: 12.0, blur: 32.0, color: rune::Color::BLACK.alpha(0.6), ..Shadow::default() }]);
        let card = cancel.surface(card);
        layer.push(scrim_animated(t, format!("{}-scrim", self.key), c.overlay.alpha(SCRIM)).backdrop_blur(4.0));
        // The layer's 16 and 16 more: 32 in from the sides.
        let card = row().w_full().px(16.0).child(card);
        layer.push(centred_layer(t, format!("{}-layer", self.key), card, f32::MAX));
    }
}
