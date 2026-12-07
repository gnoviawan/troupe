//! The commands a chat's agent left running (`ChatStatusChips`' Background segment,
//! `BackgroundCommandRow`, `background-commands.ts`): a segment of the status rail at the
//! chat's top right with the terminal glyph, the count and a spinner while one runs; its panel
//! lists each command with its title, command line, state and elapsed time, and a row shows
//! its tool call card in the chat.

use rune::{El, Tx, col, el, icon, row, text};
use serde_json::Value;
use theme::Tokens;
use theme::icons as i;

use crate::overlay::{Placement, Popover};
use crate::type_::{mono, sans};

/// One command (`BackgroundCommand`).
#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    pub tool_call_id: String,
    pub title: String,
    pub command: Option<String>,
    pub running: bool,
    pub started_ms: f64,
    pub ended_ms: Option<f64>,
}

/// `sessionBackgroundCommands`: the held list, when it is the agent's the chat runs on now and
/// the chat is neither closed nor crashed (its process is gone, and the commands with it).
#[must_use]
pub fn commands(session: &model::acp::types::Session) -> Vec<Command> {
    use model::acp::types::SessionStatus;
    if matches!(session.status, SessionStatus::Closed | SessionStatus::Error) {
        return Vec::new();
    }
    let Some(held) = &session.background_commands else { return Vec::new() };
    if held.get("agentId").and_then(Value::as_str) != Some(session.agent_id.as_str()) {
        return Vec::new();
    }
    held.get("commands")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let s = |k: &str| c.get(k).and_then(Value::as_str).map(str::to_owned);
            let running = s("state").as_deref() == Some("running");
            Some(Command {
                tool_call_id: s("toolCallId")?,
                title: s("title").unwrap_or_default(),
                command: s("command").filter(|c| !c.is_empty()),
                running,
                started_ms: c.get("startedAtMs").and_then(Value::as_f64).unwrap_or(0.0),
                ended_ms: if running { None } else { c.get("endedAtMs").and_then(Value::as_f64) },
            })
        })
        .collect()
}

/// The whole seconds `elapsed` reads at `ms`: negative and non-finite read as zero.
fn elapsed_seconds(ms: f64) -> u64 {
    if ms.is_finite() && ms > 0.0 { (ms / 1000.0).floor() as u64 } else { 0 }
}

/// What `elapsed(ms)` shows, as the seconds its label stands for (whole seconds under an hour,
/// whole minutes after, as `1h 05m` drops the seconds), and the milliseconds until that label
/// next changes. Two values are equal exactly when their labels are.
#[must_use]
pub fn elapsed_step(ms: f64) -> (u64, f64) {
    let total = elapsed_seconds(ms);
    let ms = if ms.is_finite() { ms.max(0.0) } else { 0.0 };
    if total >= 3600 {
        (total - total % 60, 60_000.0 - ms % 60_000.0)
    } else {
        (total, 1000.0 - ms % 1000.0)
    }
}

/// `formatSubagentElapsed`: `42s`, `3m 07s`, `1h 05m`.
#[must_use]
pub fn elapsed(ms: f64) -> String {
    let total = elapsed_seconds(ms);
    let (hours, minutes, seconds) = (total / 3600, (total % 3600) / 60, total % 60);
    if hours > 0 {
        format!("{hours}h {minutes:02}m")
    } else if minutes > 0 {
        format!("{minutes}m {seconds:02}s")
    } else {
        format!("{seconds}s")
    }
}

/// `useBackgroundCommands`' summary: "1 running, 2 ended".
#[must_use]
pub fn summary(commands: &[Command]) -> String {
    let running = commands.iter().filter(|c| c.running).count();
    let ended = commands.len() - running;
    let mut parts = Vec::new();
    if running > 0 {
        parts.push(format!("{running} running"));
    }
    if ended > 0 {
        parts.push(format!("{ended} ended"));
    }
    parts.join(", ")
}

/// What the segment draws.
pub struct Spec<'a> {
    pub key: String,
    pub commands: &'a [Command],
    pub open: bool,
    pub now_ms: f64,
    pub phone: bool,
}

/// The status rail with its Background segment and panel. `on_open` opens or closes the panel;
/// `on_row` gets a row's tool call id (the host closes the panel and scrolls to its card).
pub fn rail<S: 'static>(
    t: &'static Tokens,
    spec: Spec<'_>,
    on_open: impl Fn(&mut S, bool) + Clone + 'static,
    on_row: impl Fn(&mut S, &mut Tx, String) + Clone + 'static,
) -> El {
    let mut layer = Vec::new();
    let (key, phone) = (spec.key.clone(), spec.phone);
    let chip = segment(t, spec, on_open, on_row, &mut layer);
    frame(t, &key, phone, vec![chip], layer)
}

/// The status rail (`StatusRail`): its segments top to bottom in one rounded column, with the
/// popovers' layer elements after them.
pub fn frame(t: &'static Tokens, key: &str, phone: bool, segments: Vec<El>, layer: Vec<El>) -> El {
    col()
        .key(key.to_owned())
        .role("group")
        .label("Session status")
        .w(if phone { 72.0 } else { 60.0 })
        .padding(2.0)
        .gap(2.0)
        .radius(16.0)
        .fill(t.colors.rail_fill)
        .children(segments)
        .children(layer)
}

/// The Background segment and its popover; the popover's layer elements go into `layer`.
pub fn segment<S: 'static>(
    t: &'static Tokens,
    spec: Spec<'_>,
    on_open: impl Fn(&mut S, bool) + Clone + 'static,
    on_row: impl Fn(&mut S, &mut Tx, String) + Clone + 'static,
    layer: &mut Vec<El>,
) -> El {
    let c = &t.colors;
    let running = spec.commands.iter().filter(|c| c.running).count();
    let summary = summary(spec.commands);
    let (font, line) = if spec.phone { (15.0, 20.0) } else { (12.0, 16.0) };
    let toggle = on_open.clone();
    let open = spec.open;
    let mut segment = row()
        .key(format!("{}-segment", spec.key))
        .role("button")
        .label(format!("Background commands: {summary}"))
        .w_full()
        .h(if spec.phone { 44.0 } else { 28.0 })
        .gap(4.0)
        .px(4.0)
        .center()
        .radius(14.0)
        .hover(c.rail_segment_hover)
        .focusable(true)
        .child(icon(&i::TERMINAL_SQUARE, 14.0).color(if open { c.foreground } else { c.muted_foreground }))
        .child(text(format!("{}", spec.commands.len())).font(sans(12.0, 500.0, 16.0)).color(c.foreground))
        .on_press(move |s: &mut S| toggle(s, !open));
    if running > 0 {
        segment = segment.child(icon(&i::LOADER_CIRCLE, 10.0).color(c.muted_foreground).a11y_hidden());
    }
    if open {
        segment = segment.fill(c.rail_segment_active);
    }
    let mut list = col().key(format!("{}-list", spec.key)).w_full().max_h(320.0).scroll(rune::ScrollSpec { stick_bottom: false });
    for command in spec.commands {
        list = list.child(command_row(t, &spec, command, on_row.clone()));
    }
    let mut panel = col()
        .w_full()
        .child(text("Background").font(sans(if spec.phone { 15.0 } else { 14.0 }, 600.0, 20.0)).color(c.foreground).px(10.0).pt(6.0))
        .child(text(summary.clone()).font(sans(font, 400.0, line)).color(c.muted_foreground).px(10.0).pb(4.0))
        .child(list);
    if running > 0 {
        panel = panel.child(
            text("The agent gets each result when the command ends.")
                .font(sans(font, 400.0, line))
                .color(c.muted_foreground)
                .wrap()
                .px(10.0)
                .pt(4.0)
                .pb(4.0),
        );
    }
    let close = on_open.clone();
    Popover::new(format!("{}-popover", spec.key), segment)
        .label("Background")
        .child(panel)
        .open(spec.open)
        .placement(if spec.phone { Placement::BottomEnd } else { Placement::LeftStart })
        .width(if spec.phone { 340.0 } else { 360.0 })
        .padding(8.0)
        .on_close(move |s: &mut S| close(s, false))
        .build(t, layer)
}

/// `BackgroundCommandRow`: terminal glyph with its status dot, title and command line, state
/// and elapsed time, and the chevron.
fn command_row<S: 'static>(t: &'static Tokens, spec: &Spec<'_>, command: &Command, on_row: impl Fn(&mut S, &mut Tx, String) + 'static) -> El {
    let c = &t.colors;
    let (font, line) = if spec.phone { (15.0, 20.0) } else { (12.0, 16.0) };
    let title = if !command.title.is_empty() {
        command.title.clone()
    } else {
        command.command.clone().unwrap_or_else(|| "Command".to_owned())
    };
    let mark = if command.running {
        row().size(10.0, 10.0).center().radius(5.0).fill(c.card).child(icon(&i::LOADER_CIRCLE, 10.0).color(c.muted_foreground))
    } else {
        el().size(10.0, 10.0).radius(5.0).fill(c.muted_foreground).border(2.0, c.card)
    };
    let avatar = row()
        .size(32.0, 32.0)
        .center()
        .radius(16.0)
        .border(1.0, c.border)
        .fill(c.muted)
        .child(icon(&i::TERMINAL_SQUARE, 16.0).color(c.muted_foreground))
        .child(mark.pin(None, Some(-2.0), Some(-2.0), None))
        .a11y_hidden();
    let mut words = col().grow(1.0).min_w(0.0).child(
        text(title.clone()).font(sans(if spec.phone { 15.0 } else { 14.0 }, 500.0, 20.0)).color(c.foreground).single_line().truncate(),
    );
    if let Some(line_text) = &command.command {
        words = words.child(text(line_text.clone()).font(mono(12.0, 400.0, 16.0)).color(c.muted_foreground).single_line().truncate());
    }
    let end = command.ended_ms.unwrap_or(spec.now_ms);
    let state = row()
        .gap(4.0)
        .items_center()
        .child(icon(if command.running { &i::LOADER_CIRCLE } else { &i::CHECK }, 14.0).color(c.muted_foreground))
        .child(text(if command.running { "Running" } else { "Ended" }).font(sans(font, 400.0, line)).color(c.muted_foreground));
    let id = command.tool_call_id.clone();
    row()
        .key(format!("{}-row-{}", spec.key, command.tool_call_id))
        .role("button")
        .label(title)
        .w_full()
        .min_h(44.0)
        .gap(12.0)
        .px(10.0)
        .py(8.0)
        .items_center()
        .radius(8.0)
        .hover(c.foreground.alpha(0.06))
        .focusable(true)
        .child(avatar)
        .child(words)
        .child(state)
        .child(text(elapsed(end - command.started_ms)).font(sans(font, 400.0, line)).color(c.muted_foreground).min_w(32.0))
        .child(icon(&i::CHEVRON_RIGHT, 14.0).color(c.muted_foreground))
        .on_press_tx(move |s: &mut S, tx: &mut Tx| on_row(s, tx, id.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elapsed_reads_like_react() {
        assert_eq!(elapsed(4_200.0), "4s");
        assert_eq!(elapsed(187_000.0), "3m 07s");
        assert_eq!(elapsed(3_900_000.0), "1h 05m");
        assert_eq!(elapsed(-1.0), "0s");
    }

    #[test]
    fn the_summary_counts_running_and_ended() {
        let cmd = |running| Command { tool_call_id: "t".into(), title: String::new(), command: None, running, started_ms: 0.0, ended_ms: None };
        assert_eq!(summary(&[cmd(true), cmd(false), cmd(false)]), "1 running, 2 ended");
        assert_eq!(summary(&[cmd(false)]), "1 ended");
    }
}
