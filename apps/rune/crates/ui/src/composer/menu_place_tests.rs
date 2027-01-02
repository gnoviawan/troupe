//! Where the composer's menus open: at the control that opened them, and whole on screen when the
//! composer sits in a clipped pane of a split.

use std::rc::Rc;

use rune::{El, Env, Runtime, TextEdit, col, el, row};

use super::connectors::{ConnectorRow, Connectors};
use super::controls::{ModeRow, ModeView, UsageView};
use super::limit_dock::{LimitDock, Menu, MenuRow, MenuTrigger, Next, OnLimit, limit_dock};
use super::selector::SelectorHooks;
use super::menu::{Item, Row, Section};
use super::view::{AgentChoice, Foot, Hooks, MenuView, NARROW_PX, PLACEHOLDER, Place, Spec, composer};

const WINDOW: (f32, f32) = (1280.0, 800.0);

struct S {
    edit: TextEdit,
    /// The menu that is open.
    open: &'static str,
    /// The limit dock over the field: near the limit, or at it.
    dock: Option<bool>,
    place: Place,
    /// The pane's left edge and width.
    pane: (f32, f32),
    /// The height of the pane over it.
    over: f32,
    disabled: bool,
    /// The menu's rows picked.
    picked: Vec<String>,
}

fn hooks() -> Hooks<S> {
    let edit: Rc<dyn for<'a> Fn(&'a mut S) -> &'a mut TextEdit> = Rc::new(|s| &mut s.edit);
    Hooks {
        edit: edit.clone(),
        send: Rc::new(|_, _| {}),
        cancel: Rc::new(|_, _| {}),
        changed: Rc::new(|_, _| {}),
        key: Rc::new(|_, _, _| false),
        history: Rc::new(|_, _, _| false),
        measured: Rc::new(|_, _, _| {}),
        paste: Rc::new(|_, _, _| false),
        pick: Rc::new(|s: &mut S, item, _| s.picked.push(item.label.clone())),
        hover: Rc::new(|_, _| {}),
        back: Rc::new(|_, _| {}),
        add_menu: Rc::new(|_, _| {}),
        add_sheet: Rc::new(|_, _| {}),
        add: Rc::new(|_, _, _| {}),
        agent: Rc::new(|_, _| {}),
        pick_agent: Rc::new(|_, _, _| {}),
        switch: Rc::new(|_, _, _| {}),
        selector: SelectorHooks {
            act: Rc::new(|_, _, _| {}),
            search_edit: edit.clone(),
            api_key_edit: edit.clone(),
            gateway_url_edit: edit.clone(),
            gateway_key_edit: edit.clone(),
            factory_key_edit: edit,
        },
        attachment: Rc::new(|_, _| {}),
        queue: Rc::new(|_, _, _| {}),
        control: Rc::new(|_, _| {}),
        workspace: Rc::new(|_, _| {}),
        connectors: Rc::new(|_, _| {}),
    }
}

/// More commands than the menu shows at once.
fn slash() -> MenuView {
    let items = (0..20).map(|n| Item { label: format!("command-{n}"), description: None, row: Row::Command { name: format!("command-{n}"), description: None, hint: None } }).collect();
    let sections = vec![Section { heading: Some("Commands".into()), notice: None, items, rank: 0.0 }];
    MenuView { sections, highlight: 0, title: None, crumb: String::new(), empty: "No commands match." }
}

fn dock(s: &S, at_limit: bool) -> El {
    let t = theme::tokens("termul", true);
    let rows = ["Work", "Team", "Side project"].map(|name| MenuRow { id: name.into(), name: name.into(), detail: Some("49% used".into()), checked: false }).to_vec();
    let open = s.open == "limit";
    let next = if at_limit {
        let trigger = MenuTrigger::Chosen { name: "Work".into(), detail: Some("49% used".into()), tone: t.colors.success };
        let menu = Menu { trigger, rows, exhausted: Some(("Personal".into(), "Resets in 28m".into())), open };
        Next::Switch { lead: Some("Go on with"), menu: Some(menu), primary: "Switch and continue".into(), primary_icon: false, target: "Work".into() }
    } else {
        Next::Warning { switch_to: None, menu: Some(Menu { trigger: MenuTrigger::Words("Switch account"), rows, exhausted: None, open }) }
    };
    let dock = LimitDock {
        key: "limit".into(),
        at_limit,
        title: "Personal has used 91% of its 5-hour limit.".into(),
        body: Some("Resets in 28m.".into()),
        scheduled: None,
        next,
        teammate: None,
        pick_ai: false,
        phone: s.place == Place::Phone,
        dismissible: false,
    };
    limit_dock(t, &dock, &(Rc::new(|_: &mut S, _| {}) as OnLimit<S>))
}

/// The composer at the foot of its clipped pane, with a pane drawn after it.
fn view(s: &S, _: &mut rune::Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let mode = |id: &str, name: &str| ModeRow { id: id.into(), name: name.into(), description: Some("Asks before it edits".into()) };
    let (x, width) = s.pane;
    let narrow = s.place != Place::Phone && width - 32.0 < NARROW_PX;
    let spec = Spec {
        key: "c".into(),
        chat: true,
        edit: &s.edit,
        place: s.place,
        one_row: !narrow,
        narrow,
        busy: false,
        card_waits: false,
        disabled: s.disabled,
        locked: false,
        placeholder: PLACEHOLDER.into(),
        agent: Some("Opus".into()),
        agent_visual: None,
        agents: ["Opus", "Codex"].map(|name| AgentChoice { id: name.into(), name: name.into(), picked: name == "Opus", visual: None }).into(),
        agent_icons: None,
        agent_open: s.open == "agent",
        switch: None,
        selector: None,
        foot: Foot::Chat { worktree: Some("charming".into()), branch: None },
        connectors: Connectors {
            rows: (0..3).map(|n| ConnectorRow { id: n.to_string(), name: format!("server {n}"), on: true, needs_sign_in: false, icon: None }).collect(),
            open: s.open == "connectors",
            ..Connectors::default()
        },
        attachments: &[],
        thumbs: Vec::new(),
        attachment_hover: None,
        drop_active: false,
        menu: (s.open == "slash").then(slash),
        menu_in_page: false,
        add_open: matches!(s.open, "add" | "tools"),
        skills_by_dollar: false,
        tools_open: s.open == "tools",
        skills: crate::composer::skills::Skills::default(),
        matched: None,
        queue: Vec::new(),
        queue_open: true,
        queue_announcement: String::new(),
        queue_steer_joins_turn: None,
        resuming: false,
        history: None,
        strips: None,
        holds: false,
        suggestion: None,
        prompt: s.dock.map(|at_limit| dock(s, at_limit)).into_iter().collect(),
        mode: Some(ModeView {
            current: "default".into(),
            modes: vec![mode("default", "Default"), mode("acceptEdits", "Accept edits"), mode("bypassPermissions", "Bypass")],
            agent_name: None,
            open: s.open == "mode",
            opencode: false,
            disabled: false,
        }),
        usage: Some(UsageView { used: 50.0, size: 100.0, baseline: 0.0, open: s.open == "context", compact: None, cost: None, per_turn: false, stale: false }),
        cta: None,
        talk: None,
    };
    let pane = col()
        .w(width)
        .grow(1.0)
        .min_h(0.0)
        .clip_rounded(0.0)
        .px(16.0)
        .pb(12.0)
        .justify_end()
        .items_center()
        .child(col().w_full().max_w(768.0).child(composer(t, spec, &hooks())));
    let other = |key: &str| el().key(key.to_owned()).h_full().fill(t.colors.background);
    crate::overlay::root(row().w_full().h_full().child(other("before").w(x)).child(col().h_full().child(el().key("over").h(s.over)).child(pane)).child(other("after").grow(1.0)), Vec::new())
}

/// The keys of a menu's trigger and surface.
fn keys(open: &str) -> (&'static str, &'static str) {
    match open {
        "limit" => ("limit-menu", "limit-accounts-menu"),
        "add" => ("c-add", "c-add-menu-menu"),
        "tools" => ("c-add-menu-item4", "c-tools-menu"),
        "mode" => ("c-mode", "c-mode-menu"),
        "connectors" => ("c-connectors", "c-connectors-menu"),
        "context" => ("c-context", "c-context-popover-content"),
        "agent" => ("c-agent", "c-agent-menu-menu"),
        other => panic!("no menu {other}"),
    }
}

fn opened(open: &'static str, dock: Option<bool>, place: Place, pane: (f32, f32)) -> Runtime<S> {
    let size = if place == Place::Phone { (390.0, 844.0) } else { WINDOW };
    opened_in(size, 0.0, open, dock, place, pane)
}

fn opened_in(size: (f32, f32), over: f32, open: &'static str, dock: Option<bool>, place: Place, pane: (f32, f32)) -> Runtime<S> {
    let mut rt = Runtime::new(S { edit: TextEdit::new(""), open: "", dock, place, pane, over, disabled: false, picked: Vec::new() }, view, size, Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt.update(|s, tx| {
        s.open = open;
        if open == "slash" {
            tx.focus("c-field", false);
        }
    });
    rt.frame(0.032);
    rt.settle_all();
    rt.frame(1.0);
    rt
}

/// An element's rect, and the part its ancestors' clips leave visible.
fn at(rt: &Runtime<S>, key: &str) -> ([f32; 4], [f32; 4]) {
    let e = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("{key} is not drawn"));
    (e.rect, e.visible)
}

/// A pane over the whole window, and the panes of a split at both edges, wide and narrow.
const PANES: [(f32, f32); 5] = [(0.0, 1280.0), (0.0, 520.0), (0.0, 300.0), (760.0, 520.0), (980.0, 300.0)];

/// Whether two spans end or start within `by` of each other.
fn shares_an_edge(a: [f32; 4], b: [f32; 4], by: f32) -> bool {
    (a[0] - b[0]).abs() <= by || (a[0] + a[2] - b[0] - b[2]).abs() <= by
}

#[test]
fn every_menu_opens_whole_at_its_control_in_a_split_pane_too() {
    for pane in PANES {
        // A notice over the field does not push the "+" menu away from its button.
        for (open, dock) in [("add", None), ("add", Some(true)), ("mode", None), ("connectors", None), ("context", None), ("agent", None)] {
            let rt = opened(open, dock, Place::Chat, pane);
            let (trigger, menu) = keys(open);
            let ((t, _), (m, seen)) = (at(&rt, trigger), at(&rt, menu));
            assert_eq!(m, seen, "{open} in {pane:?}: the pane cuts nothing off");
            assert!(shares_an_edge(t, m, 8.0), "{open} in {pane:?}: {m:?} lines up with {t:?}");
            let gap = t[1] - m[1] - m[3];
            assert!((3.0..=5.0).contains(&gap), "{open} in {pane:?}: {m:?} is just over {t:?}");
        }
        let rt = opened("tools", None, Place::Chat, pane);
        let (trigger, menu) = keys("tools");
        let ((t, _), (m, seen)) = (at(&rt, trigger), at(&rt, menu));
        assert_eq!(m, seen, "tools in {pane:?}: the pane cuts nothing off");
        let gap = (m[0] - t[0] - t[2]).max(t[0] - m[0] - m[2]);
        assert!((0.0..=12.0).contains(&gap), "tools in {pane:?}: {m:?} is beside its row {t:?}");
    }
}

#[test]
fn the_account_menu_opens_at_its_button_and_clears_the_notice() {
    let desktop = PANES.map(|pane| (Place::Chat, pane));
    for (place, pane) in desktop.into_iter().chain([(Place::Phone, (0.0, 390.0))]) {
        for at_limit in [false, true] {
            let rt = opened("limit", Some(at_limit), place, pane);
            let (trigger, menu) = keys("limit");
            let ((t, _), (m, seen), (notice, _)) = (at(&rt, trigger), at(&rt, menu), at(&rt, "limit"));
            assert_eq!(m, seen, "at the limit {at_limit}, {pane:?}: the pane cuts nothing off");
            assert!(shares_an_edge(t, m, 1.0), "at the limit {at_limit}, {pane:?}: {m:?} lines up with {t:?}");
            let gap = notice[1] - m[1] - m[3];
            assert!((3.0..=5.0).contains(&gap), "at the limit {at_limit}, {pane:?}: {m:?} sits on {notice:?}");
        }
    }
}

#[test]
fn the_slash_menu_stays_whole_under_another_pane_and_in_a_short_window() {
    let panes = PANES.map(|pane| (WINDOW, 0.0, pane));
    for (size, over, pane) in panes.into_iter().chain([(WINDOW, 520.0, PANES[0]), ((900.0, 340.0), 0.0, (0.0, 900.0))]) {
        for dock in [None, Some(true)] {
            let rt = opened_in(size, over, "slash", dock, Place::Chat, pane);
            let ((m, seen), (card, _), (first, first_seen)) = (at(&rt, "c-menu"), at(&rt, "c-card"), at(&rt, "c-row-0"));
            assert_eq!(m, seen, "{size:?}, {over} over {pane:?}: nothing cuts it off");
            assert!(m[1] >= 8.0, "{size:?}, {over} over {pane:?}: {m:?} stays in the window");
            assert_eq!((m[0], m[2]), (card[0], card[2]), "as wide as the card");
            assert_eq!(m[1] + m[3] + 12.0, card[1], "{size:?}, {over} over {pane:?}: over the card");
            assert_eq!(first, first_seen, "{size:?}, {over} over {pane:?}: the lit row shows");
        }
    }
}

#[test]
fn the_slash_menu_goes_with_the_fields_focus_and_a_press_on_it_keeps_both() {
    let shown = |rt: &Runtime<S>| rt.elements().iter().any(|e| e.key.as_deref() == Some("c-menu") && !e.exiting);
    let mut rt = opened_in(WINDOW, 520.0, "slash", None, Place::Chat, PANES[0]);
    // A row over the pane above.
    let ([x, y, w, h], _) = at(&rt, "c-row-0");
    assert!(y + h < 520.0, "the row lies over the other pane");
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.frame(1.1);
    assert!(shown(&rt), "pressing a row does not close the menu under the pointer");
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    rt.frame(1.2);
    assert_eq!(rt.state.picked, ["command-0"]);
    assert!(rt.state.edit.focused, "typing goes on");
    // Its heading, its edge and the line under a list with no match are the menu's too.
    let ([mx, my, mw, _], _) = at(&rt, "c-menu");
    for (px, py) in [(mx + 20.0, my + 16.0), (mx + mw - 3.0, my + 40.0), (mx + mw / 2.0, my + 2.0)] {
        rt.pointer_down(px, py);
        rt.pointer_up(px, py);
        rt.frame(1.25);
        assert!(shown(&rt) && rt.state.edit.focused, "a press at {px}, {py} keeps the menu");
    }
    assert_eq!(rt.state.picked.len(), 1, "and picks nothing");

    rt.update(|_, tx| tx.focus("c-add", false));
    rt.frame(1.3);
    rt.settle_all();
    rt.frame(2.0);
    assert!(!shown(&rt), "focus left the field");
    rt.update(|_, tx| tx.focus("c-field", false));
    rt.frame(2.1);
    assert!(shown(&rt), "back in the field, the command is still being typed");
    rt.update(|s, _| s.disabled = true);
    rt.frame(2.2);
    rt.settle_all();
    rt.frame(3.0);
    assert!(!shown(&rt), "a field that takes no keys offers nothing");
}
