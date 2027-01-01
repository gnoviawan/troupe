//! Kani proof for the place in a chat's log: `cargo kani -p client`, see
//! `docs/quality/invariants.md`.

use super::*;

/// The most events after one registration here. Their numbers are any 64-bit ones.
const N: usize = 6;

/// Whatever numbers the events have: none is applied twice or out of order, and of the live ones,
/// those above the head, none is passed over without a gap.
#[kani::proof]
#[kani::unwind(7)]
fn a_live_event_is_applied_in_its_turn_or_missed_aloud() {
    let mut cursor = Cursor { log_epoch: None, last_seq: kani::any(), head_seq: kani::any() };
    // One number to watch, for all of them: live, and not there yet.
    let watched: u64 = kani::any_where(|n| *n > cursor.head_seq && *n > cursor.last_seq);
    let mut times = 0;
    for _ in 0..N {
        let seq: u64 = kani::any();
        let before = cursor.last_seq;
        match cursor.judge(seq) {
            Verdict::Apply => {
                assert!(seq > before);
                cursor.last_seq = seq;
                times += usize::from(seq == watched);
            }
            Verdict::Duplicate => assert!(seq <= before),
            // The client loads the log again. Something is missing, or it would have been applied.
            Verdict::Gap => {
                assert!(seq - 1 > before.max(cursor.head_seq));
                return;
            }
        }
    }
    assert!(times == usize::from(cursor.last_seq >= watched));
}
