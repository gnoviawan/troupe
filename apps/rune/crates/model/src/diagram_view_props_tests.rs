//! Property tests for the diagram view's pan and zoom, from 99187c2e1 (#2791) (#3012, P1.2j).

use proptest::prelude::*;

use super::{Action, MAX_ZOOM, MIN_ZOOM, PanZoom, ZOOM_STEP};

/// Any fit, including the ones the layout can report while it settles: zero, negative,
/// infinite and NaN.
fn fit() -> impl Strategy<Value = f32> {
    prop_oneof![
        0.01f32..2.0,
        Just(0.0),
        Just(-1.0),
        Just(f32::INFINITY),
        Just(f32::NAN),
    ]
}

fn delta() -> impl Strategy<Value = f32> {
    prop_oneof![
        -500.0f32..500.0,
        Just(0.0),
        Just(f32::NAN),
        Just(f32::INFINITY)
    ]
}

#[derive(Clone, Debug)]
enum Step {
    Act(Action),
    Fit(f32),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        Just(Step::Act(Action::ZoomIn)),
        Just(Step::Act(Action::ZoomOut)),
        Just(Step::Act(Action::Reset)),
        delta().prop_map(|dy| Step::Act(Action::Wheel { dy })),
        Just(Step::Act(Action::Grab)),
        (delta(), delta()).prop_map(|(dx, dy)| Step::Act(Action::Drag { dx, dy })),
        Just(Step::Act(Action::Release)),
        fit().prop_map(Step::Fit),
    ]
}

fn run(view: &mut PanZoom, steps: &[Step]) {
    for s in steps {
        match s {
            Step::Act(action) => {
                view.apply(*action);
            }
            Step::Fit(fit) => view.set_fit(*fit),
        }
    }
}

proptest! {
    /// Whatever the reader does and whatever fits the layout reports, the zoom and pan stay
    /// finite and the zoom stays at most `MAX_ZOOM`. It never goes below the smallest minimum
    /// the view has had: a touched view keeps its zoom when a larger fit raises the minimum, as
    /// Streamdown's `PanZoom` does (it updates `minZoom` but not a touched zoom), so the current
    /// minimum alone is not a bound.
    #[test]
    fn zoom_stays_in_bounds_and_the_view_stays_finite(start in fit(), steps in proptest::collection::vec(step(), 0..40)) {
        let mut view = PanZoom::fitted(start);
        let mut floor = view.min_zoom();
        for s in &steps {
            run(&mut view, std::slice::from_ref(s));
            floor = floor.min(view.min_zoom());
            prop_assert!(view.zoom.is_finite() && view.pan.iter().all(|p| p.is_finite()), "{:?} after {:?}", view, s);
            prop_assert!(view.zoom >= floor && view.zoom <= MAX_ZOOM, "{:?} after {:?} (floor {})", view, s, floor);
        }
    }

    /// From 99187c2e1 (#2791): a press is a touch even when the hand never moves, as
    /// Streamdown's `onPointerDown` marks it. After a grab, a new fit leaves the view where the
    /// reader has it; before any touch the view follows the fit, and a reset follows it again.
    #[test]
    fn a_grab_stops_the_view_following_a_new_fit(start in fit(), next in fit(), release in any::<bool>()) {
        let mut view = PanZoom::fitted(start);
        view.set_fit(next);
        prop_assert_eq!(view.zoom, PanZoom::fitted(next).zoom);

        view.apply(Action::Grab);
        if release {
            view.apply(Action::Release);
        }
        let (zoom, pan) = (view.zoom, view.pan);
        view.set_fit(start);
        prop_assert_eq!((view.zoom, view.pan), (zoom, pan));

        view.apply(Action::Reset);
        view.set_fit(next);
        prop_assert_eq!(view.zoom, PanZoom::fitted(next).zoom);
        prop_assert_eq!(view.pan, [0.0, 0.0]);
    }

    /// From 99187c2e1 (#2791): a zoom step is the reader's, unrounded, so a fit like 0.056 is
    /// left exactly one step away in each direction. Only the bounds apply. Since #2828 a step
    /// that ends within rounding of a bound ends on it, which disables its button.
    #[test]
    fn one_step_in_moves_exactly_one_step(fit in 0.01f32..1.0) {
        const ROUNDING: f32 = 1e-5;
        let mut view = PanZoom::fitted(fit);
        view.apply(Action::ZoomIn);
        prop_assert_eq!(view.zoom, (fit + ZOOM_STEP).min(MAX_ZOOM));
        view.apply(Action::ZoomOut);
        let back = fit + ZOOM_STEP - ZOOM_STEP;
        if fit <= MIN_ZOOM {
            prop_assert_eq!(view.zoom, fit);
            prop_assert!(!view.can_zoom_out());
        } else if back > MIN_ZOOM + ROUNDING {
            prop_assert_eq!(view.zoom, back);
        } else {
            prop_assert!((view.zoom - back).abs() <= ROUNDING);
        }
    }
}
