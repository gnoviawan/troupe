//! CI runs this on Linux, macOS and Windows.

use super::*;

#[test]
fn this_machine_says_how_much_memory_it_has() {
    let total = total_bytes();
    let gib = 1_u64 << 30;
    assert!(
        total.is_some_and(|bytes| bytes > gib && bytes < 64 * 1024 * gib),
        "{total:?}"
    );
}
