//! The small pieces the agents tray and its phone sheet share (`agents-tray-parts.tsx`,
//! `TrayRow.tsx`; Wonder "40 Agents Tray Collapsed" to "45 Agents Tray Stopping", "P5"):
//! agent glyphs, the status mark on an avatar corner, the avatar well, the avatar stack and
//! the Stop button.

use rune::{El, Shadow, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::agents_tray::Nest;
use super::subagents::{Glyph, Status, glyph_of, title};
use super::{Lenses, tray_motion};
use crate::type_::{TEXT_TOUCH, TEXT_XS};

/// Longest avatar stack before "+N" (`TRAY_STACK_MAX`).
pub const STACK_MAX: usize = 3;

/// What the mark on an avatar corner says (`TrayMarkKind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Running,
    Waiting,
    Done,
    Failed,
    Stopped,
}

/// A subagent's mark (`subagentMarkKind`): a running one that waits on the user shows the
/// warning dot.
#[must_use]
pub fn mark_kind(status: Status, waiting: bool) -> Mark {
    match status {
        Status::Running if waiting => Mark::Waiting,
        Status::Running => Mark::Running,
        Status::Done => Mark::Done,
        Status::Failed => Mark::Failed,
        Status::Stopped => Mark::Stopped,
    }
}

/// The surface behind an avatar: the desktop tray's popover, or the phone sheet's grouped card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ground {
    Popover,
    Muted,
}

impl Ground {
    fn color(self, t: &Tokens) -> rune::Color {
        match self {
            Ground::Popover => t.colors.popover,
            Ground::Muted => t.colors.muted,
        }
    }
}

/// A ring outside the border box (CSS `box-shadow: 0 0 0 {width}px {color}`).
pub(crate) fn ring(width: f32, color: rune::Color) -> Shadow {
    Shadow { spread: width, color, ..Shadow::default() }
}

/// Whether this build turns glyphs (spinners). The web client paints on a CPU canvas until
/// WebGPU takes over, and that canvas stops at a turned layer at the pinned Rune.
const TURNS: bool = cfg!(not(target_arch = "wasm32"));

/// `Spinner keepSpinning`: it turns under reduced motion too (it is state, not decoration).
/// Where the build cannot turn a glyph it is the still loader.
#[must_use]
pub fn spinner(size: f32, ink: rune::Color) -> El {
    if TURNS { crate::Spinner::new().size(size).decorative().build(ink, false) } else { icon(&i::LOADER_CIRCLE, size).color(ink).a11y_hidden() }
}

/// The mark on an avatar's bottom-right corner (`TrayStatusMark`): 14 points on the popover,
/// 16 on the sheet's card. A settled mark brings its own fill and rings it with the surface.
#[must_use]
pub fn status_mark(t: &Tokens, key: &str, kind: Mark, ground: Ground, still: bool) -> El {
    let c = &t.colors;
    let size = if ground == Ground::Muted { 16.0 } else { 14.0 };
    let surface = ground.color(t);
    let base = row().key(format!("{key}-{kind:?}")).size(size, size).center().radius(size / 2.0).a11y_hidden();
    let mark = match kind {
        Mark::Running => base.fill(surface).child(spinner(12.0, c.primary)),
        Mark::Waiting => base.fill(surface).child(el().size(8.0, 8.0).radius(4.0).fill(c.warning)),
        Mark::Done => base.fill(c.success).box_shadow(ring(2.0, surface)).child(icon(&i::CHECK, 10.0).color(c.background)),
        Mark::Failed => base.fill(c.destructive).box_shadow(ring(2.0, surface)).child(icon(&i::X, 10.0).color(c.primary_foreground)),
        Mark::Stopped => base.fill(c.muted_foreground).box_shadow(ring(2.0, surface)).child(el().size(6.0, 6.0).radius(1.0).fill(c.popover)),
    };
    // The mark swaps with `iconPop` when the state changes: the new one fades and grows in.
    let mark = match super::plan::status_pop(still) {
        Some(pop) => mark.sequence(pop),
        None => mark,
    };
    mark.pin(None, None, Some(-4.0), Some(-4.0))
}

/// The avatar well (`TrayAvatar`): 32 points on the desktop tray (an 8 radius, `muted`), 36 on
/// the phone sheet (a 10 radius on the card's `popover`), with its glyph and corner mark.
#[must_use]
pub fn avatar(t: &Tokens, phone: bool, glyph: El, mark: Option<El>) -> El {
    let c = &t.colors;
    let (size, radius, fill) = if phone { (36.0, 10.0, c.popover) } else { (32.0, 8.0, c.muted) };
    row().size(size, size).center().radius(radius).fill(fill).child(glyph).children(mark).a11y_hidden()
}

/// `SubagentGlyph`: the agent that runs a subagent, at `size` points: an orchestrated run's own
/// child agent, else the chat's agent (it runs the subagent natively), else the generic bot.
pub fn glyph<S: 'static>(t: &Tokens, state: &S, session: &str, tool: &model::acp::types::Object, lenses: Lenses<S>, size: f32) -> El {
    let chat_agent = (lenses.acp)(state).sessions.get(session).map_or("", |s| s.agent_id.as_str());
    match glyph_of(tool, chat_agent) {
        Glyph::Agent { agent_id, config_id, name } => (lenses.agent_glyph)(state, t, agent_id, config_id, name, size),
        Glyph::Chat(agent_id) => (lenses.agent_glyph)(state, t, agent_id, None, None, size),
        Glyph::Bot => crate::agent_icon::bot(t, size),
    }
}

/// How far a tile of the header's stack covers the one before it. With its ring that is the 3 points
/// between a tile's edge and its glyph, so no glyph is cut.
const STACK_OVERLAP: f32 = 1.5;

/// One avatar of the header's stack (`STACK_AVATAR`): 16 points, a 4 radius on `muted`, ringed
/// 1.5 points by the popover so the overlap reads.
fn stack_avatar(t: &Tokens, key: String, overlap: bool, inner: El) -> El {
    let c = &t.colors;
    let well = row().key(key).size(16.0, 16.0).center().radius(4.0).fill(c.muted).box_shadow(ring(1.5, c.popover)).child(inner);
    if overlap { well.ml(-STACK_OVERLAP) } else { well }
}

/// What the stack shows: each subagent's glyph (three at most, then "+N") and the terminal for
/// background commands.
pub struct Stack<'a> {
    pub key: &'a str,
    /// The glyph of each subagent, in row order, at 10 points, with its dispatch id.
    pub glyphs: Vec<(String, El)>,
    /// How many subagents there are in all, for the "+N" past the three shown.
    pub total: usize,
    pub commands: bool,
    pub settled: bool,
    pub still: bool,
}

/// `TrayAvatarStack`: settled, it dims to 60 % over 350 ms (`settledDim`).
#[must_use]
pub fn avatar_stack(t: &Tokens, stack: Stack<'_>) -> El {
    let c = &t.colors;
    let total = stack.total;
    let mut out = row().key(format!("{}-stack", stack.key)).items_center().a11y_hidden();
    let mut index = 0;
    for (id, glyph) in stack.glyphs.into_iter().take(STACK_MAX) {
        out = out.child(stack_avatar(t, format!("{}-stack-{id}", stack.key), index > 0, glyph));
        index += 1;
    }
    let more = total.saturating_sub(STACK_MAX);
    if more > 0 {
        let chip = row()
            .key(format!("{}-stack-more", stack.key))
            .h(16.0)
            .px(4.0)
            .center()
            .radius(4.0)
            .fill(c.muted)
            .box_shadow(ring(1.5, c.popover))
            .child(text(format!("+{more}")).font(TEXT_XS).color(c.muted_foreground).single_line());
        out = out.child(if index > 0 { chip.ml(-STACK_OVERLAP) } else { chip });
        index += 1;
    }
    if stack.commands {
        out = out.child(stack_avatar(t, format!("{}-stack-commands", stack.key), index > 0, icon(&i::TERMINAL_SQUARE, 10.0).color(c.muted_foreground)));
    }
    let dim = tray_motion::settled_dim(stack.settled, stack.still);
    out.opacity(dim.opacity).opacity_motion(dim.anim)
}

/// How big a Stop button draws: its ring, the hit area around it and the ring's corner radius.
#[derive(Clone, Copy, Debug)]
pub struct StopLook {
    pub size: f32,
    pub target: f32,
    pub radius: f32,
}

/// The wash a tray row or its header shows under the pointer, in `foreground` (`hover:bg-foreground/[0.04]`).
pub const ROW_HOVER: f32 = 0.04;
/// What a press adds over [`ROW_HOVER`] (the December 2026 UI audit, S1: hover and press are two steps).
pub const ROW_PRESS: f32 = 0.04;
/// The wash a Stop button shows under the pointer, in `foreground` (`hover:bg-foreground/[0.06]`).
pub const STOP_HOVER: f32 = 0.06;
/// What a press adds over [`STOP_HOVER`].
pub const STOP_PRESS: f32 = 0.06;

/// The desktop tray's Stop: a 28-point ring that is its own target.
pub const DESKTOP_STOP: StopLook = StopLook { size: 28.0, target: 28.0, radius: 8.0 };
/// The phone sheet's Stop: a 36-point ring in a 44-point target.
pub const PHONE_STOP: StopLook = StopLook { size: 36.0, target: 44.0, radius: 10.0 };

/// The Stop button of a running row (`TrayStopButton`): a square in a 28-point ring, or a
/// spinner and 60 % opacity while the stop waits for the agent. `size` is 28 on the desktop
/// tray and 36 on the phone sheet, where `target` is 44: the button keeps its 36 points of ring
/// inside a 44-point hit area that takes no room (`pointer-coarse:after:-inset-1`).
#[must_use]
pub fn stop_button(t: &Tokens, key: String, label: String, stopping: bool, look: StopLook, still: bool) -> El {
    let StopLook { size, target, radius } = look;
    let c = &t.colors;
    let glyph = if stopping {
        spinner(14.0, c.disabled_foreground).key(format!("{key}-stopping"))
    } else {
        el().key(format!("{key}-square")).size(10.0, 10.0).radius(2.0).fill(c.foreground).a11y_hidden()
    };
    // `iconPop`: the square and the spinner swap with a fade and a 0.96 grow.
    let glyph = match super::plan::status_pop(still) {
        Some(pop) => glyph.sequence(pop),
        None => glyph,
    };
    let visual = row().key(format!("{key}-visual")).size(size, size).center().radius(radius).box_shadow(ring(0.5, t.colors.popover_edge)).child(glyph).a11y_hidden();
    let pad = (target - size).max(0.0) / 2.0;
    let button = row().key(key).role("button").label(label).size(size + 2.0 * pad, size + 2.0 * pad).center().radius(radius).child(visual);
    // The hit area overhangs the ring and takes no room in the row.
    let button = if pad > 0.0 { button.ml(-pad).mr(-pad) } else { button };
    if stopping { button.opacity(0.6).disabled(true) } else { button.hover(c.foreground.alpha(STOP_HOVER)).press(c.foreground.alpha(STOP_PRESS)).focusable(true) }
}

/// How a nested row steps in: the inset of one level, and where a level's guide line stands and
/// how far its elbow reaches toward the avatar.
#[derive(Clone, Copy, Debug)]
pub struct Indent {
    pub step: f32,
    pub line: f32,
    pub elbow: f32,
}

/// The desktop tray's: 32 points a level, the line under the parent avatar's middle.
pub const DESKTOP_INDENT: Indent = Indent { step: 32.0, line: 24.0, elbow: 12.0 };
/// The phone sheet's: 28 points, so the fourth level still has room for its words at 390.
pub const PHONE_INDENT: Indent = Indent { step: 28.0, line: 30.0, elbow: 8.0 };

/// The guide lines of a nested row, pinned over its left inset: the lines of the levels above that
/// run on past it, then its own with an elbow at the row's middle.
pub fn guides(t: &Tokens, key: &str, nest: &Nest<'_>, indent: Indent) -> Vec<El> {
    let ink = t.colors.field_border;
    (1..=nest.depth)
        .filter_map(|level| {
            let own = level == nest.depth;
            let runs_on = nest.runs_on[level - 1];
            if !own && !runs_on {
                return None;
            }
            let left = indent.line + indent.step * (level - 1) as f32;
            let half = |ink: rune::Color| el().w(1.0).grow(1.0).fill(ink);
            let upright = col().h_full().child(half(ink)).child(half(if runs_on { ink } else { rune::Color::TRANSPARENT }));
            let elbow = own.then(|| el().w(indent.elbow - 1.0).h(1.0).fill(ink));
            Some(row().key(format!("{key}-guide-{level}")).items_center().a11y_hidden().child(upright).children(elbow).pin(Some(left), Some(0.0), None, Some(0.0)))
        })
        .collect()
}

/// A row's title, with how many subagents it started beside it.
#[must_use]
pub fn title_line(t: &Tokens, title: El, id: &str, children: usize, ground: Ground) -> El {
    let c = &t.colors;
    let (fill, font) = match ground {
        Ground::Popover => (c.muted, TEXT_XS),
        Ground::Muted => (c.popover, TEXT_TOUCH),
    };
    let line = row().w_full().min_w(0.0).gap(8.0).items_center().child(title.min_w(0.0));
    if children == 0 {
        return line;
    }
    line.child(
        row()
            .key(format!("subagent-{id}-children"))
            .h(18.0)
            .px(6.0)
            .gap(4.0)
            .items_center()
            .radius(4.0)
            .fill(fill)
            .a11y_hidden()
            .child(icon(&i::BOT, 11.0).color(c.muted_foreground))
            .child(text(children.to_string()).font(font).color(c.muted_foreground).single_line()),
    )
}

/// A row's accessible name: its title and its state, which the row itself may only show as a mark.
#[must_use]
pub fn named(title: &str, status: Status, waiting: bool, stopping: bool) -> String {
    let state = match (waiting, stopping) {
        (true, _) => "Needs input",
        (_, true) => "Stopping",
        _ => status.word(),
    };
    format!("{title}, {state}")
}

/// [`named`] for a background command.
#[must_use]
pub fn named_command(title: &str, running: bool) -> String {
    format!("{title}, {}", if running { "Running" } else { "Ended" })
}

/// What a screen reader adds to a row's name: who started it and how many it started.
#[must_use]
pub fn nest_words(nest: &Nest<'_>) -> String {
    let under = nest.under.map(|parent| format!("Subagent of {}", title(parent)));
    let started = match nest.children {
        0 => None,
        1 => Some("Started 1 subagent".to_owned()),
        n => Some(format!("Started {n} subagents")),
    };
    under.into_iter().chain(started).collect::<Vec<_>>().join(". ")
}

/// A column that holds a row's words: a title over a detail.
#[must_use]
pub fn words() -> El {
    col().grow(1.0).min_w(0.0).gap(2.0)
}
