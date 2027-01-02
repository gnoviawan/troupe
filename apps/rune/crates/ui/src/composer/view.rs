//! What the composer draws: one stack with a card and the row under it. The card holds a dock
//! (the queue, a notice, an approval), the attachments and the prompt. An empty prompt sits on one
//! line between Add and Send; with content it takes its own row over them. The row under the card
//! holds the working copy and the chips: context, model, mode, connectors. The slash or mention
//! menu opens over the stack. The host keeps the field's `TextEdit` and decides what each press
//! does through [`Hooks`].

use crate::glass::Float as _;
use std::rc::Rc;

use rune::{ClipboardContent, El, KeyEvent, Shadow, TextEdit, Tx, col, row};
use theme::Tokens;
use theme::icons as i;

pub use super::foot::{
    ComputerChoice, Foot, Mode, OnWorkspace, RepoChoice, StripMenu, Workspace, WorkspaceAct,
    WorktreeChoice,
};
use super::foot::working_copy;
use super::foot::GAP;
use super::foot_fit::{Line, Lines, Name, Row};
use super::selector::ChipRoom;
use super::Attachment;
use super::actions::{add_button, send_button, send_hint};
pub use super::attachments::picture;
use super::attachments::{Chips, attachments, drop_overlay};
pub use super::glyphs::STOP;
pub use super::input::{history_hint, phone_newline};
use super::input::{field, field_font, placeholder_line, resuming_line, suggestion_hint};
use super::menu::{Item, Section};
use super::menu_view::menu_surface;
use super::queue::OnQueue;
use super::talk::{self, Talk};
use crate::overlay::{PANELS, Placement};
use crate::type_::TEXT_XS;
use crate::paint::{pad, shadows};
use crate::pointer::{self, TOUCH_TARGET};

/// The add hook's word for the pointer resting on "Troupe tools": open its submenu, focus stays.
pub const TOOLS_HOVER: &str = "tools-hover";
/// The add hook's word for closing the Troupe tools submenu (another add-menu row was hovered).
pub const TOOLS_CLOSE: &str = "tools-close";

type Edit<S> = Rc<dyn for<'a> Fn(&'a mut S) -> &'a mut TextEdit>;
type Act<S> = Rc<dyn Fn(&mut S, &mut Tx)>;
pub(super) type OnKey<S> = Rc<dyn Fn(&mut S, &KeyEvent, &mut Tx) -> bool>;
type OnPaste<S> = Rc<dyn Fn(&mut S, &ClipboardContent, &mut Tx) -> bool>;
type OnPick<S> = Rc<dyn Fn(&mut S, &Item, &mut Tx)>;
type OnIndex<S> = Rc<dyn Fn(&mut S, usize)>;
pub type OnFlag<S> = Rc<dyn Fn(&mut S, bool)>;
pub type OnAdd<S> = Rc<dyn Fn(&mut S, &str, &mut Tx)>;
type OnWidth<S> = Rc<dyn Fn(&mut S, f32, &mut Tx)>;
pub type OnAttachment<S> = Rc<dyn Fn(&mut S, AttachAct)>;

/// A staged attachment's chip, or a file drag over the composer (`AttachmentPreviewGroup`,
/// `useAttachmentDropZone`).
#[derive(Clone, Debug, PartialEq)]
pub enum AttachAct {
    Remove(usize),
    /// The pointer rests on (true) or leaves an image chip: its hover card.
    Hover(usize, bool),
    /// A tap on an image chip on the phone: the full-screen viewer.
    View(usize),
    /// Files dropped on the composer, from another app.
    Drop(Vec<std::path::PathBuf>),
    /// A file drag enters (true) or leaves the composer.
    DropHover(bool),
}

pub use super::queue::{QueueAct, QueueRow};

/// What the composer's presses and keys do. `edit` reaches the field's model.
pub struct Hooks<S> {
    pub edit: Edit<S>,
    pub send: Act<S>,
    pub cancel: Act<S>,
    /// The field changed: the host reads the trigger again.
    pub changed: Act<S>,
    /// A key while the field has focus, before the editor (the open menu's keys, Escape).
    pub key: OnKey<S>,
    /// ArrowUp and ArrowDown prompt recall, before `key` (`useComposerPromptHistory`); the view
    /// skips it on the phone and while the field is disabled.
    pub history: OnKey<S>,
    /// The composer's laid-out width in points, after layout: below [`NARROW_PX`] it lays the
    /// toolbar out as React's narrow mode does.
    pub measured: OnWidth<S>,
    pub paste: OnPaste<S>,
    pub pick: OnPick<S>,
    pub hover: OnIndex<S>,
    pub back: Act<S>,
    /// The add menu: open it (true) or close it.
    pub add_menu: OnFlag<S>,
    /// The phone's + opens the host's Add to chat sheet instead of the menu.
    pub add_sheet: Act<S>,
    /// An add-menu row: `@`, `/`, `$`, a tool id, or `attach`; `tools` opens the Troupe tools
    /// submenu with focus in it, [`TOOLS_HOVER`] opens it under the pointer, [`TOOLS_CLOSE`]
    /// closes it. The words of [`super::skills`] do so for its submenu.
    pub add: OnAdd<S>,
    /// The agent chip: open its menu (true) or close it.
    pub agent: OnFlag<S>,
    /// An agent menu row, by config id.
    pub pick_agent: OnAdd<S>,
    /// A chat's agent switch: an agent row, the cancel button, Wait or Cancel turn and switch.
    pub switch: super::agent_menu::OnSwitch<S>,
    /// The agent and model selector (`SelectorPanelV2`), when the host draws it.
    pub selector: super::selector::SelectorHooks<S>,
    /// An attachment's presses, and a file drag over the composer.
    pub attachment: OnAttachment<S>,
    pub queue: OnQueue<S>,
    /// The mode chip and the context ring.
    pub control: super::controls::OnControl<S>,
    /// The launcher's Workspace strip (Current checkout, Existing or New worktree).
    pub workspace: OnWorkspace<S>,
    /// The foot row's Connectors menu.
    pub connectors: super::connectors::OnConnectors<S>,
}

impl<S> Clone for Hooks<S> {
    fn clone(&self) -> Self {
        Hooks {
            edit: self.edit.clone(),
            send: self.send.clone(),
            cancel: self.cancel.clone(),
            changed: self.changed.clone(),
            key: self.key.clone(),
            history: self.history.clone(),
            measured: self.measured.clone(),
            paste: self.paste.clone(),
            pick: self.pick.clone(),
            hover: self.hover.clone(),
            back: self.back.clone(),
            add_menu: self.add_menu.clone(),
            add_sheet: self.add_sheet.clone(),
            add: self.add.clone(),
            agent: self.agent.clone(),
            pick_agent: self.pick_agent.clone(),
            switch: self.switch.clone(),
            selector: self.selector.clone(),
            attachment: self.attachment.clone(),
            queue: self.queue.clone(),
            control: self.control.clone(),
            workspace: self.workspace.clone(),
            connectors: self.connectors.clone(),
        }
    }
}

/// The open menu: its rows, the highlighted row and the panel's title (a drilled-in panel).
#[derive(Clone)]
pub struct MenuView {
    pub sections: Vec<Section>,
    pub highlight: usize,
    pub title: Option<String>,
    /// The Explorer folder under the title, relative to the project.
    pub crumb: String,
    pub empty: &'static str,
}

/// Where the composer sits: the launcher's start screen, a running chat, or the phone's card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Start,
    Chat,
    Phone,
}

/// A row of the agent chip's menu.
pub struct AgentChoice {
    pub id: String,
    pub name: String,
    pub picked: bool,
    /// The agent identity behind the row; model rows carry none.
    pub visual: Option<crate::agent_icon::AgentIconData>,
}

pub struct Spec<'a> {
    /// Keys the composer's parts (`{key}-tray`, `{key}-field`, `{key}-send`).
    pub key: String,
    /// A chat's composer (not a launcher's): on the phone Return adds a line, whatever foot it
    /// shows (an empty chat shows the launcher's strip).
    pub chat: bool,
    pub edit: &'a TextEdit,
    pub place: Place,
    /// The prompt shares its line with Add and Send: an empty one, where the pane has the width.
    pub one_row: bool,
    /// The pane is narrower than [`NARROW_PX`]: the mode chip moves into the card and the
    /// working copy drops its branch.
    pub narrow: bool,
    pub busy: bool,
    /// A permission or consent card over the composer waits on the user, with the main action.
    pub card_waits: bool,
    pub disabled: bool,
    /// Nothing can be added or picked: a read-only chat, or one that is starting.
    pub locked: bool,
    pub placeholder: String,
    /// The agent chip's text, when the host shows one.
    pub agent: Option<String>,
    /// The identity behind the chip's glyph.
    pub agent_visual: Option<crate::agent_icon::AgentIconData>,
    /// The agents the chip's menu offers; none, and the chip only reports its press.
    pub agents: Vec<AgentChoice>,
    /// The shared agent-logo resolver and raster cache.
    pub agent_icons: Option<&'a crate::agent_icon::AgentIcons>,
    pub agent_open: bool,
    /// A chat's agent switch; the launcher has none.
    pub switch: Option<super::agent_menu::SwitchView>,
    /// The agent and model selector; when set it replaces the plain agent menu.
    pub selector: Option<super::selector::SelectorSpec<'a>>,
    /// The working copy under the card.
    pub foot: Foot,
    /// The desktop foot row's Connectors menu.
    pub connectors: super::connectors::Connectors,
    pub attachments: &'a [Attachment],
    /// Each attachment's picture, when it has one and it has decoded.
    pub thumbs: Vec<Option<rune::Image>>,
    /// The image chip whose hover card shows.
    pub attachment_hover: Option<usize>,
    /// A file drag is over the composer (`dragActive`): the drop overlay shows.
    pub drop_active: bool,
    pub menu: Option<MenuView>,
    /// A sample's menu: drawn over its composer in the page, whether or not the field has focus.
    pub menu_in_page: bool,
    pub add_open: bool,
    /// `$` calls the skills: the add menu offers it.
    pub skills_by_dollar: bool,
    pub tools_open: bool,
    /// What the teammate that gets the words knows how to do. Empty for everybody else.
    pub skills: super::skills::Skills,
    /// The shared-element id the tray flies under: the launcher's composer and the chat it
    /// starts carry the same one, so the card moves from the start block to the chat's dock.
    pub matched: Option<String>,
    /// The chat's queued prompts, sent top to bottom after the running turn.
    pub queue: Vec<QueueRow>,
    pub queue_open: bool,
    /// The queue's last reorder, said through its polite live region ("Moved to place 2 of 3").
    pub queue_announcement: String,
    /// Whether the chat's agent takes queued prompts into its running turn (Steer keeps it
    /// running); none hides Steer, while the chat cannot take one.
    pub queue_steer_joins_turn: Option<bool>,
    /// The stopped chat reopens, and long enough to say so: a draft still sends (it queues behind
    /// the reopen), and an empty field and Send wait.
    pub resuming: bool,
    /// The recalled prompt's place and the history's length, while one shows ("History 2/6").
    pub history: Option<(usize, usize)>,
    /// The agent's predicted next prompt, drawn on the empty field's first line in the
    /// placeholder's place with the key that takes it: `[suggestion …] [Tab]` (`[Use]`, a
    /// button, on the phone). The placeholder is empty while it shows.
    pub suggestion: Option<String>,
    /// What goes along with the words, close over them: that they begin a new topic, and which message
    /// they answer.
    pub strips: Option<El>,
    /// The words cannot go while the turn runs, so Send stays Stop.
    pub holds: bool,
    /// What is docked at the top of the card, under the queue: a chat's notices, or a phone
    /// launcher's worktree in the making.
    pub prompt: Vec<El>,
    /// A chat's modes, for the mode chip.
    pub mode: Option<super::controls::ModeView>,
    /// A chat's context window, for the ring.
    pub usage: Option<super::controls::UsageView>,
    /// The launcher's agent update action (`AgentUpdateCta`), just before Send.
    pub cta: Option<El>,
    /// A teammate's message box in Crew: its strip, which says who gets the words, stands in the
    /// foot row's place. None in Code.
    pub talk: Option<Talk>,
}

pub const PLACEHOLDER: &str = "Ask anything… (/ for commands, @ for files and chats)";
/// [`PLACEHOLDER`] while `$` calls the skills.
pub const DOLLAR_PLACEHOLDER: &str = "Ask anything… (/ for commands, $ for skills, @ for files and chats)";
pub const PHONE_PLACEHOLDER: &str = "Ask anything…";
/// While a turn runs.
pub const FOLLOW_UP: &str = "Add a follow-up…";

/// The narrow composer's breakpoint, as wide as the composer is.
pub const NARROW_PX: f32 = 400.0;
/// The slash and mention menu's distance to the card.
const MENU_GAP: f32 = 12.0;
/// What the slash and mention menu keeps to the window's top.
const WINDOW_EDGE: f32 = 8.0;

/// `TERMUL_TOOL_ICONS`: a Troupe tool's glyph in the pill, the chip, the + menu and the sheet.
pub fn tool_icon(id: &str) -> &'static rune::Icon {
    match id {
        "browser" => &i::GLOBE,
        "canvas" => &super::glyphs::FRAME,
        "comu" => &i::MONITOR,
        "automations" => &i::CLOCK,
        _ => &i::NETWORK,
    }
}

/// The card's corner. Its buttons are 8 points in from the edge with 8-point corners, so the two
/// curves share a centre.
pub const RADIUS: f32 = 16.0;
/// Between a desktop's card and the row under it.
pub(super) const OVER_FOOT: f32 = 6.0;
/// How high that row is.
pub(super) const FOOT: f32 = 32.0;

/// What it keeps free at each side.
pub(super) fn foot_side(narrow: bool) -> f32 {
    if narrow { 2.0 } else { 6.0 }
}

fn corner(spec: &Spec) -> f32 {
    if spec.talk.is_some() { talk::RADIUS } else { RADIUS }
}

fn surface(t: &Tokens, spec: &Spec, inert: bool, card: El) -> El {
    let c = &t.colors;
    if inert {
        return card.radius(corner(spec)).fill(c.card).border(0.5, c.border);
    }
    card_surface(t, format!("{}-field", spec.key), spec.busy, corner(spec), card)
}

/// The card's surface: the popover ground with a hairline and a small drop. While a turn runs the
/// hairline is blue, the colour of live work, with no glow around it. Keyboard focus in the field
/// keyed `field` shows on the card's own edge.
pub(super) fn card_surface(t: &Tokens, field: String, busy: bool, radius: f32, card: El) -> El {
    let c = &t.colors;
    let card = card.radius(radius).float_fill(t, c.popover).focus_ring_for(field, 1.0, -1.0, c.focus_ring);
    if !busy && crate::glass::on() {
        return crate::glass::lit(t, card);
    }
    if !busy {
        return shadows(card, &t.shadows.shadow_control);
    }
    let live = Shadow { spread: 1.0, color: c.primary.alpha(0.35), ..Shadow::default() };
    let drop = t.shadows.shadow_control.iter().filter(|s| s.blur > 0.0).copied();
    shadows(card, &std::iter::once(live).chain(drop).collect::<Vec<_>>())
}

/// What is attached to the top of the card, over the prompt: the queued prompts, then a notice or
/// an approval.
fn dock<S: 'static>(t: &'static Tokens, spec: &mut Spec, hooks: &Hooks<S>) -> Option<El> {
    let queue = super::queue::QueueSpec { key: &spec.key, rows: &spec.queue, open: spec.queue_open, phone: spec.place == Place::Phone, announcement: &spec.queue_announcement, steer_joins_turn: spec.queue_steer_joins_turn, teammate: spec.talk.as_ref().map(|talk| talk.name.as_str()) };
    let corner = corner(spec);
    let mut parts: Vec<El> = super::queue::queue_panel(t, &queue, &hooks.queue).into_iter().chain(std::mem::take(&mut spec.prompt)).collect();
    // The card does not clip, so the first part's own ground follows its corners.
    if !parts.is_empty() {
        let first = parts.remove(0).corners([corner, corner, 0.0, 0.0]);
        parts.insert(0, first);
    }
    (!parts.is_empty()).then(|| col().key(format!("{}-dock", spec.key)).w_full().children(parts))
}

/// The field with its suggestion. A press anywhere around the text types, as in a text field.
fn prompt<S: 'static>(t: &'static Tokens, spec: &Spec, hooks: &Hooks<S>) -> El {
    let field_key = format!("{}-field", spec.key);
    row()
        .key(format!("{}-row", spec.key))
        .cursor(rune::Cursor::Text)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(field(t, spec, hooks))
                .children(placeholder_line(t, spec))
                .children(waits(spec).then(|| resuming_line(t, spec)))
                .children(spec.suggestion.as_deref().map(|s| suggestion_hint(t, spec, hooks, s, field_font(spec)))),
        )
        .on_press(move |_: &mut S, tx: &mut rune::Tx| tx.focus(field_key.clone(), false))
}

/// The card: the dock, the attachments, the prompt, Add and Send.
fn card<S: 'static>(t: &'static Tokens, spec: &mut Spec, hooks: &Hooks<S>, layer: &mut Vec<El>) -> El {
    let phone = spec.place == Place::Phone;
    let can_send = !spec.disabled && !spec.holds && (!super::doc::js_trim(&spec.edit.text).is_empty() || !spec.attachments.is_empty());
    // Read-only with nothing to act on, unlike a stopped chat with its dock.
    let inert = spec.disabled && spec.prompt.is_empty();
    let card = col().key(format!("{}-card", spec.key)).w_full().children(dock(t, spec, hooks));
    let mut start = row()
        .key(format!("{}-tools-start", spec.key))
        .gap(6.0)
        .items_center()
        .child(add_button(t, spec, hooks, layer));
    if let Some(mode) = shown_mode(spec).filter(|_| spec.narrow) {
        start = start.child(super::controls::mode_chip(t, &spec.key, mode, true, Placement::TopStart, &hooks.control, layer));
    }
    let end = row()
        .key(format!("{}-tools-end", spec.key))
        .shrink()
        .min_w(0.0)
        .gap(8.0)
        .items_center()
        .children(spec.cta.take())
        .children(send_hint(t, spec, can_send))
        .child(send_button(t, spec, can_send, hooks));
    let prompt = prompt(t, spec, hooks);
    let has_strips = spec.strips.is_some();
    let strips = spec.strips.take();
    let over = if spec.one_row {
        strips.into_iter().collect()
    } else {
        let chips = Chips {
            key: &spec.key,
            attachments: spec.attachments,
            thumbs: &spec.thumbs,
            hover: spec.attachment_hover,
            phone,
            disabled: spec.disabled,
        };
        attachments(t, &chips, &hooks.attachment, layer).into_iter().chain(spec.history.map(|h| history_hint(t, &spec.key, h))).chain(strips).collect()
    };
    let parts = Rows {
        key: &spec.key,
        phone,
        one_row: spec.one_row,
        pad: match (phone, spec.attachments.is_empty()) {
            _ if spec.history.is_some() || has_strips => [7.0, 16.0, 4.0, 16.0],
            (true, _) => [12.0, 16.0, 2.0, 16.0],
            (false, true) => [14.0, 16.0, 4.0, 16.0],
            (false, false) => [12.0, 16.0, 4.0, 16.0],
        },
        over,
        prompt,
        start: Some(start),
        end,
    };
    let card = rows(card, parts);
    surface(t, spec, inert, card)
}

/// What a card's rows hold.
pub(super) struct Rows<'a> {
    pub key: &'a str,
    pub phone: bool,
    /// The prompt shares its line with the buttons.
    pub one_row: bool,
    /// Around a prompt on a line of its own.
    pub pad: [f32; 4],
    /// Over the prompt.
    pub over: Vec<El>,
    pub prompt: El,
    pub start: Option<El>,
    pub end: El,
}

/// The prompt between its buttons, or over them.
pub(super) fn rows(card: El, parts: Rows) -> El {
    let edge = if parts.phone { 6.0 } else { 8.0 };
    let toolbar = row().key(format!("{}-toolbar", parts.key)).w_full().items_center();
    if parts.one_row {
        let prompt = parts.prompt.grow(1.0).min_w(0.0).px(4.0);
        return card.children(parts.over).child(toolbar.padding(edge).gap(4.0).children(parts.start).child(prompt).child(parts.end));
    }
    let toolbar = pad(toolbar, [4.0, edge, edge, edge]).justify_between();
    card.children(parts.over).child(pad(parts.prompt.w_full(), parts.pad)).child(toolbar.children(parts.start).child(parts.end))
}

/// The chat reopens and nothing is drafted: the field and Send show the wait.
pub(super) fn waits(spec: &Spec) -> bool {
    spec.resuming && spec.edit.text.is_empty() && spec.attachments.is_empty()
}

/// The chat's modes, where a chip shows them; the phone's are in its model sheet.
fn shown_mode<'a>(spec: &'a Spec) -> Option<&'a super::controls::ModeView> {
    spec.mode.as_ref().filter(|m| !m.modes.is_empty() && spec.place != Place::Phone)
}

/// The model chip: the agent and model selector, or the plain agent menu.
fn model_chip<S: 'static>(t: &'static Tokens, spec: &Spec, room: ChipRoom, hooks: &Hooks<S>, layer: &mut Vec<El>) -> Option<El> {
    if let Some(selector) = &spec.selector {
        let close = hooks.agent.clone();
        return Some(super::selector::selector_chip(t, selector, room, &hooks.selector, move |s: &mut S| close(s, false)));
    }
    let agent = spec.agent.as_ref()?;
    Some(super::agent_menu::agent_chip(t, spec, agent, room.name, hooks, layer))
}

/// The model chip's name, and the effort's width.
fn model_size(spec: &Spec) -> Option<(Name, f32)> {
    match &spec.selector {
        Some(selector) => Some(super::selector::chip_size(selector)),
        None => spec.agent.as_ref().map(|agent| (super::agent_menu::chip_name(spec, agent), 0.0)),
    }
}

/// The row under the card: the working copy at the start, the chips at the end. Its width says
/// which of them show their names (`foot_fit`).
fn foot<S: 'static>(t: &'static Tokens, spec: &Spec, hooks: &Hooks<S>, layer: &mut Vec<El>) -> El {
    let phone = spec.place == Place::Phone;
    let foot_key = format!("{}-foot", spec.key);
    let (height, px, gap, chip_gap) = match (phone, spec.narrow) {
        (true, _) => (36.0, 2.0, 4.0, 4.0),
        (_, true) => (FOOT, foot_side(true), 8.0, 2.0),
        _ => (FOOT, foot_side(false), 16.0, 2.0),
    };
    let copy = working_copy(t, &spec.key, &spec.foot, spec.narrow, phone, spec.locked, &hooks.workspace);
    let ring = spec.usage.as_ref().filter(|u| u.shown());
    let mode = shown_mode(spec).filter(|_| !spec.narrow);
    let model = model_size(spec);
    let connects = !phone && spec.connectors.shown() && !matches!(spec.foot, Foot::Member { .. });
    let quiet_mode = mode.map(super::controls::mode_words).filter(|(_, danger)| !danger);
    let alone = [
        ring.map(super::controls::ring_width),
        mode.filter(|_| quiet_mode.is_none()).map(super::controls::warning_width),
        connects.then(|| super::connectors::button_width(&spec.connectors)),
    ];
    let row_spec = Row {
        place: copy.line(),
        status: copy.status(),
        chips: Line {
            names: quiet_mode.as_ref().map(|(words, _)| Name::chip(words, TEXT_XS, f32::INFINITY, 0.0)).into_iter().chain(model.map(|m| m.0)).collect(),
            fixed: alone.iter().flatten().sum::<f32>() + 3.0 * chip_gap,
        },
        // A narrow pane never shows the effort.
        effort: if spec.narrow { 0.0 } else { model.map_or(0.0, |m| m.1) },
        sides: 2.0 * px,
        gap,
    };
    let measured = row_spec.clone();
    let fit = rune::memo::layout_with(&foot_key, move |[_, _, w, _]| measured.fit(Some(w))).unwrap_or_else(|| row_spec.fit(None));

    let name = |n: usize| fit.chips.get(n).copied().unwrap_or(true);
    let room = ChipRoom { name: name(usize::from(quiet_mode.is_some())), effort: fit.effort && !spec.narrow };
    let model_least = model.map_or(0.0, |(size, _)| size.least(room.name));
    // The agent it names is not running.
    let model = model_chip(t, spec, room, hooks, layer).map(|chip| if spec.resuming || spec.disabled { chip.opacity(0.5) } else { chip });
    let mode_least = quiet_mode.is_some().then(|| row_spec.chips.names[0].least(name(0)));
    let chips_least = row_spec.chips.least(&fit.chips) + if room.effort { row_spec.effort } else { 0.0 };
    let mut chips = row()
        .key(format!("{}-foot-chips", spec.key))
        .items_center()
        .shrink()
        .gap(chip_gap)
        .children(ring.map(|u| super::controls::context_ring(t, &spec.key, u, &hooks.control, layer)))
        .children(model.map(|chip| chip.shrink().min_w(model_least)));
    if let Some(mode) = mode {
        let chip = super::controls::mode_chip(t, &spec.key, mode, quiet_mode.is_none() || name(0), Placement::TopEnd, &hooks.control, layer);
        chips = chips.child(match mode_least {
            Some(least) => chip.shrink().min_w(least),
            None => chip,
        });
    }
    if connects {
        chips = chips.child(super::connectors::button(t, &spec.key, &spec.connectors, &hooks.connectors, layer));
    }

    let mut menus = Vec::new();
    let (picks, place) = copy.draw(&fit.place, fit.short_status, &mut menus);
    // The pickers' menus mount in the window's own layer: a composer in a split pane is clipped to it.
    let mounted = |e: El| menus.into_iter().fold(e, |e, menu| e.portal(PANELS, menu));
    // One line over another keeps a finger's targets apart.
    let height = if fit.lines != Lines::One && (phone || pointer::coarse()) { TOUCH_TARGET } else { height };
    let line = || row().w_full().min_h(height).px(px).gap(gap).items_center();
    let copy_row = |items: Vec<El>| row().gap(GAP).items_center().shrink().children(items);
    if fit.lines != Lines::One {
        let items = picks.items.into_iter().chain(place.items);
        let copy = if fit.lines == Lines::Wrapped {
            copy_row(items.map(|item| row().h(height).items_center().child(item)).collect()).min_w(0.0).flex_wrap()
        } else {
            copy_row(items.collect()).min_w(picks.least + place.least)
        };
        return mounted(col().key(foot_key).w_full().child(line().child(copy)).child(line().justify_end().child(chips.min_w(chips_least))));
    }
    let (start, chips) = if phone {
        (copy_row(picks.items).min_w(picks.least), chips.children(place.items).min_w(chips_least + place.least))
    } else {
        (copy_row(picks.items.into_iter().chain(place.items).collect()).min_w(picks.least + place.least), chips.min_w(chips_least))
    };
    mounted(line().key(foot_key).justify_between().child(start).child(chips))
}

/// The composer: the open menu over the stack, then the stack. The menus' surfaces mount in the
/// window's own layer: a composer in a split pane is clipped to it.
pub fn composer<S: 'static>(t: &'static Tokens, mut spec: Spec, hooks: &Hooks<S>) -> El {
    let mut layer = Vec::new();
    let phone = spec.place == Place::Phone;
    let corner = corner(&spec);
    let card = card(t, &mut spec, hooks, &mut layer);
    let tray = format!("{}-tray", spec.key);
    let stack = match spec.talk.take() {
        Some(talk) => talk::tray(t, tray, card, talk::strip(t, talk.strip, phone)),
        None => {
            // On a phone a teammate's row has only the context ring.
            let empty = phone && matches!(spec.foot, Foot::Member { .. }) && !spec.usage.as_ref().is_some_and(|u| u.shown());
            let foot = (!empty).then(|| foot(t, &spec, hooks, &mut layer));
            col().key(tray).w_full().gap(if phone { 4.0 } else { OVER_FOOT }).child(card).children(foot)
        }
    };
    // `useAttachmentDropZone`: files dragged from another app attach to this composer.
    let stack = if spec.disabled {
        stack
    } else {
        let (drop, hover) = (hooks.attachment.clone(), hooks.attachment.clone());
        stack
            .on_drop_files(move |s: &mut S, files, _| drop(s, AttachAct::Drop(files.to_vec())))
            .on_drop_hover(move |s: &mut S, over, _| hover(s, AttachAct::DropHover(over)))
            .children(spec.drop_active.then(|| drop_overlay(t, &spec.key, corner)))
    };
    let stack = match &spec.matched {
        Some(id) => stack.matched(id.as_str()),
        None => stack,
    };
    let measured = hooks.measured.clone();
    let mut host = col()
        .key(spec.key.clone())
        .w_full()
        .on_layout_tx(move |s: &mut S, rect, tx| measured(s, rect[2], tx));
    host = host.children(spec.selector.as_ref().and_then(|s| super::selector::handoff_line(t, s)));
    // It answers the field's keys: with focus elsewhere it would lie over other panes and stay.
    if let Some(menu) = spec.menu.as_ref().filter(|_| spec.menu_in_page || (spec.edit.focused && !spec.disabled)) {
        let over = menu_surface(t, &spec.key, menu, hooks);
        let tray = format!("{}-tray", spec.key);
        // As wide as the card and over it, in the window's layer too, no taller than the room there.
        let laid_out = if spec.menu_in_page { None } else { rune::memo::window_layout_with(&tray, |[_, y, w, _]| (y, w)) };
        match laid_out {
            Some((y, w)) => {
                let room = (y - MENU_GAP - WINDOW_EDGE).max(0.0);
                layer.push(over.w(w).max_h(room).anchored(tray, rune::Side::Top, rune::Align::Start, MENU_GAP).anchored_margin(0.0));
            }
            // Not laid out yet, or a sample.
            None => {
                let over = over.pin(Some(0.0), None, Some(0.0), Some(MENU_GAP));
                host = host.child(row().key(format!("{}-menu-host", spec.key)).w_full().h(0.0).child(over));
            }
        }
    }
    layer.into_iter().fold(host.child(stack), |host, menu| host.portal(PANELS, menu))
}
