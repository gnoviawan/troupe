//! A new terminal keeps the scrollback it was opened with, including after a replay reset.

use super::{Feed, Shared, open};

#[test]
fn open_uses_the_scrollback_and_a_reset_keeps_it() {
    let shared = Shared::default();
    let cells = open(&shared, "t", 4, 2, 3);
    assert_eq!(cells.lock().expect("cells").scrollback(), 3);
    cells
        .lock()
        .expect("cells")
        .advance(b"1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n7");
    assert_eq!(
        cells.lock().expect("cells").dropped(),
        2,
        "two lines fell out of a 3-line scrollback"
    );
    let mut feed = Feed::new(shared);
    assert!(feed.absorb("t", true, b"").is_none());
    let term = cells.lock().expect("cells");
    assert_eq!(term.scrollback(), 3, "a replay reset keeps the limit");
    assert_eq!(term.dropped(), 0);
}
