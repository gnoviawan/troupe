//! The agents tray's motion presets pin the values of `chat-motion.ts` (Wonder "M1 Agents Tray
//! Motion Spec"): the same cubic coefficients and durations as its twin's table, instant and
//! without travel under reduced motion, and never a scale below 0.96.

use rune::{Anim, Curve, Easing};

use super::*;

/// The tween's duration in seconds and its cubic-bezier coefficients.
fn tween_of(anim: Anim) -> (f32, [f32; 4]) {
    match anim.curve {
        Curve::Tween { duration, easing: Easing::CubicBezier(b) } => (duration, [b.x1, b.y1, b.x2, b.y2]),
        other => panic!("not a cubic tween: {other:?}"),
    }
}

fn is_instant(anim: Anim) -> bool {
    anim.curve == Curve::Instant && anim.delay == 0.0
}

#[test]
fn the_tokens_equal_index_css() {
    assert_eq!(ease_out(), [0.23, 1.0, 0.32, 1.0], "--ease-out");
    assert_eq!(ease_smooth_out(), [0.22, 1.0, 0.36, 1.0], "--ease-smooth-out");
    assert_eq!(ease_in_out(), [0.77, 0.0, 0.175, 1.0], "--ease-in-out");
    assert_eq!([duration_quick(), duration_fast(), duration_medium(), duration_slow()], [150.0, 250.0, 350.0, 400.0]);
    assert_eq!([distance_micro(), distance_base(), distance_medium()], [4.0, 8.0, 12.0]);
}

#[test]
fn the_rows_area_opens_in_250ms_and_closes_in_150ms_on_smooth_out() {
    assert_eq!(tween_of(tray_rows_open(false)), (0.25, [0.22, 1.0, 0.36, 1.0]));
    assert_eq!(tween_of(tray_rows_close(false)), (0.15, [0.22, 1.0, 0.36, 1.0]));
}

#[test]
fn the_tray_appears_with_height_opacity_and_a_4px_rise_and_leaves_with_height_and_opacity() {
    let p = tray_appear(false);
    assert_eq!((p.enter.opacity, p.enter.x, p.enter.y, p.enter.height), (0.0, 0.0, 4.0, true));
    assert_eq!(tween_of(p.enter.anim), (0.25, [0.23, 1.0, 0.32, 1.0]));
    assert_eq!((p.exit.opacity, p.exit.x, p.exit.y, p.exit.height), (0.0, 0.0, 0.0, true), "leaving does not travel");
    assert_eq!(tween_of(p.exit.anim), (0.15, [0.23, 1.0, 0.32, 1.0]));
}

#[test]
fn a_count_rolls_4px_up_out_and_4px_up_in_over_150ms() {
    let p = count_roll(false);
    assert_eq!((p.exit.opacity, p.exit.y), (0.0, -4.0), "the old text rises and fades");
    assert_eq!((p.enter.opacity, p.enter.y), (0.0, 4.0), "the new text comes in from below");
    for leg in [p.enter, p.exit] {
        assert_eq!(tween_of(leg.anim), (0.15, [0.77, 0.0, 0.175, 1.0]));
        assert!(!leg.height && leg.x == 0.0);
    }
}

#[test]
fn settling_dims_to_60_percent_over_350ms_and_running_does_not_dim() {
    let dim = settled_dim(true, false);
    assert_eq!(dim.opacity, 0.6);
    assert_eq!(tween_of(dim.anim), (0.35, [0.77, 0.0, 0.175, 1.0]));
    assert_eq!(settled_dim(false, false).opacity, 1.0);
}

#[test]
fn the_detail_leaves_8px_left_in_150ms_and_lands_from_12px_right_in_250ms_after_60ms() {
    let out = detail_exit(false);
    assert_eq!((out.opacity, out.x, out.y), (0.0, -8.0, 0.0));
    assert_eq!(tween_of(out.anim), (0.15, [0.23, 1.0, 0.32, 1.0]));
    let enter = detail_enter(false);
    assert_eq!((enter.opacity, enter.x, enter.y), (0.0, 12.0, 0.0));
    assert_eq!(tween_of(enter.anim), (0.25, [0.23, 1.0, 0.32, 1.0]));
    assert_eq!(enter.anim.delay, 0.06);
    assert!((enter.secs() - 0.31).abs() < 1e-6, "it lands 310 ms after the chat starts leaving");
}

#[test]
fn back_mirrors_open_the_detail_leaves_12px_right_and_the_chat_returns_from_8px_left() {
    let out = detail_return(false);
    assert_eq!((out.opacity, out.x, out.y), (0.0, 12.0, 0.0));
    assert_eq!(tween_of(out.anim), (0.15, [0.23, 1.0, 0.32, 1.0]));
    let back = chat_return(false);
    assert_eq!((back.opacity, back.x, back.y), (0.0, -8.0, 0.0));
    assert_eq!(tween_of(back.anim), (0.25, [0.23, 1.0, 0.32, 1.0]));
    assert_eq!(back.anim.delay, 0.06);
    let (chat, detail) = (chat_column(false), detail_column(false));
    assert_eq!((chat.exit, chat.enter), (detail_exit(false), chat_return(false)));
    assert_eq!((detail.enter, detail.exit), (detail_enter(false), detail_return(false)));
}

#[test]
fn the_avatar_flies_on_chat_spring_soft_and_not_at_all_under_reduced_motion() {
    assert_eq!(avatar_morph(false), Anim::from(super::super::plan::spring_soft()));
    assert!(is_instant(avatar_morph(true)));
    assert_eq!(avatar_id("c1", "t1"), "subagent-avatar-c1-t1");
}

#[test]
fn a_sibling_switch_moves_8px_in_the_direction_of_travel_over_250ms() {
    let next = sibling_switch(Dir::Next, false);
    assert_eq!((next.enter.y, next.exit.y), (8.0, -8.0), "next: in from below, old one out the top");
    let prev = sibling_switch(Dir::Prev, false);
    assert_eq!((prev.enter.y, prev.exit.y), (-8.0, 8.0), "previous: the other way");
    for leg in [next.enter, next.exit, prev.enter, prev.exit] {
        assert_eq!(leg.opacity, 0.0);
        assert_eq!(tween_of(leg.anim), (0.25, [0.23, 1.0, 0.32, 1.0]));
    }
}

#[test]
fn the_reveal_ring_fades_in_150ms_holds_1200ms_and_fades_out_over_400ms() {
    let ring = reveal_ring(false);
    assert_eq!(tween_of(ring.fade_in), (0.15, [0.23, 1.0, 0.32, 1.0]));
    assert_eq!(ring.hold.curve, Curve::linear(1.2), "the hold is a linear segment");
    assert_eq!(tween_of(ring.fade_out), (0.4, [0.23, 1.0, 0.32, 1.0]));
    assert!((ring.total() - 1.75).abs() < 1e-6);
}

#[test]
fn the_springs_equal_the_chat_springs() {
    let s = chat_spring();
    assert!((s.stiffness() - 520.0 / 0.8).abs() < 1.0, "stiffness 520 over mass 0.8: {s:?}");
    assert!((s.zeta() - 30.0 / (2.0 * (520.0_f32 * 0.8).sqrt())).abs() < 1e-3, "damping 30: {s:?}");
    let soft = super::super::plan::spring_soft();
    assert!((soft.stiffness() - 420.0 / 0.9).abs() < 1.0, "CHAT_SPRING_SOFT, reused as it is: {soft:?}");
}

#[test]
fn reduced_motion_is_instant_with_no_travel_everywhere() {
    assert!(is_instant(tray_rows_open(true)) && is_instant(tray_rows_close(true)));
    assert_eq!(tray_appear(true), Preset::STILL);
    assert_eq!(count_roll(true), Preset::STILL);
    assert_eq!(sibling_switch(Dir::Next, true), Preset::STILL);
    assert_eq!(sibling_switch(Dir::Prev, true), Preset::STILL);
    assert_eq!((chat_column(true), detail_column(true)), (Preset::STILL, Preset::STILL));
    assert!(is_instant(settled_dim(true, true).anim), "the dim lands at once");
    assert_eq!(settled_dim(true, true).opacity, 0.6, "but it still dims");
    for leg in [detail_exit(true), detail_enter(true), detail_return(true), chat_return(true)] {
        assert!(is_instant(leg.anim) && !leg.travels(), "no travel: {leg:?}");
    }
    let ring = reveal_ring(true);
    assert!(is_instant(ring.fade_in) && is_instant(ring.fade_out), "the ring has no fades");
    assert!((ring.total() - 1.2).abs() < 1e-6, "but stays for the same 1.2 s");
    assert_eq!(Preset::STILL.transition(), rune::Transition::none(), "nothing for the toolkit to blend");
}

#[test]
fn no_preset_scales_and_the_toolkit_blends_only_what_travels_or_fades() {
    // The TS rule ("no scale below 0.96") holds trivially: the tray presets never scale.
    for p in [tray_appear(false), count_roll(false), sibling_switch(Dir::Next, false)] {
        for t in [p.enter.transition(), p.exit.transition()] {
            assert_eq!((t.insertion.scale, t.removal.scale), (1.0, 1.0));
        }
    }
    let rise = tray_appear(false).enter.transition();
    assert_eq!(rise.insertion.offset.y, 4.0);
    assert_eq!(rise.insertion.opacity, 0.0);
    let leave = tray_appear(false).exit.transition();
    assert_eq!(leave.removal.offset.y, 0.0, "the tray leaves in place");
}

#[test]
fn the_detail_line_crossfades_in_150ms_without_travel_and_the_rows_area_has_no_fade() {
    let p = detail_line(false);
    for leg in [p.enter, p.exit] {
        assert_eq!((leg.opacity, leg.x, leg.y), (0.0, 0.0, 0.0));
        assert_eq!(tween_of(leg.anim), (0.15, [0.77, 0.0, 0.175, 1.0]));
    }
    assert_eq!(DETAIL_THROTTLE_MS, 500.0);
    assert_eq!(detail_line(true), Preset::STILL);
    let rows = rows_transition(false);
    assert_eq!((rows.insertion.opacity, rows.removal.opacity), (1.0, 1.0), "the rows area does not fade");
    assert!(!rows.pop_layout, "its slot closes as it leaves");
    assert!((rows.springs.enter.duration - 0.25).abs() < 1e-6 && (rows.springs.exit.duration - 0.15).abs() < 1e-6);
    assert_eq!(rows_transition(true), rune::Transition::none());
}

#[test]
fn the_reveal_ring_sequence_has_one_easing_per_segment_and_none_when_still() {
    let seq = reveal_ring_sequence(false).expect("a sequence with motion");
    assert!((seq.duration() - 1.75).abs() < 1e-9, "150 + 1200 + 400 ms");
    let beats = &REVEAL_RING_BEATS;
    let at: Vec<f64> = beats.iter().map(|b| b.at).collect();
    assert_eq!(at, [0.0, 0.15, 1.35, 1.75]);
    let opacity: Vec<f32> = beats.iter().map(|b| b.opacity).collect();
    assert_eq!(opacity, [0.0, 1.0, 1.0, 0.0]);
    assert_eq!(beats[1].easing, Easing::cubic(0.23, 1.0, 0.32, 1.0), "ease-out in");
    assert_eq!(beats[2].easing, Easing::LINEAR, "level hold");
    assert_eq!(beats[3].easing, Easing::cubic(0.23, 1.0, 0.32, 1.0), "ease-out out");
    assert!(reveal_ring_sequence(true).is_none(), "no fades when still");
}

#[test]
fn a_ring_lasts_1750_ms_or_1200_ms_when_still() {
    assert!((reveal_ring_ms(false) - 1750.0).abs() < 1e-2);
    assert!((reveal_ring_ms(true) - 1200.0).abs() < 1e-2);
}
