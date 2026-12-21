//! The card of a command the agent left running (Wonder "S15 Background Command Revealed",
//! `Background Tool Card`): a filled `card` surface at radius 12 with a 40-point header (the
//! spinner, "Running in background", the command, its elapsed time and the open chevron) and,
//! once open, the command's output under a hairline on the page's `background`. Every other tool
//! call stays the flat row `tool_call::card` draws. The reveal ring of the agents tray's row
//! lies over this card as it does over a row.

use rune::{El, col, icon, row, text};
use serde_json::Value;
use theme::Tokens;
use theme::icons as i;

use super::background::Command;
use super::tool_call::{Actions, Shown, readable_output};
use crate::type_::{mono, sans};

type Object = model::acp::types::Object;

/// The header's height (`h-10`).
pub const HEADER_H: f32 = 40.0;
/// The card's corner radius (`rounded-xl`).
pub const RADIUS: f32 = 12.0;
/// Inter's figures set to equal widths (`tabular-nums`), so a ticking time does not shift its row.
const TABULAR: &str = "'cv02' 1, 'cv11' 1, 'ss01' 1, 'ss03' 1, 'tnum' 1";
/// The output's tallest height before it scrolls, as every result block does.
const OUTPUT_MAX_H: f32 = 288.0;

/// What the command printed: the terminal's output and its exit code, else the call's result
/// text, else the text blocks of its content.
#[must_use]
pub fn output(tool: &Object) -> String {
    let terminal = tool.get("terminalOutput").and_then(Value::as_str).unwrap_or("");
    if !terminal.is_empty() {
        return match tool.get("terminalExitCode").and_then(Value::as_i64) {
            Some(code) => format!("{terminal}\nexit {code}"),
            None => terminal.to_owned(),
        };
    }
    let blocks: Vec<&str> = tool
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|it| it.pointer("/content/text").and_then(Value::as_str).or_else(|| it.get("text").and_then(Value::as_str)))
        .collect();
    if !blocks.is_empty() {
        return blocks.join("\n");
    }
    readable_output(tool.get("rawOutput"))
}

/// The output lines (`Output Line`): one 12-point mono line each on a 1.6 leading, in the
/// foreground, except a leading `$ command` line (the command echoed) in the muted ink.
fn lines(t: &Tokens, key: &str, printed: &str) -> El {
    let c = &t.colors;
    let font = mono(12.0, 400.0, 19.2);
    let mut out = col().key(format!("{key}-output")).w_full().min_w(0.0).gap(2.0).px(12.0).py(10.0);
    // The hairline above the output (`shadow-[0_-0.5px_0_var(--border)]`).
    out = out.fill(c.background).border_sides([0.5, 0.0, 0.0, 0.0], c.border);
    for (n, line) in printed.lines().enumerate() {
        let ink = if n == 0 && line.starts_with("$ ") { c.muted_foreground } else { c.foreground };
        out = out.child(text(if line.is_empty() { " " } else { line }.to_owned()).font(font).color(ink).wrap());
    }
    col().w_full().max_h(OUTPUT_MAX_H).scroll(rune::ScrollSpec { stick_bottom: false }).child(out)
}

/// The card for `tool` left running as `bg`, keyed `key`.
pub fn card<S: 'static>(t: &'static Tokens, key: &str, tool: &Object, bg: &Command, shown: &Shown<S>, actions: Actions<S>, ring: Option<El>) -> El {
    let c = &t.colors;
    let printed = output(tool);
    let has_detail = !printed.is_empty();
    let what = bg.command.clone().unwrap_or_else(|| super::tool_call::describe(tool).primary);
    let mut head = row()
        .key(format!("{key}-toggle"))
        .role("button")
        .label(format!("Running in background {what}"))
        .w_full()
        .h(HEADER_H)
        .px(12.0)
        .gap(8.0)
        .items_center()
        .child(crate::Spinner::new().size(14.0).decorative().build(c.primary, false).key(format!("{key}-spinner")))
        .child(text("Running in background").font(sans(13.0, 400.0, 19.5)).color(c.foreground).single_line())
        .child(row().key(format!("{key}-label")).grow(1.0).min_w(0.0).help(what.clone()).child(text(what).font(mono(12.0, 400.0, 16.0)).color(c.muted_foreground).single_line().truncate().min_w(0.0)));
    // A command with no start stamp has no elapsed time to show (the clock skips it too).
    if bg.started_ms > 0.0 {
        let elapsed = super::background::elapsed(bg.ended_ms.unwrap_or(shown.now) - bg.started_ms);
        head = head.child(text(elapsed).key(format!("{key}-elapsed")).font(sans(12.0, 400.0, 16.0).features(TABULAR)).color(c.muted_foreground).single_line());
    }
    if has_detail {
        let turned = if shown.open { std::f32::consts::PI } else { 0.0 };
        head = head
            .child(icon(&i::CHEVRON_DOWN, 14.0).color(c.muted_foreground).icon_rotation(turned).motion(rune::Spring::new(super::turn::FOLD_SECS, 0.0)).a11y_hidden())
            .focusable(true)
            // The header answers the pointer like a tray row: a wash under it, a deeper one pressed.
            .hover(c.foreground.alpha(super::agents_tray_parts::ROW_HOVER))
            .press(c.foreground.alpha(super::agents_tray_parts::ROW_PRESS))
            .on_press(move |s: &mut S, tx: &mut rune::Tx| {
                (actions.toggle)(s);
                super::turn::glide(tx, crate::base::shimmer_text::reduced_motion());
            });
    }
    let mut body = col().key(key.to_owned()).w_full().radius(RADIUS).fill(c.card).clip_rounded(RADIUS).child(head);
    if has_detail && shown.open {
        let section = lines(t, key, &printed);
        body = body.child(section.transition(super::turn::fold_body(crate::base::shimmer_text::reduced_motion())));
    }
    match ring {
        Some(ring) => body.child(ring),
        None => body,
    }
}

