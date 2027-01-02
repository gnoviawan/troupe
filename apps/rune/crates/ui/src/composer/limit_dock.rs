//! The usage-limit docks at the top of a chat's composer card (`ComposerDock` with
//! `ClaudeLimitWarning`, `ClaudeLimitNotice`, `CodexLimitWarning`, `CodexLimitNotice`,
//! `AntigravityLimitWarning` and `AntigravityLimitNotice`). The near-limit warning is one line
//! that keeps the composer usable (an Account switch and Dismiss); the at-limit notice is a
//! [`Dock`] that offers the Account to go on with, or continuing when the window resets.

use std::rc::Rc;

use rune::{El, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::dock::{self, Dock, Tone};
use super::glyphs::GAUGE;
use crate::overlay::{Menu as Accounts, MenuItem, PANELS, Placement};
use crate::type_::{TEXT_TOUCH, TEXT_XS};
use crate::{ButtonPin, ButtonVariant, Spinner};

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
    /// A teammate goes on with this other AI in a moment.
    GoingOn(String),
    /// Go on with an Account: the label of the primary button, and the menu of the others.
    /// `target`: the id of the Account the primary button switches to.
    Switch { lead: Option<&'static str>, menu: Option<Menu>, primary: String, primary_icon: bool, target: String },
    /// No Account has room: Add account (when the host takes writes) and Continue when it resets.
    /// `passed`: that time is over.
    NoRoom { add_account: bool, resume: bool, passed: bool },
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
    /// In a teammate's chat, the teammate's name.
    pub teammate: Option<String>,
    /// The teammate can also get another AI.
    pub pick_ai: bool,
    pub phone: bool,
    /// The at-limit notice offers Dismiss. The warning always does.
    pub dismissible: bool,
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
    PickAi,
}

pub type OnLimit<S> = Rc<dyn Fn(&mut S, LimitAct)>;

/// The dock: `role="alert"` at the limit, `role="status"` near it.
pub fn limit_dock<S: 'static>(t: &'static Tokens, spec: &LimitDock, on: &OnLimit<S>) -> El {
    let mut layer = Vec::new();
    let dock = if spec.at_limit { notice(t, spec, on, &mut layer) } else { warning(t, spec, on, &mut layer) };
    // The menu mounts in the window's own layer, as the composer's own menus do.
    layer.into_iter().fold(dock, |dock, menu| dock.portal(PANELS, menu))
}

fn press<S: 'static>(on: &OnLimit<S>, act: LimitAct) -> impl Fn(&mut S) + 'static {
    let on = on.clone();
    move |s: &mut S| on(s, act.clone())
}

/// The near-limit warning: the sentence, the Account switch and Dismiss on one line. The actions
/// take their own line where the sentence has no room beside them.
fn warning<S: 'static>(t: &'static Tokens, spec: &LimitDock, on: &OnLimit<S>, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let phone = spec.phone;
    let (_, font) = dock::fonts(phone);
    let words = [Some(spec.title.as_str()), spec.body.as_deref()].into_iter().flatten().collect::<Vec<_>>().join(" ");
    let sentence = row()
        .grow(1.0)
        .min_w(MIN_SENTENCE)
        .gap(dock::ICON_GAP)
        .items_start()
        .child(dock::glyph(t, &GAUGE, Tone::Warning, font.line_px()))
        .child(text(words).font(font).color(c.foreground).wrap().min_w(0.0).grow(1.0));
    let mut actions = row().gap(4.0).items_center();
    if let Next::Warning { switch_to, menu } = &spec.next {
        if let Some((id, name)) = switch_to {
            actions = actions.child(
                dock::ghost(phone, format!("Switch to {name}"))
                    .build(t)
                    .key(format!("{}-switch", spec.key))
                    .on_press(press(on, LimitAct::Switch(id.clone()))),
            );
        }
        if let Some(menu) = menu {
            actions = actions.child(account_menu(t, spec, menu, on, layer));
        }
        actions = actions.child(dock::dismiss(t, "Dismiss", format!("{}-dismiss", spec.key)).on_press(press(on, LimitAct::Dismiss)));
    }
    row()
        .key(spec.key.clone())
        .role("status")
        .w_full()
        .pl(16.0)
        .pr(8.0)
        .py(8.0)
        .gap(8.0)
        .items_center()
        .justify_end()
        .flex_wrap()
        .fill(c.warning.alpha(0.1))
        .child(sentence)
        .child(actions)
}

/// The narrowest the warning's sentence gets beside its actions.
const MIN_SENTENCE: f32 = 240.0;

/// What the notice says while the chat gets another Account, or `name` as another AI.
fn under_way(spec: &LimitDock, name: &str) -> String {
    match (&spec.next, &spec.teammate) {
        (Next::GoingOn(_), Some(who)) => format!("{who} goes on with {name} in a moment…"),
        _ => format!("Switching to {name} and continuing…"),
    }
}

/// The at-limit notice.
fn notice<S: 'static>(t: &'static Tokens, spec: &LimitDock, on: &OnLimit<S>, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let phone = spec.phone;
    let font = if phone { TEXT_TOUCH } else { TEXT_XS };
    let mut secondary = Vec::new();
    let mut ghosts = Vec::new();
    let mut primary = None;
    if let Some((words, cancelling)) = &spec.scheduled {
        secondary.push(scheduled(t, spec, words, *cancelling, on));
    }
    match &spec.next {
        Next::Switching(name) | Next::GoingOn(name) => secondary.push(
            row()
                .key(format!("{}-switching", spec.key))
                .role("status")
                .min_h(28.0)
                .gap(8.0)
                .items_center()
                .child(Spinner::new().size(13.0).decorative().build(c.muted_foreground, false))
                .child(text(under_way(spec, name)).font(font).color(c.foreground)),
        ),
        Next::Switch { lead, menu, primary: label, primary_icon, target } => {
            secondary.extend(lead.map(|lead| text(lead).font(font).color(c.muted_foreground)));
            if let Some(menu) = menu {
                let list = if matches!(menu.trigger, MenuTrigger::Words(_)) { &mut ghosts } else { &mut secondary };
                list.push(account_menu(t, spec, menu, on, layer));
            }
            let mut b = dock::primary(phone, label.clone());
            if *primary_icon {
                b = b.icon(&i::SHUFFLE).glyph(14.0);
            }
            primary = Some(b.build(t).key(format!("{}-switch", spec.key)).on_press(press(on, LimitAct::Switch(target.clone()))));
        }
        Next::NoRoom { add_account, resume, passed } => {
            if *add_account {
                ghosts.push(
                    dock::ghost(phone, "Add account")
                        .rest_ink(c.muted_foreground)
                        .build(t)
                        .key(format!("{}-add-account", spec.key))
                        .on_press(press(on, LimitAct::AddAccount)),
                );
            }
            primary = resume.then(|| {
                let label = match &spec.teammate {
                    Some(name) if *passed => format!("Let {name} go on"),
                    Some(name) => format!("Let {name} go on then"),
                    None => "Continue when it resets".to_owned(),
                };
                dock::primary(phone, label)
                    .icon(&i::CLOCK)
                    .glyph(14.0)
                    .build(t)
                    .key(format!("{}-resume", spec.key))
                    .on_press(press(on, LimitAct::Resume))
            });
        }
        Next::Warning { .. } | Next::None => {}
    }
    if spec.pick_ai && !matches!(spec.next, Next::Switching(_) | Next::GoingOn(_)) {
        ghosts.push(
            dock::ghost(phone, "Pick another AI")
                .rest_ink(c.muted_foreground)
                .build(t)
                .key(format!("{}-pick-ai", spec.key))
                .on_press(press(on, LimitAct::PickAi)),
        );
    }
    // The words of a button without a box start where the text does, so its padding hangs outside.
    let pad = dock::size(phone).1;
    let hang = if secondary.is_empty() && !ghosts.is_empty() { pad } else { 0.0 };
    if phone && !secondary.is_empty() && !ghosts.is_empty() {
        // Beside what comes first a phone has no room for them, so they have a line of their own.
        secondary.push(row().w_full().ml(-pad).gap(8.0).items_center().flex_wrap().children(ghosts));
    } else {
        secondary.extend(ghosts);
    }
    Dock {
        key: spec.key.clone(),
        role: "alert",
        tone: Tone::Warning,
        icon: &GAUGE,
        title: &spec.title,
        text: spec.body.as_deref(),
        phone,
        secondary,
        hang,
        primary,
        dismiss: spec.dismissible.then(|| dock::dismiss(t, "Dismiss", format!("{}-dismiss", spec.key)).on_press(press(on, LimitAct::Dismiss))),
        below: None,
    }
    .build(t)
}

/// `ScheduledResume`: the clock, "Continues at 14:05" and Cancel.
fn scheduled<S: 'static>(t: &'static Tokens, spec: &LimitDock, words: &str, cancelling: bool, on: &OnLimit<S>) -> El {
    let c = &t.colors;
    row()
        .key(format!("{}-scheduled", spec.key))
        .min_w(0.0)
        .gap(8.0)
        .items_center()
        .child(icon(&i::CLOCK, 14.0).color(c.muted_foreground).a11y_hidden())
        .child(text(words.to_owned()).wrap().min_w(0.0).font(if spec.phone { TEXT_TOUCH } else { TEXT_XS }).color(c.foreground))
        .child(
            dock::ghost(spec.phone, if cancelling { "Cancelling…" } else { "Cancel" })
                .disabled(cancelling)
                .build(t)
                .ml(-dock::size(spec.phone).1)
                .key(format!("{}-cancel-resume", spec.key))
                .on_press(press(on, LimitAct::CancelResume)),
        )
}

/// `AccountChoiceMenu` (Claude) and the Codex/Antigravity "Other account" dropdown.
fn account_menu<S: 'static>(t: &'static Tokens, spec: &LimitDock, menu: &Menu, on: &OnLimit<S>, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let phone = spec.phone;
    let chevron = icon(&i::CHEVRON_DOWN, 14.0).color(c.muted_foreground).a11y_hidden();
    let pin = if menu.open { ButtonPin::Hover } else { ButtonPin::None };
    let trigger = match &menu.trigger {
        MenuTrigger::Words(words) => dock::ghost(phone, *words).trailing(chevron).pin(pin).build(t),
        MenuTrigger::Chosen { name, detail, tone } => {
            let font = if phone { TEXT_TOUCH } else { TEXT_XS };
            let usage = detail.as_ref().map(|d| text(d.clone()).font(font).color(c.muted_foreground).single_line());
            let spoken = match detail {
                Some(d) => format!("Account to go on with: {name}, {d}. Change account"),
                None => format!("Account to go on with: {name}. Change account"),
            };
            dock::ghost(phone, name.clone())
                .variant(ButtonVariant::Secondary)
                .leading(el().size(6.0, 6.0).radius(3.0).fill(*tone).a11y_hidden())
                .trailing(row().gap(6.0).items_center().children(usage).child(chevron))
                .pin(pin)
                .build(t)
                .max_w(280.0)
                .label(spoken)
        }
    };
    let trigger = trigger.key(format!("{}-menu", spec.key)).on_press(press(on, LimitAct::Menu(!menu.open)));
    let one_of_many = matches!(menu.trigger, MenuTrigger::Chosen { .. });
    let mut list = Accounts::new(format!("{}-accounts", spec.key))
        .name("Accounts")
        .width(if phone { 300.0 } else { 260.0 })
        .clear_of(spec.key.clone())
        // The warning's trigger ends its line; a notice's starts one.
        .placement(if spec.at_limit { Placement::TopStart } else { Placement::TopEnd })
        .touch(phone)
        .open(menu.open);
    for r in &menu.rows {
        let mut item = MenuItem::new(r.name.clone()).on_select(press(on, LimitAct::Pick(r.id.clone())));
        if let Some(d) = &r.detail {
            item = item.badge(d.clone());
        }
        if one_of_many {
            item = item.picked(r.checked);
        }
        list = list.item(item);
    }
    if let Some((name, note)) = &menu.exhausted {
        list = list.separator().item(MenuItem::new(name.clone()).badge(note.clone()).disabled(true));
    }
    let close = on.clone();
    list.on_close(move |s: &mut S| close(s, LimitAct::Menu(false))).build(t, layer, trigger)
}

#[cfg(test)]
#[path = "limit_dock_tests.rs"]
mod tests;
