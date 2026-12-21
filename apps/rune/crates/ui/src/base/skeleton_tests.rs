//! The skeleton pulses, and holds at full opacity with no loop under reduced motion.

use rune::{Cx, El, Env, Runtime, col};

use super::skeleton;
use crate::base::shimmer_text::sync_reduced_motion;

struct S {
    reduced: bool,
}

fn view(s: &S, _: &mut Cx<S>) -> El {
    sync_reduced_motion(s.reduced);
    col().child(skeleton(theme::tokens("termul", true)).key("sk").w(80.0).h(12.0))
}

/// `(looping, opacity)` a second in, as drawn.
fn pulse(reduced: bool) -> (bool, f32) {
    let mut rt = Runtime::new(S { reduced }, view, (100.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    for _ in 0..10 {
        rt.frame(0.1);
    }
    let sk = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("sk")).expect("the skeleton");
    sync_reduced_motion(false);
    (sk.loop_phase.is_some(), sk.opacity)
}

#[test]
fn a_skeleton_pulses_unless_the_window_reduces_motion() {
    assert!(pulse(false).0, "it pulses when motion is allowed");
    let (looping, opacity) = pulse(true);
    assert!(!looping, "reduced motion runs no loop");
    assert_eq!(opacity, 1.0, "and holds at full opacity");
}
