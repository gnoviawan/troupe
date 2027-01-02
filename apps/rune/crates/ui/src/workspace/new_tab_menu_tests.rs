//! `NewTabMenu` in the active pane, with the long shortcut labels a desktop shows.

use model::Ids;
use rune::{Cx, El, Env, Runtime, text};

use super::*;
use crate::overlay;

/// A remapped binding as long as a user can record: wider than a 224 px menu leaves it.
const LONG: &str = "Ctrl+Shift+Alt+Super+PageDown";

struct Counter(u32);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

struct S {
    ws: Workspace,
    terminal: String,
}

fn lens(s: &mut S) -> &mut Workspace {
    &mut s.ws
}

fn view(s: &S, cx: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let mut layer = Vec::new();
    let empty = || text("empty");
    let body = super::view(
        &s.ws,
        lens,
        t,
        cx,
        Slots {
            leading: Vec::new(),
            empty: &empty,
            launcher: &|| text("launcher"),
            new_tab: NewTab {
                chat: true,
                chat_shortcut: Some("Alt+T".to_owned()),
                terminal_shortcut: Some(s.terminal.clone()),
                browser_shortcut: Some("Alt+Shift+N".to_owned()),
                ..NewTab::default()
            },
            tab: &|_| None,
            title: &|_| None,
            badge: &|_| 0,
            glyph: &|_| None,
            chat_tab: &|_| super::ChatTab::default(),
            browser_tab: &|_| super::BrowserTab::default(),
            editor_busy: &|_| false,
            editor_slot: &|_| crate::editor::EditorSlot::Idle,
            terminal_closing: &|_| false,
            reload_blocked: &|_| None,
            can_fork: &|_| false,
            pop_out: false,
            dark: true,
            caption: 0.0,
        },
        &mut layer,
    );
    overlay::root(body, layer)
}

fn open_menu() -> Runtime<S> {
    open_with(LONG)
}

/// The open menu's rect when every shortcut is short.
fn open_short() -> [f32; 4] {
    let rt = open_with("Alt+N");
    rt.elements().into_iter().find(|e| e.role == "menu" && !e.exiting).expect("the open menu").rect
}

fn open_with(terminal: &str) -> Runtime<S> {
    let mut ws = Workspace::new(Box::new(Counter(0)));
    ws.activate("p", None);
    let pane = ws.tree().active_pane_id.clone();
    ws.menu = Some(pane);
    let mut rt = Runtime::new(S { ws, terminal: terminal.to_owned() }, view, (1000.0, 700.0), Env::new(true, 1.0));
    for _ in 0..3 {
        rt.frame(0.016);
    }
    rt.settle_all();
    rt.frame(0.0);
    rt
}

/// The text element that paints `words`, as laid out.
fn words(rt: &Runtime<S>, words: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| e.role == "text" && e.text.as_deref() == Some(words) && !e.exiting)
        .unwrap_or_else(|| panic!("no text \"{words}\""))
        .rect
}

/// `min-w-56`: the menu is at least 224 px wide and grows with its rows, so a long shortcut
/// stays inside it instead of running past its edge.
#[test]
fn the_new_tab_menu_grows_past_224_px_to_hold_a_long_shortcut() {
    let rt = open_menu();
    let menu = rt
        .elements()
        .into_iter()
        .find(|e| e.role == "menu" && !e.exiting)
        .expect("the open menu")
        .rect;
    assert!(menu[2] > 224.0, "wider than the 224 px minimum: {menu:?}");
    let shortcut = words(&rt, LONG);
    assert!(shortcut[0] + shortcut[2] <= menu[0] + menu[2], "the shortcut ends inside the menu: {shortcut:?} in {menu:?}");
    let short = open_short();
    assert!(short[2] >= 224.0, "short rows keep the 224 px minimum: {short:?}");
    assert!(short[2] < menu[2], "and do not take the long shortcut's width: {short:?} < {menu:?}");
}
