//! Reach, states and motion of the overlay surfaces: touch rows, picked rows, the listbox cap,
//! the phone sheet's handle, tooltips on keyboard focus and the shared motion helper.

use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime, col, el};

use super::*;
use crate::Button;

fn element(rt: &Runtime<impl Sized>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no element keyed {key}"))
}

fn settled<S: 'static>(s: S, view: fn(&S, &mut Cx<S>) -> El, size: (f32, f32)) -> Runtime<S> {
    let mut rt = Runtime::new(s, view, size, Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    rt
}

fn picker_menu(_: &(), _cx: &mut Cx<()>) -> El {
    let t = theme::tokens("termul", true);
    let mut layer = Vec::new();
    let menu = Menu::new("pick")
        .item(MenuItem::new("Plain"))
        .item(MenuItem::new("Sonnet").picked(true))
        .item(MenuItem::new("Opus").description("What it does").picked(false))
        .item(MenuItem::new("Word wrap").checked(true))
        .open(true)
        .build(t, &mut layer, el().key("opener").w(10.0).h(10.0));
    root(col().padding(20.0).child(menu), layer)
}

#[test]
fn menu_rows_grow_to_44_with_touch_text_on_a_coarse_pointer() {
    crate::pointer::sync_coarse(false);
    let rt = settled((), picker_menu, (800.0, 600.0));
    assert_eq!(element(&rt, "pick-item0").rect[3], 32.0, "a mouse keeps 32 px rows");

    crate::pointer::sync_coarse(true);
    let rt = settled((), picker_menu, (800.0, 600.0));
    crate::pointer::sync_coarse(false);
    let row = element(&rt, "pick-item0");
    assert!(row.rect[3] >= 44.0, "a finger gets 44 px rows: {:?}", row.rect);
    let label = rt.elements().into_iter().find(|e| e.path.starts_with(&row.path) && e.text.as_deref() == Some("Plain")).expect("the label");
    assert!(label.rect[3] >= 20.0, "the label is set at 15/20: {:?}", label.rect);
    let small: Vec<_> = rt.elements().into_iter().filter(|e| e.text.is_some() && e.text_style.as_ref().is_some_and(|s| s.size < 15.0)).map(|e| e.text).collect();
    assert!(small.is_empty(), "every word is set for a phone: {small:?}");
}

#[test]
fn a_picked_row_is_a_menuitemradio_on_a_fill_with_no_tick_or_lane() {
    crate::pointer::sync_coarse(false);
    let rt = settled((), picker_menu, (800.0, 600.0));
    let plain = element(&rt, "pick-item0");
    let picked = element(&rt, "pick-item1");
    let other = element(&rt, "pick-item2");
    let checkbox = element(&rt, "pick-item3");
    assert_eq!(picked.role, "menuitemradio");
    assert_eq!(other.role, "menuitemradio");
    assert_eq!(checkbox.role, "menuitemcheckbox", "checked keeps the checkbox row");
    let elements = rt.elements();
    let has_indicator = |row: &rune::ElementInfo| elements.iter().any(|e| e.path.starts_with(&row.path) && e.key.as_deref() == Some("indicator"));
    assert!(!has_indicator(&picked) && !has_indicator(&other), "no tick lane on a picked row");
    assert!(has_indicator(&checkbox), "a checkbox row keeps its tick");
    let label_x = |row: &rune::ElementInfo, words: &str| {
        elements.iter().find(|e| e.path.starts_with(&row.path) && e.text.as_deref() == Some(words)).expect("label").rect[0]
    };
    assert_eq!(label_x(&picked, "Sonnet"), label_x(&plain, "Plain"), "a picked row's label lines up with a plain row's");
}

fn long_select(_: &(), _cx: &mut Cx<()>) -> El {
    let t = theme::tokens("termul", true);
    let mut layer = Vec::new();
    let names: Vec<String> = (0..40).map(|i| format!("Option {i}")).collect();
    let options: Vec<&str> = names.iter().map(String::as_str).collect();
    let select = Select::new("many", &options).value(Some(3)).label("Many").open(true).on_close(|_: &mut ()| {}).build(t, &mut layer);
    root(col().padding(16.0).child(select), layer)
}

#[test]
fn a_long_select_listbox_stops_at_384_and_its_picked_option_has_no_tick() {
    let rt = settled((), long_select, (800.0, 1400.0));
    let list = element(&rt, "many-listbox");
    assert!(list.rect[3] <= select::LISTBOX_MAX_H + 0.5, "the listbox stops at 384 px: {:?}", list.rect);
    let picked = element(&rt, "option3");
    assert!(!rt.elements().iter().any(|e| e.path.starts_with(&picked.path) && e.key.as_deref() == Some("indicator")), "no tick");
}

#[derive(Default)]
struct Sheet {
    closed: u32,
}

fn phone_sheet(_: &Sheet, _cx: &mut Cx<Sheet>) -> El {
    let t = theme::tokens("termul", true);
    let mut layer = Vec::new();
    MobileSheet::new("model", "Model")
        .child(rune::text("Body"))
        .open(true)
        .safe_area_bottom(34.0)
        .on_close(|s: &mut Sheet| s.closed += 1)
        .build(t, (390.0, 844.0), &mut layer);
    root(col(), layer)
}

#[test]
fn the_sheet_handle_is_a_44_point_focusable_button_around_its_pill() {
    let mut rt = settled(Sheet::default(), phone_sheet, (390.0, 844.0));
    let handle = element(&rt, "handle");
    let pill = element(&rt, "handle-pill");
    assert!(handle.rect[2] >= 68.0 && handle.rect[3] >= 44.0, "the press area is 68 × 44 at least: {:?}", handle.rect);
    assert_eq!((pill.rect[2], pill.rect[3]), (36.0, 5.0), "the pill stays 36 × 5");
    assert!(handle.focusable, "Tab reaches the handle");
    assert_eq!(handle.label.as_deref(), Some("Close"));
    let sheet = element(&rt, "model-sheet");
    let words = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Body") && !e.exiting).expect("the body text");
    let below = sheet.rect[1] + sheet.rect[3] - (words.rect[1] + words.rect[3]);
    assert!(below >= 33.5, "the body clears the 34 pt safe area: {below}");
    // A press at the side of the area, well off the pill, still closes.
    let (x, y) = (handle.rect[0] + 4.0, handle.rect[1] + handle.rect[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert_eq!(rt.state.closed, 1);
}

#[derive(Default)]
struct Tip {
    open: bool,
}

fn tooltip_view(s: &Tip, _cx: &mut Cx<Tip>) -> El {
    let t = theme::tokens("termul", true);
    let mut layer = Vec::new();
    let trigger = Button::new("Split").build(t).key("split");
    let tip = Tooltip::new("split", trigger, "Split terminal").open(s.open).on_toggle(|s: &mut Tip, on| s.open = on).build(t, &mut layer);
    root(col().padding(40.0).child(tip), layer)
}

#[test]
fn a_tooltip_describes_its_trigger_and_opens_on_keyboard_focus() {
    let mut rt = settled(Tip::default(), tooltip_view, (400.0, 300.0));
    let described = rt.elements().into_iter().any(|e| e.key.as_deref() == Some("split") && !e.exiting);
    assert!(described, "the trigger is there");
    assert!(!rt.state.open);
    rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
    rt.frame(0.016);
    assert!(rt.state.open, "keyboard focus on the trigger opens the tooltip");
    rt.frame(0.016);
    assert_eq!(element(&rt, "split-tooltip").role, "tooltip");
}

#[test]
fn the_motion_helper_fades_only_under_reduced_motion() {
    let t = theme::tokens("termul", true);
    let kinds = [
        OverlayMotion::Popper { anchor: rune::Vec2::new(0.0, 0.0) },
        OverlayMotion::Tooltip { anchor: rune::Vec2::new(0.5, 1.0), warm: false },
        OverlayMotion::Dialog,
        OverlayMotion::Scrim,
        OverlayMotion::Sheet { edge: rune::Edge::Bottom },
        OverlayMotion::Toast,
    ];
    crate::base::shimmer_text::sync_reduced_motion(true);
    let reduced: Vec<_> = kinds.iter().map(|k| motion(*k, t).0).collect();
    crate::base::shimmer_text::sync_reduced_motion(false);
    for (kind, tx) in kinds.iter().zip(&reduced) {
        assert!(tx.insertion.is_opacity_only(), "{kind:?} enters on a fade alone: {:?}", tx.insertion);
    }
    let (popper, _, _) = motion(kinds[0], t);
    assert_eq!(popper.insertion.scale, t.numbers.scale_medium, "a menu grows from 0.97");
    let (dialog, _, _) = motion(OverlayMotion::Dialog, t);
    assert_eq!((dialog.insertion.scale, dialog.insertion.offset.y), (t.numbers.scale_large, 8.0), "a dialog grows from 0.96 and rises 8 px");
    let (sheet, _, _) = motion(kinds[4], t);
    assert_eq!(sheet.insertion.offset_fraction.y, 1.0, "a bottom sheet slides up by its own height");
    let (warm, _, _) = motion(OverlayMotion::Tooltip { anchor: rune::Vec2::new(0.5, 1.0), warm: true }, t);
    assert!(warm.insertion.is_opacity_only(), "a warm tooltip skips the scale");
}

#[derive(Default)]
struct Tips {
    a: bool,
    b: bool,
    card: bool,
}

fn tips_view(s: &Tips, _cx: &mut Cx<Tips>) -> El {
    let t = theme::tokens("termul", true);
    let mut layer = Vec::new();
    let a = Tooltip::new("a", el().key("a-btn").size(60.0, 30.0), "First").open(s.a).on_toggle(|s: &mut Tips, on| s.a = on).build(t, &mut layer);
    let b = Tooltip::new("b", el().key("b-btn").size(60.0, 30.0), "Second").open(s.b).on_toggle(|s: &mut Tips, on| s.b = on).build(t, &mut layer);
    let card = HoverCard::new("branch", el().key("link").size(60.0, 20.0))
        .child(el().key("card-body").size(200.0, 80.0))
        .open(s.card)
        .on_toggle(|s: &mut Tips, on| s.card = on)
        .build(t, &mut layer);
    root(col().padding(60.0).gap(0.0).child(rune::row().gap(0.0).child(a).child(b)).child(el().h(200.0)).child(card), layer)
}

fn wait(rt: &mut Runtime<Tips>, secs: f64) {
    let steps = (secs / 0.016).ceil() as usize;
    for _ in 0..steps {
        rt.frame(0.016);
    }
}

#[test]
fn a_tooltip_waits_then_a_neighbour_opens_at_once_inside_the_skip_window() {
    let mut rt = settled(Tips::default(), tips_view, (600.0, 600.0));
    let (ax, ay) = rt.find("a-btn").expect("a");
    rt.pointer_move(ax, ay);
    rt.frame(0.016);
    assert!(!rt.state.a, "the first tooltip waits for --tt-delay");
    wait(&mut rt, 0.2);
    assert!(rt.state.a, "it opens after the wait");
    let (bx, by) = rt.find("b-btn").expect("b");
    rt.pointer_move(bx, by);
    rt.frame(0.016);
    wait(&mut rt, 0.016);
    assert!(!rt.state.a, "leaving closes the first");
    assert!(rt.state.b, "the neighbour opens with no wait inside 300 ms");
}

#[test]
fn a_hover_card_stays_open_while_the_pointer_is_over_the_card() {
    let mut rt = settled(Tips::default(), tips_view, (600.0, 600.0));
    let (lx, ly) = rt.find("link").expect("link");
    rt.pointer_move(lx, ly);
    wait(&mut rt, 0.3);
    assert!(rt.state.card, "the card opens after 120 ms");
    rt.settle_all();
    rt.frame(0.0);
    let (cx, cy) = rt.find("card-body").expect("the card");
    rt.pointer_move(cx, cy);
    wait(&mut rt, 0.6);
    assert!(rt.state.card, "the card stays open under the pointer");
    rt.pointer_move(590.0, 590.0);
    rt.frame(0.016);
    assert!(rt.state.card, "it waits before closing");
    wait(&mut rt, 0.6);
    assert!(!rt.state.card, "and closes 300 ms after the pointer left both");
}

/// Rune drops a pending deferred enter on a leave without a `false`, so the stamp it left must
/// not count as a finished wait when the pointer comes back much later.
#[test]
fn a_cancelled_wait_does_not_open_the_tooltip_at_once_on_the_next_visit() {
    let mut rt = settled(Tips::default(), tips_view, (600.0, 600.0));
    let (ax, ay) = rt.find("a-btn").expect("a");
    rt.pointer_move(ax, ay);
    rt.frame(0.016);
    rt.pointer_move(590.0, 590.0);
    wait(&mut rt, 0.5);
    assert!(!rt.state.a);
    rt.pointer_move(ax, ay);
    rt.frame(0.016);
    assert!(!rt.state.a, "a fresh visit waits again for --tt-delay");
    wait(&mut rt, 0.2);
    assert!(rt.state.a, "and still opens after the full wait");
}

/// WCAG 1.4.13: a press on the trigger dismisses the tooltip (Radix closes on pointerdown), and
/// it stays shut while the pointer stays on the trigger.
#[test]
fn a_press_on_the_trigger_closes_the_tooltip_until_the_pointer_leaves() {
    let mut rt = settled(Tips::default(), tips_view, (600.0, 600.0));
    let (ax, ay) = rt.find("a-btn").expect("a");
    rt.pointer_move(ax, ay);
    wait(&mut rt, 0.2);
    assert!(rt.state.a, "open after the wait");
    rt.pointer_down(ax, ay);
    rt.frame(0.016);
    assert!(!rt.state.a, "the press closes it");
    rt.pointer_up(ax, ay);
    rt.pointer_move(ax + 2.0, ay);
    wait(&mut rt, 0.5);
    assert!(!rt.state.a, "it stays shut while the pointer stays on the trigger");
    rt.pointer_move(590.0, 590.0);
    wait(&mut rt, 0.5);
    rt.pointer_move(ax, ay);
    wait(&mut rt, 0.2);
    assert!(rt.state.a, "leaving and coming back opens it again");
}

#[test]
fn escape_on_the_focused_trigger_closes_its_tooltip() {
    let mut rt = settled(Tip::default(), tooltip_view, (400.0, 300.0));
    rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
    rt.frame(0.016);
    assert!(rt.state.open, "keyboard focus opens it");
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    rt.frame(0.016);
    assert!(!rt.state.open, "Escape closes it");
    rt.frame(0.5);
    assert!(!rt.state.open, "and it stays shut while the trigger keeps focus");
}

#[derive(Default)]
struct Corner {
    dialog: bool,
}

fn corner_view(s: &Corner, _: &mut Cx<Corner>) -> El {
    let t = theme::tokens("termul", true);
    let mut layer = Vec::new();
    if s.dialog {
        Dialog::new("bug", "Report a bug").open(true).on_close(|_: &mut Corner| {}).build(t, &mut layer);
    } else {
        Modal::new("group", "Create new group").child(rune::text("Body")).open(true).on_close(|_: &mut Corner| {}).build(t, &mut layer);
    }
    root(col(), layer)
}

/// The ✕ grows its hit box, never its drawing: the washes and the ring stay `side` square at
/// its radius, and only the invisible box around them is 44 on a finger.
#[test]
fn the_close_button_draws_at_its_side_and_reaches_44_on_a_coarse_pointer() {
    for coarse in [false, true] {
        for (dialog, side, radius) in [(false, 28.0, 6.0), (true, 32.0, 8.0)] {
            crate::pointer::sync_coarse(coarse);
            let rt = settled(Corner { dialog }, corner_view, (800.0, 600.0));
            crate::pointer::sync_coarse(false);
            let close = element(&rt, "close");
            let want = if coarse {
                crate::pointer::TOUCH_TARGET
            } else if dialog {
                32.0
            } else {
                40.0
            };
            assert_eq!((close.rect[2], close.rect[3]), (want, want), "coarse {coarse}, side {side}: the hit box");
            assert_eq!(close.role, "button");
            let drawn = if close.rect[2] == side {
                close.clone()
            } else {
                assert_eq!(close.radius, 0.0, "coarse {coarse}, side {side}: the hit box paints nothing round");
                rt.elements()
                    .into_iter()
                    .find(|e| e.path.starts_with(&close.path) && e.path != close.path && e.radius > 0.0)
                    .unwrap_or_else(|| panic!("coarse {coarse}, side {side}: the drawing"))
            };
            assert_eq!((drawn.rect[2], drawn.rect[3]), (side, side), "coarse {coarse}, side {side}: the drawing stays {side}");
            // A coarse 32 is drawn as `icon-xs` (radius 6) to get Button's 44 pt wrap.
            let want_radius = if coarse && dialog { 6.0 } else { radius };
            assert_eq!(drawn.radius, want_radius, "coarse {coarse}, side {side}: the drawing's radius");
            let (cx, cy) = (close.rect[0] + close.rect[2] / 2.0, close.rect[1] + close.rect[3] / 2.0);
            let (dx, dy) = (drawn.rect[0] + side / 2.0, drawn.rect[1] + side / 2.0);
            assert!((cx - dx).abs() < 0.5 && (cy - dy).abs() < 0.5, "the drawing is centred in the hit box");
        }
    }
}

/// The handle's press area starts at the sheet's top edge, so its wash and ring never paint
/// over the scrim, and they draw on the rounded band around the pill.
#[test]
fn the_sheet_handle_paints_its_wash_on_a_band_inside_the_sheet() {
    let mut rt = settled(Sheet::default(), phone_sheet, (390.0, 844.0));
    let sheet = element(&rt, "model-sheet");
    let handle = element(&rt, "handle");
    let band = element(&rt, "handle-wash");
    let pill = element(&rt, "handle-pill");
    assert_eq!((handle.rect[2], handle.rect[3]), mobile_sheet::HANDLE_HIT, "the press area is 68 × 44");
    assert!(handle.rect[1] >= sheet.rect[1] - 0.01, "the press area does not stick out above the sheet: {:?} vs {:?}", handle.rect, sheet.rect);
    assert_eq!((band.rect[2], band.rect[3]), mobile_sheet::HANDLE_WASH);
    assert_eq!(band.radius, 10.0);
    let [sx, sy, sw, sh] = sheet.rect;
    let [bx, by, bw, bh] = band.rect;
    assert!(bx >= sx && by >= sy && bx + bw <= sx + sw && by + bh <= sy + sh, "the band is inside the sheet: {:?}", band.rect);
    assert!((pill.rect[1] + pill.rect[3] / 2.0 - (sy + 14.0)).abs() < 1.0, "the pill stays centred in the 28 pt row: {:?}", pill.rect);
    assert!((bx + bw / 2.0 - (pill.rect[0] + pill.rect[2] / 2.0)).abs() < 0.5, "the band is centred on the pill");
    assert!((by + bh / 2.0 - (pill.rect[1] + pill.rect[3] / 2.0)).abs() < 0.5, "the band is centred on the pill");
    assert_eq!(handle.radius, 0.0, "the invisible box draws nothing");
    // A press on the band closes too.
    let (x, y) = (bx + bw / 2.0, by + bh / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert_eq!(rt.state.closed, 1);
}
