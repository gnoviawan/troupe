#[cfg(not(test))]
#[inline(always)]
pub(crate) fn mark(_: &'static str) {}

#[cfg(not(test))]
#[inline(always)]
pub(crate) fn mark_at(_: &'static str, _: bool) {}

#[cfg(not(test))]
#[inline(always)]
pub(crate) fn waits(_: f64, _: &[Option<f64>]) {}

#[cfg(test)]
pub(crate) use timing::{Probe, mark, mark_at, take, waits};

#[cfg(test)]
mod timing {
    use std::cell::{Cell, RefCell};
    use std::time::Instant;

    #[derive(Default)]
    pub(crate) struct Probe {
        pub(crate) ticks: Vec<(&'static str, u128)>,
        pub(crate) first_changed: Option<&'static str>,
        pub(crate) waits: Vec<(usize, f64)>,
    }

    thread_local! {
        static LAST: Cell<Option<Instant>> = const { Cell::new(None) };
        static PROBE: RefCell<Probe> = RefCell::new(Probe::default());
    }

    pub(crate) fn mark(name: &'static str) {
        mark_at(name, false);
    }

    /// Records the nanoseconds since the previous mark under `name`, and names the first tick
    /// of this poll after which `changed` holds.
    pub(crate) fn mark_at(name: &'static str, changed: bool) {
        let since = LAST.with(Cell::get).map_or(0, |last| last.elapsed().as_nanos());
        PROBE.with(|probe| {
            let mut probe = probe.borrow_mut();
            probe.ticks.push((name, since));
            if changed && probe.first_changed.is_none() {
                probe.first_changed = Some(name);
            }
        });
        LAST.with(|last| last.set(Some(Instant::now())));
    }

    pub(crate) fn waits(now: f64, waits: &[Option<f64>]) {
        let due: Vec<(usize, f64)> = waits.iter().enumerate().filter_map(|(i, w)| w.map(|w| (i, w - now))).collect();
        PROBE.with(|probe| probe.borrow_mut().waits = due);
        LAST.with(|last| last.set(Some(Instant::now())));
    }

    pub(crate) fn take() -> Probe {
        LAST.with(|last| last.set(Some(Instant::now())));
        PROBE.with(|probe| std::mem::take(&mut *probe.borrow_mut()))
    }
}
