use super::*;

const MINUTE: i64 = 60 * 1000;

fn at(day: u32, hour: u32, minute: u32) -> i64 {
    let time = Local.with_ymd_and_hms(2026, 12, day, hour, minute, 0);
    time.unwrap().timestamp_millis()
}

fn from(written: Option<&str>) -> FromPhone {
    FromPhone {
        kind: Kind::Telegram,
        written: written.map(str::to_string),
    }
}

#[test]
fn the_same_message_always_has_the_same_turn() {
    let turn = turn_id(Kind::Telegram, "42", 7);
    assert_eq!(turn, turn_id(Kind::Telegram, "42", 7));
    assert_ne!(turn, turn_id(Kind::Telegram, "43", 7), "another contact");
    assert!(is_from_phone(&turn));
    for other in ["crew-1", "routine-1", "claude-limit-1", "own"] {
        assert!(!is_from_phone(other), "{other}");
    }
}

#[test]
fn only_a_message_that_came_late_says_when_it_was_written() {
    let written = at(28, 6, 40);
    assert_eq!(late_line(written, written + 9 * MINUTE), None);
    // The clock of this computer is behind.
    assert_eq!(late_line(written, written - 90 * MINUTE), None);
    assert_eq!(
        late_line(written, at(28, 7, 2)).as_deref(),
        Some("Written at 06:40. The computer only got it at 07:02.")
    );
    assert_eq!(
        late_line(at(27, 23, 10), at(28, 7, 2)).as_deref(),
        Some("Written on 27 December at 23:10. The computer only got it on 28 December at 07:02.")
    );
}

#[test]
fn a_session_is_told_once_what_it_means_and_each_time_when_it_was_written() {
    let late = "Written at 06:40. The computer only got it at 07:02.";
    let whole = from(Some(late)).block(false);
    assert!(whole.starts_with("<troupe-from-phone app=\"Telegram\">\nThe user wrote this"));
    // How to link a file stands in the role.
    assert!(whole.contains("Only files in your home folder reach their phone."));
    assert!(!whole.contains("link"), "{whole}");
    assert!(whole.ends_with(&format!("\n{late}\n</troupe-from-phone>")));
    assert_eq!(
        from(None).block(true),
        "<troupe-from-phone app=\"Telegram\"/>"
    );
    assert_eq!(
        from(Some(late)).block(true),
        format!("<troupe-from-phone app=\"Telegram\">\n{late}\n</troupe-from-phone>")
    );
}
