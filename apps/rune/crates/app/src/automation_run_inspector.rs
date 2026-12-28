//! The run inspector (`canvas/run/RunInspector.tsx`) and its approval card
//! (`AutomationApprovalCard.tsx`): the step's status in the header, the iteration picker for a
//! for_each or a step in its body, timing, the decide actions while the run is parked on the
//! step, the decision or the error, and the output, which folds away and copies.

use model::automations::format::{format_date_time, stop_reason_text, trigger_label};
use model::automations::inspect::{
    OUTPUT_PREVIEW_BYTES, approval_message, output_preview, parked_here, step_decision, step_facts,
};
use model::automations::run::{LoopRun, Overlay, StepView};
use model::automations::{NodeKind, Run, RunTrigger, Step, TRIGGER, kinds};
use rune::{El, Tx, col, icon, row, text};
use theme::Tokens;
use ui::ThinBar as _;
use ui::automations::{glyph, kind_icon, step_glyph, step_tone, tone};
use ui::type_::{MONO_XS, TEXT_SM, TEXT_SM_MEDIUM, TEXT_XS, TEXT_XS_MEDIUM};
use ui::{Button, ButtonSize, ButtonVariant, write_gate};

use crate::State;
use crate::automations_view::{now_ms, offset_min};

fn status_badge(t: &Tokens, status: StepView) -> El {
    row()
        .key("inspector-status")
        .gap(4.0)
        .items_center()
        .child(step_glyph(t, status, 14.0))
        .child(
            text(status.label())
                .font(TEXT_XS_MEDIUM)
                .color(tone(t, step_tone(status))),
        )
}

fn facts(t: &Tokens, rows: Vec<(String, String)>) -> El {
    let c = &t.colors;
    col()
        .w_full()
        .gap(6.0)
        .children(rows.into_iter().map(|(term, value)| {
            row()
                .w_full()
                .gap(16.0)
                .child(text(term).font(TEXT_XS).color(c.muted_foreground))
                .child(row().grow(1.0))
                .child(text(value).font(TEXT_XS).color(c.foreground))
        }))
}

/// One toggle per iteration, its status glyph beside its number.
fn iteration_picker(t: &Tokens, loop_id: &str, lp: &LoopRun, in_body: bool, phone: bool) -> El {
    let c = &t.colors;
    let Some(picked) = lp.picked else {
        return text("No iteration has run.")
            .font(TEXT_XS)
            .color(c.muted_foreground);
    };
    let toggles = lp.iterations.iter().enumerate().map(|(index, view)| {
        let on = index as u64 == picked;
        let loop_id = loop_id.to_owned();
        row()
            .key(format!("automation-iteration-{index}"))
            .role("button")
            .label(format!("Iteration {}, {}", index + 1, view.label()))
            .checked(on)
            .h(if phone { 44.0 } else { 24.0 })
            .px(8.0)
            .gap(4.0)
            .radius(6.0)
            .items_center()
            .fill(if on { c.keycap_fill } else { c.background })
            .hover(c.foreground.alpha(0.03))
            .press(c.foreground.alpha(0.06))
            .child(step_glyph(t, *view, 12.0))
            .child(text(format!("{}", index + 1)).font(TEXT_XS).color(if on {
                c.foreground
            } else {
                c.muted_foreground
            }))
            .on_press(move |s: &mut State| s.automation_pick(loop_id.clone(), index as u64))
    });
    let shown = lp
        .iterations
        .get(picked as usize)
        .map_or("", |view| view.label());
    col()
        .key("automation-iterations")
        .role("group")
        .label("Iteration")
        .w_full()
        .gap(6.0)
        .child(
            text("Iteration")
                .font(TEXT_XS_MEDIUM)
                .color(c.muted_foreground),
        )
        .child(
            row()
                .w_full()
                .gap(4.0)
                .flex_wrap()
                .padding(4.0)
                .radius(8.0)
                .border(1.0, c.border)
                .children(toggles),
        )
        .child(
            text(format!(
                "Iteration {} of {}: {shown}.{}",
                picked + 1,
                lp.iterations.len(),
                if in_body {
                    ""
                } else {
                    " The steps in the loop show this iteration."
                }
            ))
            .font(TEXT_XS)
            .color(c.muted_foreground),
        )
}

/// The decide card: the message, then Reject and Approve behind the read-only gate. Approve
/// waits for the message; a failed step read offers "Try again" instead.
fn approval_card(s: &State, t: &'static Tokens, run: &Run, steps: Option<&[Step]>) -> Option<El> {
    let c = &t.colors;
    let parked = run.parked.as_ref()?;
    let node = run.graph.node(&parked.node_id)?;
    let ui = &s.session.automations;
    let gated = !s.writes_admitted();
    let message = approval_message(run, steps);
    let failed = steps.is_none() && ui.steps.error.is_some();
    let pending = ui
        .deciding
        .as_ref()
        .filter(|(id, _)| *id == run.id)
        .map(|(_, approved)| *approved);
    let mut card = col()
        .key("automation-approval")
        .role("region")
        .label(node.label.clone())
        .w_full()
        .radius(12.0)
        .border(1.0, c.border)
        .fill(c.card)
        .child(
            row()
                .w_full()
                .px(16.0)
                .py(12.0)
                .gap(8.0)
                .flex_wrap()
                .items_center()
                .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
                .child(icon(glyph("Hand"), 16.0).color(c.warning))
                .child(
                    text(node.label.clone())
                        .font(TEXT_SM_MEDIUM)
                        .color(c.foreground)
                        .truncate()
                        .min_w(0.0),
                )
                .child(row().grow(1.0))
                .child(
                    text(format!(
                        "Expires {}",
                        format_date_time(parked.until, now_ms(), offset_min())
                    ))
                    .font(TEXT_XS)
                    .color(c.muted_foreground),
                ),
        );
    card = match (&message, failed) {
        (None, true) => card.child(
            row()
                .w_full()
                .px(16.0)
                .py(12.0)
                .gap(8.0)
                .flex_wrap()
                .items_center()
                .child(
                    text("The message did not load, so it cannot be approved yet.")
                        .font(TEXT_SM)
                        .color(c.muted_foreground),
                )
                .child(
                    Button::new("Try again")
                        .variant(ButtonVariant::Link)
                        .size(ButtonSize::Xs)
                        .build(t)
                        .key("automation-approval-retry")
                        .on_press(|s: &mut State| s.automation_retry_steps()),
                ),
        ),
        (None, false) => card.child(
            text("Loading the message…")
                .font(TEXT_SM)
                .color(c.muted_foreground)
                .px(16.0)
                .py(12.0),
        ),
        (Some(m), _) if m.is_empty() => card,
        (Some(m), _) => card.child(
            text(m.clone())
                .key("automation-approval-message")
                .font(TEXT_SM)
                .color(c.foreground)
                .wrap_anywhere()
                .px(16.0)
                .py(12.0),
        ),
    };
    let reject = Button::new(if pending == Some(false) {
        "Rejecting…"
    } else {
        "Reject"
    })
    .variant(ButtonVariant::Outline)
    .size(ButtonSize::Sm)
    .disabled(gated || pending.is_some())
    .build(t)
    .key("automation-approval-reject")
    .on_press(|s: &mut State| s.automation_decide(false));
    let approve = Button::new(if pending == Some(true) {
        "Approving…"
    } else {
        "Approve"
    })
    .size(ButtonSize::Sm)
    .disabled(gated || pending.is_some() || message.is_none())
    .build(t)
    .key("automation-approval-approve")
    .on_press(|s: &mut State| s.automation_decide(true));
    Some(
        card.child(
            col()
                .w_full()
                .px(16.0)
                .py(12.0)
                .gap(8.0)
                .border_sides([1.0, 0.0, 0.0, 0.0], c.border)
                .child(
                    text(
                        "Approve to let the run continue. Rejecting, or no decision before it \
                         expires, fails this step.",
                    )
                    .font(TEXT_XS)
                    .color(c.muted_foreground),
                )
                .child(
                    row()
                        .gap(8.0)
                        .child(write_gate(t, gated, reject))
                        .child(write_gate(t, gated, approve)),
                ),
        ),
    )
}

/// The output as text, JSON pretty-printed; folds away and copies. Only its first
/// [`OUTPUT_PREVIEW_BYTES`] are laid out, in a box that scrolls past 320 px (React's
/// `max-h-80 overflow-auto`); Copy builds the whole text when it is pressed.
fn output(t: &'static Tokens, step: &Step, open: bool, phone: bool) -> El {
    let c = &t.colors;
    let mut section = col()
        .key("automation-output")
        .role("region")
        .label("Output")
        .w_full()
        .gap(6.0)
        .child(
            row()
                .w_full()
                .items_center()
                .child(
                    row()
                        .key("automation-output-toggle")
                        .role("button")
                        .label("Output")
                        .expanded(open)
                        .min_h(if phone { 44.0 } else { 28.0 })
                        .gap(4.0)
                        .radius(6.0)
                        .items_center()
                        .press(c.foreground.alpha(0.06))
                        .child(
                            icon(
                                glyph(if open { "ChevronDown" } else { "ChevronRight" }),
                                12.0,
                            )
                            .color(c.muted_foreground),
                        )
                        .child(
                            text("Output")
                                .font(TEXT_XS_MEDIUM)
                                .color(c.muted_foreground),
                        )
                        .on_press(|s: &mut State| s.automation_toggle_output()),
                )
                .child(row().grow(1.0))
                .child(
                    Button::new("Copy")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Xs)
                        .icon(glyph("Copy"))
                        .build(t)
                        .key("automation-output-copy")
                        .on_press(|s: &mut State, tx: &mut Tx| s.automation_copy_output(tx)),
                ),
        );
    if open && let Some((preview, cut)) = output_preview(&step.output, OUTPUT_PREVIEW_BYTES) {
        let mut content = col().w_full().gap(6.0).padding(8.0).child(
            text(preview)
                .key("automation-output-text")
                .font(MONO_XS)
                .color(c.secondary_foreground)
                .wrap_anywhere()
                .w_full(),
        );
        if cut {
            content = content.child(
                text(format!(
                    "Showing the first {} KB. Copy takes the whole output.",
                    OUTPUT_PREVIEW_BYTES / 1024
                ))
                .key("automation-output-cut")
                .font(TEXT_XS)
                .color(c.muted_foreground),
            );
        }
        section = section.child(
            // React's `max-h-80 overflow-auto`: the box hugs short output and
            // scrolls past 320 pt. A grow-based scroll area would lay out 0 pt
            // tall here, inside the inspector's own scroll.
            col()
                .key("automation-output-scroll")
                .w_full()
                .max_h(320.0)
                .radius(8.0)
                .border(1.0, c.border)
                .fill(c.background)
                .child(content)
                .scroll(rune::ScrollSpec { stick_bottom: false }).thin_bar(t),
        );
    }
    section
}

/// Timing, an approval's decision, the error and the output of one step row.
fn step_body(s: &State, t: &'static Tokens, step: &Step, kind: NodeKind, phone: bool) -> Vec<El> {
    let c = &t.colors;
    let mut out = Vec::new();
    let rows = step_facts(step, kind, now_ms(), offset_min());
    if !rows.is_empty() {
        out.push(facts(t, rows));
    }
    let decision = step_decision(step, kind);
    if let Some((decision, at)) = decision {
        let (label, tn) = decision.presentation();
        out.push(
            row()
                .key("automation-decision")
                .gap(4.0)
                .child(text(label).font(TEXT_XS).color(tone(t, tn)))
                .child(
                    text(format!(
                        "· {}",
                        format_date_time(at, now_ms(), offset_min())
                    ))
                    .font(TEXT_XS)
                    .color(c.muted_foreground),
                ),
        );
    }
    if let Some(error) = step
        .error
        .as_ref()
        .filter(|e| !e.is_empty() && decision.is_none())
    {
        out.push(
            text(stop_reason_text(error).to_owned())
                .key("automation-step-error")
                .font(MONO_XS)
                .color(c.destructive)
                .wrap_anywhere()
                .w_full()
                .px(12.0)
                .py(8.0)
                .radius(8.0)
                .fill(c.destructive.alpha(0.1)),
        );
    }
    if !step.output.is_null() {
        let ui = &s.session.automations;
        let folded = ui.output_folded.is_some() && ui.output_folded == ui.inspected;
        out.push(output(t, step, !folded, phone));
    }
    out
}

/// The inspector for the inspected step of `run`, or none when nothing is inspected.
pub(crate) fn run_inspector(
    s: &State,
    t: &'static Tokens,
    run: &Run,
    overlay: &Overlay,
    steps: Option<&[Step]>,
    phone: bool,
) -> Option<El> {
    let c = &t.colors;
    let id = s.session.automations.inspected.as_deref()?;
    let (glyph_of, title, kind, status, body): (_, String, &str, StepView, Vec<El>) =
        if id == TRIGGER {
            let fired = overlay.fired.by;
            let status = overlay
                .cards
                .get(TRIGGER)
                .map_or(StepView::Succeeded, |r| r.status);
            let rows = vec![
                ("Trigger".to_owned(), trigger_label(run.trigger).to_owned()),
                (
                    "Due".to_owned(),
                    format_date_time(run.scheduled_for, now_ms(), offset_min()),
                ),
                (
                    "Started".to_owned(),
                    format_date_time(run.started_at, now_ms(), offset_min()),
                ),
            ];
            (
                glyph(if fired == RunTrigger::Manual {
                    "Zap"
                } else {
                    "Clock"
                }),
                trigger_label(fired).to_owned(),
                "Trigger",
                status,
                vec![facts(t, rows)],
            )
        } else {
            let node = run.graph.node(id)?;
            let node_kind = node.spec.kind();
            let status = overlay
                .cards
                .get(&node.id)
                .map_or(StepView::Pending, |r| r.status);
            let mut body = Vec::new();
            let loop_id = if node_kind == NodeKind::ForEach {
                Some(node.id.clone())
            } else {
                overlay.loop_of.get(&node.id).cloned()
            };
            if let Some(loop_id) = &loop_id
                && let Some(lp) = overlay.loops.get(loop_id)
            {
                body.push(iteration_picker(t, loop_id, lp, *loop_id != node.id, phone));
            }
            if parked_here(run, &node.id, overlay)
                && let Some(card) = approval_card(s, t, run, steps)
            {
                body.push(card);
            }
            match overlay.rows.get(&node.id) {
                Some(step) => body.extend(step_body(s, t, step, node_kind, phone)),
                None => body.push(
                    text("This step has not run yet.")
                        .font(TEXT_XS)
                        .color(c.muted_foreground),
                ),
            }
            (
                kind_icon(node_kind),
                node.label.clone(),
                kinds::label(node_kind),
                status,
                body,
            )
        };
    let head = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(icon(glyph_of, 16.0).color(c.muted_foreground))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(title)
                        .font(TEXT_SM_MEDIUM)
                        .color(c.foreground)
                        .truncate(),
                )
                .child(
                    text(kind.to_owned())
                        .font(TEXT_XS)
                        .color(c.muted_foreground),
                ),
        )
        .child(status_badge(t, status))
        .child(
            Button::icon_only(
                glyph("X"),
                "Close",
                if phone {
                    ButtonSize::Touch
                } else {
                    ButtonSize::IconSm
                },
            )
            .variant(ButtonVariant::Ghost)
            .build(t)
            .key("automation-run-inspector-close")
            .on_press(|s: &mut State| s.automation_inspect_step(None)),
        );
    let body = col().w_full().gap(12.0).children(body);
    Some(
        col()
            .key("automation-run-inspector")
            .role("region")
            .label("Inspector")
            .padding(12.0)
            .gap(12.0)
            .radius(12.0)
            .border(1.0, c.border)
            .fill(c.popover)
            .child(head)
            .child(
                ui::base::scroll_area::scroll_area(t, "automation-run-inspector-scroll", body)
                    .grow(1.0)
                    .min_h(0.0),
            ),
    )
}
