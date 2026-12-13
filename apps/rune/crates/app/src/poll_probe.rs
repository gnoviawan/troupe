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
pub(crate) use counting::{Probe, allocations, mark, mark_at, take, waits};

#[cfg(test)]
mod counting {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::{Cell, RefCell};

    struct Counting;

    #[derive(Default)]
    pub(crate) struct Probe {
        pub(crate) ticks: Vec<(&'static str, u64)>,
        pub(crate) first_changed: Option<&'static str>,
        pub(crate) waits: Vec<(usize, f64)>,
    }

    thread_local! {
        static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
        static LAST: Cell<u64> = const { Cell::new(0) };
        static PROBE: RefCell<Probe> = RefCell::new(Probe::default());
    }

    fn count() {
        let _ = ALLOCATIONS.try_with(|n| n.set(n.get() + 1));
    }

    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            count();
            unsafe { System.alloc(layout) }
        }

        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            count();
            unsafe { System.alloc_zeroed(layout) }
        }

        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            count();
            unsafe { System.realloc(ptr, layout, new_size) }
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            unsafe { System.dealloc(ptr, layout) }
        }
    }

    #[global_allocator]
    static COUNTING: Counting = Counting;

    /// Heap allocations this thread made so far.
    pub(crate) fn allocations() -> u64 {
        ALLOCATIONS.with(Cell::get)
    }

    /// Records the allocations since the previous mark under `name`.
    pub(crate) fn mark(name: &'static str) {
        mark_at(name, false);
    }

    /// [`mark`], and names the first tick of this poll after which `changed` holds.
    pub(crate) fn mark_at(name: &'static str, changed: bool) {
        let since = allocations() - LAST.with(Cell::get);
        PROBE.with(|probe| {
            let mut probe = probe.borrow_mut();
            probe.ticks.push((name, since));
            if changed && probe.first_changed.is_none() {
                probe.first_changed = Some(name);
            }
        });
        LAST.with(|last| last.set(allocations()));
    }

    /// The wakes poll asks for, by their index in its `waits`, as seconds from `now`.
    pub(crate) fn waits(now: f64, waits: &[Option<f64>]) {
        let due: Vec<(usize, f64)> = waits.iter().enumerate().filter_map(|(i, w)| w.map(|w| (i, w - now))).collect();
        PROBE.with(|probe| probe.borrow_mut().waits = due);
        LAST.with(|last| last.set(allocations()));
    }

    pub(crate) fn take() -> Probe {
        LAST.with(|last| last.set(allocations()));
        PROBE.with(|probe| std::mem::take(&mut *probe.borrow_mut()))
    }
}
