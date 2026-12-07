//! The usage-limit docks at the top of a chat's composer card (`ComposerDock` with
//! `ClaudeLimitWarning`, `ClaudeLimitNotice`, `CodexLimitWarning`, `CodexLimitNotice`,
//! `AntigravityLimitWarning` and `AntigravityLimitNotice`): a warning dot, the title in the
//! foreground and the line after it, then the actions. The near-limit warning keeps the
//! composer usable (an Account switch and Dismiss); the at-limit notice offers the Account to
//! go on with, or continuing when the window resets.

use std::rc::Rc;

use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use crate::overlay::{Placement, Popover};
use crate::type_::sans;
use crate::{Button, ButtonSize, ButtonVariant};

/// One Account row in a dock's menu.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuRow {
    pub id: String,
    pub name: String,
    /// "12% used", when the Account has a usage read.
    pub detail: Option<String>,
    pub checked: bool,
}

/// A dock's Account menu and its trigger.
#[derive(Clone, Debug, PartialEq)]
pub enum MenuTrigger {
    /// `Switch account ▾` (Claude's warning) or `Other account ▾` (Codex and Antigravity at
    /// the limit).
    Words(&'static str),
    /// Claude at the limit: the chosen Account with its dot and use (`Personal · 12% used ▾`).
    Chosen { name: String, detail: Option<String>, tone: rune::Color },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    pub trigger: MenuTrigger,
    pub rows: Vec<MenuRow>,
    /// Claude's at-limit menu names the exhausted Account last ("Resets in 2h").
    pub exhausted: Option<(String, String)>,
    pub open: bool,
}

/// What the dock's second row (or the warning's actions) shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Next {
    /// The warning: an Account switch (a button or a menu) and Dismiss.
    /// `switch_to`: the id and name of the Account the button switches to.
    Warning { switch_to: Option<(String, String)>, menu: Option<Menu> },
    /// "Switching to Work and continuing…".
    Switching(String),
    /// Go on with an Account: the label of the primary button, and the menu of the others.
    /// `target`: the id of the Account the primary button switches to.
    Switch { lead: Option<&'static str>, menu: Option<Menu>, primary: String, primary_icon: bool, target: String },
    /// No Account has room: Add account (when the host takes writes) and Continue when it resets.
    NoRoom { add_account: bool, resume: bool },
    /// Nothing more than the scheduled continue.
    None,
}

/// A whole dock.
#[derive(Clone, Debug, PartialEq)]
pub struct LimitDock {
    pub key: String,
    pub at_limit: bool,
    pub title: String,
    pub body: Option<String>,
    /// "Continues at 14:05", with Cancel ("Cancelling…" while it runs).
    pub scheduled: Option<(String, bool)>,
    pub next: Next,
    pub phone: bool,
}

/// A press in a dock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LimitAct {
    /// The primary switch (`Switch to …`, or `Switch and continue`), with the id of the Account
    /// it was drawn with.
    Switch(String),
    /// A row in the Account menu.
    Pick(String),
    Menu(bool),
    Dismiss,
    Resume,
    CancelResume,
    AddAccount,
}

pub type OnLimit<S> = Rc<dyn Fn(&mut S, LimitAct)>;

/// The dock: `role="alert"` at the limit, `role="status"` near it.
pub fn limit_dock<S: 'static>(t: &'static Tokens, dock: &LimitDock, on: &OnLimit<S>) -> El {
    let c = &t.colors;
    let mut layer = Vec::new();
    let (font, line) = if dock.phone { (15.0, 22.0) } else { (12.0, 20.0) };
    let words = match &dock.body {
        Some(body) => format!("{} {body}", dock.title),
        None => dock.title.clone(),
    };
    let message = row()
        .grow(1.0)
        .min_w(0.0)
        .gap(10.0)
        .items_start()
        .child(row().h(line).items_center().child(el().size(7.0, 7.0).radius(4.0).fill(c.warning)).a11y_hidden())
        .child(
            text(words)
                .font(sans(font, 400.0, line))
                .color(c.muted_foreground)
                .spans(vec![rune::Span::new(0, dock.title.len()).color(c.foreground).weight(500.0)])
                .wrap()
                .min_w(0.0)
                .grow(1.0),
        );
    let mut first = row().w_full().gap(10.0).items_center().flex_wrap().child(message);
    let mut second = row().w_full().gap(8.0).pl(17.0).items_center().flex_wrap();
    let mut has_second = false;
    if let Some((clock, cancelling)) = &dock.scheduled {
        has_second = true;
        second = second.child(scheduled(t, dock, clock, *cancelling, on));
    }
    match &dock.next {
        Next::Warning { switch_to, menu } => {
            let mut actions = row().gap(6.0).items_center();
            if let Some((id, name)) = switch_to {
                actions = actions.child(text_action(t, dock, "switch", &format!("Switch to {name}"), on, LimitAct::Switch(id.clone())));
            }
            if let Some(menu) = menu {
                actions = actions.child(account_menu(t, dock, menu, on, &mut layer));
            }
            let dismiss = on.clone();
            let size = if dock.phone { 44.0 } else { 24.0 };
            actions = actions.child(
                row()
                    .key(format!("{}-dismiss", dock.key))
                    .role("button")
                    .label("Dismiss")
                    .size(size, size)
                    .center()
                    .radius(6.0)
                    .hover(c.foreground.alpha(0.06))
                    .focusable(true)
                    .child(icon(&i::X, 12.0).color(c.muted_foreground))
                    .on_press(move |s: &mut S| dismiss(s, LimitAct::Dismiss)),
            );
            first = first.child(actions);
        }
        Next::Switching(name) => {
            has_second = true;
            second = second.child(
                row()
                    .key(format!("{}-switching", dock.key))
                    .role("status")
                    .gap(8.0)
                    .items_center()
                    .child(icon(&i::LOADER_CIRCLE, 12.0).color(c.secondary_foreground).a11y_hidden())
                    .child(text(format!("Switching to {name} and continuing…")).font(sans(font, 400.0, line)).color(c.secondary_foreground)),
            );
        }
        Next::Switch { lead, menu, primary, primary_icon, target } => {
            has_second = true;
            if let Some(lead) = lead {
                second = second.child(text(*lead).font(sans(font, 400.0, line)).color(c.muted_foreground));
            }
            if let Some(menu) = menu {
                second = second.child(account_menu(t, dock, menu, on, &mut layer));
            }
            let mut b = Button::new(primary.clone()).size(ButtonSize::Xs);
            if *primary_icon {
                b = b.icon(&i::SHUFFLE);
            }
            let press = on.clone();
            let target = target.clone();
            second = second.child(el().grow(1.0)).child(
                b.build(t)
                    .key(format!("{}-switch", dock.key))
                    .h(if dock.phone { 44.0 } else { 24.0 })
                    .px(12.0)
                    .on_press(move |s: &mut S| press(s, LimitAct::Switch(target.clone()))),
            );
        }
        Next::NoRoom { add_account, resume } => {
            if *add_account || *resume {
                has_second = true;
            }
            if *add_account {
                second = second.child(text_action(t, dock, "add-account", "Add account", on, LimitAct::AddAccount));
            }
            if *resume {
                let press = on.clone();
                second = second.child(
                    Button::new("Continue when it resets")
                        .icon(&i::CLOCK)
                        .size(ButtonSize::Xs)
                        .build(t)
                        .key(format!("{}-resume", dock.key))
                        .h(if dock.phone { 44.0 } else { 24.0 })
                        .px(12.0)
                        .on_press(move |s: &mut S| press(s, LimitAct::Resume)),
                );
            }
        }
        Next::None => {}
    }
    let mut root = col()
        .key(dock.key.clone())
        .role(if dock.at_limit { "alert" } else { "status" })
        .w_full()
        .gap(10.0)
        .py(10.0)
        .pl(16.0)
        .pr(10.0)
        .border_sides([0.0, 0.0, 0.5, 0.0], c.border)
        .child(first);
    if has_second {
        root = root.child(second);
    }
    root.children(layer)
}

/// `COMPOSER_DOCK_TEXT_ACTION_CLASS`: a quiet ghost button.
fn text_action<S: 'static>(t: &'static Tokens, dock: &LimitDock, key: &str, label: &str, on: &OnLimit<S>, act: LimitAct) -> El {
    let press = on.clone();
    Button::new(label.to_owned())
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Xs)
        .ink(t.colors.muted_foreground)
        .build(t)
        .key(format!("{}-{key}", dock.key))
        .h(if dock.phone { 44.0 } else { 24.0 })
        .px(8.0)
        .on_press(move |s: &mut S| press(s, act.clone()))
}

/// `ScheduledResume`: the clock, "Continues at 14:05" and Cancel.
fn scheduled<S: 'static>(t: &'static Tokens, dock: &LimitDock, clock: &str, cancelling: bool, on: &OnLimit<S>) -> El {
    let c = &t.colors;
    let (font, line) = if dock.phone { (15.0, 22.0) } else { (12.0, 16.0) };
    let label = if cancelling { "Cancelling…" } else { "Cancel" };
    let press = on.clone();
    let mut cancel = row()
        .key(format!("{}-cancel-resume", dock.key))
        .role("button")
        .label(label)
        .disabled(cancelling)
        .min_h(if dock.phone { 44.0 } else { 16.0 })
        .items_center()
        .focusable(true)
        .child(text(label).font(sans(font, 500.0, line)).color(if cancelling { c.disabled_foreground } else { c.foreground }));
    if !cancelling {
        cancel = cancel.on_press(move |s: &mut S| press(s, LimitAct::CancelResume));
    }
    row()
        .key(format!("{}-scheduled", dock.key))
        .gap(8.0)
        .items_center()
        .child(icon(&i::CLOCK, 12.0).color(c.secondary_foreground).a11y_hidden())
        .child(text(format!("Continues at {clock}")).font(sans(font, 400.0, line)).color(c.secondary_foreground))
        .child(cancel)
}

/// `AccountChoiceMenu` (Claude) and the Codex/Antigravity "Other account" dropdown.
fn account_menu<S: 'static>(t: &'static Tokens, dock: &LimitDock, menu: &Menu, on: &OnLimit<S>, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let (font, line) = if dock.phone { (15.0, 22.0) } else { (12.0, 16.0) };
    let toggle = on.clone();
    let open = menu.open;
    let mut trigger = row()
        .key(format!("{}-menu", dock.key))
        .role("button")
        .min_h(if dock.phone { 44.0 } else { 24.0 })
        .gap(6.0)
        .px(8.0)
        .items_center()
        .radius(6.0)
        .hover(c.foreground.alpha(0.06))
        .focusable(true);
    match &menu.trigger {
        MenuTrigger::Words(words) => {
            trigger = trigger.label(*words).child(text(*words).font(sans(font, 500.0, line)).color(c.foreground));
        }
        MenuTrigger::Chosen { name, detail, tone } => {
            let spoken = match detail {
                Some(d) => format!("Account to go on with: {name}, {d}. Change account"),
                None => format!("Account to go on with: {name}. Change account"),
            };
            trigger = trigger
                .label(spoken)
                .child(el().size(6.0, 6.0).radius(3.0).fill(*tone).a11y_hidden())
                .child(text(name.clone()).font(sans(font, 500.0, line)).color(c.foreground).single_line().truncate().max_w(128.0));
            if let Some(d) = detail {
                trigger = trigger.child(text(d.clone()).font(sans(font, 400.0, line)).color(c.muted_foreground));
            }
        }
    }
    trigger = trigger.child(icon(&i::CHEVRON_DOWN, 12.0).color(c.muted_foreground)).on_press(move |s: &mut S| toggle(s, LimitAct::Menu(!open)));
    let mut list = col().key(format!("{}-menu-list", dock.key)).w_full().role("menu").label("Accounts");
    for r in &menu.rows {
        let pick = on.clone();
        let id = r.id.clone();
        let mut words = row().grow(1.0).min_w(0.0).gap(6.0).items_center().child(
            text(r.name.clone()).font(sans(font, 400.0, line)).color(c.foreground).single_line().truncate().min_w(0.0),
        );
        if let Some(d) = &r.detail {
            words = words.child(text(format!("· {d}")).font(sans(font, 400.0, line)).color(c.muted_foreground));
        }
        let label = match &r.detail {
            Some(d) => format!("{}, {d}", r.name),
            None => r.name.clone(),
        };
        let mut item = row()
            .key(format!("{}-pick-{}", dock.key, r.id))
            .role(if matches!(menu.trigger, MenuTrigger::Chosen { .. }) { "menuitemradio" } else { "menuitem" })
            .label(label)
            .w_full()
            .min_h(if dock.phone { 44.0 } else { 28.0 })
            .gap(8.0)
            .px(8.0)
            .items_center()
            .radius(6.0)
            .hover(c.foreground.alpha(0.06))
            .focusable(true)
            .child(words)
            .on_press(move |s: &mut S| pick(s, LimitAct::Pick(id.clone())));
        if r.checked {
            item = item.fill(c.foreground.alpha(0.1)).child(icon(&i::CHECK, 14.0).color(c.foreground));
        }
        list = list.child(item);
    }
    if let Some((name, note)) = &menu.exhausted {
        list = list.child(el().h(0.5).mx(4.0).my(4.0).fill(c.border)).child(
            row()
                .key(format!("{}-exhausted", dock.key))
                .w_full()
                .gap(6.0)
                .px(8.0)
                .py(6.0)
                .items_center()
                .child(text(name.clone()).font(sans(font, 400.0, line)).color(c.disabled_foreground).single_line().truncate().min_w(0.0))
                .child(text(format!("· {note}")).font(sans(font, 400.0, line)).color(c.disabled_foreground)),
        );
    }
    let close = on.clone();
    Popover::new(format!("{}-menu-popover", dock.key), trigger)
        .label("Accounts")
        .child(list)
        .open(menu.open)
        .placement(Placement::TopStart)
        .width(if dock.phone { 300.0 } else { 260.0 })
        .padding(4.0)
        .on_close(move |s: &mut S| close(s, LimitAct::Menu(false)))
        .build(t, layer)
}
