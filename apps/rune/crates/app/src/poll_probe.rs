#[cfg(not(test))]
#[inline(always)]
pub(crate) fn mark(_: &'static str) {}

#[cfg(test)]
pub(crate) use counting::{allocations, mark, take_marks};

#[cfg(test)]
mod counting {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::{Cell, RefCell};

    struct Counting;

    thread_local! {
        static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
        static LAST: Cell<u64> = const { Cell::new(0) };
        static MARKS: RefCell<Vec<(&'static str, u64)>> = const { RefCell::new(Vec::new()) };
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
        let since = allocations() - LAST.with(Cell::get);
        MARKS.with(|marks| marks.borrow_mut().push((name, since)));
        LAST.with(|last| last.set(allocations()));
    }

    pub(crate) fn take_marks() -> Vec<(&'static str, u64)> {
        LAST.with(|last| last.set(allocations()));
        MARKS.with(|marks| std::mem::take(&mut *marks.borrow_mut()))
    }
}
