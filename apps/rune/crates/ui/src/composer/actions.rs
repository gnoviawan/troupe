//! The composer card's two buttons: Add (its menu, or the phone's sheet) and Send, which is Stop
//! while a turn runs and the draft is empty.

use rune::{El, Tx, text};
use theme::Tokens;
use theme::icons as i;

use super::controls::CHIP_OPEN;
use super::skills;
use super::view::{Hooks, Place, Spec, TOOLS_CLOSE, TOOLS_HOVER, tool_icon, waits};
use crate::overlay::{Menu, MenuItem, Placement};
use crate::pointer::TOUCH_TARGET;
use crate::type_::{TEXT_TOUCH, TEXT_XS};
use crate::{Button, ButtonSize, ButtonVariant};

pub(super) fn send_button<S: 'static>(t: &'static Tokens, spec: &Spec, can_send: bool, hooks: &Hooks<S>) -> El {
    let phone = spec.place == Place::Phone;
    let (size, reach) = if phone { (36.0, TOUCH_TARGET) } else { (32.0, 32.0) };
    let key = format!("{}-send", spec.key);
    if spec.busy && !can_send {
        let cancel = hooks.cancel.clone();
        let label = spec.talk.as_ref().map_or_else(|| "Cancel turn".to_owned(), |talk| format!("Stop {}", talk.name));
        return Button::icon_only(&super::glyphs::STOP, label, ButtonSize::IconSm)
            // One blue button at a time: a card that waits on the user has it.
            .variant(if spec.card_waits { ButtonVariant::Secondary } else { ButtonVariant::Composer })
            .side(size)
            .reach(reach)
            .glyph(12.0)
            .build(t)
            .key(key)
            .on_press(move |s: &mut S, tx: &mut rune::Tx| cancel(s, tx));
    }
    let send = hooks.send.clone();
    let label = if spec.busy && spec.talk.is_none() { "Queue message" } else { "Send message" };
    Button::icon_only(&i::ARROW_UP, label, ButtonSize::IconSm)
        .variant(ButtonVariant::Composer)
        .disabled(!can_send)
        .loading(waits(spec))
        .side(size)
        .reach(reach)
        .glyph(if phone { 20.0 } else { 18.0 })
        .build(t)
        .key(key)
        .on_press(move |s: &mut S, tx: &mut rune::Tx| send(s, tx))
}

/// What the button beside it does while a turn runs: Esc stops the turn (a phone has no Esc key),
/// and a draft waits for the turn to end. While a stopped chat reopens, that Send still takes a
/// draft, and that a queued prompt goes once it is back. No word on Esc while it closes the model
/// panel or a strip over the words, or while a card waits on the user.
pub(super) fn send_hint(t: &Tokens, spec: &Spec, can_send: bool) -> Option<El> {
    let words = match (spec.busy, can_send) {
        // The strip under a teammate's box says what waits.
        (_, true) | (false, _) if spec.talk.is_some() => return None,
        (false, true) if spec.resuming => "Resuming…",
        (false, false) if spec.resuming && spec.queue.iter().any(|row| !row.left) => "Sends when the chat is ready",
        (true, true) => "Sends after this turn",
        (true, false) if spec.place != Place::Phone && !spec.card_waits && spec.strips.is_none() && !spec.selector.as_ref().is_some_and(|s| s.open) => "esc to stop",
        _ => return None,
    };
    let font = if spec.place == Place::Phone { TEXT_TOUCH } else { TEXT_XS };
    let hint = text(words).key(format!("{}-send-hint", spec.key)).font(font).color(t.colors.muted_foreground).single_line().truncate().shrink().min_w(0.0);
    Some(if spec.resuming && !spec.busy { hint.role("status").label(words) } else { hint })
}

/// "+" of a message box. It is lit while its menu is open.
pub fn plus(t: &Tokens, label: &str, phone: bool, open: bool) -> Button {
    let c = &t.colors;
    let (side, reach, glyph) = if phone { (36.0, TOUCH_TARGET, 20.0) } else { (32.0, 32.0, 18.0) };
    let button = Button::icon_only(&i::PLUS, label, ButtonSize::IconSm)
        .variant(ButtonVariant::Ghost)
        .side(side)
        .reach(reach)
        .glyph(glyph)
        .rest_ink(if open { c.foreground } else { c.muted_foreground });
    if open { button.fill(c.foreground.alpha(CHIP_OPEN)) } else { button }
}

pub(super) fn add_button<S: 'static>(t: &'static Tokens, spec: &Spec, hooks: &Hooks<S>, layer: &mut Vec<El>) -> El {
    // `text-muted-foreground hover:text-foreground` on the ghost's wash. A closed session keeps the
    // button (and its menu's attach rows) and only drops it from the tab order.
    let add = || {
        let label = if spec.talk.is_some() && !spec.skills.any { "Add files or photos" } else { "Add to chat" };
        plus(t, label, spec.place == Place::Phone, spec.add_open)
            // It keeps its place while the chat takes nothing.
            .disabled(spec.locked)
            .build(t)
            .key(format!("{}-add", spec.key))
            .focusable(!spec.disabled)
            .press_on_return()
    };
    if spec.locked {
        return add();
    }
    if spec.place == Place::Phone {
        let sheet = hooks.add_sheet.clone();
        return add().on_press(move |s: &mut S, tx: &mut rune::Tx| sheet(s, tx));
    }
    // A teammate is given files, and skills to use. The menu's other rows are Code's.
    if spec.talk.is_some() && spec.skills.any {
        return skills::add_menu(t, &spec.key, spec.add_open, &spec.skills, &hooks.into(), add(), layer);
    }
    if spec.talk.is_some() {
        let pick = hooks.add.clone();
        return add().help("Add files or photos").on_press(move |s: &mut S, tx: &mut Tx| pick(s, "attach", tx));
    }
    let open = hooks.add_menu.clone();
    let trigger = add().on_press(move |s: &mut S| open(s, true));
    let pick = |id: &'static str| {
        let add = hooks.add.clone();
        move |s: &mut S, tx: &mut Tx| add(s, id, tx)
    };
    let mut tools = Menu::new(format!("{}-tools", spec.key))
        .label("Ask the agent to use")
        .width(300.0)
        .placement(Placement::RightEnd)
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
    let menu = Menu::new(format!("{}-add-menu", spec.key))
        .name("Add to chat")
        .width(256.0)
        .panel()
        .placement(Placement::TopStart)
        .item(
            MenuItem::new("Add files or photos")
                .icon(&i::PAPERCLIP)
                .on_select_tx(pick("attach")),
        )
        .item(MenuItem::new("Mention").icon(&i::AT_SIGN).shortcut("@").on_select_tx(pick("@")))
        .item(MenuItem::new("Slash commands").icon(&super::glyphs::SLASH).shortcut("/").on_select_tx(pick("/")));
    let menu = if spec.skills_by_dollar { menu.item(MenuItem::new("Skills").icon(&i::SPARKLES).shortcut("$").on_select_tx(pick("$"))) } else { menu };
    let menu = menu
        .separator()
        .item(
            MenuItem::new("Troupe tools")
                .icon(&i::WRENCH)
                .disabled(spec.disabled)
                .submenu(tools)
                .on_select_tx(pick("tools"))
                // The pointer opens it without taking focus into it, as Radix's `SubTrigger`.
                .on_hover_open(pick(TOOLS_HOVER)),
        );
    let menu = skills::item(&spec.key, &spec.skills, &hooks.add).into_iter().fold(menu, Menu::item);
    let topic = skills::topic_item(&spec.skills, &hooks.add);
    topic
        .into_iter()
        .fold(menu, |menu, topic| menu.separator().item(topic))
        .open(spec.add_open)
        .on_close(move |s: &mut S| close(s, false))
        .build(t, layer, trigger)
}
