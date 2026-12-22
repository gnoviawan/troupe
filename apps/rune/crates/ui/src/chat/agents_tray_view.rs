//! The agents tray above the composer (`AgentsTray.tsx`, `TrayRow.tsx`; Wonder "40 Agents Tray
//! Collapsed" to "45 Agents Tray Stopping"): one strip, as wide as the composer, that holds every
//! subagent and background command of the chat.
//!
//! - Collapsed it is 32 points: the avatar stack, a spinner while anything runs, the count words
//!   and a chevron. The whole strip is the toggle (the phone's opens the sheet instead).
//! - Expanded it grows upward over the chat, so the composer below never moves: the tray holds a
//!   38-point slot (the strip and the 6-point gap) and sits on the slot's bottom edge.
//! - Rows: Subagents, then Background (their labels only when both exist). A subagent row opens
//!   the subagent's panel; a command row shows its tool call card in the chat. Stop shows only
//!   where `caps.stop` is `session-cancel`, and the desktop stops without asking.
//! - Settled (nothing runs), the avatars dim to 60 %, the summary steps back to muted and the
//!   spinner goes.
//!
//! Motion is `tray_motion.rs`: the tray appears with a 4-point rise, the rows area grows and
//! shrinks, the chevron turns, a changed count rolls, a new row reveals with the chat's stagger.
//! Reduced motion lands all of it at once; the spinner keeps turning.

use std::rc::Rc;

use rune::{El, Tx, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::agents_tray::{Tray, TrayRow};
use super::agents_tray_parts::{
    DESKTOP_INDENT, DESKTOP_STOP, Ground, ROW_HOVER, ROW_PRESS, Stack, avatar, avatar_stack, glyph, guides, mark_kind, named, named_command, nest_words, spinner, status_mark, stop_button, title_line,
};
use super::background::{self, Command};
use super::subagents::{
    Status, can_stop, child_calls, detail, duration_ms, subagent_id, title, tool_id, waiting as is_waiting, workspace_chip,
};
use super::{Lenses, tray_motion, turn};
use crate::type_::{MONO_XS, TEXT_SM_MEDIUM, TEXT_XS, TEXT_XS_MEDIUM};

/// The strip's height, and the gap under it (the slot it holds in the composer stack is both).
pub const STRIP_H: f32 = 32.0;
pub const GAP: f32 = 6.0;
/// The expanded rows scroll past this height (`max-h-[min(28rem,50dvh)]`).
pub const ROWS_MAX_H: f32 = 448.0;

/// What the tray draws.
pub struct Spec<'a> {
    /// `agents-tray-{session}`.
    pub key: String,
    pub session: &'a str,
    pub tray: &'a Tray<'a>,
    /// Desktop: the rows are showing.
    pub open: bool,
    /// The phone: the strip opens the sheet instead of the rows.
    pub phone: bool,
    /// The dispatch whose panel is open: its row is selected.
    pub selected: Option<&'a str>,
    /// The wall clock, in epoch milliseconds.
    pub now_ms: f64,
    /// Reduced motion.
    pub still: bool,
    /// The pane is narrower than 34rem (`@max-[34rem]`): the open strip drops its hint, and a
    /// row's workspace reads in its line instead of a chip.
    pub narrow: bool,
}

/// `@max-[34rem]`: a pane narrower than this hides the open strip's hint.
pub const HINT_MIN_W: f32 = 544.0;

/// The strip's press: the new `open` state.
pub type OnToggle<S> = Rc<dyn Fn(&mut S, &mut Tx, bool)>;
/// A background row's press: the command's tool call id.
pub type OnCommand<S> = Rc<dyn Fn(&mut S, &mut Tx, String)>;
/// A press that only collapses the tray.
pub type OnCollapse<S> = Rc<dyn Fn(&mut S, &mut Tx)>;
/// A subagent row's press, before its detail opens: the subagent's tool call id.
pub type OnOpen<S> = Rc<dyn Fn(&mut S, &mut Tx, &str)>;

/// What the tray's controls do.
pub struct Actions<S> {
    /// The strip: the desktop's `open` is the new state; on the phone it opens the sheet.
    pub toggle: OnToggle<S>,
    /// A background row: collapse the tray and show the command's tool call card.
    pub command: OnCommand<S>,
    /// A subagent row opens its detail in place of the chat. The tray stays as it is, so Back to
    /// chat returns to the row.
    pub open: OnOpen<S>,
}

impl<S> Clone for Actions<S> {
    fn clone(&self) -> Self {
        Actions { toggle: self.toggle.clone(), command: self.command.clone(), open: self.open.clone() }
    }
}

/// The rows' words ("Needs input" and the like) in their tone.
pub(super) fn status_word(t: &Tokens, status: Status, waiting: bool, stopping: bool) -> Option<(&'static str, rune::Color)> {
    let c = &t.colors;
    if waiting {
        return Some(("Needs input", c.warning));
    }
    if stopping {
        return Some(("Stopping", c.muted_foreground));
    }
    match status {
        Status::Failed => Some((Status::Failed.word(), c.destructive)),
        Status::Stopped => Some((Status::Stopped.word(), c.muted_foreground)),
        Status::Running | Status::Done => None,
    }
}

/// `TrayDetail`: the status word, then the text after a dot; the text crossfades when it
/// changes (a key per text) and shows an ellipsis when it overflows.
fn detail_line(t: &Tokens, key: &str, word: Option<(&'static str, rune::Color)>, text_line: Option<&str>, still: bool) -> Option<El> {
    if word.is_none() && text_line.is_none() {
        return None;
    }
    let c = &t.colors;
    let mut line = row().key(format!("{key}-detail")).w_full().min_w(0.0).gap(6.0).items_center();
    if let Some((word, ink)) = word {
        line = line.child(text(word).font(TEXT_XS_MEDIUM).color(ink).single_line());
    }
    if let Some(body) = text_line {
        let shown = if word.is_some() { format!("· {body}") } else { body.to_owned() };
        let words = text(shown.clone()).key(format!("{key}-detail-{shown}")).font(TEXT_XS).color(c.muted_foreground).single_line().truncate().min_w(0.0);
        line = line.child(words.transition(tray_motion::detail_line(still).transition()));
    }
    Some(line)
}

/// A row's elapsed time in its 56-point cell (`w-14 shrink-0`, right aligned), the cell kept
/// when there is none so every time lines up.
fn elapsed_cell(t: &Tokens, key: String, ms: Option<f64>) -> El {
    let cell = row().w(56.0).justify_end();
    match ms {
        Some(ms) => cell.child(text(background::elapsed(ms)).key(key).font(TEXT_XS).color(t.colors.muted_foreground).single_line()),
        None => cell,
    }
}

/// The empty 28-point slot a row without Stop keeps (`ml-3 size-7`).
fn stop_slot() -> El {
    row().ml(12.0).size(28.0, 28.0)
}

/// One row: the open part (avatar, words, chip, status, elapsed) then the Stop slot.
#[allow(clippy::too_many_arguments)]
fn tray_row(t: &Tokens, key: String, label: String, selected: bool, guides: Vec<El>, open: El, stop: Option<El>) -> El {
    let c = &t.colors;
    // The wash under the pointer is the whole row's; a press lands on the open part, which is the button.
    let open = open.key(key.clone()).role("button").label(label).press_on_return().press(c.foreground.alpha(ROW_PRESS));
    let mut outer = row().key(format!("{key}-item")).w_full().min_w(0.0).items_center().pr(4.0).radius(8.0).children(guides).child(open);
    outer = if selected { outer.fill(c.foreground.alpha(0.10)) } else { outer.hover(c.foreground.alpha(ROW_HOVER)) };
    outer.child(stop.unwrap_or_else(stop_slot))
}

/// The workspace chip (`WorkspaceChip`): "worktree · rune-fold" with the branch glyph.
fn chip(t: &Tokens, label: String) -> El {
    let c = &t.colors;
    row()
        .h(24.0)
        .px(8.0)
        .gap(4.0)
        .items_center()
        .radius(6.0)
        .fill(c.muted)
        .child(icon(&i::GIT_BRANCH, 12.0).color(c.muted_foreground).a11y_hidden())
        .child(text(label).font(TEXT_XS).color(c.muted_foreground).single_line().truncate().min_w(0.0))
}

/// `SubagentRow` in the tray.
fn subagent_row<S: 'static>(t: &'static Tokens, state: &S, spec: &Spec<'_>, r: &TrayRow<'_>, lenses: Lenses<S>, actions: &Actions<S>) -> El {
    let tool = r.tool;
    let c = &t.colors;
    let id = tool_id(tool);
    let name = title(tool);
    let waiting = is_waiting(tool, r.status);
    let sid = subagent_id(tool).filter(|s| !s.is_empty());
    let reader = (lenses.reader)(state);
    let stopping = r.status == Status::Running && sid.as_deref().is_some_and(|s| reader.is_stopping(s));
    let tools = (lenses.acp)(state).tool_calls.get(spec.session).map(Vec::as_slice).unwrap_or_default();
    let children = child_calls(tools, &id);
    let text_line = detail(tool, r.status, &children, stopping).map(|(line, _)| line);
    // A running row's line changes at most every 500 ms.
    let text_line = match text_line {
        Some(line) if r.status == Status::Running => Some(reader.throttled_detail(&id, &line, spec.now_ms)),
        other => other,
    };
    let workspace = workspace_chip(tool).filter(|c| !c.is_empty());
    // A narrow pane has no room for the chip beside the title: the workspace ends the line under it.
    let (chip_label, line_label) = if spec.narrow { (None, workspace) } else { (workspace, None) };
    let text_line = match line_label {
        Some(label) => Some(text_line.into_iter().chain([label]).collect::<Vec<_>>().join(" · ")),
        None => text_line,
    };
    let word = status_word(t, r.status, waiting, stopping);
    let name_el = text(name.clone()).font(TEXT_SM_MEDIUM).color(c.foreground).single_line().truncate();
    let mut words = super::agents_tray_parts::words().child(title_line(t, name_el, &id, r.nest.children, Ground::Popover));
    words = words.children(detail_line(t, &format!("subagent-{id}"), word, text_line.as_deref(), spec.still));
    let mark = status_mark(t, &format!("subagent-{id}-mark"), mark_kind(r.status, waiting), Ground::Popover, spec.still);
    // The avatar flies to the detail's header icon and back (`layoutId`, on `CHAT_SPRING_SOFT`):
    // the toolkit matches an element that leaves with one that mounts, so the open row's avatar
    // is a new element while its detail shows. Not after the detail stepped to a sibling.
    let held = spec.selected == Some(id.as_str());
    let mut well = avatar(t, false, glyph(t, state, spec.session, tool, lenses, 16.0), Some(mark)).key(format!("subagent-{id}-avatar{}", if held { "-held" } else { "" }));
    if !held && (lenses.reader)(state).subagent_avatar_flies(spec.session) {
        well = well.matched(tray_motion::avatar_id(spec.session, &id)).matched_motion(tray_motion::avatar_morph(spec.still));
    }
    let inset = 8.0 + DESKTOP_INDENT.step * r.nest.depth as f32;
    let mut open = row().grow(1.0).min_w(0.0).gap(12.0).pl(inset).py(8.0).items_center().radius(8.0).focusable(true).child(well).child(words);
    open = open.children(chip_label.map(|label| chip(t, label)));
    open = open.child(elapsed_cell(t, format!("subagent-elapsed-{id}"), duration_ms(tool, r.status, spec.now_ms)));
    let (session, before) = (spec.session.to_owned(), actions.open.clone());
    let open_id = id.clone();
    // The panel's Previous and Next walk the tray's own list (`siblings`).
    let siblings: Vec<String> = spec.tray.rows.iter().map(|r| tool_id(r.tool)).collect();
    let open = open.append_control_description(nest_words(&r.nest)).on_press(move |s: &mut S, tx: &mut Tx| {
        before(s, tx, &open_id);
        (lenses.reader_mut)(s).open_subagent(&session, &open_id, &siblings);
    });
    let stop = can_stop(tool, r.status).then_some(sid).flatten().map(|sid| {
        let session = spec.session.to_owned();
        let button = stop_button(t, format!("agents-tray-stop-{id}"), format!("Stop {name}"), stopping, DESKTOP_STOP, spec.still).ml(12.0);
        if stopping { button } else { button.on_press(move |s: &mut S| (lenses.stop_subagent)(s, session.clone(), sid.clone())) }
    });
    tray_row(t, format!("subagent-row-{id}"), named(&name, r.status, waiting, stopping), spec.selected == Some(id.as_str()), guides(t, &format!("subagent-{id}"), &r.nest, DESKTOP_INDENT), open, stop)
}

/// `BackgroundCommandRow` in the tray: a terminal glyph with a spinner mark while it runs, its
/// title and command line, "Running" or "Ended", and its elapsed time. An ended command steps
/// back to the muted ink and has no mark.
fn command_row<S: 'static>(t: &'static Tokens, spec: &Spec<'_>, command: &Command, actions: &Actions<S>) -> El {
    let c = &t.colors;
    let id = command.tool_call_id.clone();
    let name = if !command.title.is_empty() { command.title.clone() } else { command.command.clone().unwrap_or_else(|| "Command".to_owned()) };
    let ink = if command.running { c.muted_foreground } else { c.disabled_foreground };
    let mark = command.running.then(|| status_mark(t, &format!("command-{id}-mark"), super::agents_tray_parts::Mark::Running, Ground::Popover, spec.still));
    let well = avatar(t, false, icon(&i::TERMINAL_SQUARE, 16.0).color(ink), mark);
    let title_ink = if command.running { c.foreground } else { c.muted_foreground };
    let mut words = super::agents_tray_parts::words().child(text(name.clone()).font(TEXT_SM_MEDIUM).color(title_ink).single_line().truncate().min_w(0.0));
    if let Some(line) = &command.command {
        words = words.child(text(line.clone()).font(MONO_XS).color(c.muted_foreground).single_line().truncate().min_w(0.0));
    }
    let end = command.ended_ms.unwrap_or(spec.now_ms);
    let elapsed = Some(end - command.started_ms);
    let open = row()
        .grow(1.0)
        .min_w(0.0)
        .gap(12.0)
        .pl(8.0)
        .py(8.0)
        .items_center()
        .radius(8.0)
        .focusable(true)
        .child(well)
        .child(words)
        .child(text(if command.running { "Running" } else { "Ended" }).font(TEXT_XS).color(c.muted_foreground).single_line())
        .child(elapsed_cell(t, format!("command-elapsed-{id}"), elapsed));
    let (press, tool) = (actions.command.clone(), id.clone());
    let open = open.on_press(move |s: &mut S, tx: &mut Tx| press(s, tx, tool.clone()));
    tray_row(t, format!("agents-tray-command-{id}"), named_command(&name, command.running), false, Vec::new(), open, None)
}

/// A section's label (`SECTION_LABEL`).
fn section_label(t: &Tokens, label: &str) -> El {
    text(label.to_owned()).font(TEXT_XS_MEDIUM).color(t.colors.muted_foreground).px(8.0).pt(8.0).pb(4.0)
}

/// The expanded rows: Subagents, then Background with its note.
fn rows<S: 'static>(t: &'static Tokens, state: &S, spec: &Spec<'_>, lenses: Lenses<S>, actions: &Actions<S>) -> El {
    let c = &t.colors;
    let tray = spec.tray;
    let both = !tray.rows.is_empty() && !tray.commands.is_empty();
    let reveal = |key: String, index: usize, body: El| turn::row_reveal(key, Some(index), spec.still, body);
    let mut list = col().key(format!("{}-rows", spec.key)).w_full().max_h(ROWS_MAX_H).scroll(rune::ScrollSpec { stick_bottom: false });
    if !tray.rows.is_empty() {
        let mut section = col().w_full().padding(4.0);
        if both {
            section = section.child(section_label(t, "Subagents"));
        }
        for (index, r) in tray.rows.iter().enumerate() {
            let id = tool_id(r.tool);
            section = section.child(reveal(format!("{}-reveal-{id}", spec.key), index, subagent_row(t, state, spec, r, lenses, actions)));
        }
        list = list.child(section);
    }
    if !tray.commands.is_empty() {
        let mut section = col().w_full().padding(4.0);
        if !tray.rows.is_empty() {
            section = section.border_sides([0.5, 0.0, 0.0, 0.0], c.border);
        }
        let running = tray.commands_running();
        if both || running > 0 {
            let mut head = row().w_full().px(8.0).pt(8.0).pb(4.0).gap(8.0).items_center();
            if both {
                head = head.child(text("Background").font(TEXT_XS_MEDIUM).color(c.muted_foreground));
            }
            if running > 0 {
                let note = format!("{}The agent gets each result when the command ends.", if both { "· " } else { "" });
                head = head.child(text(note).font(TEXT_XS).color(c.muted_foreground).min_w(0.0));
            }
            section = section.child(head);
        }
        for (index, command) in tray.commands.iter().enumerate() {
            let key = format!("{}-reveal-{}", spec.key, command.tool_call_id);
            section = section.child(reveal(key, tray.rows.len() + index, command_row(t, spec, command, actions)));
        }
        list = list.child(section);
    }
    crate::base::scroll_area::list_bar(t, list)
}

/// The strip's chevron: it turns 180 degrees over 250 ms (`CHEVRON_TRANSITION`) while open; the
/// web build swaps the glyph, and reduced motion swaps it at once.
fn chevron(open: bool, ink: rune::Color, still: bool) -> El {
    if !turn::TURNS || still {
        return icon(if open { &i::CHEVRON_UP } else { &i::CHEVRON_DOWN }, 14.0).color(ink).a11y_hidden();
    }
    let turned = if open { std::f32::consts::PI } else { 0.0 };
    icon(&i::CHEVRON_DOWN, 14.0).color(ink).rotate(turned).rotate_motion(turn::fold_curve()).a11y_hidden()
}

/// The 32-point strip (`TrayHeader`).
fn strip<S: 'static>(t: &'static Tokens, state: &S, spec: &Spec<'_>, lenses: Lenses<S>, actions: &Actions<S>) -> El {
    let c = &t.colors;
    let tray = spec.tray;
    let settled = tray.all_settled();
    let summary = tray.summary();
    let expanded = spec.open && !spec.phone;
    let glyphs = tray.rows.iter().take(super::agents_tray_parts::STACK_MAX).map(|r| (tool_id(r.tool), glyph(t, state, spec.session, r.tool, lenses, 10.0))).collect();
    let stack = avatar_stack(t, Stack { key: &spec.key, glyphs, total: tray.rows.len(), commands: !tray.commands.is_empty(), settled, still: spec.still });
    // The count rolls when it changes: a keyed text whose old one leaves up and new one enters
    // from below (`countRoll`).
    let ink = if settled { c.muted_foreground } else { c.foreground };
    let words = text(summary.clone())
        .key(format!("{}-summary-{summary}", spec.key))
        .font(TEXT_XS_MEDIUM)
        .color(ink)
        .single_line()
        .truncate()
        .min_w(0.0)
        .transition(tray_motion::count_roll(spec.still).transition());
    let mut strip = row()
        .key(format!("{}-toggle", spec.key))
        .role("button")
        .label(summary.clone())
        .w_full()
        .h(STRIP_H)
        .pl(10.0)
        .pr(4.0)
        .gap(8.0)
        .items_center()
        // The header answers the pointer as a row does: a wash under it, a deeper one while pressed.
        .hover(c.foreground.alpha(ROW_HOVER))
        .press(c.foreground.alpha(ROW_PRESS))
        .focusable(true)
        .child(stack);
    if !spec.phone {
        strip = strip.expanded(expanded);
    }
    if expanded {
        strip = strip.border_sides([0.0, 0.0, 0.5, 0.0], c.border);
    }
    if tray.any_running() {
        // The spinner pops in and out with the chat's `iconPop`, and keeps turning under reduced motion.
        let pop = super::plan::status_pop(spec.still);
        let spin = row().key(format!("{}-spinner", spec.key)).child(spinner(12.0, c.primary));
        strip = strip.child(match pop {
            Some(pop) => spin.sequence(pop),
            None => spin,
        });
    }
    strip = strip.child(words).child(el().grow(1.0).min_w(0.0));
    if expanded && !spec.narrow {
        strip = strip.child(text("Click a row to open it").font(TEXT_XS).color(c.muted_foreground).single_line());
    }
    let toggle = row().size(24.0, 24.0).center().radius(6.0).child(chevron(expanded, c.muted_foreground, spec.still));
    strip = strip.child(toggle);
    let (act, open) = (actions.toggle.clone(), spec.open);
    strip.press_on_return().on_press(move |s: &mut S, tx: &mut Tx| act(s, tx, !open))
}

/// The tray in its 38-point slot, or None while the chat has no subagent and no command. The
/// slot is what the composer stack reserves; the tray sits on its bottom edge and grows up.
pub fn tray<S: 'static>(t: &'static Tokens, state: &S, spec: Spec<'_>, lenses: Lenses<S>, actions: &Actions<S>) -> Option<El> {
    if spec.tray.is_empty() {
        return None;
    }
    let c = &t.colors;
    let mut content = col().child(strip(t, state, &spec, lenses, actions));
    if spec.open && !spec.phone {
        content = content.child(rows(t, state, &spec, lenses, actions).transition(tray_motion::rows_transition(spec.still)));
    }
    let card = crate::paint::clipped(col().key(format!("{}-card", spec.key)).role("group").label("Agents").w_full().fill(c.popover), 12.0, content);
    let card = crate::paint::shadows(card, &[super::agents_tray_parts::ring(0.5, c.popover_edge), rune::Shadow { y: 1.0, blur: 2.0, color: rune::Color::BLACK.alpha(0.5), ..rune::Shadow::default() }]);
    let live = el().key(format!("{}-live", spec.key)).role("status").label(spec.tray.live_status()).size(0.0, 0.0);
    let slot = col().key(spec.key.clone()).w_full().h(STRIP_H + GAP).child(card.pin(Some(0.0), None, Some(0.0), Some(GAP))).child(live);
    Some(slot.transition(tray_motion::tray_appear(spec.still).transition()))
}
