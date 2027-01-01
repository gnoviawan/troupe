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

/// All that this file can say, with the names and numbers of the table in
/// `docs/design/crew.md`. [`WHO_UNSEEN`] stands in its first table, since the
/// app says it too.
fn all_there_is() -> Vec<String> {
    let at = |hour: u32, minute: u32| {
        let time = Local.with_ymd_and_hms(2026, 12, 28, hour, minute, 0);
        time.unwrap().timestamp_millis()
    };
    let limit = |hour: u32| u64::try_from(at(hour, 0)).unwrap();
    let mia_and_leo = crew(&["Mia", "Leo"]);
    let mate = |name: &str, title: &str, does| Mate {
        name: name.to_string(),
        title: title.to_string(),
        does,
    };
    let mut mates = vec![
        mate("Mia", "Customer care", IS_AT_WORK),
        mate("Leo", "", IS_FREE),
        mate("Bima", "", IS_PAUSED),
        mate("Raka", "", WAITS_FOR_YOU),
        mate("Ana", "", AT_LIMIT),
    ];
    mates.extend((mates.len()..34).map(|_| mate("Leo", "", IS_FREE)));
    let listed = super::crew(&mates, &["Shop team".to_string()]);
    let off = |hours: i64, had_no_line, got: &[(&str, usize)]| {
        let off = WasOff {
            since: at(9, 45) - hours * 60 * 60 * 1000 - 40 * 60 * 1000,
            until: at(9, 45),
            had_no_line,
        };
        let got = got.iter().map(|(who, count)| ((*who).into(), *count));
        was_off(&off, &got.collect::<Vec<_>>(), "Telegram")
    };
    let long_off = off(30, false, &[]);
    let days = long_off.find("Telegram keeps").unwrap();

    let mut all: Vec<String> = listed.lines().map(str::to_string).collect();
    all.extend(MENU.iter().map(|(_, says)| (*says).to_string()));
    let fixed = [
        ABOUT,
        FAREWELL,
        for_whom(false),
        for_whom(true),
        FILE_TOO_BIG,
        FILE_IS_GONE,
        REST_IN_TROUPE,
        TOO_MANY,
        NOT_WAITING,
        OPEN_TROUPE,
        ANSWER_IN_TROUPE,
        IN_PRIVATE,
        NOW_PRIVATE,
        SOMEBODY,
        NOT_ALL,
        HOLDS_SECRET,
        ASKS_WITH_FORM,
        WANTS_APP,
        own_words(true),
        own_words(false),
        &long_off[days..],
    ];
    all.extend(fixed.map(str::to_string));
    let shop = || "Shop team".to_string();
    all.extend([
        greeting("Dina", &mia_and_leo),
        greeting("Dina", &[]),
        is_for("Mia"),
        nobody(&Nobody::KeepsToItself(shop())),
        nobody(&Nobody::Left(Some("Mia".into()))),
        nobody(&Nobody::Left(None)),
        nobody(&Nobody::GroupIsGone),
        nobody(&Nobody::EmptyGroup(shop())),
        nobody(&Nobody::NoCrew),
        cannot_read("Mia", Unreadable::Voice),
        cannot_read("Mia", Unreadable::Video),
        cannot_read("Mia", Unreadable::Other),
        waits_for_answer("Mia", true),
        waits_for_answer("Mia", false),
        can_go_on("Mia", limit(14), at(9, 0)),
        can_go_on("Mia", u64::MAX, at(9, 0)),
        from_then(at(7, 0), at(9, 0)),
        from_then(i64::MAX, at(9, 0)),
        did_not_work("Mia"),
        did_not_work_in("Shop team"),
        went_in_circles("Mia", 5),
        cannot_ask("Mia"),
        reached_limit("Mia"),
        in_group("Mia", "Shop team"),
        asks("Mia"),
        has_secret("Mia"),
        said_nothing("Mia"),
        files_stay(1),
        files_stay(3),
        file_not_sent("menu.pdf"),
        still_works("Mia"),
        is_done("Mia"),
        has_stopped("Mia"),
        works_no_more("Mia"),
        off(1, false, &[("Mia", 1)]),
        off(1, false, &[("Mia", 2)]),
        off(1, true, &[("Mia", 1), ("Leo", 1)]),
        was_cut_off("Mia"),
        was_read_before("Mia"),
        gave_up(Some("Mia"), 1),
        gave_up(None, 2),
        stopped(&mia_and_leo, 0),
        stopped(&mia_and_leo[..1], 1),
        stopped(&mia_and_leo[..1], 2),
        stopped(&[], 0),
        more_findings(2),
        answered("Glass"),
        format!("Not sent{ON_COMPUTER}"),
    ]);
    all
}

#[test]
fn the_word_table_has_every_sentence_once_and_no_other() {
    let doc = include_str!("../../../../docs/design/crew.md");
    let (_, table) = doc
        .split_once("**What Troupe says there by itself**")
        .unwrap();
    let rows = table.lines().skip_while(|line| !line.starts_with("|---"));
    let rows = rows.skip(1).take_while(|line| line.starts_with("| "));
    let quoted = rows.flat_map(|row| row.split('"').skip(1).step_by(2));
    let mut written: Vec<&str> = quoted.collect();
    written.sort_unstable();
    let mut all = all_there_is();
    all.sort_unstable();
    all.dedup();
    assert_eq!(written, all);
}

/// The words of "One word for each thing" that are wrong wherever they stand.
#[test]
fn nothing_says_a_word_that_only_we_know() {
    const OURS: [&str; 20] = [
        "member",
        "assistant",
        "agent",
        "agents",
        "host",
        "server",
        "client",
        "session",
        "turn",
        "bot",
        "token",
        "api",
        "webhook",
        "account",
        "socket",
        "offline",
        "queued",
        "payload",
        "approve",
        "cancel",
    ];
    for said in all_there_is() {
        let said = said.to_lowercase();
        let mut words = said.split(|c: char| !c.is_alphanumeric());
        let ours = words.find(|word| OURS.contains(word));
        assert_eq!(ours, None, "{said}");
    }
}
