//! What a switch to another computer warns about.

use super::*;

#[test]
fn a_lost_answer_counts_only_while_the_host_knows_the_command() {
    let mut s = State::default();
    let now = crate::ids::now_ms();
    let old = ("command-1".to_owned(), now - RETRY_MS - 1_000.0);
    s.crew_ui.routines.commands.insert(1, old.clone());
    s.crew_ui.rooms.commands.insert(1, old);
    assert!(!s.crew_has_unanswered(), "nobody waits for an answer from an hour ago");

    s.crew_ui.routines.commands.insert(2, ("command-2".to_owned(), now));
    assert!(s.crew_has_unanswered());
    s.crew_ui.routines.commands.clear();
    s.crew_ui.rooms.commands.insert(2, ("command-3".to_owned(), now));
    assert!(s.crew_has_unanswered());
}
