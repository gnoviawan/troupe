//! `Dialog` and `AlertDialog` (`components/ui/dialog.tsx`, `alert-dialog.tsx`) and
//! `ConfirmDialog` (`components/ConfirmDialog.tsx`): modal panels centred in the window over a
//! scrim. `ConfirmDialog` has `default` and `danger` variants, never `destructive`; a danger
//! confirm opens on Cancel so a stray Return destroys nothing.

use rune::{El, Shadow, col, icon, row, text};
use theme::Tokens;

use super::{Close, OverlayMotion, animate, centred_layer, scrim_animated, window_height};
use crate::ThinBar as _;
use crate::paint::{clipped, shadows};
use crate::type_::{TEXT_SM, sans};
use crate::{Button, ButtonSize, ButtonVariant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DialogKind {
    /// A form or detail: `bg-card`, a ✕ in the corner, scrim at 90 %.
    #[default]
    Dialog,
    /// A confirm inside chat or the phone shell (`alertdialog`): `bg-background`, no ✕, scrim
    /// at 80 %, the title on a 28 px line.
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
    /// The window's height, so a panel taller than the window (less 16 px each side) scrolls
    /// instead of running off screen. Unset, the overlay root's last laid-out height is used.
    pub fn max_height(mut self, window_h: f32) -> Self {
        self.max_h = Some(window_h);
        self
    }
    pub fn open(mut self, o: bool) -> Self {
        self.open = o;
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
        let (wash, fill, title_line, tracking, gap, role) = if alert {
            (0.8, c.background, 28.0, 0.0, 8.0, "alertdialog")
        } else {
            (0.9, c.card, 18.0, -0.45, 6.0, "dialog")
        };
        let own_header = self.header.is_some();
        let fill = if own_header { c.popover } else { fill };
        let title = text(self.title.clone()).key("title").font(sans(18.0, 600.0, title_line).tracking(tracking)).color(c.foreground).wrap();
        let title = if let Some(glyph) = self.title_icon {
            row().key("title-row").items_center().gap(8.0).child(glyph).child(title)
        } else {
            title
        };
        let mut header = col().key("header").w_full().gap(gap);
        if let Some(eyebrow) = self.eyebrow {
            header = header.child(row().key("eyebrow").w_full().pr(32.0).child(eyebrow));
        }
        header = header.child(title);
        if let Some(d) = &self.description {
            header = header.child(text(d.clone()).key("description").font(TEXT_SM).color(c.muted_foreground).wrap());
        }
        let header = self.header.unwrap_or(header);
        let window = self.max_h.or_else(window_height);
        let body = if self.stacked {
            let middle = col().key("middle").w_full().shrink().min_h(0.0).gap(16.0).items_stretch();
            vec![middle.scroll(rune::ScrollSpec { stick_bottom: false }).children(self.body).thin_bar(t)]
        } else {
            self.body
        };
        let mut panel = col()
            .key(format!("{}-dialog", self.key))
            .role(role)
            .label(self.title)
            .description(self.description.unwrap_or_default())
            .w_full()
            .max_w(self.width)
            // A Rune border takes no room: 24 px of padding plus the 1 px border.
            .padding(25.0)
            .gap(16.0)
            .radius(16.0)
            .fill(fill)
            .border(1.0, c.border)
            .child(header)
            .children(body);
        if let Some(h) = window.filter(|_| self.stacked) {
            // The layer keeps 16 px over and under it.
            panel = panel.max_h((h - 32.0).max(0.0));
        }
        if !self.footer.is_empty() {
            let footer = if self.stacked {
                col().children(self.footer.into_iter().rev().map(|button| button.w_full().radius(10.0)))
            } else {
                row().justify_end().children(self.footer)
            };
            panel = panel.child(footer.key("footer").w_full().gap(8.0));
        }
        if !alert && !own_header {
            // A 32 px ghost ✕ whose glyph keeps the old 16 px spot (17 in from the top and the
            // right edge), so the title clears it as before.
            let button = close.press(super::close_button(t, "Close", 32.0));
            panel = panel.child(row().key("corner").absolute(0.0, 9.0).w_full().pr(9.0).justify_end().child(button));
        }
        let panel = close.surface(shadows(panel, &t.shadows.elevation_lg));
        layer.push(scrim_animated(t, format!("{}-scrim", self.key), c.overlay.alpha(wash)));
        layer.push(centred_layer(t, format!("{}-layer", self.key), panel, self.width, window));
    }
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
    open: bool,
    cancel: Option<Close>,
    confirm: Option<Close>,
    secondary: Option<(String, Close)>,
    extra: Option<El>,
    phone: bool,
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
            open: false,
            cancel: None,
            confirm: None,
            secondary: None,
            extra: None,
            phone: false,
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
    /// Cancel and the confirm side by side as 44-point buttons.
    pub fn phone(mut self, on: bool) -> Self {
        self.phone = on;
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
    /// The action is running: both buttons are disabled and the confirm reads "Loading...".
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
        if self.phone && self.open {
            let (Some(cancel), Some(confirm)) = (self.cancel.take(), self.confirm.take()) else { return };
            return self.build_phone(t, cancel, confirm, layer);
        }
        let (Some(cancel), Some(confirm), true) = (self.cancel, self.confirm, self.open) else { return };
        let c = &t.colors;
        let danger = self.variant == ConfirmVariant::Danger;
        let mut lead = row().key("body").w_full().items_start().gap(16.0).padding(24.0);
        if danger {
            let warn = theme::icons::named("AlertTriangle").expect("bundled icon");
            lead = lead.child(
                row()
                    .key("mark")
                    .size(40.0, 40.0)
                    .radius(crate::paint::PILL)
                    .fill(c.destructive.alpha(0.1))
                    .center()
                    .a11y_hidden()
                    .child(icon(warn, 20.0).color(c.destructive)),
            );
        }
        lead = lead.child(
            col()
                .grow(1.0)
                .shrink()
                .gap(4.0)
                .child(text(self.title.clone()).key("title").font(sans(14.0, 600.0, 20.0)).color(c.foreground).wrap())
                .child(text(self.message.clone()).key("message").font(TEXT_SM).color(c.muted_foreground).wrap())
                .children(self.extra.map(|extra| extra.mt(16.0))),
        );
        let disabled = self.loading;
        let mut cancel_button = Button::new(self.cancel_label).variant(ButtonVariant::Outline).size(ButtonSize::Sm).disabled(disabled).build(t).key("cancel");
        let confirm_variant = if danger { ButtonVariant::Destructive } else { ButtonVariant::Default };
        let label = if self.loading { "Loading...".to_owned() } else { self.confirm_label };
        let mut confirm_button = Button::new(label).variant(confirm_variant).size(ButtonSize::Sm).disabled(disabled).build(t).key("confirm");
        if !disabled {
            cancel_button = cancel.press(cancel_button);
            confirm_button = confirm.press(confirm_button);
            if danger {
                cancel_button = cancel_button.autofocus();
            } else {
                confirm_button = confirm_button.autofocus();
            }
        }
        let footer = row()
            .key("footer")
            .w_full()
            .px(24.0)
            .pt(13.0)
            .pb(12.0)
            .justify_end()
            .gap(8.0)
            .fill(c.secondary.alpha(0.5))
            .border_sides([1.0, 0.0, 0.0, 0.0], c.border)
            .child(cancel_button)
            .children(self.secondary.map(|(label, action)| {
                let button = Button::new(label)
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .ink(c.destructive)
                    .disabled(disabled)
                    .build(t)
                    .key("secondary");
                if disabled { button } else { action.press(button) }
            }))
            .child(confirm_button);
        let card = col()
            .key(format!("{}-dialog", self.key))
            .role("alertdialog")
            .label(self.title)
            .description(self.message)
            .w_full()
            .max_w(400.0)
            .fill(c.card)
            .border(1.0, c.border);
        let card = clipped(card, 8.0, col().padding(1.0).child(lead).child(footer));
        let card = cancel.surface(shadows(card, &t.shadows.elevation_lg));
        layer.push(scrim_animated(t, format!("{}-scrim", self.key), c.overlay.alpha(0.6)).backdrop_blur(4.0));
        layer.push(centred_layer(t, format!("{}-layer", self.key), card, 400.0, self.max_h.or_else(window_height)));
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
        let label = if self.loading { "Loading...".to_owned() } else { self.confirm_label };
        let (fill, ink) = if danger { (c.destructive, c.primary_foreground) } else { (c.primary_fill, c.primary_foreground) };
        let mut confirm_button = button(label, "confirm", fill, ink, false);
        if !disabled {
            cancel_button = cancel.press(cancel_button).autofocus();
            confirm_button = confirm.press(confirm_button);
        } else {
            cancel_button = cancel_button.opacity(0.5);
            confirm_button = confirm_button.opacity(0.5);
        }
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
            .padding(20.0)
            .gap(16.0)
            .radius(16.0)
            .fill(c.popover)
            .child(words)
            .child(row().key("footer").w_full().gap(8.0).child(cancel_button).child(confirm_button));
        let card = shadows(card, &[Shadow { spread: 0.5, color: c.popover_edge, ..Shadow::default() }, Shadow { y: 12.0, blur: 32.0, color: rune::Color::BLACK.alpha(0.6), ..Shadow::default() }]);
        let card = cancel.surface(card);
        layer.push(scrim_animated(t, format!("{}-scrim", self.key), c.overlay.alpha(0.6)).backdrop_blur(4.0));
        let place = col().key(format!("{}-layer", self.key)).absolute(0.0, 0.0).w_full().h_full().px(32.0).center().child(card);
        layer.push(animate(place, OverlayMotion::Dialog, t));
    }
}
