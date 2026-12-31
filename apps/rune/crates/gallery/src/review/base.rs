//! Base component findings. A tinted box marks a hit area: what a finger or the pointer can
//! reach, drawn around the control so a small target is visible.

use rune::{El, col, el, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::type_::{MONO_XS, TEXT_SM, TEXT_XS};
use ui::*;

use super::{Call, Case, Severity};
use crate::Ctx;

/// A control inside its hit area, drawn as a tinted box `w`×`h` with a label under it.
pub(super) fn hit(t: &Tokens, label: &str, w: f32, h: f32, control: El) -> El {
    let tint = t.colors.primary_fill;
    col()
        .gap(8.0)
        .items_center()
        .child(row().w(w).h(h).items_center().justify_center().radius(4.0).fill(tint.alpha(0.14)).border(1.0, tint.alpha(0.6)).child(control))
        .child(text(label.to_owned()).font(MONO_XS).color(t.colors.muted_foreground))
}

pub(super) fn line(children: Vec<El>) -> El {
    row().flex_wrap().gap(20.0).items_end().children(children)
}

pub(super) fn spec(t: &Tokens, rows: &[(&str, &str)]) -> El {
    col().w_full().gap(6.0).children(rows.iter().map(|(what, value)| {
        row()
            .w_full()
            .gap(12.0)
            .child(text((*what).to_owned()).font(TEXT_XS).color(t.colors.foreground).w(170.0).wrap())
            .child(text((*value).to_owned()).font(MONO_XS).color(t.colors.muted_foreground).grow(1.0).wrap())
    }))
}

/* ------------------------------------------------------- touch targets */

fn icon_sm(t: &Tokens) -> El {
    IconActionButton::new(&i::COPY, "Copy").size(IconActionSize::Sm).build(t)
}

fn hits_before(c: &Ctx) -> El {
    let t = c.t;
    line(vec![
        hit(t, "IconAction sm 24", 24.0, 24.0, icon_sm(t)),
        hit(t, "Button IconXs 24", 24.0, 24.0, Button::new("").icon(&i::PLUS).size(ButtonSize::IconXs).variant(ButtonVariant::Ghost).build(t)),
        hit(t, "Switch 36×20", 36.0, 20.0, Switch::new(true).label("On").build(t)),
        hit(t, "Panel icon 28", 28.0, 28.0, panel_icon_button(t, &i::PLUS, "New file")),
        hit(t, "Segment 28", 64.0, 28.0, text("History").font(TEXT_XS).color(t.colors.foreground)),
    ])
}

fn hits_after(c: &Ctx) -> El {
    let t = c.t;
    line(vec![
        hit(t, "44 on touch", 44.0, 44.0, icon_sm(t)),
        hit(t, "40 desktop, 44 touch", 44.0, 44.0, Button::new("").icon(&i::PLUS).size(ButtonSize::IconXs).variant(ButtonVariant::Ghost).build(t)),
        hit(t, "60×44 on touch", 60.0, 44.0, Switch::new(true).label("On").build(t)),
        hit(t, "36 desktop, 44 touch", 44.0, 44.0, panel_icon_button(t, &i::PLUS, "New file")),
        hit(t, "40 desktop, 44 touch", 64.0, 44.0, text("History").font(TEXT_XS).color(t.colors.foreground)),
    ])
}

fn dense_before(c: &Ctx) -> El {
    let t = c.t;
    col()
        .gap(10.0)
        .child(row().gap(2.0).children((0..3).map(|_| hit(t, "", 24.0, 24.0, icon_sm(t)))))
        .child(text("Dense group: 2 px gaps on every pointer; once each button has a 44 px touch area they overlap by 18 px.").font(TEXT_XS).color(t.colors.muted_foreground).wrap())
}

fn dense_after(c: &Ctx) -> El {
    let t = c.t;
    col()
        .gap(10.0)
        .child(row().gap(0.0).children((0..3).map(|_| hit(t, "", 44.0, 44.0, icon_sm(t)))))
        .child(text("On touch: 20 px gaps, so the 44 px areas meet and never overlap (React: pointer-coarse:gap-5).").font(TEXT_XS).color(t.colors.muted_foreground).wrap())
}

/* ----------------------------------------------------------- resizable */

fn panes(t: &Tokens, handle: El) -> El {
    let pane = |name: &str| col().grow(1.0).h(96.0).items_center().justify_center().child(text(name.to_owned()).font(TEXT_XS).color(t.colors.muted_foreground));
    row().w_full().h(96.0).radius(8.0).border(1.0, t.colors.border).clip_rounded(8.0).child(pane("Explorer")).child(handle).child(pane("Editor"))
}

fn resize_before(c: &Ctx) -> El {
    let t = c.t;
    col()
        .gap(8.0)
        .child(panes(t, resizable_handle(t, ResizableDirection::Horizontal, true)))
        .child(text("Tab lands on the 1 px line: no ring, no arrow keys, a 1 px drag target.").font(TEXT_XS).color(t.colors.muted_foreground).wrap())
}

fn resize_after(c: &Ctx) -> El {
    let t = c.t;
    let strip = row()
        .key("review-resize")
        .role("separator")
        .label("Resize panels")
        .w(8.0)
        .h_full()
        .justify_center()
        .focusable(true)
        .focus_ring(2.0, 0.0, t.colors.focus_ring)
        .fill(t.colors.primary_fill.alpha(0.14))
        .child(el().w(1.0).h_full().fill(t.colors.border));
    col()
        .gap(8.0)
        .child(panes(t, strip))
        .child(text("An 8 px strip (16 on touch) around the 1 px line, the 2 px ring, and ←/→ steps of 10 px. Tab to it to see the ring.").font(TEXT_XS).color(t.colors.muted_foreground).wrap())
}

/* -------------------------------------------------------------- button */

fn touch_before(c: &Ctx) -> El {
    let t = c.t;
    line(vec![
        hit(t, "Touch: padding 0", 110.0, 44.0, Button::new("Open folder").size(ButtonSize::Touch).variant(ButtonVariant::Secondary).build(t)),
        hit(t, "Touch icon: ~16×44", 44.0, 44.0, Button::new("").icon(&i::SETTINGS).size(ButtonSize::Touch).variant(ButtonVariant::Secondary).build(t)),
    ])
}

fn touch_after(c: &Ctx) -> El {
    let t = c.t;
    let padded = Button::new("Open folder").size(ButtonSize::Default).variant(ButtonVariant::Secondary).build(t).h(44.0).px(16.0);
    let square = Button::new("").icon(&i::SETTINGS).size(ButtonSize::Icon).variant(ButtonVariant::Secondary).build(t).w(44.0).h(44.0);
    line(vec![hit(t, "16 px sides", 140.0, 56.0, padded), hit(t, "min 44×44", 56.0, 56.0, square)])
}

fn loading_before(c: &Ctx) -> El {
    let t = c.t;
    let spin = Spinner::new().size(16.0).decorative().build(t.colors.foreground, c.still);
    line(vec![
        Button::new("Save changes").variant(ButtonVariant::Secondary).build(t),
        Button::new("Save changes").variant(ButtonVariant::Secondary).leading(spin).build(t),
    ])
}

fn loading_after(c: &Ctx) -> El {
    let t = c.t;
    let spin = Spinner::new().size(16.0).decorative().build(t.colors.foreground, c.still);
    line(vec![
        Button::new("Save changes").variant(ButtonVariant::Secondary).leading(el().w(16.0).h(16.0)).build(t),
        Button::new("Save changes").variant(ButtonVariant::Secondary).leading(spin).build(t),
    ])
}

fn link_before(c: &Ctx) -> El {
    let t = c.t;
    line(vec![
        Button::new("Read the docs").variant(ButtonVariant::Link).build(t),
        Button::new("Read the docs").variant(ButtonVariant::Link).pin(ButtonPin::Hover).build(t),
        Button::new("Cancel").variant(ButtonVariant::Ghost).pin(ButtonPin::Pressed).build(t),
    ])
}

fn link_after(c: &Ctx) -> El {
    let t = c.t;
    let k = &t.colors;
    let underlined = col().gap(1.0).child(text("Read the docs").font(TEXT_SM).color(k.primary)).child(el().w_full().h(1.0).fill(k.primary));
    line(vec![
        Button::new("Read the docs").variant(ButtonVariant::Link).build(t),
        row().h(40.0).px(16.0).items_center().child(underlined),
        Button::new("Cancel").variant(ButtonVariant::Ghost).build(t),
    ])
}

/* ----------------------------------------------------------------- kbd */

fn kbd_before(c: &Ctx) -> El {
    let t = c.t;
    line(vec![kbd(t, "mod+k"), kbd(t, "mod+shift+p"), Kbd::new("mod+k").mac(true).build(t), Kbd::new("").build(t)])
}

fn kbd_after(c: &Ctx) -> El {
    let t = c.t;
    let k = &t.colors;
    let chip = |label: &str| {
        row()
            .h(18.0)
            .min_w(18.0)
            .px(6.0)
            .pt(1.0)
            .pb(2.0)
            .items_center()
            .justify_center()
            .radius(5.0)
            .fill(k.control_fill)
            .border_sides([1.0, 1.0, 2.0, 1.0], k.border)
            .child(text(label.to_owned()).font(ui::type_::sans(12.0, 500.0, 12.0)).color(k.muted_foreground))
    };
    line(vec![chip("Ctrl K"), chip("Ctrl Shift P"), chip("⌘K"), text("(empty: nothing)").font(MONO_XS).color(k.muted_foreground)])
}

/* --------------------------------------------------------------- specs */

fn states_before(c: &Ctx) -> El {
    spec(
        c.t,
        &[
            ("Segmented, inactive", "no hover, no press"),
            ("Pressed pill", "no press fill; 28 px on touch"),
            ("Panel field", "no hover edge, no disabled look"),
            ("Input", "no hover border step (its doc says it has one)"),
            ("IconAction on touch", "a tap changes only the ink"),
            ("Toggle, pressed", "hover repaints muted over the accent fill"),
            ("Textarea", "fixed rows×20+18 high; clips long text"),
        ],
    )
}

fn states_after(c: &Ctx) -> El {
    spec(
        c.t,
        &[
            ("Segmented, inactive", "hover ink foreground; press foreground 6%"),
            ("Pressed pill", "press foreground 8%; 44 on touch"),
            ("Panel field", "hover border field-border; disabled border + 0.6"),
            ("Input", "hover border field-border unless focused or disabled"),
            ("IconAction on touch", "press fill row-hover"),
            ("Toggle, pressed", "no hover repaint; press foreground 8%"),
            ("Textarea", "min 80, grows with its content, capped by the caller"),
        ],
    )
}

fn parity_before(c: &Ctx) -> El {
    spec(
        c.t,
        &[
            ("Label", "clicking it does nothing"),
            ("Accordion", "no ↑/↓/Home/End between triggers; no hover"),
            ("Scroll area", "vertical only; thumb 8 px (React 7)"),
            ("Segmented track", "padding 3 (React p-0.5 = 2)"),
            ("Resizable, vertical", "grip not turned 90°"),
            ("Bubble reactions", "14 from the leading edge (React 8 from trailing)"),
            ("DiffStat, Kbd", "no tabular figures; Kbd no 0.02em tracking"),
            ("WriteGate", "no non-focusable mode for menu rows"),
            ("Button IconLg", "same as Icon (40, radius 8)"),
            ("Icon + label buttons", "same padding both sides"),
        ],
    )
}

fn parity_after(c: &Ctx) -> El {
    spec(
        c.t,
        &[
            ("Label", "for_key: focus the field on click"),
            ("Accordion", "roving focus; underline (or fill) on hover in both clients"),
            ("Scroll area", "add the horizontal bar, or document; thumb 7"),
            ("Segmented track", "2 if padding sits inside the border"),
            ("Resizable, vertical", "grip 16×12, glyph turned"),
            ("Bubble reactions", "8 from the trailing edge, y −10"),
            ("DiffStat, Kbd", "'tnum' 1 in both clients; tracking 0.24"),
            ("WriteGate", "focusable: bool"),
            ("Button IconLg", "44, or remove"),
            ("Icon + label buttons", "icon side 2 px tighter (14/10/6)"),
        ],
    )
}

pub const CASES: &[Case] = &[
    Case {
        title: "Touch targets under 44",
        severity: Severity::Blocking,
        call: Call::Fix,
        source: "base/icon_action_button.rs:52-55, button.rs:100, switch.rs:99-109, panel_styles.rs:195-197, :52 (Rune has no coarse-pointer path; React pads most of these)",
        problem: "On a touch screen these controls are hit only where they are drawn: 24, 28 or 36×20 px. React adds invisible areas with pointer-coarse:after for most of them; Rune has no coarse-pointer input at all.",
        fix: "A coarse-pointer flag in ui, and an invisible hit area of 44×44 on touch (40 on desktop where the row allows), keeping each control's look.",
        before: hits_before,
        after: hits_after,
    },
    Case {
        title: "Dense icon groups overlap once they have touch areas",
        severity: Severity::Blocking,
        call: Call::Fix,
        source: "base/icon_action_button.rs:91 (rune-only)",
        problem: "The dense group keeps 2 px gaps on every pointer. React widens them to 20 px on touch so the 44 px areas meet.",
        fix: "Dense gap 20 on a coarse pointer, 2 otherwise.",
        before: dense_before,
        after: dense_after,
    },
    Case {
        title: "Resizable handle: invisible focus, no keys, 1 px target",
        severity: Severity::Blocking,
        call: Call::Fix,
        source: "base/resizable.rs:18-21 (both clients: React's strip is 4 px)",
        problem: "Tab lands on the handle with no ring and the arrow keys do nothing; the drag target is the 1 px line.",
        fix: "The 2 px focus ring, ←/→ (↑/↓ vertical) steps of 10 px, and an 8 px strip (16 on touch) centred on the line; React's after:w-1 becomes after:w-2.",
        before: resize_before,
        after: resize_after,
    },
    Case {
        title: "Touch buttons have no side padding",
        severity: Severity::Should,
        call: Call::Fix,
        source: "base/button.rs:98, :329-332 (both clients: button.tsx touch is h-11 only)",
        problem: "Size Touch is 44 tall with padding 0 and no width, so the label meets the edge and an icon-only button is about 16×44.",
        fix: "16 px sides like Default, min width 44, and a 6 px invisible slop.",
        before: touch_before,
        after: touch_after,
    },
    Case {
        title: "Loading widens the button",
        severity: Severity::Should,
        call: Call::Fix,
        source: "base/button.rs:262-266, :373-375 (both clients)",
        problem: "A spinner is added beside the label, so going to loading widens the button by 24 px and shifts whatever sits next to it.",
        fix: "Reserve the 16 px icon slot, or put the spinner in the icon slot, so idle and loading keep one width.",
        before: loading_before,
        after: loading_after,
    },
    Case {
        title: "Link hover dims; pinned press scales ghost and link",
        severity: Severity::Should,
        call: Call::Fix,
        source: "base/button.rs:193-202, :363-365 (rune-only)",
        problem: "Link hover drops the ink to 80%, which reads as disabled; React underlines. The gallery's pinned Pressed scales every variant to 0.96, though ghost and link never scale and the real press is 0.97.",
        fix: "Underline on hover with a 4 px offset; the pinned press scales 0.97 only where press-scale applies.",
        before: link_before,
        after: link_after,
    },
    Case {
        title: "Kbd chip sits 1 px low and lacks tracking (from this session's Kbd change)",
        severity: Severity::Should,
        call: Call::Fix,
        source: "base/kbd.rs:203-214 (rune-only)",
        problem: "A Rune border takes no layout space, but the chip pads as if it did: 5 px sides against React's 6, and the 2 px lip isn't reserved, so glyphs sit about 1 px low. No 0.02em tracking or tabular figures, and an empty key list still draws a chip.",
        fix: "Sides 6 (md 7), pt 1, pb 2; tracking 0.24 and 'tnum' 1; draw nothing when there are no keys.",
        before: kbd_before,
        after: kbd_after,
    },
    Case {
        title: "Missing hover, press and disabled states",
        severity: Severity::Should,
        call: Call::Fix,
        source: "base/panel_styles.rs:47-67, :106-110, :162; input.rs:76-86; icon_action_button.rs:78-82; toggle.rs:114-119; textarea.rs:52-56",
        problem: "Several controls show no answer to a hover or a press, or lose a state React has.",
        fix: "Each row on the right, matching React's classes.",
        before: states_before,
        after: states_after,
    },
    Case {
        title: "Smaller parity and API gaps",
        severity: Severity::Nit,
        call: Call::Yours,
        source: "label.rs:9-12, accordion.rs:52-63, scroll_area.rs:13-20, panel_styles.rs:40, resizable.rs:27-35, bubble.rs:237, diff_stat_counts.rs:32, write_gate.rs:11, button.rs:99, :94-98",
        problem: "Small differences from React, or behaviour React has that Rune skips.",
        fix: "Each row on the right; most are a few lines.",
        before: parity_before,
        after: parity_after,
    },
];

