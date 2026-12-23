//! The agents tray on the phone (`AgentsSheet.tsx`; Wonder "P5 Phone Agents Sheet", "P6 Phone
//! Stop Confirm"): the strip opens the existing bottom sheet (`MobileSheet`), titled with the
//! count words, and the tray's sections show as grouped cards. Rows are 36-point avatars, 15-point
//! titles and a 13-point detail line that leads with the elapsed time. Stop is a 36-point square
//! beside a running row that asks first ("Stop agent?").

use std::rc::Rc;

use rune::{El, Tx, col, row, text};
use theme::Tokens;

use super::agents_tray::{StopAsk, Tray, TrayRow};
use super::agents_tray_parts::{Ground, Mark, avatar, glyph, mark_kind, status_mark, stop_button, PHONE_STOP, ROW_HOVER, ROW_PRESS};
use super::background::{self, Command};
use super::subagents::{Status, can_stop, child_calls, detail, duration_ms, subagent_id, title, tool_id, usage_parts, waiting as is_waiting, workspace_chip};
use super::Lenses;
use crate::overlay::dialog::{ConfirmDialog, ConfirmVariant};
use crate::type_::{MONO_XS, sans};

/// The sheet's overlay key.
pub const KEY: &str = "agents-sheet";

/// What the sheet draws.
pub struct Spec<'a> {
    pub session: &'a str,
    pub tray: &'a Tray<'a>,
    /// The wall clock, in epoch milliseconds.
    pub now_ms: f64,
    pub still: bool,
}

/// Asks before a stop (`Some`), or stops asking.
pub type OnAsk<S> = Rc<dyn Fn(&mut S, Option<StopAsk>)>;

/// What the sheet's controls do.
pub struct Actions<S> {
    /// Runs before a row opens its surface (the sheet closes).
    pub row: super::agents_tray_view::OnCollapse<S>,
    /// A background row: the sheet closes and the command's tool call card shows.
    pub command: super::agents_tray_view::OnCommand<S>,
    pub ask: OnAsk<S>,
}

const ROW_PAD: [f32; 2] = [10.0, 12.0];

fn detail_text(t: &Tokens, key: String, word: Option<(&'static str, rune::Color)>, body: String) -> El {
    let c = &t.colors;
    let mut line = row().key(key).w_full().min_w(0.0).gap(4.0).items_center();
    if let Some((word, ink)) = word {
        line = line.child(text(word).font(sans(13.0, 500.0, 19.5)).color(ink).single_line());
    }
    if !body.is_empty() {
        line = line.child(text(body).font(sans(13.0, 400.0, 19.5)).color(c.muted_foreground).single_line().truncate().min_w(0.0));
    }
    line
}

/// One row of a card: the open button over its words, then whatever sits beside it (Stop).
fn card_row(t: &Tokens, key: String, label: String, last: bool, open: El, side: Option<El>) -> El {
    let c = &t.colors;
    let mut out = row().key(format!("{key}-item")).w_full().min_w(0.0).gap(12.0).items_center().py(ROW_PAD[0]).pl(ROW_PAD[1]).pr(8.0);
    if !last {
        out = out.border_sides([0.0, 0.0, 0.5, 0.0], c.border);
    }
    out.child(open.key(key).role("button").label(label)).children(side)
}

fn subagent_row<S: 'static>(t: &'static Tokens, state: &S, spec: &Spec<'_>, r: &TrayRow<'_>, last: bool, lenses: Lenses<S>, actions: &Actions<S>) -> El {
    let tool = r.tool;
    let c = &t.colors;
    let id = tool_id(tool);
    let name = title(tool);
    let waiting = is_waiting(tool, r.status);
    let sid = subagent_id(tool).filter(|s| !s.is_empty());
    let stopping = r.status == Status::Running && sid.as_deref().is_some_and(|s| (lenses.reader)(state).is_stopping(s));
    let tools = (lenses.acp)(state).tool_calls.get(spec.session).map(Vec::as_slice).unwrap_or_default();
    let children = child_calls(tools, &id);
    // A running row says how long and how much (the progress line is the desktop tray's); a
    // settled one leads with its elapsed time, then its result.
    let rest: Vec<String> = if r.status == Status::Running {
        usage_parts(tool, &children).into_iter().chain(workspace_chip(tool).filter(|c| !c.is_empty())).collect()
    } else {
        detail(tool, r.status, &children, false).map(|(line, _)| line).into_iter().collect()
    };
    let line = if waiting {
        detail_text(t, format!("agents-sheet-{id}-detail"), Some(("Needs input", c.warning)), String::new())
    } else {
        let elapsed = duration_ms(tool, r.status, spec.now_ms).map(background::elapsed);
        let body = elapsed.into_iter().chain(rest).collect::<Vec<_>>().join(" · ");
        let word = (r.status == Status::Failed).then_some((Status::Failed.word(), c.destructive));
        detail_text(t, format!("agents-sheet-{id}-detail"), word, body)
    };
    let mark = status_mark(t, &format!("agents-sheet-{id}-mark"), mark_kind(r.status, waiting), Ground::Muted, spec.still);
    let well = avatar(t, true, glyph(t, state, spec.session, tool, lenses, 18.0), Some(mark));
    let words = super::agents_tray_parts::words().child(text(name.clone()).font(sans(15.0, 500.0, 22.5)).color(c.foreground).single_line().truncate().min_w(0.0)).child(line);
    let open = row().grow(1.0).min_w(0.0).gap(12.0).items_center().press(t.colors.foreground.alpha(ROW_HOVER + ROW_PRESS)).child(well).child(words);
    let (session, open_id, before) = (spec.session.to_owned(), id.clone(), actions.row.clone());
    let siblings: Vec<String> = spec.tray.rows.iter().map(|r| tool_id(r.tool)).collect();
    let open = open.on_press(move |s: &mut S, tx: &mut Tx| {
        before(s, tx);
        (lenses.reader_mut)(s).open_subagent(&session, &open_id, &siblings);
    });
    let stop = can_stop(tool, r.status).then_some(sid).flatten().map(|sid| {
        let session = spec.session.to_owned();
        let ask = actions.ask.clone();
        let button = stop_button(t, format!("agents-sheet-stop-{id}"), format!("Stop {name}"), stopping, PHONE_STOP, spec.still);
        if stopping { button } else { button.on_press(move |s: &mut S| ask(s, Some(StopAsk { session: session.clone(), subagent_id: sid.clone() }))) }
    });
    // The mark is decoration, so the label says the state.
    let state_word = if waiting { "Needs input" } else { r.status.word() };
    card_row(t, format!("agents-sheet-row-{id}"), format!("{name}, {state_word}"), last, open, stop)
}

fn command_row<S: 'static>(t: &'static Tokens, spec: &Spec<'_>, command: &Command, last: bool, actions: &Actions<S>) -> El {
    let c = &t.colors;
    let id = command.tool_call_id.clone();
    let name = if !command.title.is_empty() { command.title.clone() } else { command.command.clone().unwrap_or_else(|| "Command".to_owned()) };
    let ink = if command.running { c.muted_foreground } else { c.disabled_foreground };
    let mark = command.running.then(|| status_mark(t, &format!("agents-sheet-{id}-mark"), Mark::Running, Ground::Muted, spec.still));
    let well = avatar(t, true, rune::icon(&theme::icons::TERMINAL_SQUARE, 18.0).color(ink), mark);
    let title_ink = if command.running { c.foreground } else { c.muted_foreground };
    let end = command.ended_ms.unwrap_or(spec.now_ms);
    let elapsed = Some(background::elapsed(end - command.started_ms));
    let line: Vec<String> = command.command.iter().map(|line| format!("{line} ·")).chain(elapsed).collect();
    let words = super::agents_tray_parts::words()
        .child(text(name.clone()).font(sans(15.0, 500.0, 22.5)).color(title_ink).single_line().truncate().min_w(0.0))
        .child(text(line.join(" ")).font(MONO_XS).color(c.muted_foreground).single_line().truncate().min_w(0.0));
    let open = row().grow(1.0).min_w(0.0).gap(12.0).items_center().press(t.colors.foreground.alpha(ROW_HOVER + ROW_PRESS)).child(well).child(words);
    let (press, tool) = (actions.command.clone(), id.clone());
    let open = open.on_press(move |s: &mut S, tx: &mut Tx| press(s, tx, tool.clone()));
    card_row(t, format!("agents-sheet-command-{id}"), name, last, open, None)
}

/// A card of rows (`GROUP_CLASS`): `muted`, a 12 radius, ringed by the popover edge, a hairline
/// between rows.
fn group(t: &Tokens, rows: Vec<El>) -> El {
    let c = &t.colors;
    col().w_full().radius(12.0).fill(c.muted).clip_rounded(12.0).box_shadow(super::agents_tray_parts::ring(0.5, c.popover_edge)).children(rows)
}

fn label(t: &Tokens, words: &str) -> El {
    text(words.to_owned()).font(sans(13.0, 500.0, 19.5)).color(t.colors.muted_foreground).px(4.0)
}

/// The sheet's title: the count words (`MobileSheetContent title={tray.summary}`).
#[must_use]
pub fn title_of(tray: &Tray<'_>) -> String {
    tray.summary()
}

/// The sheet's body: Subagents, then Background with its note. The labels name the sections
/// only when both are there.
pub fn body<S: 'static>(t: &'static Tokens, state: &S, spec: &Spec<'_>, lenses: Lenses<S>, actions: &Actions<S>) -> El {
    let tray = spec.tray;
    let both = !tray.rows.is_empty() && !tray.commands.is_empty();
    let mut out = col().key(format!("{KEY}-body")).w_full().gap(12.0);
    if !tray.rows.is_empty() {
        let count = tray.rows.len();
        let rows = tray.rows.iter().enumerate().map(|(n, r)| subagent_row(t, state, spec, r, n + 1 == count, lenses, actions)).collect();
        let mut section = col().w_full().gap(6.0);
        if both {
            section = section.child(label(t, "Subagents"));
        }
        out = out.child(section.child(group(t, rows)));
    }
    if !tray.commands.is_empty() {
        let count = tray.commands.len();
        let rows = tray.commands.iter().enumerate().map(|(n, c)| command_row(t, spec, c, n + 1 == count, actions)).collect();
        let mut section = col().w_full().gap(6.0);
        if both {
            section = section.child(label(t, "Background"));
        }
        section = section.child(group(t, rows));
        if tray.commands_running() > 0 {
            section = section.child(text("The agent gets each result when the command ends.").font(sans(13.0, 400.0, 19.5)).color(t.colors.muted_foreground).px(4.0).wrap());
        }
        out = out.child(section);
    }
    out
}

/// The phone Stop's confirm (`SubagentRowStop`'s `AlertDialog`, "P6 Phone Stop Confirm"): "Stop
/// agent?" over "Its work so far is kept.", while the asked subagent can still be stopped.
pub fn confirm<S: 'static>(t: &'static Tokens, tray: &Tray<'_>, asking: Option<&StopAsk>, session: &str, lenses: Lenses<S>, ask: &OnAsk<S>, layer: &mut Vec<El>) {
    let Some(asking) = asking.filter(|a| a.session == session && tray.stoppable(&a.subagent_id)) else { return };
    let (cancel, confirm) = (ask.clone(), ask.clone());
    let target = asking.clone();
    ConfirmDialog::new(format!("{KEY}-stop-confirm"), "Stop agent?", "Its work so far is kept.")
        .variant(ConfirmVariant::Danger)
        .phone(true)
        .confirm_label("Stop")
        .open(true)
        .on_cancel(move |s: &mut S| cancel(s, None))
        .on_confirm(move |s: &mut S| {
            confirm(s, None);
            (lenses.stop_subagent)(s, target.session.clone(), target.subagent_id.clone());
        })
        .build(t, layer);
}
