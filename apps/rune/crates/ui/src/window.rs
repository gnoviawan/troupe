//! Which window is running. The desktop app draws several windows on one thread (the shell and
//! the chats popped out of it), so state kept per thread for "the open menu" belongs to one of
//! them. The app calls [`enter`] as a window's poll and view start.

use std::cell::RefCell;

thread_local! {
    static CURRENT: RefCell<String> = const { RefCell::new(String::new()) };
}

/// The window keyed `key` runs from now on.
pub fn enter(key: Option<&str>) {
    let key = key.unwrap_or_default();
    CURRENT.with_borrow_mut(|current| {
        if current != key {
            key.clone_into(current);
        }
    });
}

/// The key of the window that runs now; empty when none said.
pub fn current() -> String {
    CURRENT.with_borrow(String::clone)
}

/// Whether the window keyed `key` runs now.
pub fn is_current(key: &str) -> bool {
    CURRENT.with_borrow(|current| current == key)
}
