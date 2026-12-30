//! `SubagentPanel` (`SubagentPanel.tsx`): the detail view a subagent row opens. Back, its place
//! among the chat's subagents and Close; the avatar, title, meta line and status with Stop; then
//! its work read like a chat: the workspace, the task as the opening turn, the messages it wrote
//! (and the parent's follow-ups) with its tool calls between them, and the result when it adds
//! something. Escape closes it; Up and Down step to the previous and next subagent.

use model::acp::types::Object;
use rune::{El, col, el, icon, row, text};
use serde_json::Value;
use theme::Tokens;
use theme::icons as i;

use crate::ThinBar as _;
use super::subagents::{
    ParentTurn, Status, avatar_frame, background, can_stop, child_calls, duration_ms, elapsed_text, last_message, now_ms, parent_of, record, record_num,
    record_str, result_text, status, status_label, subagent_id, title, tool_id, type_chip, waiting,
};
use super::{Ctx, Lenses};
use crate::markdown::{self, Hooks};
use crate::type_::{MONO_XS, TEXT_SM, TEXT_SM_SEMIBOLD, TEXT_TOUCH, TEXT_XS, TEXT_XS_MEDIUM, sans};
use crate::{Button, ButtonSize, ButtonVariant, IconActionButton};

/// What the open panel shows: the dispatch, its place among its siblings, and whether a stop
/// is on its way.
pub struct PanelSpec<'a> {
    pub session: &'a str,
    pub tool: &'a Object,
    pub index: usize,
    pub total: usize,
    /// The dispatches before and after this one, which the arrows and Up/Down open.
    pub prev: Option<String>,
    pub next: Option<String>,
    /// Where the dispatch's turn stands.
    pub parent: ParentTurn,
    /// `isSessionAgentLive` for the chat.
    pub agent_live: bool,
    pub stopping: bool,
    pub agent_name: &'a str,
    /// The subagent agent's glyph, resolved by the host.
    pub glyph: El,
    /// The phone sheet: Previous and Next show as buttons (`mobileSheetDrag`).
    pub phone: bool,
}

/// Prompts longer than this many lines (or characters) clamp to three lines until expanded.
const PROMPT_LINES: usize = 3;
const PROMPT_CHARS: usize = 240;

/// `formatTokens`: `950 tok`, `12.5k tok`, `1.2M tok`.
pub fn format_tokens(tokens: f64) -> String {
    let n = tokens.round().max(0.0);
    let compact = |value: f64, unit: &str| format!("{}{unit} tok", format!("{value:.1}").trim_end_matches(".0"));
    if n < 1000.0 {
        format!("{n} tok")
    } else if n < 1_000_000.0 {
        compact(n / 1000.0, "k")
    } else {
        compact(n / 1_000_000.0, "M")
    }
}

/// The header's meta line: the child agent (else the role or purpose), the model, the tool count
/// (`subagentToolCount`) and the tokens used.
pub fn meta(tool: &Object, children: usize) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    parts.extend(record_str(tool, &["agent", "name"]).or_else(|| type_chip(tool)).map(str::to_owned));
    parts.extend(record_str(tool, &["model"]).map(str::to_owned));
    let count = children.max(record_num(tool, "/usage/toolUses").map_or(0, |n| n.max(0.0) as usize));
    if count > 0 {
        parts.push(format!("{count} {}", if count == 1 { "tool" } else { "tools" }));
    }
    parts.extend(record_num(tool, "/usage/totalTokens").map(format_tokens));
    parts.retain(|p| !p.is_empty());
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// `diffStatParts`: "3 files changed, +42 -7" as its files, additions and removals.
pub fn diff_stat_parts(stat: &str) -> Option<(&str, &str, Option<&str>)> {
    let (files, rest) = stat.rsplit_once(',')?;
    let rest = rest.trim().strip_prefix('+')?;
    let (added, removed) = match rest.split_once(char::is_whitespace) {
        Some((added, removed)) => (added, Some(removed.trim().strip_prefix('-')?)),
        None => (rest, None),
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    (digits(added) && removed.is_none_or(digits)).then_some((files, added, removed))
}

/// `endsTheSteps`: the result is the end of what the subagent wrote, so the steps show it.
fn ends_the_steps(tool: &Object, result: &str) -> bool {
    let answer = result.trim();
    let written: String = messages(tool).iter().filter(|m| m.sender.is_none()).map(|m| m.text).collect();
    !answer.is_empty() && written.trim().ends_with(answer)
}

/// One of `subagentMessages`: the subagent's text, or a follow-up its parent sent.
struct Message<'a> {
    seq: f64,
    text: &'a str,
    sender: Option<&'a str>,
}

fn messages(tool: &Object) -> Vec<Message<'_>> {
    let Some(items) = tool.get("subagentMessages").and_then(Value::as_array) else { return Vec::new() };
    items
        .iter()
        .filter_map(|m| {
            Some(Message {
                seq: m.get("seq").and_then(Value::as_f64).unwrap_or(f64::MAX),
                text: m.get("text").and_then(Value::as_str)?,
                sender: m.get("sender").and_then(Value::as_str).filter(|s| !s.is_empty()),
            })
        })
        .collect()
}

fn small(t: &Tokens, words: impl Into<String>) -> El {
    text(words.into()).font(TEXT_XS).color(t.colors.muted_foreground).wrap()
}

/// S13's `Steps Unavailable Note`: a missing-data line as a bordered card with an info glyph.
fn note(t: &Tokens, words: impl Into<String>) -> El {
    let c = &t.colors;
    row()
        .w_full()
        .min_w(0.0)
        .gap(10.0)
        .px(14.0)
        .py(12.0)
        .items_center()
        .radius(12.0)
        .box_shadow(super::agents_tray_parts::ring(0.5, c.border))
        .child(icon(&i::INFO, 16.0).color(c.muted_foreground).a11y_hidden())
        .child(text(words.into()).font(TEXT_SM).color(c.muted_foreground).wrap().grow(1.0).min_w(0.0))
}

/// The task a subagent never shared: the same note as a missing step list.
pub(super) fn missing_task(t: &Tokens, agent_name: &str) -> El {
    note(t, format!("{agent_name} did not share the task it gave this subagent."))
}

/// S12's `Result Card`: the result's prose on `card` in a hairline ring.
fn result_card(t: &Tokens, body: El) -> El {
    let c = &t.colors;
    crate::paint::pad(col(), [14.0, 16.0, 14.0, 16.0]).w_full().min_w(0.0).gap(8.0).radius(12.0).fill(c.card).box_shadow(super::agents_tray_parts::ring(0.5, c.border)).child(body)
}

/// S14's `Error Card`: the failure on `destructive-soft` (`destructive` at 12 %) with a cross.
fn error_card(t: &Tokens, words: &str) -> El {
    let c = &t.colors;
    crate::paint::pad(row(), [14.0, 16.0, 14.0, 16.0])
        .w_full()
        .min_w(0.0)
        .gap(10.0)
        .items_start()
        .radius(12.0)
        .fill(c.destructive.alpha(0.12))
        .child(icon(&i::X, 16.0).color(c.destructive).mt(4.0).a11y_hidden())
        .child(text(words.to_owned()).font(TEXT_TOUCH).color(c.foreground).wrap().grow(1.0).min_w(0.0))
}

pub(super) fn section(t: &Tokens, title: &str, body: Vec<El>) -> El {
    col().w_full().min_w(0.0).gap(8.0).child(text(title).font(TEXT_XS_MEDIUM).color(t.colors.muted_foreground)).children(body)
}

/// Whether message `n` of `count` is still being written: the run is live and it is the last
/// agent message and the last message of all (`subagentChatMessages`). A parent follow-up
/// after it means it finished.
pub(super) fn streams(running: bool, n: usize, last_agent: Option<usize>, count: usize) -> bool {
    running && last_agent == Some(n) && n + 1 == count
}

/// The bubble's side padding: its text wraps this much narrower than the prompt column (S11's
/// `Task Prompt`: `px-3.5`, `max-w-[560px]`).
const PROMPT_PAD_X: f32 = 28.0;
pub(super) const PROMPT_MAX_W: f32 = 560.0;
/// `Task Prompt Text`: 15 on a 1.6 line.
const PROMPT_TEXT: rune::TextStyle = TEXT_TOUCH;

/// Whether `prompt` takes more than three lines (`line-clamp-3` overflows). Once the panel has
/// laid out, its wrapped lines are counted at the bubble's width; before, a long or
/// many-line source stands in.
fn prompt_overflows(prompt: &str, width: Option<f32>) -> bool {
    match width.map(|w| w.min(PROMPT_MAX_W) - PROMPT_PAD_X).filter(|w| *w > 0.0) {
        Some(w) => {
            let style = PROMPT_TEXT;
            let (_, line) = rune::text::measure("X", &[], style, None);
            let (_, tall) = rune::text::measure(prompt, &[], style, Some(w));
            line > 0.0 && tall > line * PROMPT_LINES as f32 + 0.5
        }
        None => prompt.lines().count() > PROMPT_LINES || prompt.chars().count() > PROMPT_CHARS,
    }
}

/// `PromptTurn` (S11's `Task Prompt`): a prompt sent to the subagent in a `muted` bubble on the
/// right, clamped to three lines until expanded, with who sent it over a follow-up. Show full
/// prompt sits inside the bubble.
#[allow(clippy::too_many_arguments)]
pub(super) fn prompt_turn<S: 'static>(t: &'static Tokens, session: &str, key: String, prompt: &str, sender: Option<&str>, open: bool, width: Option<f32>, lenses: Lenses<S>) -> El {
    let c = &t.colors;
    let long = prompt_overflows(prompt, width);
    let mut body = text(prompt.to_owned()).font(PROMPT_TEXT).color(c.foreground).wrap();
    if long && !open {
        body = body.max_lines(PROMPT_LINES);
    }
    // A browser sizes a box of wrapped text to its whole line: the bubble is as wide as it may
    // be once the prompt wraps, and as wide as its words before.
    let wraps = rune::text::measure(prompt, &[], PROMPT_TEXT, None).0 > PROMPT_MAX_W - PROMPT_PAD_X;
    let mut bubble = crate::paint::pad(col(), [10.0, 14.0, 10.0, 14.0]).max_w(PROMPT_MAX_W).radius(16.0).fill(c.muted).min_w(0.0).gap(6.0).child(body);
    if wraps {
        bubble = bubble.w_full();
    }
    if long {
        let (session, toggled) = (session.to_owned(), key.clone());
        let label = if open { "Show less" } else { "Show full prompt" };
        bubble = bubble.child(
            row()
                .key(format!("{key}-more"))
                .role("button")
                .label(label)
                .self_start()
                .focusable(true)
                .child(text(label).font(sans(13.0, 500.0, 19.5)).color(c.muted_foreground).group_color(c.foreground).single_line())
                .on_press(move |s: &mut S| (lenses.reader_mut)(s).toggle_subagent_prompt(&session, &toggled)),
        );
    }
    let mut turn = col().key(key).w_full().items_end().min_w(0.0).gap(4.0);
    if let Some(sender) = sender {
        turn = turn.child(text(sender.to_owned()).font(TEXT_XS_MEDIUM).color(c.muted_foreground).px(4.0));
    }
    turn.child(bubble)
}

/// `WorkspaceSection`: the worktree's path and branch, or the chat's own folder.
fn workspace(t: &Tokens, ws: &Value) -> El {
    let c = &t.colors;
    let field = |k: &str| ws.get(k).and_then(Value::as_str).filter(|s| !s.is_empty());
    let line = |glyph: &'static rune::Icon, words: &str| {
        row()
            .w_full()
            .min_w(0.0)
            .gap(8.0)
            .items_center()
            .child(icon(glyph, 14.0).color(c.muted_foreground).a11y_hidden())
            .child(text(words.to_owned()).font(MONO_XS).color(c.foreground).single_line().truncate().min_w(0.0))
    };
    let mut rows: Vec<El> = Vec::new();
    rows.extend(field("path").map(|p| line(&i::FOLDER, p)));
    rows.extend(field("branch").map(|b| line(&i::GIT_BRANCH, b)));
    rows.extend(field("base").map(|b| small(t, b).pl(22.0)));
    if rows.is_empty() {
        rows.push(small(t, "Runs in the chat's own folder."));
    }
    section(t, "Workspace", vec![col().w_full().gap(6.0).children(rows)])
}

/// `DiffSummary`: the settled worktree run's diff stat in its tones, and its branch.
fn diff_summary(t: &Tokens, stat: &str, branch: Option<&str>) -> El {
    let c = &t.colors;
    let note = TEXT_XS;
    let files = |words: &str| {
        row().gap(6.0).items_center().child(icon(&i::FILE_DIFF, 14.0).color(c.muted_foreground).a11y_hidden()).child(text(words.to_owned()).font(note).color(c.foreground))
    };
    let mut out = row().key("subagent-panel-diff").w_full().flex_wrap().gap(12.0).px(12.0).py(8.0).radius(8.0).border(1.0, c.border).items_center();
    match diff_stat_parts(stat) {
        Some((names, added, removed)) => {
            let mut counts = row().child(text(format!("+{added}")).font(note).color(c.success));
            if let Some(removed) = removed {
                counts = counts.child(text(format!(" \u{2212}{removed}")).font(note).color(c.destructive));
            }
            out = out.child(files(names)).child(counts);
        }
        None => out = out.child(files(stat)),
    }
    if let Some(branch) = branch {
        out = out.child(
            row()
                .min_w(0.0)
                .gap(6.0)
                .items_center()
                .child(icon(&i::GIT_BRANCH, 14.0).color(c.muted_foreground).a11y_hidden())
                .child(text(branch.to_owned()).font(MONO_XS).color(c.foreground).single_line().truncate().min_w(0.0)),
        );
    }
    out
}

/// What a step is: the subagent's words, or a tool call (or nested subagent) between them.
#[derive(Clone, Copy, PartialEq, Eq)]
enum StepKind {
    Message,
    Call,
}

/// `Steps`: the subagent's messages with its tool calls between them, in arrival order; a
/// muted line says why when the agent reports nothing.
pub(super) fn steps<S: 'static>(ctx: &Ctx<S>, s: &S, tool: &Object, parent_turn: ParentTurn, agent_live: bool, agent_name: &str) -> Vec<El> {
    let id = tool_id(tool);
    let running = status(tool, parent_turn, agent_live) == Status::Running;
    let tools = ctx.tools(s);
    // `buildTimeline` drops plan calls: the plan lives in the plan panel, not as a step. A nested
    // subagent is a row of the agents tray, not a step.
    let children: Vec<&Object> = child_calls(tools, &id).into_iter().filter(|c| !model::acp::is_plan_tool(c) && record(c).is_none()).collect();
    let said = messages(tool);
    if said.is_empty() && children.is_empty() {
        // S13: the agent that runs the subagent is the one that reports (its own name for an
        // orchestrated run), else the chat's agent runs it natively.
        let reporter = record_str(tool, &["agent", "name"]).filter(|n| !n.is_empty()).unwrap_or(agent_name);
        let missing = match record(tool).and_then(|r| r.pointer("/caps/transcript")).and_then(Value::as_str).unwrap_or("none") {
            "final" => Some(format!("{reporter} reports only this subagent's result, not its steps.")),
            "none" => Some(format!("{reporter} doesn't report what this subagent does.")),
            _ => running.then(|| "Nothing to show yet.".to_owned()),
        };
        return missing.map(|m| note(ctx.t, m)).into_iter().collect();
    }
    let last_agent = said.iter().rposition(|m| m.sender.is_none());
    let reader = (ctx.lenses.reader)(s);
    let mut items: Vec<(f64, StepKind, El)> = said
        .iter()
        .enumerate()
        .map(|(n, m)| {
            // Keyed by the message's own seq, so a message dropped by retention moves no other
            // one's expansion; a message without a seq falls back to its place.
            let key = if m.seq < f64::MAX { format!("subagent-step-{id}-s{}", m.seq) } else { format!("subagent-step-{id}-n{n}") };
            let body = match m.sender {
                Some(_) => prompt_turn(ctx.t, &ctx.session, key.clone(), m.text, m.sender.or(Some(agent_name)), reader.is_subagent_prompt_open(&ctx.session, &key), reader.subagent_prompt_width(), ctx.lenses),
                None => markdown::prose(ctx.t, &key, m.text, streams(running, n, last_agent, said.len()), &ctx.hooks.for_message(&key)),
            };
            (m.seq, StepKind::Message, body)
        })
        .collect();
    for child in children {
        let seq = child.get("seq").and_then(Value::as_f64).unwrap_or(f64::MAX);
        items.push((seq, StepKind::Call, super::rows::tool_card(ctx, s, child)));
    }
    items.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Consecutive calls read as one group (`Step Tool Rows`, 2 points apart); a message sits 16
    // points from the group around it.
    let mut out: Vec<El> = Vec::new();
    let mut calls: Vec<El> = Vec::new();
    for (_, kind, step) in items {
        if kind == StepKind::Call {
            calls.push(step);
            continue;
        }
        if !calls.is_empty() {
            out.push(col().w_full().min_w(0.0).gap(2.0).children(std::mem::take(&mut calls)));
        }
        out.push(step);
    }
    if !calls.is_empty() {
        out.push(col().w_full().min_w(0.0).gap(2.0).children(calls));
    }
    vec![col().key(format!("subagent-steps-{id}")).w_full().min_w(0.0).gap(16.0).children(out)]
}

/// `Outcome`: while running, a note until the result comes (and a background run's output
/// file); settled, the error, the result when the steps don't end with it, and the diff.
pub(super) fn outcome<S: 'static>(ctx: &Ctx<S>, tool: &Object, st: Status, agent_name: &str) -> Option<El> {
    let t = ctx.t;
    let id = tool_id(tool);
    let output = background(tool)
        .then(|| record_str(tool, &["outputFile"]))
        .flatten()
        .map(|f| text(format!("Output file: {f}")).font(MONO_XS).color(t.colors.muted_foreground).wrap());
    if st == Status::Running {
        let live = record(tool).and_then(|r| r.pointer("/caps/transcript")).and_then(Value::as_str) == Some("live");
        let mut out: Vec<El> = Vec::new();
        if !live && last_message(tool).is_none() {
            out.push(note(t, "The result shows here when it finishes."));
        }
        out.extend(output);
        return (!out.is_empty()).then(|| col().w_full().gap(8.0).children(out));
    }
    let result = result_text(tool).filter(|r| !r.trim().is_empty());
    let error = (record_str(tool, &["activity"]) == Some("idle"))
        .then(|| record_str(tool, &["end", "error"]))
        .flatten()
        .map(str::trim)
        .filter(|e| !e.is_empty());
    let ws = record(tool).and_then(|r| r.get("workspace")).filter(|w| w.get("mode").and_then(Value::as_str) == Some("worktree"));
    let diff = ws.and_then(|w| Some(diff_summary(t, w.get("diffStat")?.as_str()?, w.get("branch").and_then(Value::as_str))));
    if result.is_none() && error.is_none() {
        let note = if background(tool) && record_str(tool, &["source"]) != Some("orchestrated") {
            format!("This subagent ran in the background and reported to {agent_name}, not to this chat.")
        } else {
            "The subagent returned no result.".to_owned()
        };
        let out: Vec<El> = std::iter::once(self::note(t, note)).chain(output).chain(diff).collect();
        return Some(col().w_full().gap(8.0).children(out));
    }
    let shown = result.as_deref().filter(|r| !ends_the_steps(tool, r));
    // A failure shows as the error card, and the result below it only when it says more.
    let error = error.or_else(|| (st == Status::Failed).then(|| shown.map(str::trim)).flatten());
    let shown = shown.filter(|r| error != Some(r.trim()));
    if shown.is_none() && error.is_none() && output.is_none() && diff.is_none() {
        return None;
    }
    let mut body: Vec<El> = Vec::new();
    body.extend(error.map(|e| error_card(t, e)));
    body.extend(shown.map(|r| result_card(t, markdown::prose(t, &format!("subagent-result-{id}"), r, false, &ctx.hooks))));
    body.extend(output);
    body.extend(diff);
    Some(section(t, "Result", body).pt(8.0).key(format!("subagent-result-section-{id}")))
}

/// Whether focus sits in the panel's chrome (its top bar, header and foot) or nowhere, where
/// Up and Down step between siblings; anywhere else is its body.
pub(super) fn in_chrome(focused: Option<&str>) -> bool {
    const CHROME: [&str; 7] = ["subagent-surface-", "subagent-back-", "subagent-close-", "subagent-prev-", "subagent-next-", "subagent-stop-", "subagent-back-to-chat-"];
    focused.is_none_or(|key| CHROME.iter().any(|prefix| key.starts_with(prefix)))
}

/// Escape closes the detail; Up and Down step to the previous and next sibling from its own
/// chrome only: in the body (the work, a prompt's Show full prompt, a tool card) the arrows stay
/// the control's (`data-subagent-panel-body`).
pub(super) fn nav_keys<S: 'static>(
    session: String,
    prev: Option<String>,
    next: Option<String>,
    total: usize,
    focus_on_close: Option<String>,
    lenses: Lenses<S>,
) -> impl Fn(&mut S, &rune::KeyEvent, &mut rune::Tx) -> bool + 'static {
    move |s: &mut S, key: &rune::KeyEvent, tx: &mut rune::Tx| {
        if key.mods != rune::Mods::default() {
            return false;
        }
        let to = match key.key {
            rune::Key::Escape => {
                (lenses.reader_mut)(s).close_subagent(&session);
                if let Some(focus) = &focus_on_close {
                    tx.focus_when_shown(focus.clone(), tx.focus_visible());
                }
                return true;
            }
            rune::Key::Up | rune::Key::Down if total < 2 || !in_chrome(tx.focused()) => return false,
            rune::Key::Up => prev.as_ref(),
            rune::Key::Down => next.as_ref(),
            _ => return false,
        };
        if let Some(to) = to {
            (lenses.reader_mut)(s).step_subagent(&session, to);
        }
        true
    }
}

/// `SubagentPanel`.
pub fn panel<S: 'static>(t: &'static Tokens, state: &S, p: PanelSpec, hooks: Hooks<S>, lenses: Lenses<S>) -> El {
    let c = &t.colors;
    let st = status(p.tool, p.parent, p.agent_live);
    let wait = waiting(p.tool, st);
    let id = tool_id(p.tool);
    let ctx = Ctx { t, session: p.session.to_owned(), rows: std::rc::Rc::default(), lenses, hooks, phone: p.phone, marks: Default::default(), past: Default::default() };
    let children = child_calls(ctx.tools(state), &id).len();
    let close = {
        let session = p.session.to_owned();
        move || {
            let session = session.clone();
            move |s: &mut S| (lenses.reader_mut)(s).close_subagent(&session)
        }
    };
    let back = {
        let session = p.session.to_owned();
        // The dispatches the chat holds now: Back skips a parent the tool-call window dropped.
        let held: std::collections::BTreeSet<String> = ctx.tools(state).iter().map(|tool| tool_id(tool).to_owned()).collect();
        move |s: &mut S| (lenses.reader_mut)(s).back_subagent(&session, |id| held.contains(id))
    };
    let step = |to: Option<String>| {
        let session = p.session.to_owned();
        move |s: &mut S| {
            if let Some(to) = &to {
                (lenses.reader_mut)(s).step_subagent(&session, to);
            }
        }
    };
    let mut place = parent_of(ctx.tools(state), p.tool).map_or_else(|| "Subagent of this chat".to_owned(), |parent| format!("Subagent of {}", title(parent)));
    if p.total > 1 {
        place.push_str(&format!(" · {} of {}", p.index + 1, p.total));
    }
    let mut top = row()
        .w_full()
        .min_h(44.0)
        .gap(4.0)
        .px(6.0)
        .pt(4.0)
        .items_center()
        .child(IconActionButton::new(&i::ARROW_LEFT, "Back").build(t).key(format!("subagent-back-{}", p.session)).on_press(back))
        .child(text(place).font(TEXT_XS).color(c.muted_foreground).single_line().truncate().min_w(0.0).grow(1.0));
    if p.phone && p.total > 1 {
        top = top
            .child(IconActionButton::new(&i::CHEVRON_LEFT, "Previous subagent").disabled(p.prev.is_none()).build(t).key(format!("subagent-prev-{}", p.session)).on_press(step(p.prev.clone())))
            .child(IconActionButton::new(&i::CHEVRON_RIGHT, "Next subagent").disabled(p.next.is_none()).build(t).key(format!("subagent-next-{}", p.session)).on_press(step(p.next.clone())));
    }
    let top = top.child(IconActionButton::new(&i::X, "Close").build(t).key(format!("subagent-close-{}", p.session)).on_press(close()));
    let size = if crate::pointer::coarse() { ButtonSize::Touch } else { ButtonSize::Xs };
    let mut actions = row().gap(8.0).flex_wrap().items_center().child(status_label(t, st, wait));
    if let Some(time) = elapsed_text(t, duration_ms(p.tool, st, now_ms())) {
        actions = actions.child(text("·").font(TEXT_XS).color(c.muted_foreground).a11y_hidden()).child(time);
    }
    if can_stop(p.tool, st)
        && let Some(sub) = subagent_id(p.tool).filter(|id| !id.is_empty())
    {
        let session = p.session.to_owned();
        let label = if p.stopping { "Stopping" } else { "Stop" };
        actions = actions.child(el().grow(1.0)).child(
            Button::new(label)
                .icon(&i::SQUARE)
                .variant(ButtonVariant::Outline)
                .size(size)
                .disabled(p.stopping)
                .build(t)
                .key(format!("subagent-stop-{session}"))
                .on_press(move |s: &mut S| (lenses.stop_subagent)(s, session.clone(), sub.clone())),
        );
    }
    let mut named = col().grow(1.0).min_w(0.0).gap(6.0);
    let mut heading = col().w_full().min_w(0.0).child(text(title(p.tool)).font(TEXT_SM_SEMIBOLD).color(c.foreground).wrap().max_lines(2));
    if let Some(line) = meta(p.tool, children) {
        heading = heading.child(text(line).key(format!("subagent-meta-{id}")).font(TEXT_XS).color(c.muted_foreground).single_line().truncate().min_w(0.0));
    }
    named = named.child(heading).child(actions);
    let head = row()
        .w_full()
        .gap(12.0)
        .px(16.0)
        .pt(4.0)
        .pb(12.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        .child(avatar_frame(t, p.glyph, st, wait, false))
        .child(named);
    let mut body: Vec<El> = Vec::new();
    if let Some(ws) = record(p.tool).and_then(|r| r.get("workspace")).filter(|w| w.is_object()) {
        body.push(workspace(t, ws));
    }
    let prompt = record_str(p.tool, &["prompt"]).filter(|s| !s.trim().is_empty());
    let task_key = format!("subagent-prompt-{id}");
    let task = match prompt {
        Some(prompt) => {
            let reader = (lenses.reader)(state);
            prompt_turn(t, p.session, task_key.clone(), prompt, None, reader.is_subagent_prompt_open(p.session, &task_key), reader.subagent_prompt_width(), lenses)
        }
        None => missing_task(t, p.agent_name),
    };
    let work = col()
        .w_full()
        .min_w(0.0)
        .child(task)
        .children(steps(&ctx, state, p.tool, p.parent, p.agent_live, p.agent_name))
        // The column's width is the prompts' room: the clamp counts their wrapped lines in it.
        .on_layout(move |s: &mut S, [_, _, w, _]: [f32; 4]| {
            (lenses.reader_mut)(s).set_subagent_prompt_width(w);
        });
    body.push(work);
    body.extend(outcome(&ctx, p.tool, st, p.agent_name));
    let scroll = col()
        .key(format!("subagent-panel-body-{id}"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .child(col().w_full().gap(20.0).px(16.0).py(16.0).children(body))
        .thin_bar(t);
    let foot = row()
        .w_full()
        .gap(8.0)
        .px(16.0)
        .py(8.0)
        .items_center()
        .border_sides([1.0, 0.0, 0.0, 0.0], c.border)
        .child(icon(&i::CLOCK, 14.0).color(c.muted_foreground))
        .child(text(super::subagent_detail::footer_words(p.tool, st)).font(TEXT_XS).color(c.muted_foreground).wrap().grow(1.0).min_w(0.0))
        .child(Button::new("Back to chat").variant(ButtonVariant::Ghost).size(size).build(t).key(format!("subagent-back-to-chat-{}", p.session)).on_press(close()));
    let (session, prev, next, total) = (p.session.to_owned(), p.prev, p.next, p.total);
    let inner = col()
        .key(format!("subagent-panel-{id}"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(head)
        .child(scroll);
    // The surface, its top bar and its foot keep their keys across siblings, so focus a step
    // takes away (a control of the old subagent's) is handed to one of theirs, and the keys
    // still come here.
    col()
        .key(format!("subagent-surface-{}", p.session))
        .role("complementary")
        .label("Subagent")
        .h_full()
        .min_h(0.0)
        .fill(c.card)
        .on_key(nav_keys(session, prev, next, total, None, lenses))
        .child(top)
        .child(inner)
        .child(foot)
}
