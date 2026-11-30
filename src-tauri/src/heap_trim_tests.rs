use super::*;

#[test]
fn idle_schedule_never_trims() {
    let mut schedule = TrimSchedule::default();
    for _ in 0..10 {
        assert!(!schedule.tick(0));
    }
}

#[test]
fn a_large_read_trims_on_the_next_ticks_then_stops() {
    let mut schedule = TrimSchedule::default();
    assert!(schedule.tick(LARGE_READ_BYTES));
    for _ in 1..TRIM_TICKS {
        assert!(schedule.tick(0));
    }
    assert!(!schedule.tick(0));
    assert!(!schedule.tick(0));
}

#[test]
fn a_read_during_the_countdown_rearms_it() {
    let mut schedule = TrimSchedule::default();
    assert!(schedule.tick(LARGE_READ_BYTES));
    assert!(schedule.tick(LARGE_READ_BYTES));
    for _ in 0..(TRIM_TICKS - 1) {
        assert!(schedule.tick(0));
    }
    assert!(!schedule.tick(0));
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
