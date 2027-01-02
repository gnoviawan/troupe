//! The docked notices' one layout, drawn by the three notices that use it.

use std::rc::Rc;

use rune::{Env, Runtime};

use super::limit_dock::{LimitDock, Menu, MenuRow, MenuTrigger, Next, limit_dock};
use crate::chat::lifecycle::{Stopped, stopped_notice};
use crate::chat::notice::{Actions, Spec, error_notice};

struct S {
    kind: &'static str,
    w: f32,
    phone: bool,
    /// The room over the notice.
    above: f32,
}

fn view(s: &S, _: &mut rune::Cx<S>) -> rune::El {
    let t = theme::tokens("termul", true);
    let limit = |next: Next| {
        let dock = LimitDock { key: "n".into(), at_limit: true, title: "Personal reached its 5-hour limit".into(), body: Some("Resets in 2h 40m.".into()), scheduled: None, next, teammate: None, pick_ai: s.kind == "pick", phone: s.phone, dismissible: false };
        limit_dock(t, &dock, &(Rc::new(|_: &mut S, _| {}) as super::limit_dock::OnLimit<S>))
    };
    let notice = match s.kind {
        "stopped" => stopped_notice(t, Stopped { key: "n".into(), reason: None, action: "Resume chat", new_chat: true, phone: s.phone }, |_: &mut S| {}, |_: &mut S| {}),
        "error" | "final" => error_notice(
            t,
            Spec { key: "n".into(), title: "The last turn did not finish.", message: "Internal error".into(), code: (s.kind == "error").then_some(-32603.0), data: None, raw: None, details_open: false, retry: (s.kind == "error").then_some("Retry"), phone: s.phone },
            Actions { details: Box::new(|_: &mut S| {}), retry: Box::new(|_: &mut S| {}), dismiss: Box::new(|_: &mut S| {}), fix: None },
        ),
        "no room" => limit(Next::NoRoom { add_account: true, resume: true, passed: false }),
        _ => limit(Next::Switch {
            lead: Some("Go on with"),
            menu: Some(Menu {
                trigger: MenuTrigger::Chosen { name: "Work".into(), detail: Some("12% used".into()), tone: t.colors.success },
                rows: vec![
                    MenuRow { id: "work".into(), name: "Work".into(), detail: Some("12% used".into()), checked: true },
                    MenuRow { id: "team".into(), name: "Team".into(), detail: None, checked: false },
                ],
                exhausted: Some(("Personal".into(), "Resets in 2h 40m".into())),
                open: s.kind == "menu",
            }),
            primary: "Switch and continue".into(),
            primary_icon: false,
            target: "work".into(),
        }),
    };
    rune::col().h(600.0).pt(s.above).child(rune::col().w(s.w).child(notice))
}

fn draw(kind: &'static str, w: f32, phone: bool) -> Runtime<S> {
    draw_under(300.0, kind, w, phone)
}

fn draw_under(above: f32, kind: &'static str, w: f32, phone: bool) -> Runtime<S> {
    let mut rt = Runtime::new(S { kind, w, phone, above }, view, (800.0, 600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn rect(rt: &Runtime<S>, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} is not drawn")).0
}

fn right(r: [f32; 4]) -> f32 {
    r[0] + r[2]
}

/// The left edge of the drawn text that is exactly `words`.
fn text_x(rt: &Runtime<S>, words: &str) -> f32 {
    rt.elements().into_iter().find(|e| e.text.as_deref() == Some(words)).unwrap_or_else(|| panic!("no text {words}")).rect[0]
}

#[test]
fn a_secondary_action_starts_on_the_titles_edge_and_the_primary_ends_at_the_right() {
    for (kind, title, first, primary, inset) in [
        ("stopped", "This chat stopped.", "New chat", "n-action", 16.0),
        ("no room", "Personal reached its 5-hour limit", "Add account", "n-resume", 16.0),
        ("switch", "Personal reached its 5-hour limit", "Go on with", "n-switch", 16.0),
    ] {
        let rt = draw(kind, 768.0, false);
        assert_eq!(text_x(&rt, first), text_x(&rt, title), "{kind}: the first action's text sits under the title");
        assert_eq!(right(rect(&rt, primary)), 768.0 - inset, "{kind}: the primary ends the row");
    }
    let rt = draw("error", 768.0, false);
    assert_eq!(text_x(&rt, "Details"), text_x(&rt, "The last turn did not finish."));
    assert!(right(rect(&rt, "n-retry")) < rect(&rt, "n-dismiss")[0] + 8.0, "Dismiss comes after the primary");
}

#[test]
fn a_dock_keeps_its_actions_inside_a_narrow_pane_and_a_phone() {
    for (kind, primary) in [("stopped", "n-action"), ("no room", "n-resume"), ("switch", "n-switch"), ("error", "n-retry")] {
        for phone in [false, true] {
            let rt = draw(kind, 340.0, phone);
            let [x, y, w, h] = rect(&rt, primary);
            let dock = rect(&rt, "n");
            assert!(x >= 0.0 && x + w <= 340.0, "{kind}, phone {phone}: {x} + {w} stays in the dock");
            assert!(y + h <= dock[1] + dock[3], "{kind}, phone {phone}: the dock grows around a second row");
            assert!(!phone || h >= 44.0, "{kind}: a thumb-sized action");
        }
    }
}

#[test]
fn a_notice_with_only_dismiss_keeps_it_on_the_titles_line() {
    let rt = draw("final", 768.0, false);
    let title = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("The last turn did not finish.")).expect("the title").rect;
    let [_, y, _, h] = rect(&rt, "n-dismiss");
    assert!((y + h / 2.0 - title[1] - title[3] / 2.0).abs() <= 3.0, "{y} {h} beside {title:?}");
    assert!(rect(&rt, "n")[3] < rect(&draw("error", 768.0, false), "n")[3], "no empty row");
}

#[test]
fn the_account_menu_marks_the_chosen_account_and_names_the_exhausted_one() {
    let rt = draw("menu", 768.0, false);
    let rows: Vec<(String, String, bool)> = rt
        .elements()
        .into_iter()
        .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("n-accounts-item") && !k.contains('/')))
        .map(|e| (e.role.to_owned(), e.label.unwrap_or_default(), e.focusable))
        .collect();
    assert_eq!(
        rows,
        [
            ("menuitemradio".to_owned(), "Work 12% used".to_owned(), true),
            ("menuitemradio".to_owned(), "Team".to_owned(), true),
            ("menuitem".to_owned(), "Personal Resets in 2h 40m".to_owned(), false),
        ]
    );
}

#[test]
fn the_account_menu_opens_over_the_whole_notice_and_stays_on_screen() {
    let menu = |above| {
        let mut rt = draw_under(above, "menu", 768.0, false);
        rt.frame(0.016);
        rt.settle_all();
        (rect(&rt, "n-accounts-menu"), rect(&rt, "n"))
    };
    let (list, notice) = menu(300.0);
    assert!(list[1] + list[3] <= notice[1], "clear of the notice: {list:?} {notice:?}");
    let (list, _) = menu(10.0);
    assert!(list[1] >= 0.0 && list[1] + list[3] <= 600.0, "on screen with no room above: {list:?}");
}

/// "Pick another AI" was pushed in by its own padding, under a line that starts at the title.
#[test]
fn on_a_phone_a_button_that_starts_a_line_has_its_words_under_the_title() {
    for w in [358.0, 288.0] {
        let rt = draw("pick", w, true);
        let title = text_x(&rt, "Personal reached its 5-hour limit");
        assert!((text_x(&rt, "Pick another AI") - title).abs() < 0.5 && (text_x(&rt, "Go on with") - title).abs() < 0.5, "{w}");
        let (menu, pick, go) = (rect(&rt, "n-menu"), rect(&rt, "n-pick-ai"), rect(&rt, "n-switch"));
        assert!(menu[1] + menu[3] <= pick[1] && pick[1] + pick[3] <= go[1], "{w}: {menu:?}, {pick:?}, {go:?}");
        assert!((right(go) - (w - 16.0)).abs() < 0.5, "{w}: the primary ends its row, {go:?}");
    }
    let rt = draw("pick", 768.0, false);
    assert_eq!(rect(&rt, "n-pick-ai")[1], rect(&rt, "n-menu")[1], "a window has them in one line");
}
