use super::*;

const MB: u64 = 1024;
const START_KB: u64 = 100 * MB;
const ROUND_TICKS: usize = (TRIM_TICKS + QUIET_TICKS) as usize;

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

    fn tick(&mut self, read_bytes: u64) -> bool {
        let trims = self.schedule.tick(read_bytes, self.used_kb + self.freed_kb);
        if trims {
            self.freed_kb = 0;
            self.schedule.trimmed(self.used_kb);
        }
        trims
    }

    /// Which of the next `ticks` ticks trim when nothing else happens.
    fn idle(&mut self, ticks: usize) -> Vec<bool> {
        (0..ticks).map(|_| self.tick(0)).collect()
    }
}

/// A round's ticks: the trims, then the pause.
fn round() -> Vec<bool> {
    (0..ROUND_TICKS)
        .map(|tick| tick < usize::from(TRIM_TICKS))
        .collect()
}

#[test]
fn an_idle_host_never_trims() {
    assert_eq!(Process::new().idle(20), [false; 20]);
}

#[test]
fn growth_under_the_limit_does_not_trim() {
    let mut process = Process::new();
    process.freed_kb = GROWTH_KB - 1;
    assert_eq!(process.idle(20), [false; 20]);
}

/// Small steps add up: the limit is on the growth since the last trim, not on
/// one tick's growth.
#[test]
fn slow_growth_over_the_limit_runs_one_round() {
    let mut process = Process::new();
    for _ in 0..3 {
        process.freed_kb += GROWTH_KB / 4;
        assert!(!process.tick(0));
    }
    process.freed_kb += GROWTH_KB / 4;
    assert_eq!(process.idle(ROUND_TICKS), round());
    assert_eq!(process.idle(20), [false; 20]);
}

#[test]
fn growth_that_a_trim_cannot_release_runs_one_round() {
    let mut process = Process::new();
    process.used_kb += 4 * GROWTH_KB;
    assert_eq!(process.idle(ROUND_TICKS), round());
    assert_eq!(process.idle(20), [false; 20]);
    // Growth counts from the new level.
    process.freed_kb = GROWTH_KB - 1;
    assert!(!process.tick(0));
    process.freed_kb = GROWTH_KB;
    assert!(process.tick(0));
}

/// Memory still in use at a round's first trim and freed before its second is
/// given back by the second.
#[test]
fn a_round_releases_what_was_still_held_at_its_first_trim() {
    let mut process = Process::new();
    process.used_kb += 4 * GROWTH_KB;
    assert!(process.tick(0));
    process.used_kb = START_KB;
    process.freed_kb = 4 * GROWTH_KB;
    assert!(process.tick(0));
    assert_eq!(process.freed_kb, 0);
}

/// The process shrinks without a trim (a large mapping is freed), then grows
/// again to where it was: that growth counts.
#[test]
fn growth_counts_from_the_lowest_level_since_the_last_trim() {
    let mut process = Process::new();
    process.used_kb += 2 * GROWTH_KB;
    assert_eq!(process.idle(ROUND_TICKS), round());
    process.used_kb = START_KB;
    assert_eq!(process.idle(5), [false; 5]);
    process.freed_kb = GROWTH_KB;
    assert!(process.tick(0));
}

#[test]
fn a_large_read_runs_one_round_without_growth() {
    let mut process = Process::new();
    assert!(process.tick(LARGE_READ_BYTES));
    assert_eq!(process.idle(ROUND_TICKS - 1), round()[1..]);
    assert_eq!(process.idle(20), [false; 20]);
}

/// The caller of a read that ends during a round may still hold its records
/// at the round's last trim, so the next round must cover it.
#[test]
fn a_large_read_during_a_round_runs_another_one() {
    let mut process = Process::new();
    assert!(process.tick(LARGE_READ_BYTES));
    assert!(process.tick(LARGE_READ_BYTES));
    assert_eq!(process.idle(ROUND_TICKS - 2), round()[2..]);
    assert_eq!(process.idle(ROUND_TICKS), round());
    assert!(!process.tick(0));
}

#[test]
fn a_busy_host_pauses_between_rounds() {
    let mut process = Process::new();
    let trims: Vec<bool> = (0..10 * ROUND_TICKS)
        .map(|_| {
            process.freed_kb += 2 * GROWTH_KB;
            process.tick(LARGE_READ_BYTES)
        })
        .collect();
    assert_eq!(trims, round().repeat(10));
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

#[test]
fn large_reads_are_noted() {
    let before = noted_bytes();
    note_read(LARGE_READ_BYTES as usize);
    assert!(noted_bytes() - before >= LARGE_READ_BYTES);
}
