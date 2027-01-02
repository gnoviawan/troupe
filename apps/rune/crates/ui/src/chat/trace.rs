//! The row of a session trace (`model::acp::tool_extras`). A notice is a quiet tinted box
//! with its severity's glyph. A compaction is a divider, as an agent switch is, that opens to
//! the summary it kept.

use model::acp::tool_extras::{Trace, TraceKind};
use rune::{Color, El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::Ctx;
use crate::ThinBar as _;
use crate::type_::{TEXT_TOUCH, TEXT_TOUCH_MEDIUM, TEXT_XS, TEXT_XS_MEDIUM};

fn look(t: &Tokens, trace: &Trace) -> (&'static rune::Icon, Color) {
    let c = &t.colors;
    match trace.kind {
        TraceKind::Info => (&i::INFO, c.muted_foreground),
        TraceKind::Warning => (&i::ALERT_TRIANGLE, c.warning),
        TraceKind::Error => (&i::ALERT_CIRCLE, c.destructive),
        TraceKind::Compaction if trace.failed => (&i::ALERT_CIRCLE, c.destructive),
        TraceKind::Compaction => (&i::CHEVRONS_DOWN_UP, c.muted_foreground),
        TraceKind::Handoff => (&i::REFRESH_CW, c.muted_foreground),
    }
}

pub(super) fn row_of<S: 'static>(ctx: &Ctx<S>, s: &S, key: &str, trace: &Trace) -> El {
    if matches!(trace.kind, TraceKind::Compaction | TraceKind::Handoff) { compaction(ctx, s, key, trace) } else { notice(ctx.t, ctx.phone, key, trace) }
}

fn notice(t: &Tokens, phone: bool, key: &str, trace: &Trace) -> El {
    let c = &t.colors;
    let (glyph, ink) = look(t, trace);
    let (body, strong) = if phone { (TEXT_TOUCH, TEXT_TOUCH_MEDIUM) } else { (TEXT_XS, TEXT_XS_MEDIUM) };
    let mut words = col().grow(1.0).min_w(0.0).gap(2.0).child(text(trace.title.clone()).font(strong).color(c.foreground).wrap().selectable(true));
    if !trace.detail.is_empty() {
        words = words.child(text(trace.detail.clone()).font(body).color(c.muted_foreground).wrap().selectable(true));
    }
    let role = if trace.kind == TraceKind::Error { "alert" } else { "status" };
    col().w_full().py(4.0).child(
        row()
            .key(format!("{key}-notice"))
            .role(role)
            .w_full()
            .gap(8.0)
            .px(12.0)
            .py(8.0)
            .radius(8.0)
            .border(1.0, ink.alpha(0.3))
            .fill(ink.alpha(0.06))
            .child(row().mt(if phone { 5.0 } else { 1.0 }).child(icon(glyph, 14.0).color(ink)).a11y_hidden())
            .child(words),
    )
}

fn compaction<S: 'static>(ctx: &Ctx<S>, s: &S, key: &str, trace: &Trace) -> El {
    let t = ctx.t;
    let c = &t.colors;
    let (glyph, ink) = look(t, trace);
    let small = if ctx.phone { TEXT_TOUCH } else { TEXT_XS };
    // The reader is shared by every chat.
    let open_key = format!("trace-open-{}-{key}", ctx.session);
    let folds = !trace.detail.is_empty();
    let open = folds && (ctx.lenses.reader)(s).is_tool_open(&open_key);
    let rule = || el().h(1.0).grow(1.0).fill(c.border).a11y_hidden();
    let mut chip = row()
        .gap(6.0)
        .items_center()
        .min_w(0.0)
        .radius(999.0)
        .border(1.0, c.border.alpha(0.6))
        .fill(c.muted.alpha(0.4))
        .px(10.0)
        .py(2.0)
        .child(icon(glyph, 12.0).color(ink).a11y_hidden())
        .child(text(trace.title.clone()).font(small).color(c.muted_foreground).single_line().truncate().min_w(0.0));
    let mut trigger = row().key(format!("{key}-toggle")).label(trace.title.clone()).w_full().min_h(32.0).gap(12.0).items_center();
    if folds {
        // A down chevron, not a rotated right one: a rotated icon stops the CPU canvas (pin).
        let chevron = if open { &i::CHEVRON_DOWN } else { &i::CHEVRON_RIGHT };
        chip = chip.child(icon(chevron, 12.0).color(c.muted_foreground).a11y_hidden());
        let reader = ctx.lenses.reader_mut;
        trigger = trigger.role("button").focusable(true).expanded(open).on_press(move |s: &mut S| reader(s).toggle_tool(&open_key));
    }
    let mut frame = col().w_full().py(4.0).child(trigger.child(rule()).child(chip).child(rule()));
    if open {
        frame = frame.child(
            col()
                .key(format!("{key}-summary"))
                .w_full()
                .mt(8.0)
                .max_h(240.0)
                .radius(6.0)
                .border(1.0, c.border.alpha(0.5))
                .fill(c.muted.alpha(0.4))
                .scroll(rune::ScrollSpec { stick_bottom: false })
                .child(col().w_full().px(12.0).py(8.0).child(text(trace.detail.clone()).font(small).color(c.muted_foreground).wrap().selectable(true).min_w(0.0)))
                .thin_bar(t),
        );
    }
    frame
}
