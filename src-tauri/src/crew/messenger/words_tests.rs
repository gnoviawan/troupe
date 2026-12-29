use super::*;

fn crew(names: &[&str]) -> Vec<String> {
    names.iter().map(ToString::to_string).collect()
}

#[test]
fn the_greeting_says_who_is_there_and_how_to_begin() {
    assert_eq!(
        greeting("Dina Kopi", &crew(&["Mia", "Leo", "Bima", "Raka"])),
        "Hi Dina, this is your crew: Mia, Leo, Bima and Raka. \
         Begin with a name, like this: Mia, what came in today?"
    );
    assert_eq!(
        greeting(" ", &crew(&["Mia"])),
        "Hi, this is your crew: Mia. Begin with a name, like this: Mia, what came in today?"
    );
}

#[test]
fn a_big_crew_and_an_empty_one_have_a_greeting_too() {
    let many = crew(&["Mia", "Leo", "Bima", "Raka", "Ana", "Ben", "Cici", "Dodi"]);
    let six = greeting("Dina", &many[..6]);
    assert!(six.contains("Mia, Leo, Bima, Raka, Ana and Ben. "), "{six}");
    let eight = greeting("Dina", &many);
    assert!(
        eight.contains("Mia, Leo, Bima, Raka, Ana, Ben and 2 more. "),
        "{eight}"
    );
    assert_eq!(
        greeting("Dina", &[]),
        "Hi Dina, this is your crew. Nobody is on it yet. Hire somebody in Troupe."
    );
}

#[test]
fn a_time_of_another_day_says_the_day() {
    let at = |day: u32, hour: u32| {
        let time = Local.with_ymd_and_hms(2026, 12, day, hour, 0, 0);
        time.unwrap().timestamp_millis()
    };
    let limit = u64::try_from(at(28, 16)).unwrap();
    assert_eq!(
        can_go_on("Mia", limit, at(28, 9)),
        "Mia can go on at 16:00."
    );
    let other_day = can_go_on("Mia", limit, at(27, 9));
    assert_eq!(other_day, "Mia can go on at 16:00 on 28 December.");
    assert_eq!(from_then(at(28, 7), at(28, 9)), "From 07:00.");
    let day_before = from_then(at(27, 22), at(28, 9));
    assert_eq!(day_before, "From 22:00 on 27 December.");
}

#[test]
fn the_crew_is_listed_with_what_each_one_does() {
    let mate = |name: &str, title: &str, does| Mate {
        name: name.to_string(),
        title: title.to_string(),
        does,
    };
    let mates = [
        mate("Mia", "Customer care", IS_AT_WORK),
        mate("Leo", " ", IS_FREE),
    ];
    assert_eq!(
        super::crew(&mates, &["Shop team".to_string()]),
        "Mia (Customer care): at work\nLeo: free\nGroups: Shop team"
    );
    assert!(super::crew(&[], &[]).starts_with("Nobody is on your crew yet."));
}

#[test]
fn a_stop_says_who_stopped_and_what_is_not_read() {
    let who = ["Mia".to_string(), "Leo".to_string()];
    assert_eq!(stopped(&who, 0), "Mia and Leo stopped.");
    let one = stopped(&who[..1], 1);
    assert_eq!(
        one,
        "Mia stopped. One message that waited will not be read."
    );
    assert_eq!(
        stopped(&[], 0),
        "Nobody does anything for you here right now."
    );
}

#[test]
fn what_was_given_up_is_counted() {
    assert_eq!(
        gave_up(Some("Mia"), 1),
        "Mia did not get to a message of yours for a day. Write it again if you still need it."
    );
    assert!(gave_up(None, 2).starts_with("Nobody got 2 messages of yours for a day,"));
}

#[test]
fn a_time_off_says_when_and_who_has_the_messages() {
    let at = |day: u32, hour: u32| {
        let time = Local.with_ymd_and_hms(2026, 12, day, hour, 5, 0);
        time.unwrap().timestamp_millis()
    };
    let mut off = WasOff {
        since: at(27, 23),
        until: at(28, 8),
        had_no_line: false,
    };
    let got = |all: &[(&str, usize)]| -> Vec<(String, usize)> {
        let all = all.iter();
        all.map(|(who, count)| ((*who).to_string(), *count))
            .collect()
    };
    assert_eq!(
        was_off(&off, &got(&[("Mia", 2)]), "Telegram"),
        "Your computer was off from 23:05 to 08:05. Mia has your 2 messages now."
    );
    off.had_no_line = true;
    assert_eq!(
        was_off(&off, &got(&[("Mia", 1), ("Leo", 3)]), "Telegram"),
        "Your computer had no connection from 23:05 to 08:05. Mia and Leo have your messages now."
    );
    off.since = at(25, 23);
    assert_eq!(
        was_off(&off, &[], "Telegram"),
        "Your computer had no connection from 23:05 on 25 December to 08:05 on 28 December. \
         Telegram keeps messages for one day. Older ones may be missing."
    );
}
