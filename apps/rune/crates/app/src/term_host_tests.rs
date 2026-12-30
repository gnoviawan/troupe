//! A new terminal keeps the scrollback it was opened with, including after a replay reset.

use super::{Feed, Shared, open};

#[test]
fn open_uses_the_scrollback_and_a_reset_keeps_it() {
    let shared = Shared::default();
    let cells = open(&shared, "t", 4, 2, 3, Vec::new());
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

/// The host sends a new shell's output from the start, which clears the cells first.
#[test]
fn a_replay_from_the_start_keeps_what_the_terminal_starts_with() {
    let shared = Shared::default();
    let cells = open(&shared, "t", 20, 5, 100, vec!["before".into()]);
    let text = || crate::term_history::text_of(&cells.lock().expect("cells")).expect("text");
    assert_eq!(text(), ["before"]);
    let mut feed = Feed::new(shared);
    feed.absorb("t", true, b"$ one");
    assert_eq!(text(), ["before", "$ one"]);
    feed.absorb("t", true, b"$ one two");
    assert_eq!(text(), ["before", "$ one two"], "and once only");
}

/// What an attach says about the terminal reaches the app, before the output that came with it.
#[test]
fn an_attach_hands_over_the_terminals_state() {
    use super::{TermEvent, TerminalStateSnapshot};
    let shared = Shared::default();
    open(&shared, "t", 20, 5, 100, Vec::new());
    let mut feed = Feed::new(shared);
    let state = TerminalStateSnapshot { cwd: None, git_branch: Some("main".into()), git_status: None, exit_code: Some(3), exited: true };
    let (mut events, mut writes) = (Vec::new(), Vec::new());
    let replay = client::terminal::Output::Replay { terminal_id: "t".into(), reset: true, gap: false, bytes: b"$ ".to_vec(), snapshot: state.clone() };
    feed.output(replay, &mut events, &mut writes);
    assert!(matches!(&events[..], [TermEvent::Attached(id, got), TermEvent::Changed(changed)] if id == "t" && changed == "t" && *got == state), "{events:?}");
}
