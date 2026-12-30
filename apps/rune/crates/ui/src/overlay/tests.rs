use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime, col, el};

use super::*;
use crate::Button;

#[derive(Default)]
struct S {
    overlays: Overlays,
    renamed: u32,
}

fn view(s: &S, _cx: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let mut layer = Vec::new();
    let opener = Button::new("View options").build(t).key("opener").on_press(|s: &mut S| s.overlays.open("menu"));
    let menu = Menu::new("menu")
        .item(MenuItem::new("Rename…").on_select(|s: &mut S| s.overlays.open("rename")))
        .item(MenuItem::new("Split right"))
        .open(s.overlays.is_open("menu"))
        .on_close(|s: &mut S| {
            s.overlays.close("menu");
        })
        .build(t, &mut layer, opener);
    Dialog::new("rename", "Rename session")
        .description("The name shows in the tab bar.")
        .footer(Button::new("Save").build(t).key("save").on_press(|s: &mut S| s.renamed += 1))
        .open(s.overlays.is_open("rename"))
        .on_close(|s: &mut S| {
            s.overlays.close("rename");
        })
        .build(t, &mut layer);
    root(col().padding(20.0).child(menu), layer)
}

fn runtime() -> Runtime<S> {
    let mut rt = Runtime::new(S::default(), view, (800.0, 600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn press(rt: &mut Runtime<S>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    rt.frame(0.016);
}

fn tap(rt: &mut Runtime<S>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
}

fn focused(rt: &Runtime<S>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key)
}

fn present(rt: &Runtime<S>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

#[test]
fn escape_closes_the_dialog_then_the_menu_and_focus_returns_to_the_opener() {
    let mut rt = runtime();
    press(&mut rt, Key::Tab);
    assert_eq!(focused(&rt).as_deref(), Some("opener"));
    press(&mut rt, Key::Text(" ".into()));
    assert!(present(&rt, "menu-menu"), "Space on the opener opens the menu");

    assert_eq!(focused(&rt).as_deref(), Some("menu-item0"), "a menu the keyboard opened focuses its first row");
    press(&mut rt, Key::Down);
    assert_eq!(focused(&rt).as_deref(), Some("menu-item1"));
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Text(" ".into()));
    assert_eq!(rt.state.overlays.top(), Some("rename"));
    assert!(present(&rt, "rename-dialog"), "the dialog opens over the menu");

    press(&mut rt, Key::Escape);
    assert_eq!(rt.state.overlays.top(), Some("menu"), "Escape closes the dialog only");
    assert!(present(&rt, "menu-menu"));
    assert!(!present(&rt, "rename-dialog"));

    press(&mut rt, Key::Escape);
    assert_eq!(rt.state.overlays.depth(), 0);
    assert!(!present(&rt, "menu-menu"));
    assert_eq!(focused(&rt).as_deref(), Some("opener"), "focus returns to the opener");
}

#[test]
fn tab_stays_inside_the_open_dialog() {
    let mut rt = runtime();
    rt.update(|s, _| s.overlays.open("rename"));
    rt.frame(0.016);
    let inside = ["close", "save"];
    for _ in 0..4 {
        press(&mut rt, Key::Tab);
        let key = focused(&rt);
        assert!(key.as_deref().is_some_and(|k| inside.contains(&k)), "focus left the dialog: {key:?}");
    }
}

#[test]
fn a_press_outside_closes_the_top_overlay() {
    let mut rt = runtime();
    tap(&mut rt, "opener");
    assert!(rt.state.overlays.is_open("menu"));
    rt.pointer_down(700.0, 500.0);
    rt.pointer_up(700.0, 500.0);
    rt.frame(0.016);
    assert_eq!(rt.state.overlays.depth(), 0);
}

#[test]
fn the_back_stack_closes_from_the_top_and_takes_children_with_a_parent() {
    let mut o = Overlays::default();
    o.open("sheet");
    o.open("sheet/model");
    o.open("sheet/model/effort");
    o.open("sheet");
    assert_eq!(o.depth(), 3, "opening an open key changes nothing");
    assert_eq!(o.above("sheet"), ["sheet/model".to_owned(), "sheet/model/effort".to_owned()]);
    assert_eq!(o.pop().as_deref(), Some("sheet/model/effort"));
    assert_eq!(o.close("sheet"), vec!["sheet/model".to_owned(), "sheet".to_owned()]);
    assert_eq!(o.depth(), 0);
    assert!(o.close("sheet").is_empty());
}

#[test]
fn history_sentinels_follow_the_stack_and_tell_back_presses_from_our_own() {
    let mut h = HistorySentinels::default();
    assert_eq!(h.reconcile(2), Some(HistoryStep::Push(1..3)));
    assert_eq!(h.reconcile(2), None);
    // Escape closed one overlay: consume its entry; the popstate that causes is ours.
    assert_eq!(h.reconcile(1), Some(HistoryStep::Back(1)));
    assert_eq!(h.popstate(1), 0);
    // The user pressed back onto a page entry: the top overlay closes and no step follows.
    assert_eq!(h.popstate(0), 1);
    assert_eq!(h.reconcile(0), None);
    // A back press with nothing open is the page's own.
    assert_eq!(h.popstate(0), 0);
}

#[test]
fn history_sentinels_mark_their_own_back_step_so_a_router_ignores_its_stale_url() {
    let mut h = HistorySentinels::default();
    assert_eq!(h.reconcile(1), Some(HistoryStep::Push(1..2)));
    // A palette pick closes the palette: our back step lands under the sentinel.
    assert_eq!(h.reconcile(0), Some(HistoryStep::Back(1)));
    h.popstate(0);
    assert!(h.last_pop_was_own(), "our own step: the URL it lands on predates the pick");
    // The user's Back is not ours.
    h.popstate(0);
    assert!(!h.last_pop_was_own());
}

#[test]
fn history_sentinels_close_one_overlay_per_entry_and_undo_a_forward() {
    let mut h = HistorySentinels::default();
    assert_eq!(h.reconcile(3), Some(HistoryStep::Push(1..4)));
    assert_eq!(h.popstate(1), 2, "going back two entries closes two overlays");
    assert_eq!(h.reconcile(1), None);
    // Forward lands on a sentinel whose overlay is gone: step back off it, close nothing.
    assert_eq!(h.popstate(2), 0);
    assert_eq!(h.reconcile(1), Some(HistoryStep::Back(1)));
}

#[test]
fn a_reloaded_page_is_not_on_an_overlay_entry_though_the_browser_kept_it() {
    // Before the reload the page sat on a sentinel, and the browser still has that entry.
    let mut before = HistorySentinels::default();
    assert_eq!(before.reconcile(2), Some(HistoryStep::Push(1..3)));
    assert!(before.on_entry());
    // The reload starts the counters over: the kept entry's overlay is gone and nothing will
    // ever consume the entry, so the hash router settles again instead of staying stuck.
    let mut after = HistorySentinels::default();
    assert!(!after.on_entry());
    assert_eq!(after.reconcile(0), None, "no step follows: the orphaned entries are inert");
}

#[test]
fn on_entry_follows_the_pushed_sentinels_across_backs_and_forwards() {
    let mut h = HistorySentinels::default();
    assert!(!h.on_entry());
    assert_eq!(h.reconcile(2), Some(HistoryStep::Push(1..3)));
    assert!(h.on_entry());
    // Escape closed both overlays: our own back step consumes the entries. Until its popstate
    // lands the page is still on a sentinel, or the hash router would read the entry early.
    assert_eq!(h.reconcile(0), Some(HistoryStep::Back(2)));
    assert!(h.on_entry());
    assert_eq!(h.popstate(0), 0);
    assert!(!h.on_entry());
    // The user backing out one entry at a time is on a sentinel until the last one closes.
    assert_eq!(h.reconcile(2), Some(HistoryStep::Push(1..3)));
    assert_eq!(h.popstate(1), 1);
    assert!(h.on_entry(), "the page sits on the depth-1 sentinel");
    assert_eq!(h.popstate(0), 1);
    assert!(!h.on_entry());
}

#[test]
fn a_failed_history_call_keeps_the_entries_that_exist() {
    let mut h = HistorySentinels::default();
    assert_eq!(h.reconcile(2), Some(HistoryStep::Push(1..3)));
    h.failed(1);
    assert_eq!(h.reconcile(0), Some(HistoryStep::Back(1)), "never back over an entry never pushed");
    h.failed(1);
    assert_eq!(h.reconcile(1), None, "a failed back expects no popstate");
}

#[test]
fn toasts_show_four_and_leave_after_their_time() {
    let mut toasts = Toasts::default();
    for i in 0..5 {
        toasts.push(0.0, ToastKind::Message, format!("toast {i}"), None);
    }
    assert_eq!(toasts.visible().iter().map(|t| t.id).collect::<Vec<_>>(), [2, 3, 4, 5]);
    assert!(toasts.expire(toast::DURATION + 0.1));
    let left: Vec<_> = toasts.visible().iter().map(|t| t.title.clone()).collect();
    assert_eq!(left, ["toast 0"], "the waiting toast gets its full time once shown");
    assert!(!toasts.expire(toast::DURATION + 1.0));
    assert!(toasts.expire(2.0 * toast::DURATION + 0.2));
    assert!(toasts.visible().is_empty());
}

#[test]
fn a_loading_toast_is_updated_in_place_and_keeps_its_place_and_clock() {
    let mut toasts = Toasts::default();
    let first = toasts.push(0.0, ToastKind::Loading, "Downloading update 0.7.1...", Some("0% complete"));
    toasts.stick(first);
    let other = toasts.push(0.0, ToastKind::Success, "Saved", None);
    toasts.update(first, "Downloading update 0.7.1...", Some("42% complete"));
    let shown = toasts.visible();
    assert_eq!(shown.iter().map(|t| t.id).collect::<Vec<_>>(), [first, other], "it keeps its place");
    assert_eq!(shown[0].description.as_deref(), Some("42% complete"));
    assert_eq!(shown[0].kind, ToastKind::Loading);
    assert!(shown[0].sticky && shown[0].until.is_none(), "it has no timer");
    // An unknown id changes nothing.
    toasts.update(99, "x", None);
    assert_eq!(toasts.visible().len(), 2);
    assert!(toasts.expire(toast::DURATION + 0.1), "the other toast leaves on its clock");
    assert!(toasts.contains(first), "a loading toast stays until it is dismissed");
}

#[test]
fn a_sheet_drag_closes_past_the_threshold_or_on_a_flick_and_settles_otherwise() {
    use rune::Phase::{Down, Move, Up};
    let h = 600.0;
    let mut d = SheetDrag::default();
    d.step(Down, 0.0, 0.0, h, false);
    assert_eq!(d.step(Move, 3.0, 0.01, h, false), SheetRelease::None);
    assert_eq!(d.y, 0.0, "a tap stays a tap inside the slop");
    d.step(Move, 80.0, 0.1, h, false);
    assert_eq!(d.y, 80.0);
    assert_eq!(d.step(Up, 80.0, 0.5, h, false), SheetRelease::Close, "past min(64, 15 %) closes");
    assert_eq!(d.y, 0.0);

    d.step(Down, 0.0, 1.0, h, false);
    d.step(Move, 10.0, 1.1, h, false);
    d.step(Move, 30.0, 2.0, h, false);
    assert_eq!(d.step(Up, 30.0, 2.01, h, false), SheetRelease::Settle, "a slow short pull springs back");

    d.step(Down, 0.0, 3.0, h, false);
    d.step(Move, 30.0, 3.05, h, false);
    assert_eq!(d.step(Up, 30.0, 3.06, h, false), SheetRelease::Close, "a downward flick closes");

    d.step(Down, 0.0, 4.0, h, false);
    d.step(Move, -50.0, 4.1, h, false);
    assert_eq!(d.y, -10.0, "an upward pull follows a fifth of the finger");
    assert_eq!(d.step(Up, -50.0, 4.2, h, true), SheetRelease::Settle);
}

#[test]
fn a_toast_a_dismissal_reveals_gets_its_full_time() {
    let mut toasts = Toasts::default();
    for i in 0..5 {
        toasts.push(0.0, ToastKind::Message, format!("toast {i}"), None);
    }
    toasts.dismiss(3);
    assert!(!toasts.expire(1.0));
    let first = &toasts.visible()[0];
    assert_eq!((first.title.as_str(), first.until), ("toast 0", Some(1.0 + toast::DURATION)));
    assert!(toasts.expire(toast::DURATION + 0.1), "the others leave on their own time");
    assert_eq!(toasts.visible().len(), 1);
}

#[test]
fn a_toast_can_stay_longer_or_shorter_than_the_default() {
    let mut toasts = Toasts::default();
    let undo = toasts.push(0.0, ToastKind::Message, "Note deleted", None);
    let saved = toasts.push(0.0, ToastKind::Message, "Saved to Notes", None);
    toasts.lasts(undo, 5.0, 0.0);
    toasts.lasts(saved, 2.0, 0.0);
    assert!(toasts.expire(2.1));
    assert_eq!(toasts.visible().iter().map(|t| t.id).collect::<Vec<_>>(), [undo]);
    assert!(!toasts.expire(toast::DURATION + 0.1), "the undo toast outlives the default");
    assert!(toasts.expire(5.1));
    assert!(toasts.visible().is_empty());
}

#[test]
fn a_hovered_stack_keeps_the_time_its_toasts_had_left() {
    let mut toasts = Toasts::default();
    toasts.push(0.0, ToastKind::Message, "Saved", None);
    toasts.hold(Hold::Pointer, true, 1.0);
    assert!(toasts.paused());
    assert_eq!(toasts.next_expiry(), None, "no clock is due while the pointer rests on the stack");
    assert!(!toasts.expire(30.0), "a toast does not leave under the pointer");
    assert_eq!(toasts.visible().len(), 1);
    toasts.hold(Hold::Pointer, false, 30.0);
    assert!(!toasts.paused());
    assert_eq!(toasts.visible()[0].until, Some(33.0), "3 of its 4 seconds were left at 1.0");
    assert!(!toasts.expire(32.9));
    assert!(toasts.expire(33.1));
    assert!(toasts.visible().is_empty());
}

#[test]
fn a_hidden_page_holds_the_stack_and_showing_it_releases_it() {
    let mut toasts = Toasts::default();
    let id = toasts.push(0.0, ToastKind::Message, "Saved", None);
    toasts.hold(Hold::Hidden, true, 2.0);
    assert!(!toasts.expire(60.0));
    assert_eq!(toasts.next_expiry(), None);
    // A toast raised while the page is away starts once it shows, with its whole time.
    let fresh = toasts.push(30.0, ToastKind::Message, "Pushed in the background", None);
    assert_eq!(toasts.visible().iter().find(|t| t.id == fresh).and_then(|t| t.until), None);
    toasts.hold(Hold::Hidden, false, 60.0);
    let until = |id: u64| toasts.visible().iter().find(|t| t.id == id).and_then(|t| t.until);
    assert_eq!(until(id), Some(62.0), "the first toast had 2 seconds left at 2.0");
    assert_eq!(until(fresh), Some(64.0), "the background toast gets its full four seconds on show");
    assert!(toasts.expire(62.1));
    assert!(!toasts.expire(63.9));
    assert!(toasts.expire(64.1));
}

#[test]
fn one_reason_releasing_leaves_the_toasts_held_by_the_other() {
    let mut toasts = Toasts::default();
    toasts.push(0.0, ToastKind::Message, "Saved", None);
    toasts.hold(Hold::Pointer, true, 1.0);
    toasts.hold(Hold::Hidden, true, 2.0);
    toasts.hold(Hold::Pointer, false, 3.0);
    assert!(toasts.paused(), "the hidden page still holds it");
    assert!(!toasts.expire(20.0));
    toasts.hold(Hold::Hidden, false, 20.0);
    assert_eq!(toasts.visible()[0].until, Some(23.0), "held from 1.0 to 20.0");
}

#[test]
fn select_wrap_options_bounds_listbox_to_trigger_and_wraps_while_default_stays_single_line() {
    const LONG: &str = "Use the incremental workspace-scoped migration pipeline with automatic rollback checkpoints and narrow viewport checks";

    #[derive(Default)]
    struct SelState {
        wrap_open: bool,
        compact_open: bool,
        picked: Option<usize>,
    }

    fn sel_view(s: &SelState, _cx: &mut Cx<SelState>) -> El {
        let t = theme::tokens("termul", true);
        let mut layer = Vec::new();
        let wrapped = Select::new("wrapped", &["Short", LONG])
            .value(s.picked)
            .label("Wrapped")
            .wrap_options(true)
            .open(s.wrap_open)
            .on_open(|s: &mut SelState| s.wrap_open = !s.wrap_open)
            .on_pick(|s: &mut SelState, i| {
                s.picked = Some(i);
                s.wrap_open = false;
            })
            .on_close(|s: &mut SelState| s.wrap_open = false)
            .build(t, &mut layer)
            .w_full();
        let compact = Select::new("compact", &["Short", LONG])
            .value(Some(0))
            .label("Compact")
            .width(224.0)
            .open(s.compact_open)
            .on_open(|s: &mut SelState| s.compact_open = !s.compact_open)
            .on_pick(|s: &mut SelState, _| s.compact_open = false)
            .on_close(|s: &mut SelState| s.compact_open = false)
            .build(t, &mut layer);
        root(col().w_full().padding(16.0).gap(12.0).child(wrapped).child(compact), layer)
    }

    let mut rt = Runtime::new(SelState::default(), sel_view, (360.0, 480.0), Env::new(true, 1.0));
    rt.frame(0.0);

    let rect_of = |rt: &Runtime<SelState>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
            .unwrap_or_else(|| panic!("missing element {key}"))
            .rect
    };

    // Open wrapping select: listbox matches trigger width (328px) and wraps LONG onto multiple lines.
    let (x, y) = rt.find("wrapped-trigger").expect("wrapped trigger");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    // The listbox grows in from 0.97; measure it where it lands.
    rt.settle_all();
    rt.frame(0.0);

    let trigger = rect_of(&rt, "wrapped-trigger");
    let listbox = rect_of(&rt, "wrapped-listbox");
    let wrapped_opt = rect_of(&rt, "option1");
    assert!((listbox[2] - trigger[2]).abs() <= 2.0, "wrapped listbox ({listbox:?}) should match trigger ({trigger:?})");
    assert!(listbox[0] >= 8.0 && listbox[0] + listbox[2] <= 352.0, "listbox must fit inside 360px window: {listbox:?}");
    assert!(wrapped_opt[3] > 40.0, "wrapped option should grow past single-line 32px height: {wrapped_opt:?}");

    // Clicking the wrapped option picks it and closes the listbox.
    let (ox, oy) = rt.find("option1").expect("wrapped option");
    rt.pointer_down(ox, oy);
    rt.pointer_up(ox, oy);
    rt.frame(0.016);
    assert_eq!(rt.state.picked, Some(1));
    assert!(!rt.state.wrap_open);

    // Default compact Select keeps single-line 32px option rows.
    let (cx, cy) = rt.find("compact-trigger").expect("compact trigger");
    rt.pointer_down(cx, cy);
    rt.pointer_up(cx, cy);
    rt.frame(0.016);
    rt.settle_all();
    rt.frame(0.0);
    let compact_opt = rect_of(&rt, "option1");
    assert!(compact_opt[3] <= 33.0, "default compact option stays single-line (<=32px): {compact_opt:?}");
}

const LONG_LABEL: &str = "Attach the selected files to this chat";

/// A menu with one long-labelled row, `width` wide or sized to its rows.
fn long_label_view(width: &Option<f32>, _cx: &mut Cx<Option<f32>>) -> El {
    let t = theme::tokens("termul", true);
    let mut layer = Vec::new();
    let opener = Button::new("New tab").build(t).key("opener");
    let mut menu = Menu::new("long-label").item(MenuItem::new(LONG_LABEL).shortcut("Ctrl+Shift+Alt+T")).open(true);
    if let Some(w) = *width {
        menu = menu.width(w);
    }
    root(col().padding(20.0).child(menu.build(t, &mut layer, opener)), layer)
}

/// The menu's rect, its row label's element and its shortcut's rect.
fn long_label_menu(width: Option<f32>) -> ([f32; 4], rune::ElementInfo, [f32; 4]) {
    let mut rt = Runtime::new(width, long_label_view, (800.0, 600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    let elements = rt.elements();
    let find = |key: &str| elements.iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no {key}"));
    let menu = elements.iter().find(|e| e.role == "menu" && !e.exiting).expect("the open menu").rect;
    let item = find("long-label-item0");
    let in_row = |words: &str| {
        elements
            .iter()
            .find(|e| e.path.starts_with(&item.path) && e.path != item.path && e.text.as_deref() == Some(words))
            .unwrap_or_else(|| panic!("no \"{words}\" in the row"))
            .clone()
    };
    (menu, in_row(LONG_LABEL), in_row("Ctrl+Shift+Alt+T").rect)
}

/// A menu that sizes to its rows grows to hold a row's whole label beside its shortcut, as
/// React's `min-w-8` menu does, instead of reading "Attach the sel…".
#[test]
fn a_menu_sized_to_its_rows_keeps_a_rows_whole_label() {
    let (menu, label, shortcut) = long_label_menu(None);
    let natural = label.text_size.expect("the label is laid out")[0];
    assert!(!label.text_cut, "the label is not cut");
    assert!(label.rect[2] >= natural - 0.5, "the whole label is drawn: {} >= {natural}", label.rect[2]);
    assert!(label.rect[0] + label.rect[2] <= shortcut[0], "the label ends before its shortcut: {:?} {shortcut:?}", label.rect);
    assert!(shortcut[0] + shortcut[2] <= menu[0] + menu[2], "the shortcut ends inside the menu: {shortcut:?} in {menu:?}");
}

/// A menu given a fixed width (the composer's 240 px worktree and branch menus, the rail's
/// 192 px "Move to group") cuts a row's long label with "…" inside its edge, and never paints
/// it past the menu.
#[test]
fn a_fixed_width_menu_cuts_a_long_label_inside_its_edge() {
    let (menu, label, shortcut) = long_label_menu(Some(160.0));
    assert_eq!(menu[2], 160.0, "the menu keeps its width: {menu:?}");
    assert!(label.text_cut, "the long label is cut with an ellipsis");
    assert!(label.rect[0] + label.rect[2] <= shortcut[0], "the label ends before its shortcut: {:?} {shortcut:?}", label.rect);
    assert!(shortcut[0] + shortcut[2] <= menu[0] + menu[2], "the shortcut ends inside the menu: {shortcut:?} in {menu:?}");
}

#[derive(Default)]
struct Sub {
    tools: bool,
}

fn sub_view(s: &Sub, _cx: &mut Cx<Sub>) -> El {
    let t = theme::tokens("termul", true);
    let mut layer = Vec::new();
    let tools = Menu::new("tools")
        .item(MenuItem::new("Computer Use").description("Operate desktop apps in the background"))
        .open(s.tools);
    let menu = Menu::new("add")
        .item(MenuItem::new("Mention"))
        .item(MenuItem::new("Troupe tools").submenu(tools).on_select(|s: &mut Sub| s.tools = true))
        .open(true)
        .build(t, &mut layer, el().key("opener").w(10.0).h(10.0));
    root(col().padding(20.0).child(menu), layer)
}

#[test]
fn right_opens_the_focused_rows_submenu_and_does_nothing_on_a_plain_row() {
    let mut rt = Runtime::new(Sub::default(), sub_view, (800.0, 600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let right = |rt: &mut Runtime<Sub>| {
        rt.key(KeyEvent { key: Key::Right, mods: Mods::default() });
        rt.frame(0.016);
    };
    rt.update_if(|_, tx| {
        tx.focus("add-item0", true);
        true
    });
    rt.frame(0.016);
    assert_eq!(rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key).as_deref(), Some("add-item0"));
    right(&mut rt);
    assert!(!rt.state.tools, "Right on Mention opens nothing");
    rt.key(KeyEvent { key: Key::End, mods: Mods::default() });
    rt.frame(0.016);
    right(&mut rt);
    assert!(rt.state.tools, "Right on Troupe tools opens its submenu, as Radix's SubTrigger does");
    let line = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("tools-item0")).expect("the submenu row");
    assert_eq!(line.label.as_deref(), Some("Computer Use"));
}

/// A project menu with two submenus and a plain row, as the rail's: Settings, Default shell ▸,
/// Move to group ▸.
#[derive(Default)]
struct Subs {
    overlays: Overlays,
    picked: u32,
}

fn subs_view(s: &Subs, _cx: &mut Cx<Subs>) -> El {
    let t = theme::tokens("termul", true);
    let mut layer = Vec::new();
    let sub = |key: &'static str, row: &'static str| {
        Menu::new(key).width(160.0).item(MenuItem::new(row).on_select(|s: &mut Subs| s.picked += 1)).open(s.overlays.is_open(key)).on_close(
            move |s: &mut Subs| {
                s.overlays.close(key);
            },
        )
    };
    let menu = Menu::new("project")
        .width(224.0)
        .item(MenuItem::new("Settings").on_select(|s: &mut Subs| s.picked += 1))
        .item(MenuItem::new("Default shell").submenu(sub("shell", "Bash")).on_select(|s: &mut Subs| s.overlays.open("shell")))
        .item(MenuItem::new("Move to group").submenu(sub("moves", "No group (root)")).on_select(|s: &mut Subs| s.overlays.open("moves")))
        .open(true)
        .on_close(|s: &mut Subs| {
            s.overlays.close("project");
        })
        .build(t, &mut layer, el().key("opener").w(10.0).h(10.0));
    root(col().padding(20.0).child(menu), layer)
}

fn subs_runtime() -> Runtime<Subs> {
    let mut state = Subs::default();
    state.overlays.open("project");
    let mut rt = Runtime::new(state, subs_view, (800.0, 600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

/// The centre of the element keyed `key`.
fn centre(rt: &Runtime<Subs>, key: &str) -> (f32, f32) {
    let r = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("{key} is drawn")).rect;
    (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
}

/// Moves the pointer onto `key` and waits `rest` seconds there.
fn rest_on(rt: &mut Runtime<Subs>, key: &str, rest: f64) {
    let (x, y) = centre(rt, key);
    rt.pointer_move(x, y);
    rt.frame(0.0);
    rt.frame(rest);
    rt.frame(0.0);
}

fn open_subs(rt: &Runtime<Subs>) -> Vec<&str> {
    rt.state.overlays.keys().iter().map(String::as_str).filter(|k| *k != "project").collect()
}

#[test]
fn resting_on_a_submenu_row_opens_its_submenu_after_the_intent_delay() {
    let mut rt = subs_runtime();
    let (x, y) = centre(&rt, "project-item1");
    rt.pointer_move(x, y);
    rt.frame(0.0);
    rt.frame(0.05);
    assert!(open_subs(&rt).is_empty(), "a pass shorter than the delay opens nothing");
    rt.frame(0.06);
    rt.frame(0.0);
    assert_eq!(open_subs(&rt), ["shell"], "resting on Default shell opens its submenu, as Radix's SubTrigger does");
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("shell-menu")), "the submenu is drawn");
}

#[test]
fn resting_on_a_sibling_submenu_row_swaps_the_open_submenu() {
    let mut rt = subs_runtime();
    rest_on(&mut rt, "project-item1", 0.12);
    assert_eq!(open_subs(&rt), ["shell"]);
    rest_on(&mut rt, "project-item2", 0.12);
    assert_eq!(open_subs(&rt), ["moves"], "one submenu at a time: Move to group replaces Default shell");
    let expanded: Vec<_> = rt.elements().into_iter().filter(|e| e.expanded == Some(true)).filter_map(|e| e.key).filter(|k| k.starts_with("project-item")).collect();
    assert_eq!(expanded, ["project-item2"], "only the open submenu's row is expanded");
}

#[test]
fn pressing_a_sibling_submenu_row_swaps_the_open_submenu() {
    let mut rt = subs_runtime();
    rest_on(&mut rt, "project-item1", 0.12);
    let (x, y) = centre(&rt, "project-item2");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert_eq!(open_subs(&rt), ["moves"], "a click opens the sibling and closes the first");
}

#[test]
fn resting_on_a_plain_row_closes_the_open_submenu() {
    let mut rt = subs_runtime();
    rest_on(&mut rt, "project-item1", 0.12);
    assert_eq!(open_subs(&rt), ["shell"]);
    rest_on(&mut rt, "project-item0", 0.03);
    assert_eq!(open_subs(&rt), ["shell"], "crossing Settings on the way somewhere keeps the submenu");
    rt.frame(0.1);
    rt.frame(0.0);
    assert!(open_subs(&rt).is_empty(), "resting on Settings closes Default shell's submenu");
}

#[test]
fn the_pointer_inside_the_submenu_or_outside_the_menu_keeps_it_open() {
    let mut rt = subs_runtime();
    rest_on(&mut rt, "project-item1", 0.12);
    rest_on(&mut rt, "shell-item0", 0.5);
    assert_eq!(open_subs(&rt), ["shell"], "moving into the submenu keeps it open");
    rt.pointer_move(780.0, 580.0);
    rt.frame(0.0);
    rt.frame(0.5);
    assert_eq!(open_subs(&rt), ["shell"], "leaving the whole menu keeps it open, as Radix does");
    rest_on(&mut rt, "shell-item0", 0.12);
    let (x, y) = centre(&rt, "shell-item0");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert_eq!(rt.state.picked, 1, "the submenu's row still picks");
}

#[test]
fn right_on_a_sibling_submenu_row_swaps_the_open_submenu() {
    let mut rt = subs_runtime();
    rt.update_if(|_, tx| {
        tx.focus("project-item1", true);
        true
    });
    rt.frame(0.016);
    rt.key(KeyEvent { key: Key::Right, mods: Mods::default() });
    rt.frame(0.016);
    assert_eq!(open_subs(&rt), ["shell"], "Right opens the focused row's submenu");
    rt.update_if(|_, tx| {
        tx.focus("project-item2", true);
        true
    });
    rt.frame(0.016);
    rt.key(KeyEvent { key: Key::Right, mods: Mods::default() });
    rt.frame(0.016);
    assert_eq!(open_subs(&rt), ["moves"], "Right on Move to group closes Default shell's submenu first");
}

/// A context menu of 14 items, open at the press point `C.at` (`Menu::at`).
struct C {
    at: rune::PointerPress,
}

fn context_view(s: &C, _cx: &mut Cx<C>) -> El {
    let t = theme::tokens("termul", true);
    let mut layer = Vec::new();
    let mut menu = Menu::new("ctx").at(Some(s.at)).open(true).on_close(|_: &mut C| {});
    for i in 0..14 {
        menu = menu.item(MenuItem::new(format!("Item {i}")));
    }
    let menu = menu.build(t, &mut layer, el().key("row").w(200.0).h(28.0));
    root(col().padding(20.0).child(menu), layer)
}

/// The menu's rect and its last item's.
fn menu_rects(at: rune::PointerPress) -> ([f32; 4], [f32; 4]) {
    let mut rt = Runtime::new(C { at }, context_view, (800.0, 600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.5);
    let shown = rt.elements().into_iter().filter(|e| !e.exiting).collect::<Vec<_>>();
    let menu = shown.iter().find(|e| e.key.as_deref() == Some("ctx-menu")).expect("the menu").rect;
    let last = shown.iter().find(|e| e.label.as_deref() == Some("Item 13")).expect("the last item").rect;
    (menu, last)
}

fn menu_rect(at: rune::PointerPress) -> [f32; 4] {
    menu_rects(at).0
}

/// QA 2026-12-20: a chat row's context menu opened under the press and ran past the window's
/// bottom edge (taller than the room under the press and over it). As Radix's ContextMenu, it
/// sits right of the press and shifts to stay inside the window.
#[test]
fn a_context_menu_taller_than_the_room_on_either_side_stays_inside_the_window() {
    let ([x, y, w, h], last) = menu_rects(rune::PointerPress { x: 100.0, y: 300.0 });
    // The last item is in the window: reachable.
    assert!(last[1] + last[3] <= 600.0 - 8.0, "the last item {last:?}");
    assert!(h > 300.0, "taller than the room on either side of the press: {h}");
    assert!(y >= 8.0 && y + h <= 600.0 - 8.0 + 0.5, "inside the window: y {y}, h {h}");
    assert!((x - 100.0).abs() < 1.0, "starts at the press: x {x}, w {w}");

    // Room under the press: it opens there, its top on the press.
    let [x, y, ..] = menu_rect(rune::PointerPress { x: 100.0, y: 20.0 });
    assert!((x - 100.0).abs() < 1.0 && (y - 20.0).abs() < 1.0, "at the press: {x}, {y}");

    // At the right edge it flips to the press's left.
    let [x, _, w, _] = menu_rect(rune::PointerPress { x: 780.0, y: 20.0 });
    assert!(x + w <= 780.0 + 0.5, "left of the press: x {x}, w {w}");
}

/// Radix's `SubContent`: Left on a submenu's row closes that submenu (not the menu) and gives
/// focus back to the row that opened it; Left on that row with its submenu open closes it too.
#[test]
fn left_closes_the_open_submenu_and_focus_returns_to_its_row() {
    let mut rt = subs_runtime();
    let left = || KeyEvent { key: Key::Left, mods: Mods::default() };
    rt.update_if(|_, tx| {
        tx.focus("project-item1", true);
        true
    });
    rt.frame(0.016);
    rt.key(KeyEvent { key: Key::Right, mods: Mods::default() });
    rt.frame(0.016);
    assert_eq!(open_subs(&rt), ["shell"]);
    rt.update_if(|_, tx| {
        tx.focus("shell-item0", true);
        true
    });
    rt.frame(0.016);
    rt.key(left());
    rt.frame(0.016);
    rt.frame(0.016);
    assert!(open_subs(&rt).is_empty(), "Left in the submenu closes it");
    assert!(rt.state.overlays.is_open("project"), "and leaves the menu open");
    assert_eq!(rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key).as_deref(), Some("project-item1"), "focus is back on Default shell");
    rt.key(KeyEvent { key: Key::Right, mods: Mods::default() });
    rt.frame(0.016);
    assert_eq!(open_subs(&rt), ["shell"]);
    rt.key(left());
    rt.frame(0.016);
    assert!(open_subs(&rt).is_empty(), "Left on the open submenu's row closes it");
    assert!(rt.state.overlays.is_open("project"));
    rt.key(left());
    rt.frame(0.016);
    assert!(rt.state.overlays.is_open("project"), "Left with no submenu open leaves the menu alone");
}

/// The ✕ on a dialog and on a modal: a ghost button big enough to hit, in the Tab order.
#[test]
fn dialog_and_modal_close_buttons_are_focusable_and_big_enough_to_hit() {
    #[derive(Default)]
    struct M {
        modal_open: bool,
        closed: u32,
    }
    fn modal_view(s: &M, _: &mut Cx<M>) -> El {
        let t = theme::tokens("termul", true);
        let mut layer = Vec::new();
        if s.modal_open {
            Modal::new("group", "Create new group")
                .child(rune::text("Body"))
                .open(true)
                .on_close(|s: &mut M| {
                    s.modal_open = false;
                    s.closed += 1;
                })
                .build(t, &mut layer);
        } else {
            Dialog::new("bug", "Report a bug")
                .open(true)
                .on_close(|s: &mut M| s.closed += 1)
                .build(t, &mut layer);
        }
        root(col(), layer)
    }
    for (modal, min) in [(false, 32.0), (true, 28.0)] {
        let mut rt = Runtime::new(M { modal_open: modal, closed: 0 }, modal_view, (800.0, 600.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let close = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("close") && !e.exiting).expect("the close button");
        assert!(close.rect[2] >= min && close.rect[3] >= min, "modal {modal}: at least {min} points: {:?}", close.rect);
        assert!(close.focusable, "modal {modal}: Tab reaches the close button");
        assert_eq!(close.label.as_deref(), Some("Close"));
        rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
        rt.frame(0.016);
        let focus = rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
        assert_eq!(focus.as_deref(), Some("close"), "modal {modal}: the ✕ is the only stop, so Tab lands on it");
        let (x, y) = rt.find("close").expect("the close button");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.032);
        assert_eq!(rt.state.closed, 1, "modal {modal}: a press closes");
    }
}

const TALL_ROWS: usize = 40;

/// The composer's repo and Connectors menus: a trigger near the window's foot opening a list
/// longer than the window.
fn tall_menu_view(cap: &Option<f32>, _cx: &mut Cx<Option<f32>>) -> El {
    let t = theme::tokens("termul", true);
    let mut layer = Vec::new();
    let opener = Button::new("Repository").build(t).key("opener");
    let mut menu = Menu::new("tall").width(280.0).placement(Placement::TopStart).label("MCP servers · 3 on");
    for i in 0..TALL_ROWS {
        menu = menu.item(MenuItem::new(format!("gnoviawan/repo-{i} · Download on start")));
    }
    if let Some(h) = *cap {
        menu = menu.max_height(h);
    }
    menu = menu.separator().item(MenuItem::new("Manage MCP servers")).open(true);
    root(col().pt(340.0).pl(20.0).child(menu.build(t, &mut layer, opener)), layer)
}

/// A menu longer than the room above its trigger stays inside the window and scrolls, as
/// React's `max-h-[--radix-dropdown-menu-content-available-height] overflow-y-auto` does,
/// instead of running its rows over the composer and off the window's edge.
#[test]
fn a_menu_longer_than_the_window_stays_inside_it_and_scrolls() {
    let (win_h, margin) = (400.0, 8.0);
    let mut rt = Runtime::new(None, tall_menu_view, (800.0, win_h), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    let rect = |rt: &Runtime<Option<f32>>, key: &str| {
        rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no {key}")).rect
    };
    let menu = rt.elements().into_iter().find(|e| e.role == "menu" && !e.exiting).expect("the open menu").rect;
    assert!(menu[1] >= margin - 0.5 && menu[1] + menu[3] <= win_h - margin + 0.5, "the menu stays inside the window: {menu:?}");
    let first = rect(&rt, "tall-item1");
    assert!(first[1] >= menu[1], "the list opens at its first row: {first:?} in {menu:?}");
    assert_eq!(first[3], 32.0, "rows keep their height");

    let last_key = format!("tall-item{}", TALL_ROWS + 2);
    let last = rect(&rt, &last_key);
    assert!(last[1] >= menu[1] + menu[3], "the last row starts below the fold: {last:?} in {menu:?}");
    for _ in 0..40 {
        rt.wheel(menu[0] + 40.0, menu[1] + 40.0, -400.0);
        rt.frame(1.0 / 60.0);
    }
    rt.settle_all();
    rt.frame(0.0);
    let last = rect(&rt, &last_key);
    assert!(last[1] + last[3] <= menu[1] + menu[3] + 0.5, "a wheel brings the last row into the menu: {last:?} in {menu:?}");
}

/// Given a cap, a long menu stops there even with room to spare, as the composer's Connectors
/// (416) and repository (384) menus do on the web.
#[test]
fn a_capped_menu_stops_at_its_max_height() {
    let mut rt = Runtime::new(Some(384.0), tall_menu_view, (800.0, 1400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    let menu = rt.elements().into_iter().find(|e| e.role == "menu" && !e.exiting).expect("the open menu").rect;
    assert!(menu[3] <= 384.5 && menu[3] >= 380.0, "the menu stops at its cap: {menu:?}");
}

/// The widths, in points, of the borders drawn on the edge of the element keyed `key`.
fn edges<S>(rt: &Runtime<S>, key: &str, scale: f32) -> Vec<f32> {
    let rect = rt.presented(key).unwrap_or_else(|| panic!("{key} is drawn")).0.map(|v| v * scale);
    rt.instances().iter().filter(|i| i.rect == rect && i.params[0] > 0.0 && i.border[3] > 0.0).map(|i| i.params[0] / scale).collect()
}

#[test]
fn a_popover_has_one_thin_edge() {
    let mut rt = Runtime::new(S::default(), view, (800.0, 600.0), Env::new(true, 2.0));
    rt.frame(0.0);
    tap(&mut rt, "opener");
    rt.frame(1.0);
    rt.frame(2.0);
    assert_eq!(edges(&rt, "menu-menu", 2.0), [0.5]);
    let line = |t: &Tokens| popover_shadow(t).iter().any(|s| s.blur == 0.0);
    for (family, dark) in [("termul", true), ("termul", false), ("ayu", true)] {
        assert!(!line(theme::tokens(family, dark)), "{family}: no second line in the shadow");
    }
    let light = popover_shadow(theme::tokens("termul", false));
    assert!(light.iter().all(|s| s.color.a < 0.3), "a light theme keeps a light shadow: {light:?}");
}

#[test]
fn a_field_and_a_select_show_the_field_edge_at_rest() {
    fn form(edit: &rune::TextEdit, _: &mut Cx<rune::TextEdit>) -> El {
        let t = theme::tokens("termul", true);
        let mut layer = Vec::new();
        let select = Select::new("select", &["One", "Two"]).build(t, &mut layer);
        root(col().padding(20.0).child(crate::Input::new(edit).build(t).key("input")).child(select), layer)
    }
    let mut rt = Runtime::new(rune::TextEdit::new(""), form, (400.0, 300.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let edge = theme::tokens("termul", true).colors.field_border;
    let edged: Vec<_> = rt.elements().into_iter().filter(|e| e.border_color == Some(edge)).map(|e| e.role).collect();
    assert_eq!(edged.len(), 2, "both: {edged:?}");
}

/// The rail's Add project submenu lists every project. It opens beside its row, or beside a
/// press for a context menu, and has no trigger above or below to measure from.
#[test]
fn a_submenu_longer_than_the_window_stays_inside_it_and_scrolls() {
    fn view(_: &(), _: &mut Cx<()>) -> El {
        let t = theme::tokens("termul", true);
        let mut layer = Vec::new();
        let mut sub = Menu::new("sub").width(192.0).open(true);
        for i in 0..TALL_ROWS {
            sub = sub.item(MenuItem::new(format!("project-{i}")));
        }
        let menu = Menu::new("menu").width(200.0).placement(Placement::BottomStart).item(MenuItem::new("Add project").submenu(sub)).open(true);
        root(col().pt(200.0).pl(20.0).child(menu.build(t, &mut layer, Button::new("Group").build(t).key("opener"))), layer)
    }
    let (win_h, margin) = (400.0, 8.0);
    let mut rt = Runtime::new((), view, (800.0, win_h), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    let rect = |rt: &Runtime<()>, key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no {key}")).rect;
    let sub = rect(&rt, "sub-menu");
    assert!(sub[1] >= margin - 0.5 && sub[1] + sub[3] <= win_h - margin + 0.5, "inside the window: {sub:?}");
    let last_key = format!("sub-item{}", TALL_ROWS - 1);
    for _ in 0..40 {
        rt.wheel(sub[0] + 40.0, sub[1] + 40.0, -400.0);
        rt.frame(1.0 / 60.0);
    }
    rt.settle_all();
    rt.frame(0.0);
    let last = rect(&rt, &last_key);
    assert!(last[1] >= sub[1] - 0.5 && last[1] + last[3] <= sub[1] + sub[3] + 0.5, "a wheel brings the last row into it: {last:?} in {sub:?}");
}
