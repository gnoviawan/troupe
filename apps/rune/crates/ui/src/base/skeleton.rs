//! `Skeleton` (`components/ui/skeleton.tsx`): a `skeleton` block pulsing between full and half
//! opacity every 2 s (`animate-pulse`: `cubic-bezier(0.4, 0, 0.6, 1)`). Under reduced motion it
//! holds at full opacity with no loop. Size stays at the call site.

use rune::{Beat, Easing, El, LoopSpec, Sequence, el};
use theme::Tokens;

/// Tailwind's `pulse` curve.
const PULSE_EASE: Easing = Easing::cubic(0.4, 0.0, 0.6, 1.0);

/// `@keyframes pulse { 50% { opacity: .5 } }` over 2 s.
const PULSE: &[Beat] = &[
    Beat::new(0.0).opacity(1.0),
    Beat::new(1.0).opacity(0.5).easing(PULSE_EASE),
    Beat::new(2.0).opacity(1.0).easing(PULSE_EASE),
];

pub fn skeleton(t: &Tokens) -> El {
    let block = el().radius(6.0).fill(t.colors.skeleton).a11y_hidden();
    if crate::motion::reduced_motion() {
        return block;
    }
    block.looping(LoopSpec::sequence(Sequence::new(PULSE).repeating()))
}

#[cfg(test)]
#[path = "skeleton_tests.rs"]
mod tests;
