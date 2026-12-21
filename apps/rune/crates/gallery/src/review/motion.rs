//! Motion findings. The demos are pressable: a trigger opens a stand-in surface with today's
//! behaviour (no transition) or with the proposed transition, so the two can be felt side by side.

use rune::{Anim, Curve, El, Easing, Transition, Tx, col, el, row, text};
use theme::Tokens;
use ui::paint::shadows;
use ui::type_::{MONO_XS, TEXT_SM, TEXT_XS, sans};
use ui::*;

use super::{Call, Case, Severity};
use crate::{Ctx, State};

/// Bits of `State::review_on`, one per demo.
const MENU_BEFORE: u64 = 1 << 0;
const MENU_AFTER: u64 = 1 << 1;
const DIALOG_BEFORE: u64 = 1 << 2;
const DIALOG_AFTER: u64 = 1 << 3;
const SHEET_BEFORE: u64 = 1 << 4;
const SHEET_AFTER: u64 = 1 << 5;
const TIP_BEFORE: u64 = 1 << 6;
const TIP_AFTER: u64 = 1 << 7;
const KNOB_AFTER: u64 = 1 << 8;
const ACC_AFTER: u64 = 1 << 9;

pub(super) fn on(c: &Ctx, bit: u64) -> bool {
    c.s.review_on & bit != 0
}

pub(super) fn trigger(t: &Tokens, label: &str, bit: u64, open: bool) -> El {
    Button::new(if open { format!("Close {label}") } else { format!("Open {label}") })
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Sm)
        .build(t)
        .key(format!("review-trigger-{bit}"))
        .self_start()
        .on_press(move |s: &mut State| s.review_on ^= bit)
}

fn ease(e: [f32; 4]) -> Easing {
    Easing::cubic(e[0], e[1], e[2], e[3])
}

fn ms(v: f32) -> f32 {
    (v / 1000.0).max(0.001)
}

/// A stand-in menu: the menu shell (12 radius, 4 padding) with three rows.
fn menu_panel(t: &Tokens) -> El {
    let k = &t.colors;
    let rows = ["Rename", "Duplicate", "Delete chat"].map(|label| row().h(32.0).px(8.0).items_center().radius(8.0).child(text(label).font(TEXT_XS).color(k.foreground)));
    shadows(col().w(200.0).padding(4.0).radius(12.0).fill(k.popover).border(1.0, k.border).children(rows), &t.shadows.elevation_md)
}

fn dialog_panel(t: &Tokens) -> El {
    let k = &t.colors;
    shadows(
        col()
            .w(280.0)
            .padding(20.0)
            .gap(8.0)
            .radius(12.0)
            .fill(k.popover)
            .border(1.0, k.border)
            .child(text("Rename session").font(sans(16.0, 600.0, 24.0)).color(k.foreground))
            .child(text("The name shows in the tab bar.").font(TEXT_XS).color(k.muted_foreground)),
        &t.shadows.elevation_lg,
    )
}

fn sheet_panel(t: &Tokens) -> El {
    let k = &t.colors;
    shadows(
        col()
            .w(180.0)
            .h(150.0)
            .padding(16.0)
            .gap(6.0)
            .fill(k.popover)
            .border_sides([0.0, 0.0, 0.0, 1.0], k.border)
            .child(text("Session details").font(TEXT_SM).color(k.foreground))
            .child(text("Opened from the right edge.").font(TEXT_XS).color(k.muted_foreground).wrap()),
        &t.shadows.elevation_xl,
    )
}

fn tooltip_pill(t: &Tokens) -> El {
    let k = &t.colors;
    row().h(28.0).px(10.0).items_center().radius(8.0).fill(k.foreground).child(text("New terminal  Ctrl T").font(TEXT_XS).color(k.background))
}

/// A trigger and the surface under it; `motion` is the proposed transition, or none for today.
fn demo(c: &Ctx, label: &str, bit: u64, surface: El, motion: Option<(Transition, f32, f32, [f32; 4])>, h: f32) -> El {
    let open = on(c, bit);
    let mut stage = col().w_full().h(h).clip_rounded(8.0);
    if open {
        let mut s = surface.key(format!("review-surface-{bit}"));
        s = match motion {
            Some((tr, enter, exit, curve)) => s.transition(tr).transition_motion(Curve::tween(ms(enter), ease(curve)), Curve::tween(ms(exit), ease(curve))),
            None => s.transition(Transition::none()),
        };
        stage = stage.child(s);
    }
    col().gap(12.0).child(trigger(c.t, label, bit, open)).child(stage)
}

fn note(t: &Tokens, s: &str) -> El {
    text(s.to_owned()).font(MONO_XS).color(t.colors.muted_foreground).wrap()
}

/* ---------------------------------------------------------- overlays */

fn menu_before(c: &Ctx) -> El {
    col().gap(8.0).child(demo(c, "menu", MENU_BEFORE, menu_panel(c.t), None, 120.0)).child(note(c.t, "Mounts and unmounts in one frame."))
}

fn menu_after(c: &Ctx) -> El {
    let t = c.t;
    let n = &t.numbers;
    let tr = Transition::asymmetric(Transition::scale(n.scale_medium), Transition::opacity());
    col()
        .gap(8.0)
        .child(demo(c, "menu", MENU_AFTER, menu_panel(t), Some((tr, n.duration_fast, n.duration_quick, t.easings.ease_smooth_out)), 120.0))
        .child(note(t, "In: fade + scale 0.97, 250 ms ease-smooth-out. Out: fade, 150 ms."))
}

fn dialog_before(c: &Ctx) -> El {
    col().gap(8.0).child(demo(c, "dialog", DIALOG_BEFORE, dialog_panel(c.t), None, 110.0)).child(note(c.t, "Panel and scrim mount instantly."))
}

fn dialog_after(c: &Ctx) -> El {
    let t = c.t;
    let tr = Transition::asymmetric(Transition::scale(t.numbers.scale_large).combined(Transition::offset(0.0, 8.0)), Transition::opacity());
    col()
        .gap(8.0)
        .child(demo(c, "dialog", DIALOG_AFTER, dialog_panel(t), Some((tr, 200.0, 140.0, t.easings.ease_out)), 110.0))
        .child(note(t, "In: fade + scale 0.96 + 8 px rise, 200 ms ease-out. Out: fade, 140 ms."))
}

fn sheet_before(c: &Ctx) -> El {
    col().gap(8.0).child(demo(c, "sheet", SHEET_BEFORE, sheet_panel(c.t), None, 150.0)).child(note(c.t, "Appears at its edge with no slide."))
}

fn sheet_after(c: &Ctx) -> El {
    let t = c.t;
    let tr = Transition::asymmetric(Transition::offset(180.0, 0.0), Transition::offset(180.0, 0.0));
    col()
        .gap(8.0)
        .child(demo(c, "sheet", SHEET_AFTER, sheet_panel(t), Some((tr, 300.0, 200.0, t.easings.ease_drawer)), 150.0))
        .child(note(t, "Slides by its width: 300 ms ease-drawer in, 200 ms out. Reduced motion: fade."))
}

fn tip_before(c: &Ctx) -> El {
    col()
        .gap(8.0)
        .child(demo(c, "tooltip", TIP_BEFORE, tooltip_pill(c.t), None, 40.0))
        .child(note(c.t, "Pops in at full size; keyboard focus never opens it; each new trigger waits 80 ms again."))
}

fn tip_after(c: &Ctx) -> El {
    let t = c.t;
    let tr = Transition::asymmetric(Transition::scale(t.numbers.tt_scale), Transition::opacity());
    col()
        .gap(8.0)
        .child(demo(c, "tooltip", TIP_AFTER, tooltip_pill(t), Some((tr, t.numbers.tt_in_dur, t.numbers.tt_out_dur, [0.23, 1.0, 0.32, 1.0])), 40.0))
        .child(note(t, "In: fade + scale 0.98 over tt-in-dur on ease-out; out: tt-out-dur. Opens on keyboard focus; skips the delay within 300 ms of the last one."))
}

/* -------------------------------------------------------- base motion */

fn knob_before(c: &Ctx) -> El {
    let t = c.t;
    let on = c.s.switch_on;
    col()
        .gap(8.0)
        .child(Switch::new(on).label("Notifications").build(t).on_press(|s: &mut State| s.switch_on = !s.switch_on))
        .child(note(t, "The knob jumps from x 2 to x 18."))
}

fn knob_after(c: &Ctx) -> El {
    let t = c.t;
    let k = &t.colors;
    // Starts on, as the live Switch beside it does: the bit records a flip.
    let on = !on(c, KNOB_AFTER);
    let curve = t.easings.ease_out;
    let ms_quick = t.numbers.duration_quick;
    let track = row()
        .key("review-knob")
        .role("switch")
        .label("Notifications")
        .w(36.0)
        .h(20.0)
        .px(2.0)
        .items_center()
        .radius(10.0)
        .fill(if on { k.switch_track_on } else { k.switch_track_off })
        .focusable(true)
        .child(el().w(16.0).h(16.0).ml(if on { 16.0 } else { 0.0 }).radius(8.0).fill(if on { k.switch_thumb_on } else { k.switch_thumb_off }))
        .on_press(move |s: &mut State, tx: &mut Tx| {
            tx.motion_curve(Anim::new(Curve::tween(ms(ms_quick), ease(curve))));
            s.review_on ^= KNOB_AFTER;
        });
    col().gap(8.0).child(track).child(note(t, "The knob travels 150 ms on ease-out, no overshoot; reduced motion snaps."))
}

fn acc_before(c: &Ctx) -> El {
    let t = c.t;
    let open = c.s.accordion;
    let items = vec![
        AccordionItem::new("What runs on open?", "The shell restarts in the same folder.").open(open == Some(0)),
        AccordionItem::new("Where do logs go?", "To the project's .troupe/logs folder.").open(open == Some(1)),
    ];
    col()
        .gap(8.0)
        .child(Accordion::new(items).build(t, "review-acc", |s: &mut State, n| s.accordion = if s.accordion == Some(n) { None } else { Some(n) }))
        .child(note(t, "The body shows and hides at once; the chevron turns on the default spring."))
}

fn acc_after(c: &Ctx) -> El {
    let t = c.t;
    let k = &t.colors;
    let open = on(c, ACC_AFTER);
    let curve = t.easings.ease_smooth_out;
    let mut item = col()
        .w_full()
        .border_sides([0.0, 0.0, 1.0, 0.0], k.border)
        .child(
            row()
                .key("review-acc-trigger")
                .role("button")
                .label("What runs on open?")
                .w_full()
                .py(12.0)
                .items_center()
                .focusable(true)
                .child(text("What runs on open?").font(sans(14.0, 500.0, 20.0)).color(k.foreground).grow(1.0))
                .child(text(if open { "−" } else { "+" }).font(TEXT_SM).color(k.muted_foreground))
                .on_press(|s: &mut State| s.review_on ^= ACC_AFTER),
        );
    if open {
        item = item.child(
            text("The shell restarts in the same folder.")
                .font(TEXT_SM)
                .color(k.muted_foreground)
                .pb(12.0)
                .key("review-acc-body")
                .transition(Transition::asymmetric(Transition::offset(0.0, -4.0).combined(Transition::opacity()), Transition::opacity()))
                .transition_motion(Curve::tween(0.25, ease(curve)), Curve::tween(0.15, ease(curve))),
        );
    }
    col().gap(8.0).child(item).child(note(t, "Body: 250 ms in, 150 ms out on ease-smooth-out; chevron 250 ms (acc-chevron). Reduced motion: none."))
}

/* ----------------------------------------------------- token use, specs */

fn spec(t: &Tokens, rows: &[(&str, &str)]) -> El {
    col().w_full().gap(6.0).children(rows.iter().map(|(what, value)| {
        row()
            .w_full()
            .gap(12.0)
            .child(text((*what).to_owned()).font(TEXT_XS).color(t.colors.foreground).w(170.0).wrap())
            .child(text((*value).to_owned()).font(MONO_XS).color(t.colors.muted_foreground).grow(1.0).wrap())
    }))
}

fn tokens_before(c: &Ctx) -> El {
    spec(
        c.t,
        &[
            ("Spinner lap", "LoopSpec::rotation(0.5) typed"),
            ("Subagent dim", "cubic(0.4, 0, 0.2, 1), 0.15 s typed"),
            ("Glow, selector rows", "Spring::new(0.2), smooth(0.2/0.15/0.1)"),
            ("Plan card", "stiffness 420, damping 38"),
            ("Toast curve", "cubic(0.23, 1, 0.32, 1) typed"),
            ("tt-in-ease token", "[0, 0, 0.58, 1] (CSS ease-out)"),
            ("ease-bounce-strong", "[0.34, 3.85, 0.64, 1]"),
        ],
    )
}

fn tokens_after(c: &Ctx) -> El {
    spec(
        c.t,
        &[
            ("Spinner lap", "numbers.duration_very_slow"),
            ("Subagent dim", "easings.ease_out, duration_quick"),
            ("Glow, selector rows", "duration_quick / duration_fast tweens"),
            ("Plan card", "keep, with a comment on why a spring"),
            ("Toast curve", "easings.ease_out, duration_fast / quick"),
            ("tt-in-ease token", "[0.23, 1, 0.32, 1]"),
            ("ease-bounce-strong", "celebration only, documented"),
        ],
    )
}

fn reduced_before(c: &Ctx) -> El {
    spec(
        c.t,
        &[
            ("Skeleton pulse", "loops under reduced motion"),
            ("Latest pill ping", "loops forever, every second"),
            ("Toast", "rise + fade always run"),
            ("Marquee", "no hold, no pause on hover or focus"),
            ("Toast stack", "spread and collapse jump"),
        ],
    )
}

fn reduced_after(c: &Ctx) -> El {
    spec(
        c.t,
        &[
            ("Skeleton pulse", "hold opacity 1; ease (0.4, 0, 0.6, 1)"),
            ("Latest pill ping", "static disc"),
            ("Toast", "opacity only"),
            ("Marquee", "hold 18%, sweep to 46%, hold, return by 82%; pause on hover, press, focus"),
            ("Toast stack", "offset and scale 250 ms ease-smooth-out"),
        ],
    )
}

fn press_before(c: &Ctx) -> El {
    spec(
        c.t,
        &[
            ("Button press", "scale 0.97 on the default spring"),
            ("IconSwap", "scale 0.96, symmetric spring"),
            ("RollingText figure", "rolls a changing figure over 0.3 s"),
            ("MobileSheet", "open/close jump; React slides 500 ms"),
        ],
    )
}

fn press_after(c: &Ctx) -> El {
    spec(
        c.t,
        &[
            ("Button press", "150 ms ease-out [0.23, 1, 0.32, 1]"),
            ("IconSwap", "in 200 ms ease-drawer, out 120 ms, out before in"),
            ("RollingText figure", "no animation (motion.md), or record the exception"),
            ("MobileSheet", "300 ms ease-drawer up, 200 ms down (motion.md)"),
        ],
    )
}

pub const CASES: &[Case] = &[
    Case {
        title: "Menus, selects and popovers open in one frame",
        severity: Severity::Should,
        call: Call::Fix,
        source: "overlay/menu.rs:392, select.rs:252, floating.rs:154 (Popover), floating.rs:265 (HoverCard); React popover has no scale",
        problem: "Every anchored surface mounts and unmounts instantly. React's menus grow from the trigger; motion.md asks for 250 ms in and a 150 ms fade out.",
        fix: "One shared overlay motion: fade + scale 0.97 from the trigger, 250 ms ease-smooth-out in, 150 ms fade out; reduced motion: 150 ms fade. Add the scale to React's popover too.",
        before: menu_before,
        after: menu_after,
    },
    Case {
        title: "Dialogs, Modal, ConfirmDialog and the palette open in one frame",
        severity: Severity::Should,
        call: Call::Fix,
        source: "overlay/dialog.rs:146, dialog.rs:313, modal.rs:122, command.rs:201; React ConfirmDialog 150/100 ms",
        problem: "Panel and scrim mount instantly. React dialogs scale and rise over 200 ms and close over 140 ms; React's ConfirmDialog uses 150/100 ms on framer's default curve.",
        fix: "Panel: fade + scale 0.96 + 8 px rise, 200 ms ease-out in, 140 ms out; scrim fades with it. Same timings for ConfirmDialog in both clients.",
        before: dialog_before,
        after: dialog_after,
    },
    Case {
        title: "Sheets appear without sliding",
        severity: Severity::Should,
        call: Call::Fix,
        source: "overlay/sheet.rs:133, mobile_sheet.rs:251",
        problem: "Sheet and MobileSheet jump into place; only a drag moves them.",
        fix: "Slide by the sheet's size: 300 ms ease-drawer in, 200 ms out; scrim fades; reduced motion: fade.",
        before: sheet_before,
        after: sheet_after,
    },
    Case {
        title: "Tooltip: no motion, no keyboard, no skip-delay",
        severity: Severity::Should,
        call: Call::Fix,
        source: "overlay/floating.rs:217, :9, :161, :200",
        problem: "The pill pops in full size, keyboard focus never opens it (the text is only attached while open), and moving between triggers waits 80 ms each time. HoverCard also closes before the pointer can reach it.",
        fix: "Fade + scale 0.98 over tt-in-dur, out over tt-out-dur; always set the description; open on focus-visible; skip the delay within 300 ms; HoverCard keeps open over its content with a 300 ms close delay.",
        before: tip_before,
        after: tip_after,
    },
    Case {
        title: "Switch knob jumps",
        severity: Severity::Blocking,
        call: Call::Fix,
        source: "base/switch.rs:90-92 (rune-only); React: transition-transform 150 ms ease-out",
        problem: "The knob teleports between the two ends: a state change with no motion, where the web client slides it.",
        fix: "Animate the knob's x over duration-quick (150 ms) on ease-out, no overshoot; snap under reduced motion.",
        before: knob_before,
        after: knob_after,
    },
    Case {
        title: "Accordion body has no motion",
        severity: Severity::Should,
        call: Call::Fix,
        source: "base/accordion.rs:77-86, :66-69 (rune-only); React accordion-down/up 250 ms",
        problem: "Content shows and hides at once and the chevron turns on the default spring, unlike React's 250 ms on ease-smooth-out.",
        fix: "Body presence 250 ms in / 150 ms out on ease-smooth-out, chevron 250 ms (acc-chevron); none under reduced motion.",
        before: acc_before,
        after: acc_after,
    },
    Case {
        title: "Motion values typed instead of read from tokens",
        severity: Severity::Should,
        call: Call::Fix,
        source: "base/spinner.rs:82, chat/subagents.rs:661, glow/mod.rs:74, composer/selector, chat/plan.rs:27, overlay/toast.rs:397; theme tt-in-ease, ease-bounce-strong",
        problem: "Durations, springs and curves are typed per call site, so changing a token changes nothing there; two theme curves are weaker or wilder than the rules.",
        fix: "Read numbers.duration_* and easings.* everywhere; tt-in-ease to the strong ease-out; ease-bounce-strong for celebrations only.",
        before: tokens_before,
        after: tokens_after,
    },
    Case {
        title: "Loops and stacks without a reduced-motion path",
        severity: Severity::Should,
        call: Call::Fix,
        source: "base/skeleton.rs:11, chat/latest.rs:67, overlay/toast.rs:397, :102, base/marquee_text.rs:28-31",
        problem: "The skeleton, the latest-pill ping and toasts run under reduced motion; the marquee never holds or pauses (WCAG 2.2.2); the toast stack jumps when it spreads.",
        fix: "Hold or fade under reduced motion; the marquee's hold-sweep-hold-return sequence with pause on hover, press and focus; animate the stack 250 ms.",
        before: reduced_before,
        after: reduced_after,
    },
    Case {
        title: "Press, swap and figure motion off the rules",
        severity: Severity::Nit,
        call: Call::Yours,
        source: "base/button.rs:347-349, icon_swap.rs:16, composer/controls.rs:291, overlay/mobile_sheet.rs:251",
        problem: "The press scale and icon swap run on default springs; a figure rolls although motion.md says figures don't animate; MobileSheet would follow React's 500 ms rather than motion.md's 300 ms.",
        fix: "150 ms ease-out press; split icon swap 200/120; drop the roll or record it; pick 300 ms for sheets and write it in motion.md.",
        before: press_before,
        after: press_after,
    },
];
