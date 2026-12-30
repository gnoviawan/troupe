//! Property tests for the device-trust model, one per past fix (#3012, P1.2b).

use proptest::prelude::*;

use super::*;

proptest! {
    /// From dc5c39483 (#2630): the host rejects a pairing code at its expiry whether or not a
    /// New code request is still in flight, so the countdown never pauses for one. At any tick,
    /// the remaining time and "expired" follow from the code's age alone.
    #[test]
    fn the_pairing_countdown_ignores_an_in_flight_new_code(
        received in 0u64..1_000_000,
        lifetime in 0u64..600_000,
        ticks in proptest::collection::vec(0u64..2_000_000, 1..8),
        regenerating in any::<bool>(),
    ) {
        let mut model = PairingModel {
            status: PairingStatus::Ready,
            received_mono_ms: Some(received),
            lifetime_ms: lifetime,
            regenerating,
            ..PairingModel::default()
        };
        let mut ticks = ticks;
        ticks.sort_unstable();
        for now in ticks {
            let expired = model.tick(now);
            let remaining = lifetime.saturating_sub(now.saturating_sub(received));
            prop_assert_eq!(model.remaining_ms, remaining, "at {}", now);
            prop_assert_eq!(expired, remaining == 0, "at {}", now);
        }
    }
}
