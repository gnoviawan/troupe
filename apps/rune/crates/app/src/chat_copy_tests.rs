//! Copy ticks expire independently at React's 1.5 seconds (`useMessageCopy`).

use crate::State;

#[test]
fn copy_ticks_expire_independently_at_their_deadline() {
    let mut s = State::default();
    s.chat.copy_ticks.insert("copy:a".into(), 10.0);
    s.chat.copy_ticks.insert("copy:b".into(), 11.0);
    assert!(!s.copy_ticks_tick(9.99), "neither is due yet");
    assert!(
        s.copy_ticks_tick(10.0),
        "a's deadline turns its button back"
    );
    assert!(!s.chat.copy_ticks.contains_key("copy:a"));
    assert_eq!(
        s.chat.copy_ticks.get("copy:b"),
        Some(&11.0),
        "b keeps its own deadline"
    );
    assert!(!s.copy_ticks_tick(10.99));
    assert!(s.copy_ticks_tick(11.0));
    assert!(s.chat.copy_ticks.is_empty());
}
