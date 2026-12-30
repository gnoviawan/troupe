//! The spinner holds still under reduced motion by itself.

use rune::{Cx, El, Env, Runtime, col};

use super::Spinner;
use crate::base::shimmer_text::sync_reduced_motion;

struct S {
    reduced: bool,
}

fn view(s: &S, _: &mut Cx<S>) -> El {
    sync_reduced_motion(s.reduced);
    col().child(Spinner::new().build(rune::Color::WHITE, false).key("spin"))
}

fn turning(reduced: bool) -> bool {
    let mut rt = Runtime::new(S { reduced }, view, (100.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.1);
    let spin = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("spin")).expect("the spinner");
    sync_reduced_motion(false);
    spin.loop_phase.is_some()
}

#[test]
fn a_spinner_turns_unless_the_window_reduces_motion() {
    assert!(turning(false), "it turns when motion is allowed");
    assert!(!turning(true), "reduced motion holds it still, though the caller passed still = false");
}
