use super::*;

#[test]
fn zoom_in_steps_by_a_tenth_and_stops_at_three() {
    let mut v = PanZoom::default();
    assert!(v.apply(Action::ZoomIn));
    assert_eq!(v.zoom, 1.1);
    for _ in 0..40 {
        v.apply(Action::ZoomIn);
    }
    assert_eq!(v.zoom, MAX_ZOOM);
    assert!(!v.can_zoom_in(), "Zoom in is disabled at 3");
    assert!(!v.apply(Action::ZoomIn), "a press at the top changes nothing");
}

#[test]
fn zoom_out_stops_at_a_tenth_or_the_smaller_fit() {
    let mut v = PanZoom::default();
    for _ in 0..40 {
        v.apply(Action::ZoomOut);
    }
    assert_eq!(v.zoom, MIN_ZOOM);
    assert!(!v.can_zoom_out());

    let mut small = PanZoom::fitted(0.05);
    assert_eq!(small.min_zoom(), 0.05, "a fit below 0.1 is the floor");
    assert!(!small.can_zoom_out());
    small.apply(Action::ZoomOut);
    assert_eq!(small.zoom, 0.05);
}

#[test]
fn zoom_in_disables_on_the_twentieth_click() {
    let mut v = PanZoom::default();
    for _ in 0..20 {
        assert!(v.can_zoom_in());
        assert!(v.apply(Action::ZoomIn));
    }
    assert_eq!(v.zoom, MAX_ZOOM);
    assert!(!v.can_zoom_in(), "Zoom in is disabled without a twenty-first click");
}

#[test]
fn zoom_out_disables_after_twenty_nine_clicks_from_maximum() {
    let mut v = PanZoom::default();
    for _ in 0..21 {
        v.apply(Action::ZoomIn);
    }
    assert_eq!(v.zoom, MAX_ZOOM);
    for _ in 0..29 {
        assert!(v.can_zoom_out());
        assert!(v.apply(Action::ZoomOut));
    }
    assert_eq!(v.zoom, MIN_ZOOM);
    assert!(!v.can_zoom_out(), "Zoom out is disabled without a thirtieth click");
}

#[test]
fn ten_steps_land_near_whole_numbers() {
    let mut v = PanZoom::default();
    for _ in 0..10 {
        v.apply(Action::ZoomIn);
    }
    assert!((v.zoom - 2.0).abs() < 1e-5, "ten reader steps land on 2, within f32 drift: {}", v.zoom);
}

#[test]
fn a_wheel_turn_zooms_by_one_step_either_way() {
    let mut v = PanZoom::default();
    v.apply(Action::Wheel { dy: 12.0 });
    assert_eq!(v.zoom, 1.1, "content moving down (deltaY < 0) zooms in");
    v.apply(Action::Wheel { dy: -3.0 });
    v.apply(Action::Wheel { dy: -3.0 });
    assert_eq!(v.zoom, 0.9, "content moving up (deltaY > 0) zooms out");
    v.apply(Action::Wheel { dy: 0.0 });
    assert_eq!(v.zoom, 1.0, "a zero deltaY zooms in, as `deltaY > 0 ? -step : step` does");
}

#[test]
fn a_drag_pans_from_where_the_press_began() {
    let mut v = PanZoom::default();
    v.apply(Action::Grab);
    assert!(v.panning());
    v.apply(Action::Drag { dx: 10.0, dy: -4.0 });
    v.apply(Action::Drag { dx: 25.0, dy: 5.0 });
    assert_eq!(v.pan, [25.0, 5.0], "travel is measured from the press, not added up");
    v.apply(Action::Release);
    assert!(!v.panning());
    v.apply(Action::Grab);
    v.apply(Action::Drag { dx: -5.0, dy: 0.0 });
    assert_eq!(v.pan, [20.0, 5.0], "a second drag starts from where the first left it");
}

#[test]
fn a_press_that_never_moves_still_counts_as_touching() {
    let mut v = PanZoom::default();
    v.apply(Action::Grab);
    v.apply(Action::Release);
    assert!(!v.panning(), "the press let go");
    v.set_fit(0.4);
    assert_eq!(v.zoom, 1.0, "the reader touched it, so it no longer follows its fit");
}

#[test]
fn a_move_that_goes_nowhere_is_still_the_readers_view() {
    let mut v = PanZoom::default();
    v.apply(Action::Grab);
    v.apply(Action::Drag { dx: 0.0, dy: 0.0 });
    v.apply(Action::Release);
    v.set_fit(0.4);
    assert_eq!(v.zoom, 1.0, "the press alone stops the view following its fit");

    let mut v = PanZoom::default();
    v.apply(Action::Grab);
    v.apply(Action::Drag { dx: 8.0, dy: 0.0 });
    v.apply(Action::Drag { dx: 0.0, dy: 0.0 });
    v.apply(Action::Release);
    v.set_fit(0.6);
    assert_eq!(v.zoom, 1.0, "a drag that moved and came back is still the reader's");
}

#[test]
fn zoom_out_reaches_a_fit_finer_than_a_tenth() {
    let mut v = PanZoom::fitted(0.056);
    v.apply(Action::ZoomIn);
    assert!((v.zoom - 0.156).abs() < 1e-6, "one full step, unrounded: {}", v.zoom);
    v.apply(Action::ZoomOut);
    assert!((v.zoom - 0.056).abs() < 1e-6, "the step back lands on the fit: {}", v.zoom);
    assert!(!v.can_zoom_out(), "Zoom out is disabled at the fit");
}

#[test]
fn zoom_out_under_a_grown_fit_leaves_the_zoom() {
    let mut v = PanZoom::fitted(0.05);
    v.apply(Action::Grab);
    v.apply(Action::Drag { dx: 4.0, dy: 0.0 });
    v.apply(Action::Release);
    v.set_fit(0.2);
    assert_eq!(v.zoom, 0.05, "the reader's zoom stays under the new floor");
    assert!(!v.apply(Action::ZoomOut));
    assert!(!v.apply(Action::Wheel { dy: -1.0 }));
    assert_eq!(v.zoom, 0.05, "zooming out never enlarges it");
    v.apply(Action::ZoomIn);
    assert_eq!(v.zoom, 0.15);
}

#[test]
fn a_drag_without_a_press_does_nothing() {
    let mut v = PanZoom::default();
    assert!(!v.apply(Action::Drag { dx: 10.0, dy: 10.0 }));
    assert_eq!(v.pan, [0.0, 0.0]);
}

#[test]
fn reset_goes_back_to_the_fit_centred() {
    let mut v = PanZoom::fitted(0.5);
    v.apply(Action::ZoomIn);
    v.apply(Action::Grab);
    v.apply(Action::Drag { dx: 30.0, dy: 30.0 });
    v.apply(Action::Release);
    assert!(v.apply(Action::Reset));
    assert_eq!((v.zoom, v.pan), (0.5, [0.0, 0.0]));
}

#[test]
fn an_untouched_view_follows_its_fit_and_a_touched_one_stays() {
    let mut v = PanZoom::default();
    v.set_fit(0.4);
    assert_eq!(v.zoom, 0.4);
    v.apply(Action::ZoomIn);
    v.set_fit(0.8);
    assert_eq!(v.zoom, 0.5, "the reader's zoom stays");
    assert_eq!(v.fit(), 0.8);
    v.apply(Action::Reset);
    assert_eq!(v.zoom, 0.8);
    v.set_fit(0.6);
    assert_eq!(v.zoom, 0.6, "after Reset it follows the fit again");
}

#[test]
fn a_fit_never_grows_the_diagram() {
    assert_eq!(PanZoom::fitted(2.5).zoom, 1.0);
    assert_eq!(PanZoom::fitted(f32::NAN).zoom, 1.0);
    assert_eq!(PanZoom::fitted(0.0).zoom, 1.0);
}
