//! The mode menu's groups, words and the keys that move in it.

use rune::{Cx, El, ElementInfo, Env, Key, KeyEvent, Mods, Runtime};

use std::rc::Rc;

use super::controls::{ControlAct, ModeRow, ModeView, OnControl, mode_chip};
use crate::overlay::{Placement, root};

struct App {
    modes: &'static [(&'static str, &'static str, &'static str)],
    acts: Vec<ControlAct>,
}

const CLAUDE: &[(&str, &str, &str)] = &[
    ("bypassPermissions", "Bypass Permissions", "Runs everything without asking"),
    ("acceptEdits", "Accept edits", ""),
    ("default", "Default", "Asks before edits and commands, and then goes on asking about every other thing it is about to do in this chat"),
];

fn view(s: &App, _: &mut Cx<App>) -> El {
    let mode = |&(id, name, says): &(&str, &str, &str)| ModeRow { id: id.into(), name: name.into(), description: Some(says.into()) };
    let model = ModeView { current: "default".into(), modes: s.modes.iter().map(mode).collect(), agent_name: Some("Claude Code".into()), open: true, disabled: false, opencode: false };
    let on: OnControl<App> = Rc::new(|s, act| s.acts.push(act));
    let mut layer = Vec::new();
    let chip = mode_chip(theme::tokens("termul", true), "c", &model, true, Placement::BottomStart, &on, &mut layer);
    root(rune::col().padding(20.0).child(chip), layer)
}

fn draw(modes: &'static [(&'static str, &'static str, &'static str)]) -> Runtime<App> {
    let mut rt = Runtime::new(App { modes, acts: Vec::new() }, view, (800.0, 600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    rt
}

fn rows(rt: &Runtime<App>) -> Vec<ElementInfo> {
    let mut rows: Vec<_> = rt.elements().into_iter().filter(|e| e.role == "menuitemradio").collect();
    rows.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    rows
}

fn words(rt: &Runtime<App>, words: &str) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| e.text.as_deref() == Some(words))
}

#[test]
fn modes_group_by_risk_and_a_dangerous_one_warns() {
    let rt = draw(CLAUDE);
    let names: Vec<_> = rows(&rt).into_iter().filter_map(|r| r.label).collect();
    assert_eq!(names, ["Default", "Accept edits", "Bypass Permissions"]);
    assert!(words(&rt, "Ask first").is_some() && words(&rt, "Let Claude Code act").is_some());
    assert!(words(&rt, "Runs everything without asking. Use with care.").is_some());
    let warning = theme::tokens("termul", true).colors.warning;
    assert_eq!(words(&rt, "Bypass Permissions").unwrap().text_color, Some(warning));
    assert_ne!(words(&rt, "Accept edits").unwrap().text_color, Some(warning));
}

#[test]
fn a_long_description_wraps_and_a_missing_one_leaves_a_short_row() {
    let rt = draw(CLAUDE);
    let heights: Vec<f32> = rows(&rt).iter().map(|r| r.rect[3]).collect();
    assert!(heights[0] >= 60.0, "three lines or more: {heights:?}");
    assert_eq!(heights[1], 32.0);
    let (menu, says) = (rt.presented("c-mode-menu").unwrap().0, words(&rt, CLAUDE[2].2).unwrap().rect);
    assert!(says[0] + says[2] <= menu[0] + menu[2] - 16.0, "{says:?} in {menu:?}");
}

#[test]
fn one_group_needs_no_heading() {
    let rt = draw(&[("default", "Default", ""), ("plan", "Plan", "")]);
    let said = rt.elements().into_iter().filter(|e| e.text.as_deref() == Some("Ask first")).count();
    assert_eq!(said, 1, "only the chip says it");
}

#[test]
fn the_arrow_keys_reach_a_mode_and_return_picks_it() {
    let mut rt = draw(CLAUDE);
    for key in [Key::Home, Key::Down, Key::Enter] {
        rt.key(KeyEvent { key, mods: Mods::default() });
        rt.frame(0.016);
    }
    assert_eq!(rt.state.acts, [ControlAct::Mode("acceptEdits".into())]);
}

#[test]
fn the_modes_of_pi_group_by_risk() {
    use super::controls::{Risk, chip_label, mode_kind};
    let rt = draw(&[("fullAccess", "Full access", ""), ("acceptEdits", "Accept edits", ""), ("default", "Ask first", "")]);
    let names: Vec<_> = rows(&rt).into_iter().filter_map(|r| r.label).collect();
    assert_eq!(names, ["Ask first", "Accept edits", "Full access"]);
    assert!(words(&rt, "Other modes").is_none());
    assert!(words(&rt, "Use with care.").is_some());
    assert_eq!(["default", "acceptEdits", "fullAccess"].map(|id| mode_kind(id).0), [Risk::Ask, Risk::Act, Risk::Danger]);
    assert_eq!(chip_label("fullAccess", "Full access"), "Full access");
}
