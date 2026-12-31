use super::*;

const START_KB: u64 = 100 * 1024;
/// The growth that starts a round, spelled out so that a changed limit fails.
const LIMIT_KB: u64 = 256 * 1024;
/// A round's ticks, spelled out for the same reason: two trims, then a pause.
const ROUND: [bool; 4] = [true, true, false, false];
const HOUR_TICKS: usize = 360;

/// A process whose resident size is `used_kb` in use plus `freed_kb` that a
/// trim gives back.
struct Process {
    schedule: TrimSchedule,
    used_kb: u64,
    freed_kb: u64,
}

impl Process {
    fn new() -> Self {
        Self {
            schedule: TrimSchedule::new(START_KB),
            used_kb: START_KB,
            freed_kb: 0,
        }
    }

    fn tick(&mut self, read_bytes: u64) -> Option<TrimReason> {
        let reason = self.schedule.tick(read_bytes, self.used_kb + self.freed_kb);
        if reason.is_some() {
            self.freed_kb = 0;
            self.schedule.trimmed(self.used_kb);
        }
        reason
    }

    /// Which of the next `ticks` ticks trim when nothing else happens.
    fn idle(&mut self, ticks: usize) -> Vec<bool> {
        (0..ticks).map(|_| self.tick(0).is_some()).collect()
    }
}

#[test]
fn an_idle_host_trims_once_an_hour() {
    let mut process = Process::new();
    for _ in 0..3 {
        assert_eq!(process.idle(HOUR_TICKS - 1), [false; HOUR_TICKS - 1]);
        assert_eq!(process.tick(0), Some(TrimReason::Periodic));
    }
}

#[test]
fn the_hour_counts_from_the_last_trim() {
    let mut process = Process::new();
    process.idle(HOUR_TICKS / 2);
    process.freed_kb = LIMIT_KB;
    assert_eq!(process.idle(2), ROUND[..2]);
    assert_eq!(process.idle(HOUR_TICKS - 1), [false; HOUR_TICKS - 1]);
    assert_eq!(process.tick(0), Some(TrimReason::Periodic));
}

/// Data in use at a round's last trim and freed later leaves the resident size
/// flat, so no growth shows it.
#[test]
fn heap_freed_after_a_round_is_released_within_an_hour() {
    let mut process = Process::new();
    process.used_kb += 8 * LIMIT_KB;
    assert_eq!(process.idle(4), ROUND);
    process.used_kb -= 8 * LIMIT_KB;
    process.freed_kb = 8 * LIMIT_KB;
    process.idle(HOUR_TICKS);
    assert_eq!(process.freed_kb, 0);
}

#[test]
fn a_periodic_trim_is_followed_by_the_pause_too() {
    let mut process = Process::new();
    process.idle(HOUR_TICKS - 1);
    assert_eq!(process.tick(0), Some(TrimReason::Periodic));
    process.freed_kb = LIMIT_KB;
    assert_eq!(process.idle(2), [false; 2]);
    assert_eq!(process.tick(0), Some(TrimReason::Growth));
}

#[test]
fn growth_under_the_limit_does_not_trim() {
    let mut process = Process::new();
    process.freed_kb = LIMIT_KB - 1;
    assert_eq!(process.idle(20), [false; 20]);
}

/// Small steps add up: the limit is on the growth since the last trim, not on
/// one tick's growth.
#[test]
fn slow_growth_over_the_limit_runs_one_round() {
    let mut process = Process::new();
    for _ in 0..3 {
        process.freed_kb += LIMIT_KB / 4;
        assert_eq!(process.tick(0), None);
    }
    process.freed_kb += LIMIT_KB / 4;
    assert_eq!(process.tick(0), Some(TrimReason::Growth));
    assert_eq!(process.idle(3), ROUND[1..]);
    assert_eq!(process.idle(20), [false; 20]);
}

#[test]
fn growth_that_a_trim_cannot_release_runs_one_round() {
    let mut process = Process::new();
    process.used_kb += 4 * LIMIT_KB;
    assert_eq!(process.idle(4), ROUND);
    assert_eq!(process.idle(20), [false; 20]);
    // Growth counts from the new level.
    process.freed_kb = LIMIT_KB - 1;
    assert_eq!(process.tick(0), None);
    process.freed_kb = LIMIT_KB;
    assert_eq!(process.tick(0), Some(TrimReason::Growth));
}

/// Memory still in use at a round's first trim and freed before its second is
/// given back by the second.
#[test]
fn a_round_releases_what_was_still_held_at_its_first_trim() {
    let mut process = Process::new();
    process.used_kb += 4 * LIMIT_KB;
    assert_eq!(process.tick(0), Some(TrimReason::Growth));
    process.used_kb = START_KB;
    process.freed_kb = 4 * LIMIT_KB;
    assert_eq!(process.tick(0), Some(TrimReason::Growth));
    assert_eq!(process.freed_kb, 0);
}

/// The process shrinks without a trim (a large mapping is freed), then grows
/// again to where it was: that growth counts.
#[test]
fn growth_counts_from_the_lowest_level_since_the_last_trim() {
    let mut process = Process::new();
    process.used_kb += 2 * LIMIT_KB;
    assert_eq!(process.idle(4), ROUND);
    process.used_kb = START_KB;
    assert_eq!(process.idle(5), [false; 5]);
    process.freed_kb = LIMIT_KB;
    assert_eq!(process.tick(0), Some(TrimReason::Growth));
}

#[test]
fn a_large_read_runs_one_round_without_growth() {
    let mut process = Process::new();
    assert_eq!(process.tick(LARGE_READ_BYTES), Some(TrimReason::LargeRead));
    assert_eq!(process.idle(3), ROUND[1..]);
    assert_eq!(process.idle(20), [false; 20]);
}

/// The caller of a read that ends during a round may still hold its records at
/// the round's last trim, so the next round must cover it. That round names the
/// read, although its bytes were taken on an earlier tick.
#[test]
fn a_large_read_during_a_round_runs_another_one_for_that_reason() {
    for read_at in 1..ROUND.len() {
        let mut process = Process::new();
        process.freed_kb = LIMIT_KB;
        for (at, trims) in ROUND.into_iter().enumerate() {
            let read_bytes = if at == read_at { LARGE_READ_BYTES } else { 0 };
            assert_eq!(
                process.tick(read_bytes),
                trims.then_some(TrimReason::Growth),
                "read at {read_at}, tick {at}"
            );
        }
        for trims in ROUND {
            assert_eq!(process.tick(0), trims.then_some(TrimReason::LargeRead));
        }
        assert_eq!(process.tick(0), None);
    }
}

#[test]
fn a_busy_host_pauses_between_rounds() {
    let mut process = Process::new();
    let trims: Vec<bool> = (0..10 * ROUND.len())
        .map(|_| {
            process.freed_kb += 2 * LIMIT_KB;
            process.tick(LARGE_READ_BYTES).is_some()
        })
        .collect();
    assert_eq!(trims, ROUND.repeat(10));
}

#[test]
fn small_reads_are_not_noted() {
    // Other tests may note large reads concurrently, so only the absence of
    // our own small read can be checked: it must never be the whole delta.
    let before = noted_bytes();
    note_read(1024);
    let delta = noted_bytes() - before;
    assert!(delta == 0 || delta >= LARGE_READ_BYTES);
}

/// The only test that takes the pending bytes, so reads that other tests note
/// at the same time can only add to them.
#[test]
fn a_noted_large_read_reaches_the_schedule() {
    let before = noted_bytes();
    note_read(LARGE_READ_BYTES as usize);
    assert!(noted_bytes() - before >= LARGE_READ_BYTES);
    let mut schedule = TrimSchedule::new(START_KB);
    assert_eq!(
        schedule.tick(take_pending_bytes(), START_KB),
        Some(TrimReason::LargeRead)
    );
}
