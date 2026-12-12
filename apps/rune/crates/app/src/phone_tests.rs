//! #2484: the phone drawer's leftward swipe-to-dismiss (`useDrawerSwipeDismiss`).

use rune::{Phase, Runtime};

use crate::State;
use crate::phone::{DRAWER_DISMISS_VELOCITY, DRAWER_SWIPE_SLOP, DrawerSwipe, DrawerSwipeRelease};
use crate::tests::runtime_at;

fn swipe_to(swipe: &mut DrawerSwipe, x: f32) -> DrawerSwipeRelease {
    swipe.step(Phase::Move, x, 0.0, [0.0, 0.0], 390.0, false)
}

#[test]
fn a_press_inside_the_slop_never_starts_a_swipe() {
    let mut swipe = DrawerSwipe::default();
    assert_eq!(swipe.step(Phase::Down, 0.0, 0.0, [0.0, 0.0], 390.0, false), DrawerSwipeRelease::None);
    assert_eq!(swipe_to(&mut swipe, -(DRAWER_SWIPE_SLOP - 0.5)), DrawerSwipeRelease::None);
    assert_eq!(swipe.offset(), 0.0, "under 8 pt is still a tap");
    assert_eq!(swipe.step(Phase::Up, -7.5, 0.0, [0.0, 0.0], 390.0, false), DrawerSwipeRelease::None);
}

#[test]
fn the_drawer_follows_a_leftward_drag_and_rubber_bands_a_rightward_one() {
    let mut swipe = DrawerSwipe::default();
    swipe.step(Phase::Down, 0.0, 0.0, [0.0, 0.0], 390.0, false);
    assert_eq!(swipe_to(&mut swipe, -40.0), DrawerSwipeRelease::None);
    assert_eq!(swipe.offset(), -40.0, "leftward travel tracks the finger 1:1");
    swipe.step(Phase::Move, 20.0, 0.0, [0.0, 0.0], 390.0, false);
    assert_eq!(swipe.offset(), 4.0, "a rightward reversal follows a fifth of the finger");
}

#[test]
fn a_vertical_move_or_a_rightward_pull_from_rest_is_never_a_swipe() {
    let mut vertical = DrawerSwipe::default();
    vertical.step(Phase::Down, 0.0, 0.0, [0.0, 0.0], 390.0, false);
    assert_eq!(vertical.step(Phase::Move, -20.0, -40.0, [0.0, 0.0], 390.0, false), DrawerSwipeRelease::None);
    assert_eq!(vertical.offset(), 0.0, "the list scrolls instead");
    assert_eq!(vertical.step(Phase::Up, -20.0, -40.0, [-2000.0, 0.0], 390.0, false), DrawerSwipeRelease::None);

    let mut rightward = DrawerSwipe::default();
    rightward.step(Phase::Down, 0.0, 0.0, [0.0, 0.0], 390.0, false);
    assert_eq!(rightward.step(Phase::Move, 30.0, 0.0, [0.0, 0.0], 390.0, false), DrawerSwipeRelease::None);
    assert_eq!(rightward.offset(), 0.0, "a rightward pull at rest is ignored");
    // Even a later leftward move does not revive the gesture, as React dropped its listener.
    assert_eq!(rightward.step(Phase::Move, -60.0, 0.0, [0.0, 0.0], 390.0, false), DrawerSwipeRelease::None);
    assert_eq!(rightward.step(Phase::Up, -60.0, 0.0, [-400.0, 0.0], 390.0, false), DrawerSwipeRelease::None);
}

#[test]
fn release_past_min_80_pt_or_20_percent_closes_the_drawer() {
    let mut wide = DrawerSwipe::default();
    wide.step(Phase::Down, 0.0, 0.0, [0.0, 0.0], 390.0, false);
    swipe_to(&mut wide, -77.0);
    assert_eq!(wide.step(Phase::Up, -77.0, 0.0, [0.0, 0.0], 390.0, false), DrawerSwipeRelease::Settle, "390 pt wide draws the line at 78");
    assert_eq!(wide.offset(), 0.0, "a settled drawer is back home");

    let mut far = DrawerSwipe::default();
    far.step(Phase::Down, 0.0, 0.0, [0.0, 0.0], 390.0, false);
    swipe_to(&mut far, -79.0);
    assert_eq!(far.step(Phase::Up, -79.0, 0.0, [0.0, 0.0], 390.0, false), DrawerSwipeRelease::Close);

    let mut narrow = DrawerSwipe::default();
    narrow.step(Phase::Down, 0.0, 0.0, [0.0, 0.0], 300.0, false);
    narrow.step(Phase::Move, -59.0, 0.0, [0.0, 0.0], 300.0, false);
    assert_eq!(narrow.step(Phase::Up, -59.0, 0.0, [0.0, 0.0], 300.0, false), DrawerSwipeRelease::Settle, "300 pt wide draws the line at 60");
    let mut narrow_far = DrawerSwipe::default();
    narrow_far.step(Phase::Down, 0.0, 0.0, [0.0, 0.0], 300.0, false);
    narrow_far.step(Phase::Move, -61.0, 0.0, [0.0, 0.0], 300.0, false);
    assert_eq!(narrow_far.step(Phase::Up, -61.0, 0.0, [0.0, 0.0], 300.0, false), DrawerSwipeRelease::Close);
}

#[test]
fn a_fast_leftward_flick_closes_before_the_distance_threshold() {
    let mut flick = DrawerSwipe::default();
    flick.step(Phase::Down, 0.0, 0.0, [0.0, 0.0], 390.0, false);
    swipe_to(&mut flick, -20.0);
    assert_eq!(
        flick.step(Phase::Up, -20.0, 0.0, [-(DRAWER_DISMISS_VELOCITY + 1.0), 0.0], 390.0, false),
        DrawerSwipeRelease::Close
    );

    let mut slow = DrawerSwipe::default();
    slow.step(Phase::Down, 0.0, 0.0, [0.0, 0.0], 390.0, false);
    swipe_to(&mut slow, -20.0);
    assert_eq!(
        slow.step(Phase::Up, -20.0, 0.0, [-(DRAWER_DISMISS_VELOCITY - 1.0), 0.0], 390.0, false),
        DrawerSwipeRelease::Settle,
        "150 pt/s is the line"
    );
}

#[test]
fn a_cancelled_release_never_closes_but_settles() {
    let mut swipe = DrawerSwipe::default();
    swipe.step(Phase::Down, 0.0, 0.0, [0.0, 0.0], 390.0, false);
    swipe_to(&mut swipe, -120.0);
    assert_eq!(swipe.step(Phase::Up, -120.0, 0.0, [-2000.0, 0.0], 390.0, true), DrawerSwipeRelease::Settle);
}

fn drawer() -> Runtime<State> {
    let mut rt = runtime_at((390.0, 844.0));
    rt.update_if(|s, _| {
        s.open_drawer();
        true
    });
    for _ in 0..4 {
        rt.frame(0.016);
    }
    assert!(rt.state.overlays.is_open(crate::DRAWER));
    rt
}

#[test]
fn a_left_swipe_past_the_threshold_closes_the_open_drawer() {
    let mut rt = drawer();
    let (x, y) = rt.find("drawer-head").expect("the drawer's head");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.016);
    for step in 1..=8 {
        rt.pointer_move(x - 15.0 * step as f32, y);
        rt.frame(0.016);
        assert!(rt.state.phone.swipe.offset() < 0.0, "the drawer follows the finger");
    }
    for _ in 0..12 {
        rt.frame(0.016);
    }
    rt.pointer_up(x - 120.0, y);
    rt.frame(0.016);
    rt.frame(0.032);
    assert!(!rt.state.overlays.is_open(crate::DRAWER), "120 pt left closes the drawer");
    assert_eq!(rt.state.phone.swipe.offset(), 0.0);
}

#[test]
fn a_vertical_drag_in_the_drawer_scrolls_rather_than_closing_it() {
    let mut rt = drawer();
    let (x, y) = rt.find("drawer-head").expect("the drawer's head");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.016);
    for step in 1..=8 {
        rt.pointer_move(x, y + 15.0 * step as f32);
        rt.frame(0.016);
    }
    rt.pointer_up(x, y + 120.0);
    rt.frame(0.016);
    rt.frame(0.032);
    assert!(rt.state.overlays.is_open(crate::DRAWER), "a vertical drag leaves it open");
}
