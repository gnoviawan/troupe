//! The composer's agent chip and its menu (`AgentModelSelector`). The launcher's menu picks
//! the agent a new chat starts on. A chat's menu lists the models of the agent its next send
//! runs on, then every agent: picking another one arms the switch (`armAgentSwitch`), and the
//! next send runs it. An armed chip reads `→ name` with a cancel button beside it, and a busy
//! chat answers a pick with Wait or Cancel turn and switch (`BusyBlock`).

use std::rc::Rc;

use rune::{El, Tx, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::foot_fit::Name;
use super::view::{AgentChoice, Hooks, Place, Spec};
use crate::agent_icon::{AgentIconData, AgentIcons};
use crate::overlay::{Menu, MenuItem, Placement};
use crate::type_::{TEXT_TOUCH, TEXT_XS};

pub type OnSwitch<S> = Rc<dyn Fn(&mut S, SwitchAct, &mut Tx)>;

/// A press in a chat's agent menu or on its cancel button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SwitchAct {
    /// An agent row, by config id.
    Agent(String),
    /// Drop the armed switch: the next send stays with the chat's agent.
    Cancel,
    /// Leave a busy chat's pick for later.
    Wait,
    /// Stop the running turn, then arm the pick.
    CancelTurnAndSwitch,
    /// The phone's chip opens the model sheet instead of the menu.
    OpenSheet,
}

/// A chat's agent switch, as its menu shows it.
pub struct SwitchView {
    /// Every agent; `picked` is the one the next send runs on.
    pub agents: Vec<AgentChoice>,
    /// The armed target's name.
    pub armed: Option<String>,
    /// A pick the busy chat holds: the chat's agent name, and whether cancelling its turn
    /// clears the way (nothing but the turn blocks).
    pub busy: Option<(String, bool)>,
}


/// An agent glyph inside the composer; model rows, which carry no visual, keep
/// the generic bot glyph.
fn visual(t: &Tokens, icons: Option<&AgentIcons>, data: Option<&AgentIconData>, size: f32) -> El {
    let empty = AgentIconData::default();
    let data = data.unwrap_or(&empty);
    // `AgentGlyph`: the lucide `Bot` when the agent has no icon, never a letter tile.
    match icons {
        Some(icons) => icons.view_or_bot(t, data.input(), size, 2.0, t.colors.foreground.alpha(0.8), t.dark),
        None => AgentIcons::default().view_or_bot(t, data.input(), size, 1.0, t.colors.foreground.alpha(0.8), t.dark),
    }
}

fn chip<S: 'static>(t: &'static Tokens, spec: &Spec, label: &str, named: bool, hooks: &Hooks<S>) -> El {
    let c = &t.colors;
    let agent = hooks.agent.clone();
    let armed = spec.switch.as_ref().and_then(|sw| sw.armed.as_ref()).is_some();
    let ink = if armed { c.foreground } else { c.muted_foreground };
    let mut chip = row()
        .key(format!("{}-agent", spec.key))
        .h(28.0)
        .px(6.0)
        .gap(6.0)
        .items_center()
        .min_w(0.0)
        .shrink()
        .radius(8.0)
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .press_on_return()
        .hover(c.foreground.alpha(0.06))
        .press(c.foreground.alpha(crate::base::button::GHOST_PRESS));
    if !named {
        chip = chip.help(label.to_owned());
    }
    let words = |font| named.then(|| text(label.to_owned()).font(font).color(ink).single_line().truncate().min_w(0.0));
    // A phone composer's chip is `MobileModelPill` whatever it opens (a chat's sheet, or the
    // launcher's agent menu): a 36 px chip with a 44 px hit area and `text-sm`, which React's
    // phone text floor makes 15/24 regular. The desktop chip keeps 12/16.
    if spec.place == Place::Phone {
        chip = chip
            .h(44.0)
            .my(-4.0)
            .pl(4.0)
            .pr(6.0)
            .radius(8.0)
            .child(visual(t, spec.agent_icons, spec.agent_visual.as_ref(), 14.0))
            .children(words(TEXT_TOUCH));
        if phone_sheet(spec) {
            let switch = hooks.switch.clone();
            return chip.on_press(move |s: &mut S, tx: &mut Tx| switch(s, SwitchAct::OpenSheet, tx));
        }
        // A launcher has no switch yet, so its menu opens as on the desktop, on the phone pill.
        return chip
            .child(icon(&i::CHEVRON_DOWN, 12.0).color(c.muted_foreground))
            .on_press(move |s: &mut S| agent(s, true));
    }
    chip = chip
        .child(visual(t, spec.agent_icons, spec.agent_visual.as_ref(), 12.0))
        .children(words(TEXT_XS));
    if !armed {
        chip = chip.child(icon(&i::CHEVRON_DOWN, 12.0).color(c.muted_foreground));
    }
    chip.on_press(move |s: &mut S| agent(s, true))
}

/// A phone chat's chip opens the model sheet (`MobileModelSheet`), not a menu.
fn phone_sheet(spec: &Spec) -> bool {
    spec.place == Place::Phone && spec.switch.is_some()
}

/// The chip's name for the row it sits in.
pub(super) fn chip_name(spec: &Spec, label: &str) -> Name {
    let phone = spec.place == Place::Phone;
    let armed = spec.switch.as_ref().is_some_and(|sw| sw.armed.is_some());
    Name::chip(label, if phone { TEXT_TOUCH } else { TEXT_XS }, f32::INFINITY, if armed { 6.0 } else { 0.0 })
}

/// The chip, its menu, and the cancel button of an armed switch.
pub(super) fn agent_chip<S: 'static>(t: &'static Tokens, spec: &Spec, label: &str, named: bool, hooks: &Hooks<S>, layer: &mut Vec<El>) -> El {
    let trigger = chip(t, spec, label, named, hooks);
    let menu = if (spec.agents.is_empty() && spec.switch.is_none()) || phone_sheet(spec) {
        trigger
    } else {
        menu(t, spec, hooks).build(t, layer, trigger)
    };
    if spec.switch.as_ref().and_then(|sw| sw.armed.as_ref()).is_none() {
        return menu;
    }
    let switch = hooks.switch.clone();
    // A phone gets a 44px hit area around the 22px button, as `before:-inset-2.5` does.
    let reach = if spec.place == Place::Phone { 11.0 } else { 0.0 };
    let cancel = row()
        .key(format!("{}-agent-switch-cancel", spec.key))
        .w(22.0 + 2.0 * reach)
        .h(22.0 + 2.0 * reach)
        .mx(-reach)
        .my(-reach)
        .center()
        .role("button")
        .label("Cancel agent switch")
        .press_on_return()
        .child(
            row()
                .w(22.0)
                .h(22.0)
                .center()
                .radius(4.0)
                .hover(t.colors.foreground.alpha(0.1))
                .child(icon(&i::X, 10.0).color(t.colors.muted_foreground).a11y_hidden()),
        )
        .on_press(move |s: &mut S, tx: &mut Tx| switch(s, SwitchAct::Cancel, tx));
    row().gap(2.0).items_center().min_w(0.0).child(menu.shrink().min_w(0.0)).child(cancel)
}

fn menu<S: 'static>(t: &Tokens, spec: &Spec, hooks: &Hooks<S>) -> Menu {
    let mut menu = Menu::new(format!("{}-agent-menu", spec.key))
        .name("Agent")
        .width(240.0)
        .placement(if spec.place == Place::Phone { Placement::TopStart } else { Placement::TopEnd });
    let switch = spec.switch.as_ref();
    if switch.is_some() && !spec.agents.is_empty() {
        menu = menu.label("Models");
    }
    for choice in &spec.agents {
        let (pick, id) = (hooks.pick_agent.clone(), choice.id.clone());
        let mut item = MenuItem::new(choice.name.clone()).checked(choice.picked);
        if choice.visual.is_some() {
            item = item.leading(visual(t, spec.agent_icons, choice.visual.as_ref(), 14.0));
        }
        menu = menu.item(item.on_select_tx(move |s: &mut S, tx: &mut Tx| pick(s, &id, tx)));
    }
    let close = hooks.agent.clone();
    let menu = menu.on_close(move |s: &mut S| close(s, false)).open(spec.agent_open);
    match switch {
        Some(sw) => switch_rows(t, spec.agent_icons, menu, sw, !spec.agents.is_empty(), hooks),
        None => menu,
    }
}

fn switch_rows<S: 'static>(t: &Tokens, icons: Option<&AgentIcons>, mut menu: Menu, sw: &SwitchView, after_models: bool, hooks: &Hooks<S>) -> Menu {
    if after_models {
        menu = menu.separator();
    }
    menu = menu.label("Agents");
    let act = |a: SwitchAct| {
        let switch = hooks.switch.clone();
        move |s: &mut S, tx: &mut Tx| switch(s, a.clone(), tx)
    };
    for agent in &sw.agents {
        menu = menu.item(
            MenuItem::new(agent.name.clone())
                .leading(visual(t, icons, agent.visual.as_ref(), 14.0))
                .checked(agent.picked)
                .on_select_tx(act(SwitchAct::Agent(agent.id.clone()))),
        );
    }
    match (&sw.busy, &sw.armed) {
        (Some((agent, can_cancel)), _) => {
            let status = if *can_cancel {
                format!("{agent} is working on a turn.")
            } else {
                "This chat is busy. Wait for the queued prompts or the open request to finish.".to_owned()
            };
            menu = menu.separator().label(status).item(MenuItem::new("Wait").on_select_tx(act(SwitchAct::Wait)));
            if *can_cancel {
                menu = menu.item(MenuItem::new("Cancel turn and switch").on_select_tx(act(SwitchAct::CancelTurnAndSwitch)));
            }
            menu
        }
        (None, Some(armed)) => menu.separator().label(format!("Switches to {armed} on the next send")),
        (None, None) => menu,
    }
}
