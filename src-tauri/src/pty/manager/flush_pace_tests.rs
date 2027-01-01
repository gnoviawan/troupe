//! Output goes out soon when somebody waits for it, and in fewer messages when it just goes on.

use proptest::prelude::*;

use super::*;

const MS: Duration = Duration::from_millis(1);

/// The waits after pieces that each came as soon as they could.
fn waits(pace: &mut FlushPace, now: &mut Instant, pieces: usize, bytes: usize) -> Vec<u128> {
    let wait = |_| {
        let wait = pace.sent(*now, bytes);
        *now += wait;
        wait.as_millis()
    };
    (0..pieces).map(wait).collect()
}

/// A redraw comes in a few parts. They must not wait for the steady pace, or vim feels slow.
#[test]
fn a_few_pieces_after_a_pause_go_out_quickly_and_the_rest_steadily() {
    let (mut pace, mut now) = (FlushPace::default(), Instant::now());
    assert_eq!(waits(&mut pace, &mut now, 6, 100), [4, 4, 8, 16, 16, 16]);
    now += 30 * MS;
    assert_eq!(waits(&mut pace, &mut now, 3, 100), [4, 4, 10], "a short pause earns some of it back");
    now += 100 * MS;
    assert_eq!(waits(&mut pace, &mut now, 4, 100), [4, 4, 8, 16], "a long one all of it");
}

/// A program that prints as fast as it can must not be collected for long: what doesn't fit the
/// buffer is thrown away.
#[test]
fn large_batches_keep_the_short_interval() {
    let (mut pace, mut now) = (FlushPace::default(), Instant::now());
    assert_eq!(waits(&mut pace, &mut now, 20, MAX_CHUNK + 1), [4; 20]);
    assert_eq!(waits(&mut pace, &mut now, 1, MAX_CHUNK), [16], "and then the steady one again");
}

proptest! {
    /// However the output comes: never more messages than the steady pace and the quick ones allow.
    #[test]
    fn no_stretch_of_output_has_more_messages_than_allowed(quiet in prop::collection::vec(prop_oneof![3 => Just(0u64), 2 => 0..20u64, 1 => 0..200u64], 1..120)) {
        let start = Instant::now();
        let (mut pace, mut now, mut sent) = (FlushPace::default(), start, Vec::new());
        for quiet in quiet {
            sent.push(now);
            let wait = pace.sent(now, 100);
            prop_assert!((FLUSH_INTERVAL..=FLUSH_STEADY).contains(&wait), "{:?}", wait);
            now += wait + u32::try_from(quiet).unwrap() * MS;
        }
        for (first, from) in sent.iter().enumerate() {
            for (last, to) in sent.iter().enumerate().skip(first) {
                let allowed = (*to - *from).as_millis() / FLUSH_STEADY.as_millis() + u128::from(FLUSH_QUICK);
                prop_assert!((last - first + 1) as u128 <= allowed, "{} messages in {:?}", last - first + 1, *to - *from);
            }
        }
    }
}
