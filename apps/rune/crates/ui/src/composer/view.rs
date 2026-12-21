//! What the composer draws (`ChatInputBar` and the launcher's composer, Composer V2): the tray
//! with its raised card (the attachment row, the field, the toolbar with Add, the agent chip
//! and Send) and the foot row (the working copy and Connectors), with the slash or mention menu
//! over the tray (`composer-menu.tsx`). The host keeps the field's `TextEdit` and decides what
//! each press does through [`Hooks`].

use crate::overlay::FieldMenu as _;
use std::rc::Rc;

use rune::{ClipboardContent, El, KeyEvent, PillStyle, TextEdit, Tx, col, el, icon, row, text, text_input};
use theme::Tokens;
use theme::icons as i;

use super::field::pill_of;
pub use super::foot::{
    ComputerChoice, Foot, Mode, OnWorkspace, RepoChoice, StripMenu, Workspace, WorkspaceAct,
    WorktreeChoice,
};
use super::foot::{phone_strip, worktree};
use super::menu::{Item, Row, Section};
use super::{Attachment, Pill};
use crate::overlay::{HoverCard, Menu, MenuItem, Placement};

/// The add hook's word for the pointer resting on "Troupe tools": open its submenu, focus stays.
pub const TOOLS_HOVER: &str = "tools-hover";
/// The add hook's word for closing the Troupe tools submenu (another add-menu row was hovered).
pub const TOOLS_CLOSE: &str = "tools-close";
use crate::paint::{pad, shadows};
use crate::type_::sans;
use crate::{Button, ButtonSize, ButtonVariant};

type Edit<S> = Rc<dyn for<'a> Fn(&'a mut S) -> &'a mut TextEdit>;
type Act<S> = Rc<dyn Fn(&mut S, &mut Tx)>;
type OnKey<S> = Rc<dyn Fn(&mut S, &KeyEvent, &mut Tx) -> bool>;
type OnPaste<S> = Rc<dyn Fn(&mut S, &ClipboardContent, &mut Tx) -> bool>;
type OnPick<S> = Rc<dyn Fn(&mut S, &Item, &mut Tx)>;
type OnIndex<S> = Rc<dyn Fn(&mut S, usize)>;
type OnFlag<S> = Rc<dyn Fn(&mut S, bool)>;
type OnAdd<S> = Rc<dyn Fn(&mut S, &str, &mut Tx)>;
type OnWidth<S> = Rc<dyn Fn(&mut S, f32, &mut Tx)>;
use super::queue::OnQueue;
type OnAttachment<S> = Rc<dyn Fn(&mut S, AttachAct)>;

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
    /// A press around the field or on the one-line body's empty area: the composer opens and the
    /// field takes focus (`useComposerFold`'s `onMouseDown`).
    pub open: Act<S>,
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
    /// The field's laid-out width in points, after layout. Prompt recall reads it to tell a
    /// soft-wrapped line from the first and last visual line.
    pub field_width: OnWidth<S>,
    pub paste: OnPaste<S>,
    pub pick: OnPick<S>,
    pub hover: OnIndex<S>,
    pub back: Act<S>,
    /// The add menu: open it (true) or close it.
    pub add_menu: OnFlag<S>,
    /// The phone's + opens the host's Add to chat sheet instead of the menu.
    pub add_sheet: Act<S>,
    /// An add-menu row: `@`, `/`, a tool id, or `attach`; `tools` opens the Troupe tools
    /// submenu with focus in it, [`TOOLS_HOVER`] opens it under the pointer, [`TOOLS_CLOSE`]
    /// closes it.
    pub add: OnAdd<S>,
    /// The agent chip: open its menu (true) or close it.
    pub agent: OnFlag<S>,
    /// An agent menu row, by config id.
    pub pick_agent: OnAdd<S>,
    /// A chat's agent switch: an agent row, the cancel button, Wait or Cancel turn and switch.
    pub switch: super::agent_menu::OnSwitch<S>,
    /// The agent and model selector (`SelectorPanelV2`), when the host draws it.
    pub selector: super::selector::SelectorHooks<S>,
    /// The account chips' presses.
    pub account: super::account_chip::OnAccount<S>,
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
            open: self.open.clone(),
            cancel: self.cancel.clone(),
            changed: self.changed.clone(),
            key: self.key.clone(),
            history: self.history.clone(),
            measured: self.measured.clone(),
            field_width: self.field_width.clone(),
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
            account: self.account.clone(),
            attachment: self.attachment.clone(),
            queue: self.queue.clone(),
            control: self.control.clone(),
            workspace: self.workspace.clone(),
            connectors: self.connectors.clone(),
        }
    }
}

/// The open menu: its rows, the highlighted row and the panel's title (a drilled-in panel).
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

/// The docked chat composer opens on focus (`useComposerFold`): one line at rest (`+`, the
/// mode glyph, the field, the model name, the ring and Send), two rows while its field has
/// focus or it holds a draft. Off for the launcher and the phone, which always show two rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fold {
    Off,
    Rest,
    Open,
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
    pub fold: Fold,
    /// The pane is narrower than [`NARROW_PX`]: React's narrow composer (no docked fold, the
    /// model chip scrolling in the toolbar's remaining width) so Send stays inside the card.
    pub narrow: bool,
    pub busy: bool,
    pub disabled: bool,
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
    /// The Claude, Codex or Antigravity account chip of the agent the composer runs.
    pub accounts: Vec<super::account_chip::AccountChipView>,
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
    pub add_open: bool,
    pub tools_open: bool,
    /// The shared-element id the tray flies under: the launcher's composer and the chat it
    /// starts carry the same one, so the card moves from the start block to the chat's dock.
    pub matched: Option<String>,
    /// The chat's queued prompts, sent top to bottom after the running turn.
    pub queue: Vec<QueueRow>,
    pub queue_open: bool,
    /// The queue's last reorder, said through its polite live region ("Moved to place 2 of 3").
    pub queue_announcement: String,
    /// The chat's agent takes queued prompts into its running turn (Steer keeps it running).
    pub queue_steer_joins_turn: bool,
    /// The recalled prompt's place and the history's length, while one shows ("History 2/6").
    pub history: Option<(usize, usize)>,
    /// The agent's predicted next prompt, drawn on the empty field's first line in the
    /// placeholder's place with the key that takes it: `[suggestion …] [Tab]` (`[Use]`, a
    /// button, on the phone). The placeholder is empty while it shows.
    pub suggestion: Option<String>,
    /// The approval the chat waits on (`PermissionPrompt`), drawn under the queue.
    pub prompt: Option<El>,
    /// A chat's modes, for the chip right of `+`.
    pub mode: Option<super::controls::ModeView>,
    /// A chat's context window, for the ring.
    pub usage: Option<super::controls::UsageView>,
    /// The launcher's agent update action (`AgentUpdateCta`): left of the agent chip, and on
    /// the phone just before Send.
    pub cta: Option<El>,
}

pub const PLACEHOLDER: &str = "Ask anything… (/ for commands, @ for files and chats)";
pub const PHONE_PLACEHOLDER: &str = "Ask anything…";

/// React's narrow composer breakpoint (`NARROW_PANE_PX`): a pane narrower than this drops the
/// docked fold and lets the model chip scroll, so the prompt and Send keep the card's width.
pub const NARROW_PX: f32 = 400.0;

/// A Troupe tool's glyph (`TERMUL_TOOL_ICONS`).
/// `TERMUL_TOOL_ICONS`: a Troupe tool's glyph in the pill, the chip, the + menu and the sheet.
pub fn tool_icon(id: &str) -> &'static rune::Icon {
    match id {
        "browser" => &i::GLOBE,
        "canvas" => &i::CANVAS,
        "comu" => &i::MONITOR,
        "automations" => &i::CALENDAR_CLOCK,
        _ => &i::BOT,
    }
}

fn pill_look(t: &Tokens, id: &str) -> PillStyle {
    let c = &t.colors;
    let glyph: &'static rune::Icon = match pill_of(id) {
        Some(Pill::Skill { .. }) => &i::SPARKLES,
        Some(Pill::Command { .. }) => &i::TERMINAL,
        Some(Pill::File { abs_path, .. }) if abs_path.ends_with('/') => &i::FOLDER,
        Some(Pill::File { .. }) => &i::FILE_TEXT,
        Some(Pill::Context { .. } | Pill::Conversation { .. }) => &i::MESSAGE_SQUARE,
        Some(Pill::Tool { id }) => tool_icon(&id),
        Some(Pill::Note { .. }) => &i::NOTE,
        Some(Pill::Canvas { .. }) => &i::LAYERS,
        None => &i::FILE_TEXT,
    };
    // `CanvasChip`: primary ink on a primary/10 tint.
    if matches!(pill_of(id), Some(Pill::Canvas { .. })) {
        return PillStyle::default().bg(c.primary.alpha(0.1)).fg(c.primary).icon(glyph);
    }
    let ink = if matches!(pill_of(id), Some(Pill::Skill { .. })) {
        c.primary
    } else {
        c.foreground
    };
    PillStyle::default().bg(c.muted).fg(ink).icon(glyph)
}

/// The desktop composer field's text style (14 px on a 22.75 line). Prompt recall measures
/// soft wraps with this same style.
pub fn chat_field_style() -> rune::TextStyle {
    sans(14.0, 400.0, 22.75)
}

fn field<S: 'static>(t: &'static Tokens, spec: &Spec, hooks: &Hooks<S>) -> El {
    let c = &t.colors;
    // The editor's min and max height (`CHAT_START_INPUT_*`, 26 to 78 in a chat,
    // `COMPOSER_PHONE_INPUT_*`); 14 px text on 1.625 lines, 16 px on the phone.
    // Opens on focus: up to six lines (`COMPOSER_FOLD_MAX_HEIGHT`).
    let (min_h, max_h, font) = match (spec.place, spec.fold, spec.narrow) {
        (Place::Start, ..) => (40.0, 160.0, chat_field_style()),
        // React keeps the docked composer's six-line cap on a narrow pane even though it
        // never folds there (`dockedFold`, not `foldEnabled`), so a draft grows the same way.
        (Place::Chat, _, true) => (26.0, 22.75 * 6.0, chat_field_style()),
        (Place::Chat, Fold::Off, _) => (26.0, 78.0, chat_field_style()),
        (Place::Chat, _, _) => (26.0, 22.75 * 6.0, chat_field_style()),
        (Place::Phone, ..) => (24.0, 120.0, sans(16.0, 400.0, 24.0)),
    };
    let (edit, change, key, paste, submit, field_width) = (
        hooks.edit.clone(),
        hooks.changed.clone(),
        field_keys(spec, hooks),
        hooks.paste.clone(),
        hooks.send.clone(),
        hooks.field_width.clone(),
    );
    let input = text_input(spec.edit, font)
        .key(format!("{}-field", spec.key))
        .label("Message")
        .placeholder(spec.placeholder.clone(), c.muted_foreground)
        .color(c.foreground)
        .w_full()
        .pill_style(move |id| pill_look(t, id))
        .on_edit_menu(rune::edit_access(move |s: &mut S| edit(s)))
        .on_input_change(move |s: &mut S, tx| change(s, tx))
        .on_input_key(move |s: &mut S, k, tx| key(s, k, tx))
        .on_input_paste(move |s: &mut S, content, tx| paste(s, content, tx))
        .on_submit(move |s: &mut S, tx| submit(s, tx))
        .on_layout_tx(move |s: &mut S, rect, tx| field_width(s, rect[2], tx))
        .disabled(spec.disabled);
    // React's placeholder is one line, clipped with an ellipsis (`::before` out of flow,
    // `white-space: nowrap; text-overflow: ellipsis`); a wrapped field would instead wrap the
    // hint over several lines, a character or two per line in a narrow pane. The field is
    // unwrapped only while it is empty, so typed text keeps its soft wrapping.
    let input = if spec.edit.text.is_empty() { input.nowrap() } else { input };
    rune::auto_grow(input, 1, 8).min_h(min_h).max_h(max_h)
}

/// The field's keys before the editor, in `ChatInputBar.handleKeyDown`'s order: prompt recall
/// (off on the phone), the host's keys (the open menu, Escape), then on a phone chat a plain
/// Return adds a new line, as a soft keyboard has no Shift+Return; only Send sends there.
fn field_keys<S: 'static>(spec: &Spec, hooks: &Hooks<S>) -> OnKey<S> {
    let recall = spec.place != Place::Phone && !spec.disabled;
    let phone_chat = spec.place == Place::Phone && spec.chat;
    let (history, key, edit, change) = (hooks.history.clone(), hooks.key.clone(), hooks.edit.clone(), hooks.changed.clone());
    Rc::new(move |s: &mut S, k: &KeyEvent, tx: &mut Tx| {
        if recall && history(s, k, tx) {
            return true;
        }
        if key(s, k, tx) {
            return true;
        }
        if phone_chat && phone_newline(k) {
            let shifted = KeyEvent { key: rune::Key::Enter, mods: rune::Mods { shift: true, ..k.mods } };
            edit(s).key_in(&shifted, None);
            change(s, tx);
            return true;
        }
        false
    })
}

/// A Return the phone turns into a new line: no Shift (already one), Cmd or Ctrl (they send).
pub fn phone_newline(k: &KeyEvent) -> bool {
    k.key == rune::Key::Enter && !k.mods.shift && !k.mods.cmd && !k.mods.ctrl
}

/// `ComposerHistoryHint`: "History 2/6" over the field while a recalled prompt shows, a 12/16
/// muted caption.
fn history_hint(t: &Tokens, key: &str, (index, total): (usize, usize)) -> El {
    pad(row().key(format!("{key}-history")).w_full(), [10.0, 18.0, 0.0, 18.0])
        .live_region(rune::LiveRegion::Polite)
        .child(text(format!("History {index}/{total}")).font(sans(12.0, 400.0, 16.0)).color(t.colors.muted_foreground))
}

/// `ComposerSuggestionHint`: the agent's predicted next prompt over the empty field's first
/// line, in the placeholder's place, then the key that takes it: `[suggestion …] [Tab]`. One
/// line: a long suggestion ends in an ellipsis and the key stays in view. The phone has no Tab
/// key: there the key is a `Use` button that takes the suggestion through the host's Tab, so
/// both fill the field the same way and neither sends. Out of flow, it never moves the caret
/// or grows the field; screen readers hear it once, as a sentence.
fn suggestion_hint<S: 'static>(t: &Tokens, spec: &Spec, hooks: &Hooks<S>, text_value: &str, font: rune::TextStyle) -> El {
    let c = &t.colors;
    let phone = spec.place == Place::Phone;
    let spoken = format!("Suggestion: {text_value}. {}", if phone { "Use it with the Use button." } else { "Press Tab to use it." });
    // On the phone the row is the Use button's 44 points tall, centred on the 24-point line.
    let (top, min_h) = if phone { (-10.0, 44.0) } else { (0.0, 0.0) };
    let line = row()
        .key(format!("{}-suggestion", spec.key))
        .absolute(0.0, top)
        .min_h(min_h)
        .w_full()
        .items_center()
        .gap(6.0)
        .live_region(rune::LiveRegion::Polite)
        .label(spoken)
        .child(text(text_value.to_owned()).font(font).color(c.muted_foreground).single_line().truncate().shrink().min_w(0.0));
    if !phone {
        return line.child(crate::base::kbd::kbd(t, "Tab"));
    }
    let key = hooks.key.clone();
    let tab = KeyEvent { key: rune::Key::Tab, mods: rune::Mods::default() };
    // Phone floor (DESIGN.md): 15px text and a 44-point tap target. The chip stays small; the
    // pressable box around it is 44 by 44, centred on the field's line (the overlay is out of
    // flow, so the field does not grow).
    let chip = pad(row(), [0.0, 8.0, 0.0, 8.0])
        .radius(6.0)
        .border(1.0, c.border)
        .child(text("Use").font(sans(15.0, 500.0, 24.0)).color(c.foreground));
    let use_button = row()
        .key(format!("{}-suggestion-use", spec.key))
        .min_h(44.0)
        .min_w(44.0)
        .center()
        .child(chip)
        .role("button")
        .label("Use suggestion")
        .focusable(!spec.disabled)
        .on_press(move |s: &mut S, tx: &mut rune::Tx| {
            key(s, &tab, tx);
        });
    line.child(use_button)
}

fn send_button<S: 'static>(t: &'static Tokens, spec: &Spec, can_send: bool, hooks: &Hooks<S>) -> El {
    let phone = spec.place == Place::Phone;
    let size = if phone { 36.0 } else { 32.0 };
    let key = format!("{}-send", spec.key);
    if spec.busy && !can_send {
        let cancel = hooks.cancel.clone();
        return Button::icon_only(&i::SQUARE, "Cancel turn", ButtonSize::IconSm)
            .variant(ButtonVariant::Composer)
            .build(t)
            .key(key)
            .w(size)
            .h(size)
            .on_press(move |s: &mut S, tx: &mut rune::Tx| cancel(s, tx));
    }
    let send = hooks.send.clone();
    let label = if spec.busy { "Queue message" } else { "Send message" };
    Button::icon_only(&i::ARROW_UP, label, ButtonSize::IconSm)
        .variant(ButtonVariant::Composer)
        .disabled(!can_send)
        .build(t)
        .key(key)
        .w(size)
        .h(size)
        .on_press(move |s: &mut S, tx: &mut rune::Tx| send(s, tx))
}

fn add_button<S: 'static>(t: &'static Tokens, spec: &Spec, hooks: &Hooks<S>, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    if spec.place == Place::Phone {
        // Composer V2 phone (Paper "2.6b"): a 36-point ghost button with a 20-point glyph.
        let sheet = hooks.add_sheet.clone();
        return row()
            .key(format!("{}-add", spec.key))
            .w(36.0)
            .h(36.0)
            .center()
            .radius(10.0)
            .role("button")
            .label("Add to chat")
            .focusable(!spec.disabled)
            // The ghost button's wash (`secondary` is the card's own fill in dark themes): one on
            // hover, a second stacked under a press.
            .hover(c.foreground.alpha(crate::base::button::GHOST_HOVER))
            .press(c.foreground.alpha(crate::base::button::GHOST_PRESS))
            .hover_group()
            .child(icon(&i::PLUS, 20.0).color(c.muted_foreground).group_color(c.foreground))
            .on_press(move |s: &mut S, tx: &mut rune::Tx| sheet(s, tx));
    }
    let open = hooks.add_menu.clone();
    let trigger = row()
        .key(format!("{}-add", spec.key))
        .w(32.0)
        .h(32.0)
        .center()
        .radius(8.0)
        .role("button")
        .label("Add to chat")
        .focusable(!spec.disabled)
        .hover(c.foreground.alpha(crate::base::button::GHOST_HOVER))
        .press(c.foreground.alpha(crate::base::button::GHOST_PRESS))
        .hover_group()
        .child(icon(&i::PLUS, 16.0).color(c.muted_foreground).group_color(c.foreground))
        .on_press(move |s: &mut S| open(s, true));
    let pick = |id: &'static str| {
        let add = hooks.add.clone();
        move |s: &mut S, tx: &mut Tx| add(s, id, tx)
    };
    let mut tools = Menu::new(format!("{}-tools", spec.key))
        .label("Ask the agent to use")
        .width(256.0)
        .open(spec.tools_open)
        // Resting on another row of the add menu closes it.
        .on_close({
            let add = hooks.add.clone();
            move |s: &mut S| add(s, TOOLS_CLOSE, &mut Tx::default())
        });
    for tool in super::wire::TOOLS {
        tools = tools.item(
            MenuItem::new(tool.label)
                .icon(tool_icon(tool.id))
                .description(tool.description)
                .on_select_tx(pick(tool.id)),
        );
    }
    let close = hooks.add_menu.clone();
    Menu::new(format!("{}-add-menu", spec.key))
        .name("Add to chat")
        .width(224.0)
        .placement(Placement::TopStart)
        .item(
            MenuItem::new("Add files or photos")
                .icon(&i::PAPERCLIP)
                .on_select_tx(pick("attach")),
        )
        .item(MenuItem::new("Mention").icon(&i::AT_SIGN).shortcut("@").on_select_tx(pick("@")))
        .item(MenuItem::new("Slash commands").icon(&i::TERMINAL).shortcut("/").on_select_tx(pick("/")))
        .separator()
        .item(
            MenuItem::new("Troupe tools")
                .icon(&i::WRENCH)
                .disabled(spec.disabled)
                .submenu(tools)
                .on_select_tx(pick("tools"))
                // The pointer opens it without taking focus into it, as Radix's `SubTrigger`.
                .on_hover_open(pick(TOOLS_HOVER)),
        )
        .open(spec.add_open)
        .on_close(move |s: &mut S| close(s, false))
        .build(t, layer, trigger)
}

/// A picture `w` by `h` points at most, its aspect kept; a muted box until it decodes.
pub fn picture(image: Option<&rune::Image>, w: f32, h: f32) -> El {
    let Some((image, [iw, ih])) = image.and_then(|i| i.size().map(|n| (i, n))) else {
        return el().w(w).h(h);
    };
    let scale = (w / iw.max(1) as f32).min(h / ih.max(1) as f32);
    el().w(iw as f32 * scale).h(ih as f32 * scale).pixels(image.pixels())
}

/// `AttachmentPreviewGroup`: a chip per staged attachment (32 points, a 20-point picture or a
/// file glyph, the name, remove). An image chip shows its picture in a hover card on the
/// desktop and opens the full-screen viewer on a tap on the phone.
fn attachments<S: 'static>(t: &'static Tokens, spec: &Spec, hooks: &Hooks<S>, layer: &mut Vec<El>) -> Option<El> {
    if spec.attachments.is_empty() {
        return None;
    }
    let c = &t.colors;
    let phone = spec.place == Place::Phone;
    let chips: Vec<El> = spec.attachments.iter().enumerate().map(|(n, a)| {
        let thumb = spec.thumbs.get(n).cloned().flatten();
        let has_picture = a.has_preview();
        let name = a.chip_name();
        let label = super::attach::aria_label(a.name());
        let lead = if has_picture {
            row()
                .w(20.0)
                .h(20.0)
                .center()
                .radius(4.0)
                .fill(c.background)
                .clip_rounded(4.0)
                .child(picture(thumb.as_ref(), 20.0, 20.0))
        } else {
            let glyph = if super::attach::is_image_mime(match a {
                Attachment::Image { mime_type, .. } | Attachment::FileRef { mime_type, .. } | Attachment::FileEmbed { mime_type, .. } => mime_type,
            }) {
                &i::IMAGE_ICON
            } else {
                &i::FILE_TEXT
            };
            row().w(20.0).h(20.0).center().radius(4.0).fill(c.background).child(icon(glyph, 12.0).color(c.muted_foreground))
        };
        let mut info = row()
            .key("info")
            .gap(6.0)
            .items_center()
            .min_w(0.0)
            .child(lead)
            .child(
                text(name.clone())
                    .font(sans(if phone { 15.0 } else { 12.0 }, 500.0, 16.0))
                    .color(c.foreground)
                    .truncate()
                    .max_w(160.0),
            );
        if has_picture {
            info = info.role("button").label(label.clone());
            if phone {
                // A 44-point tap target on the phone (DESIGN.md).
                info = info.min_h(44.0).min_w(44.0);
                let open = hooks.attachment.clone();
                info = info.on_press(move |s: &mut S| open(s, AttachAct::View(n)));
            }
        }
        let info = if has_picture && !phone {
            let hover = hooks.attachment.clone();
            let mut card = HoverCard::new(format!("{}-attachment-{n}-preview", spec.key), info)
                .placement(Placement::Top)
                .open(spec.attachment_hover == Some(n))
                .on_toggle(move |s: &mut S, on| hover(s, AttachAct::Hover(n, on)));
            card = card.child(row().w_full().h(128.0).center().child(picture(thumb.as_ref(), 222.0, 128.0)));
            card.build(t, layer)
        } else {
            info
        };
        let remove = hooks.attachment.clone();
        let remove_size = if phone { 44.0 } else { 20.0 };
        row()
            .key(format!("{}-attachment-{n}", spec.key))
            .h(if phone { 44.0 } else { 32.0 })
            .pl(8.0)
            .pr(4.0)
            .gap(6.0)
            .items_center()
            .radius(8.0)
            .fill(c.muted)
            .help(a.name().to_owned())
            .child(info)
            .child(
                row()
                    .key("remove")
                    .w(remove_size)
                    .h(remove_size)
                    .center()
                    .role("button")
                    .label(format!("Remove {label}"))
                    .focusable(!spec.disabled)
                    .child(icon(&i::X, 12.0).color(c.muted_foreground))
                    .on_press(move |s: &mut S| remove(s, AttachAct::Remove(n))),
            )
    }).collect();
    Some(
        row()
            .key(format!("{}-attachments", spec.key))
            .w_full()
            .gap(6.0)
            .pt(10.0)
            .px(10.0)
            .flex_wrap()
            .children(chips),
    )
}

/// `ComposerDropOverlay`: over the tray while a file drag is on it.
fn drop_overlay(t: &Tokens, key: &str, radius: f32) -> El {
    let c = &t.colors;
    row()
        .key(format!("{key}-drop-overlay"))
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .gap(8.0)
        .radius(radius)
        .border(2.0, c.primary.alpha(0.6))
        .fill(c.background.alpha(0.8))
        .child(icon(&i::PAPERCLIP, 16.0).color(c.foreground))
        .child(text("Drop files to attach").font(sans(14.0, 500.0, 20.0)).color(c.foreground))
}

fn menu_row<S: 'static>(t: &'static Tokens, key: &str, n: usize, item: &Item, lit: bool, hooks: &Hooks<S>) -> El {
    let c = &t.colors;
    let (glyph, tint, drill): (Option<&'static rune::Icon>, _, bool) = match &item.row {
        Row::Skill(_) => (Some(&i::SPARKLES), c.primary, false),
        Row::Command { .. } => (Some(&i::TERMINAL), c.muted_foreground, false),
        Row::Notes | Row::Note(_) => (
            Some(&i::NOTE),
            c.muted_foreground,
            matches!(item.row, Row::Notes),
        ),
        Row::Conversations | Row::Chat(_) => (
            Some(&i::MESSAGE_SQUARE),
            c.muted_foreground,
            matches!(item.row, Row::Conversations),
        ),
        Row::Explorer => (Some(&i::FOLDER), c.muted_foreground, true),
        Row::Canvas => (Some(&i::CANVAS), c.muted_foreground, true),
        Row::CanvasLayer(_) => (Some(&i::LAYERS), c.muted_foreground, false),
        Row::Dir(_) => (Some(&i::FOLDER), c.muted_foreground, true),
        Row::UseFolder(_) => (Some(&i::FOLDER), c.muted_foreground, false),
        Row::File(_) => (Some(&i::FILE), c.muted_foreground, false),
        Row::Config { .. } | Row::Mode { .. } => (Some(&i::SLIDERS), c.muted_foreground, false),
    };
    let dimmed = matches!(&item.row, Row::Dir(e) | Row::File(e) if e.ignored);
    let tile = matches!(item.row, Row::Conversations | Row::Notes | Row::Explorer | Row::Canvas);
    let mut e = row()
        .key(format!("{key}-row-{n}"))
        .w_full()
        .min_h(44.0)
        .px(8.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .role("option");
    if lit {
        e = e.fill(c.foreground.alpha(0.06));
    }
    if let Some(g) = glyph {
        let glyph = icon(g, 14.0).color(if tile { c.foreground } else { tint });
        e = e.child(if tile {
            row().w(24.0).h(24.0).center().radius(6.0).fill(c.muted).child(glyph)
        } else {
            glyph
        });
    }
    e = e.child(
        text(item.label.clone())
            .font(sans(12.0, 500.0, 16.0))
            .color(if dimmed { c.muted_foreground } else { c.foreground })
            .truncate(),
    );
    if let Row::Command { hint: Some(hint), .. } = &item.row {
        e = e.child(
            text(hint.clone())
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .truncate(),
        );
    }
    if let Some(d) = &item.description {
        e = e.child(
            text(d.clone())
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .truncate()
                .shrink()
                .grow(1.0),
        );
    } else {
        e = e.child(el().grow(1.0));
    }
    if let Row::Chat(chat) = &item.row {
        e = e.child(
            text(format!("{} · {}", chat.agent.as_deref().unwrap_or("Agent"), chat.age))
                .key(format!("{key}-row-{n}-meta"))
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground),
        );
    }
    if item.row.selected() {
        e = e.child(icon(&i::CHECK, 14.0).color(c.foreground));
    }
    if drill {
        e = e.child(icon(&i::CHEVRON_RIGHT, 14.0).color(c.muted_foreground));
    }
    let (pick, hover, picked) = (hooks.pick.clone(), hooks.hover.clone(), item.clone());
    e.on_press(move |s: &mut S, tx: &mut rune::Tx| pick(s, &picked, tx))
        .on_hover(move |s: &mut S| hover(s, n))
}

fn menu_surface<S: 'static>(t: &'static Tokens, key: &str, menu: &MenuView, hooks: &Hooks<S>) -> El {
    let c = &t.colors;
    let mut list = col()
        .key(format!("{key}-list"))
        .w_full()
        .max_h(256.0)
        .scroll(rune::ScrollSpec { stick_bottom: false });
    let mut n = 0;
    for (s, section) in menu.sections.iter().enumerate() {
        let mut group = col().key(format!("{key}-section-{s}")).w_full();
        if let Some(h) = &section.heading {
            group = group.child(pad(
                text(h.clone()).font(sans(12.0, 500.0, 16.0)).color(c.muted_foreground),
                [8.0, 8.0, 4.0, 8.0],
            ));
        }
        if let Some(notice) = &section.notice {
            group = group.child(pad(
                text(notice.clone()).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground),
                [6.0, 8.0, 6.0, 8.0],
            ));
        }
        for item in &section.items {
            group = group.child(menu_row(t, key, n, item, n == menu.highlight, hooks));
            n += 1;
        }
        list = list.child(group);
    }
    if n == 0 && menu.sections.iter().all(|s| s.notice.is_none()) {
        list = list.child(pad(
            text(menu.empty).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground),
            [6.0, 8.0, 6.0, 8.0],
        ));
    }
    let mut surface = crate::overlay::popover_surface(
        t,
        pad(col().key(format!("{key}-menu")).role("listbox").w_full(), [4.0; 4]),
        12.0,
    );
    if let Some(title) = &menu.title {
        let back = hooks.back.clone();
        surface = surface.child(
            row()
                .key(format!("{key}-menu-back"))
                .min_h(44.0)
                .px(8.0)
                .gap(6.0)
                .items_center()
                .role("button")
                .label("Back")
                .child(icon(&i::CHEVRON_LEFT, 12.0).color(c.foreground))
                .child(text(title.clone()).font(sans(12.0, 600.0, 16.0)).color(c.foreground))
                .child(
                    text(menu.crumb.clone())
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.muted_foreground)
                        .truncate()
                        .shrink(),
                )
                .on_press(move |s: &mut S, tx: &mut rune::Tx| back(s, tx)),
        );
    }
    surface.child(list)
}

/// The composer: the open menu over the tray, then the tray, with the add menu's surface
/// anchored out of flow (no ancestor of a composer clips).
pub fn composer<S: 'static>(t: &'static Tokens, mut spec: Spec, hooks: &Hooks<S>) -> El {
    let mut layer = Vec::new();
    let layer = &mut layer;
    let c = &t.colors;
    let can_send = !spec.disabled && (!super::doc::js_trim(&spec.edit.text).is_empty() || !spec.attachments.is_empty());
    let rest = spec.fold == Fold::Rest;
    // Opens on focus, open: 16 above the field, 18 left, 14 right, 10 above the toolbar.
    let (row_pad, toolbar_pad) = match (spec.place, spec.fold) {
        (Place::Start, _) => ([12.0, 8.0, 4.0, 14.0], [0.0, 8.0, 8.0, 8.0]),
        (Place::Chat, Fold::Off) => ([16.0, 10.0, 10.0, 18.0], [0.0, 8.0, 8.0, 8.0]),
        (Place::Chat, Fold::Open) => ([16.0, 14.0, 10.0, 18.0], [0.0, 8.0, 8.0, 8.0]),
        (Place::Chat, Fold::Rest) => ([0.0; 4], [8.0; 4]),
        (Place::Phone, _) => ([11.0, 14.0, 2.0, 16.0], [0.0, 6.0, 6.0, 4.0]),
    };
    let input_row = pad(row().key(format!("{}-row", spec.key)).gap(4.0).items_start(), row_pad)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(field(t, &spec, hooks))
                .children(spec.suggestion.as_deref().map(|s| suggestion_hint(t, &spec, hooks, s, field_font(&spec)))),
        );
    // At rest the row is the toolbar's middle, between its two groups.
    let input_row = if rest { input_row.grow(1.0).min_w(0.0) } else { input_row.w_full() };
    // The row around the field reads as the field: a press there types, so the I-beam, not a hand.
    let input_row = input_row.cursor(rune::Cursor::Text);
    let input_row = if spec.fold == Fold::Off {
        let field_key = format!("{}-field", spec.key);
        input_row.on_press(move |_: &mut S, tx: &mut rune::Tx| tx.focus(field_key.clone(), false))
    } else {
        let open = hooks.open.clone();
        input_row.on_press(move |s: &mut S, tx: &mut rune::Tx| open(s, tx))
    };
    let ring = spec.usage.as_ref().filter(|u| u.shown()).map(|u| super::controls::context_ring(t, &spec.key, u, &hooks.control, layer));
    // The ring sits on the field's first line; opens on focus (and the phone) put it by Send.
    let (input_row, end_ring) = match ring {
        Some(ring) if spec.place != Place::Phone && spec.fold == Fold::Off => (input_row.child(ring.mr(-8.0).my(-3.0)), None),
        ring => (input_row, ring),
    };
    let mut start = row()
        .key(format!("{}-tools-start", spec.key))
        .gap(6.0)
        .items_center()
        .child(add_button(t, &spec, hooks, layer));
    if let Some(mode) = spec.mode.as_ref().filter(|m| !m.modes.is_empty() && spec.place != Place::Phone) {
        start = start.child(super::controls::mode_chip(t, &spec.key, mode, rest, &hooks.control, layer));
    }
    // React's narrow toolbar (`toolbarMode === 'narrow'`): the right group takes the free
    // width and the model chip scrolls inside it, so the left group and Send always fit. On a
    // wide pane the group hugs its content and nothing scrolls.
    let narrow = spec.narrow && spec.place != Place::Phone;
    let chip_slot = |key: String, chip: El| -> El {
        if narrow {
            // A leading grow spacer keeps the chip at the right when it fits; when it is wider
            // than the slot it starts at the slot's left, so the whole chip scrolls into view
            // (flex-end alignment would put its leading text out of reach).
            row()
                .key(key)
                .grow(1.0)
                .min_w(0.0)
                .items_center()
                .scroll_x()
                .child(el().grow(1.0))
                .child(chip)
        } else {
            chip
        }
    };
    let mut end = row()
        .key(format!("{}-tools-end", spec.key))
        .gap(4.0)
        .items_center()
        .min_w(0.0)
        .justify_end();
    if narrow {
        end = end.grow(1.0);
    }
    let cta = spec.cta.take();
    let (cta, phone_cta) = if spec.place == Place::Phone { (None, cta) } else { (cta, None) };
    if let Some(cta) = cta {
        end = end.child(cta);
    }
    if let Some(selector) = &spec.selector {
        let close = hooks.agent.clone();
        let chip = super::selector::selector_chip(t, selector, rest, &hooks.selector, move |s: &mut S| close(s, false), layer);
        if spec.place == Place::Phone {
            start = start.child(chip);
        } else {
            end = end.child(chip_slot(format!("{}-tools-chip", spec.key), chip));
        }
    } else if let Some(agent) = &spec.agent {
        let chip = super::agent_menu::agent_chip(t, &spec, agent, hooks, layer);
        if spec.place == Place::Phone {
            start = start.child(chip);
        } else {
            end = end.child(chip_slot(format!("{}-tools-chip", spec.key), chip));
        }
    }
    // `ClaudeAccountChip` and its twins: right of the mode chip (on the phone, of the pill).
    for account in &spec.accounts {
        start = start.child(super::account_chip::account_chip(t, &spec.key, account, &hooks.account, layer));
    }
    if let Some(ring) = end_ring {
        end = end.child(ring);
    }
    if let Some(cta) = phone_cta {
        end = end.child(cta);
    }
    end = end.child(send_button(t, &spec, can_send, hooks));
    let toolbar = pad(
        row()
            .key(format!("{}-toolbar", spec.key))
            .w_full()
            .items_center()
            .justify_between(),
        toolbar_pad,
    )
    .child(start);
    let (toolbar, input_row) = if rest {
        // The body's empty area (between and around the groups) opens it too.
        let open = hooks.open.clone();
        let toolbar = toolbar.gap(6.0).child(input_row).cursor(rune::Cursor::Text).on_press(move |s: &mut S, tx: &mut rune::Tx| open(s, tx));
        (toolbar, None)
    } else {
        (toolbar, Some(input_row))
    };
    let toolbar = toolbar.child(end);
    let mut card = col().key(format!("{}-card", spec.key)).w_full();
    // `ComposerBeamShell`: the light runs round the card, under its content. On the desktop the
    // card is flush with the tray's top and sides and opaque, so it carries its own beam there;
    // the tray's beam below still lights the foot row.
    if spec.busy {
        let key = if spec.place == Place::Phone { spec.key.to_string() } else { format!("{}-card", spec.key) };
        card = card.child(super::beam::beam(t, &key, 20.0, c.popover));
    }
    let queue = super::queue::QueueSpec { key: &spec.key, rows: &spec.queue, open: spec.queue_open, phone: spec.place == Place::Phone, announcement: &spec.queue_announcement, steer_joins_turn: spec.queue_steer_joins_turn };
    if let Some(queue) = super::queue::queue_panel(t, &queue, &hooks.queue) {
        card = card.child(queue);
    }
    if let Some(prompt) = spec.prompt.take() {
        card = card.child(prompt);
    }
    if let Some(row) = attachments(t, &spec, hooks, layer) {
        card = card.child(row);
    }
    card = card
        .children(spec.history.map(|h| history_hint(t, &spec.key, h)))
        .children(input_row)
        .child(toolbar);
    let tray = if spec.place == Place::Phone {
        let card = shadows(card.radius(20.0).fill(c.popover), &t.shadows.shadow_control);
        match &spec.foot {
            Foot::Launcher { branch, workspace } => {
                let strip = phone_strip(t, &spec.key, branch.as_deref(), workspace.as_ref(), &hooks.workspace, layer);
                col().key(format!("{}-tray", spec.key)).w_full().child(card).children(strip)
            }
            Foot::Member { .. } | Foot::Chat { .. } | Foot::Quick => card.key(format!("{}-tray", spec.key)),
        }
    } else {
        // Flush with the tray's top and sides: the tray's radius, no inset (`COMPOSER_RAISED_CLASS`).
        let card = shadows(card.radius(20.0).fill(c.popover), &t.shadows.shadow_control);
        let foot = row()
            .key(format!("{}-foot", spec.key))
            .w_full()
            .h(40.0)
            .px(8.0)
            .gap(16.0)
            .items_center()
            .justify_between()
            .child(worktree(t, &spec.key, &spec.foot, &hooks.workspace, layer))
            .children((!matches!(spec.foot, Foot::Member { .. })).then(|| super::connectors::button(t, &spec.key, &spec.connectors, &hooks.connectors, layer)));
        col()
            .key(format!("{}-tray", spec.key))
            .w_full()
            .radius(20.0)
            .border(0.5, c.border)
            .fill(c.card)
            .children(spec.busy.then(|| super::beam::beam(t, &spec.key, 20.0, c.card)))
            .child(card)
            .child(foot)
    };
    // `useAttachmentDropZone`: files dragged from another app attach to this composer.
    let tray = if spec.disabled {
        tray
    } else {
        let (drop, hover) = (hooks.attachment.clone(), hooks.attachment.clone());
        let tray = tray
            .on_drop_files(move |s: &mut S, files, _| drop(s, AttachAct::Drop(files.to_vec())))
            .on_drop_hover(move |s: &mut S, over, _| hover(s, AttachAct::DropHover(over)));
        if spec.drop_active {
            tray.child(drop_overlay(t, &spec.key, 20.0))
        } else {
            tray
        }
    };
    let tray = match &spec.matched {
        Some(id) => tray.matched(id.as_str()),
        None => tray,
    };
    let measured = hooks.measured.clone();
    let mut host = col()
        .key(spec.key.clone())
        .w_full()
        .on_layout_tx(move |s: &mut S, rect, tx| measured(s, rect[2], tx));
    if let Some(menu) = &spec.menu {
        let over = menu_surface(t, &spec.key, menu, hooks).pin(Some(8.0), None, Some(8.0), Some(4.0));
        host = host.child(row().key(format!("{}-menu-host", spec.key)).w_full().h(0.0).child(over));
    }
    host.child(tray).children(std::mem::take(layer))
}

/// The field's text style: the suggestion overlay draws in it so it sits where the placeholder
/// would.
fn field_font(spec: &Spec) -> rune::TextStyle {
    match spec.place {
        Place::Phone => sans(16.0, 400.0, 24.0),
        _ => chat_field_style(),
    }
}
