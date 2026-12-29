#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What is kept: that nothing happens twice, also after this computer went off
//! in between, that nobody but the connected person is in it, and that it is
//! gone when it is not needed.

use super::super::test_server::{dina, talk, DINA, STRANGER};
use super::super::{Button, Came, Command, Does, MessageRef, Out, PersonId, What, Words, Written};
use super::*;

const NOW: i64 = 1_800_000_000_000;

fn contact(id: &str) -> Contact {
    Contact {
        id: PersonId(id.to_string()),
        name: "Kopi crew".into(),
        username: "kopi_crew_bot".into(),
    }
}

/// A store with Dina connected.
fn store() -> (MessengerStore, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let store = MessengerStore::open(dir.path()).unwrap();
    store.connect(Kind::Telegram, &contact("1"), NOW).unwrap();
    assert!(store.meet(&dina(), &talk(), NOW).unwrap());
    (store, dir)
}

fn written(message: &str, text: &str) -> Written {
    Written {
        message: MessageRef(message.to_string()),
        text: text.into(),
        forwarded: None,
        quoted: None,
        answers: None,
        files: Vec::new(),
        album: None,
        unreadable: None,
    }
}

fn came(mark: i64, text: &str) -> Came {
    Came {
        mark: Mark(mark),
        at: NOW,
        from: dina(),
        talk: talk(),
        what: What::Message(written(&format!("m{mark}"), text)),
    }
}

fn keep(store: &MessengerStore, came: &[Came]) -> Kept {
    let up_to = came.last().map(|one| one.mark);
    store.keep(came, up_to, NOW).unwrap()
}

fn text_of(one: &Inbound) -> &str {
    match &one.what {
        What::Message(written) => &written.text,
        other => panic!("no message: {other:?}"),
    }
}

fn texts(all: &[Inbound]) -> Vec<&str> {
    all.iter().map(text_of).collect()
}

fn out(text: &str) -> Parcel {
    Parcel::Message(Out {
        who: Some("Mia".into()),
        words: Words::Exact(text.into()),
        buttons: Vec::new(),
        answers: None,
        silent: false,
    })
}

/// Every text in the files of the store.
fn all_bytes(dir: &tempfile::TempDir) -> Vec<u8> {
    let files = std::fs::read_dir(dir.path()).unwrap();
    files
        .flat_map(|file| std::fs::read(file.unwrap().path()).unwrap())
        .collect()
}

fn holds(dir: &tempfile::TempDir, text: &str) -> bool {
    all_bytes(dir)
        .windows(text.len())
        .any(|part| part == text.as_bytes())
}

#[test]
fn the_same_message_twice_is_one_also_after_a_restart() {
    let (store, dir) = store();
    let two = [
        came(7, "did the roaster answer?"),
        came(8, "and the price?"),
    ];
    assert_eq!(keep(&store, &two).new, 2);
    assert_eq!(keep(&store, &two).new, 0);
    drop(store);
    let store = MessengerStore::open(dir.path()).unwrap();
    assert_eq!(keep(&store, &two).new, 0);
    assert_eq!(store.link().unwrap().unwrap().after, Some(Mark(8)));
    assert_eq!(store.new_ones().unwrap().len(), 2);

    // Also when it was over long ago.
    assert!(store.finish(Mark(7)).unwrap());
    assert_eq!(keep(&store, &two).new, 0);
}

/// After a quiet week the numbers begin anew, maybe lower.
#[test]
fn a_lower_number_is_not_an_older_message() {
    let (store, _dir) = store();
    keep(&store, &[came(900, "before the holidays")]);
    assert_eq!(keep(&store, &[came(12, "after them")]).new, 1);
    assert_eq!(store.link().unwrap().unwrap().after, Some(Mark(12)));
    let all = store.new_ones().unwrap();
    assert_eq!(texts(&all), ["before the holidays", "after them"]);
}

/// Within six days the messenger is asked for what comes after the last one.
/// Later it may have begun with any number, and then it is asked for all.
#[test]
fn after_six_quiet_days_all_is_asked_for_until_something_comes() {
    const LAST: i64 = 6 * DAY_MS - 1;
    let (store, _dir) = store();
    let after = |now: i64| store.link().unwrap().unwrap().looks_after(now);
    assert_eq!(after(NOW), None, "nothing came yet");
    keep(&store, &[came(900, "before the holidays")]);
    assert_eq!(after(NOW), Some(Mark(900)));
    assert_eq!(after(NOW + LAST), Some(Mark(900)));
    assert_eq!(after(NOW + LAST + 1), None);
    // The clock was set back: nobody knows how long it was quiet.
    assert_eq!(after(NOW - 1), None);

    // The same again and a lower one, as the messenger gives them then.
    let later = NOW + 9 * DAY_MS;
    let look = [came(900, "before the holidays"), came(12, "after them")];
    let kept = store.keep(&look, Some(Mark(12)), later).unwrap();
    assert_eq!(kept.new, 1);
    assert_eq!(after(later), Some(Mark(12)));
    assert_eq!(after(later + LAST + 1), None);
}

#[test]
fn a_stranger_leaves_no_trace_but_what_they_sent_counts_as_seen() {
    let (store, dir) = store();
    let mut theirs = came(5, "hello, who is this?");
    theirs.from.id = PersonId(STRANGER.to_string());
    theirs.talk = Address(STRANGER.to_string());
    // Dina's number in a group is not her talk.
    let mut in_group = came(6, "hello from a group");
    in_group.talk = Address("-100".to_string());
    assert_eq!(keep(&store, &[theirs, in_group]), Kept::default());
    assert_eq!(store.link().unwrap().unwrap().after, Some(Mark(6)));
    assert!(!holds(&dir, "who is this"));
    assert!(!holds(&dir, "hello from a group"));
}

#[test]
fn a_turn_has_its_messages_once() {
    let (store, dir) = store();
    keep(
        &store,
        &[came(1, "order twenty kilos"), came(2, "for Friday")],
    );
    for mark in [1, 2] {
        assert!(store.assign(Mark(mark), "mia").unwrap());
        assert!(!store.assign(Mark(mark), "leo").unwrap());
    }
    assert_eq!(store.awaited().unwrap(), ["mia"]);
    let marks = [Mark(1), Mark(2)];
    assert!(store.begin(&marks, "phone-1").unwrap());
    assert!(!store.begin(&marks, "phone-2").unwrap());

    // Off, and on again, before anybody knows whether the turn started.
    drop(store);
    let store = MessengerStore::open(dir.path()).unwrap();
    let begun = store.begun().unwrap();
    assert_eq!(begun.len(), 1);
    assert_eq!((&*begun[0].turn_id, &*begun[0].to), ("phone-1", "mia"));
    assert_eq!(
        texts(&begun[0].messages),
        ["order twenty kilos", "for Friday"]
    );

    store.taken("phone-1").unwrap();
    assert!(store.begun().unwrap()[0].messages.is_empty());
    assert!(store.turn_over("phone-1", &[], NOW).unwrap());
    assert!(!store.turn_over("phone-1", &[], NOW).unwrap());
    assert!(store.begun().unwrap().is_empty());
}

/// A turn begins with all of its messages, or not at all.
#[test]
fn a_turn_takes_no_half_of_its_messages() {
    let (store, _dir) = store();
    keep(&store, &[came(1, "one"), came(2, "two")]);
    store.assign(Mark(1), "mia").unwrap();
    assert!(!store.begin(&[Mark(1), Mark(2)], "phone-1").unwrap());
    assert_eq!(store.waiting_for("mia").unwrap().len(), 1);
}

#[test]
fn a_changed_message_is_read_as_changed_until_a_turn_has_it() {
    let (store, _dir) = store();
    let changed = |mark: i64, text: &str| Came {
        what: What::Changed(written("m1", text)),
        ..came(mark, "")
    };
    // Both in one look, and the same look twice.
    let look = [came(1, "ten kilos"), changed(2, "twenty kilos")];
    for new in [1, 0] {
        assert_eq!(keep(&store, &look).new, new);
        assert_eq!(texts(&store.new_ones().unwrap()), ["twenty kilos"]);
    }
    store.assign(Mark(1), "mia").unwrap();
    store.begin(&[Mark(1)], "phone-1").unwrap();
    let late = changed(3, "thirty kilos");
    assert_eq!(keep(&store, std::slice::from_ref(&late)).new, 1);
    assert_eq!(store.new_ones().unwrap()[0].what, late.what);
    assert_eq!(texts(&store.begun().unwrap()[0].messages), ["twenty kilos"]);
}

#[test]
fn two_hundred_messages_wait_and_not_one_more() {
    let (store, _dir) = store();
    let many: Vec<_> = (1..=201).map(|mark| came(mark, "hello")).collect();
    let kept = keep(&store, &many);
    assert_eq!((kept.new, kept.too_many), (200, 1));
    // A press is no message: it would be a yes that nobody hears.
    let mut press = came(300, "");
    press.what = What::Command(Command::Stop, MessageRef("m300".to_string()));
    assert_eq!(keep(&store, &[press]).new, 1);
}

#[test]
fn a_message_that_waited_a_day_is_given_up_and_the_person_is_told_once() {
    let (store, _dir) = store();
    keep(&store, &[came(1, "still there?")]);
    assert!(store.given_up(NOW + DAY_MS).unwrap().is_empty());
    let given_up = store.given_up(NOW + DAY_MS + 1).unwrap();
    assert_eq!(texts(&given_up), ["still there?"]);
    let say = Say {
        id: "late:1".to_string(),
        parcel: out("write it again"),
        about: About::default(),
    };
    assert!(store.finish_with(&[Mark(1)], Some(&say), NOW).unwrap());
    assert!(!store.finish_with(&[Mark(1)], Some(&say), NOW).unwrap());
    assert!(store.given_up(NOW + DAY_MS + 1).unwrap().is_empty());
    assert_eq!(store.next_out(NOW).unwrap().unwrap().parcel, say.parcel);
}

#[test]
fn after_a_disconnect_a_turn_that_ends_says_nothing_more() {
    let (store, _dir) = store();
    keep(&store, &[came(1, "hello")]);
    store.assign(Mark(1), "mia").unwrap();
    store.begin(&[Mark(1)], "phone-1").unwrap();
    assert!(store.is_to_start("phone-1").unwrap());
    store.disconnect().unwrap();
    assert!(!store.is_to_start("phone-1").unwrap());
    let say = Say {
        id: "end:phone-1".to_string(),
        parcel: out("that did not work"),
        about: About::default(),
    };
    assert!(!store.turn_over("phone-1", &[say], NOW).unwrap());
    assert!(!store.was_posted("end:phone-1").unwrap());
}

#[test]
fn a_turn_that_could_not_start_gives_its_messages_back_in_their_place() {
    let (store, _dir) = store();
    keep(&store, &[came(1, "one"), came(2, "two")]);
    store.assign(Mark(1), "mia").unwrap();
    store.begin(&[Mark(1)], "phone-1").unwrap();
    store.assign(Mark(2), "mia").unwrap();
    store.wait_again("phone-1").unwrap();
    assert_eq!(texts(&store.waiting_for("mia").unwrap()), ["one", "two"]);
    // One that has them keeps them.
    store.begin(&[Mark(1)], "phone-1").unwrap();
    store.taken("phone-1").unwrap();
    store.wait_again("phone-1").unwrap();
    assert_eq!(texts(&store.waiting_for("mia").unwrap()), ["two"]);
}

#[test]
fn an_older_message_does_not_change_whom_the_person_wrote_to_last() {
    let (store, _dir) = store();
    store.wrote_to("leo", NOW).unwrap();
    store.wrote_to("mia", NOW - 1).unwrap();
    let last = store.link().unwrap().unwrap().last_to;
    assert_eq!(last, Some(("leo".to_string(), NOW)));
}

#[test]
fn what_goes_out_goes_once_and_in_order() {
    let (store, dir) = store();
    let about = About {
        to: Some("mia".to_string()),
        request_id: Some("perm-1".to_string()),
        ..About::default()
    };
    assert!(store
        .post("ask:perm-1", &out("send it?"), &about, NOW)
        .unwrap());
    assert!(!store
        .post("ask:perm-1", &out("send it?"), &about, NOW)
        .unwrap());
    store
        .post("turn:2", &out("done"), &About::default(), NOW)
        .unwrap();

    store.try_later("ask:perm-1", NOW + 5000).unwrap();
    drop(store);
    let store = MessengerStore::open(dir.path()).unwrap();
    let first = store.next_out(NOW).unwrap().unwrap();
    assert_eq!((&*first.id, first.tries), ("ask:perm-1", 1));
    assert_eq!(first.not_before, NOW + 5000);
    assert_eq!(first.parcel, out("send it?"));

    let message = MessageRef("77".to_string());
    store.sent("ask:perm-1", Some(&message), NOW).unwrap();
    assert!(!store
        .post("ask:perm-1", &out("send it?"), &about, NOW)
        .unwrap());
    assert_eq!(store.about(&message).unwrap(), Some(about));
    assert_eq!(store.shown_for("perm-1").unwrap(), [message]);
    assert_eq!(store.next_out(NOW).unwrap().unwrap().id, "turn:2");
    store.not_sent("turn:2").unwrap();
    assert_eq!(store.next_out(NOW).unwrap(), None);
}

#[test]
fn one_that_waits_on_purpose_holds_up_nobody() {
    let (store, _dir) = store();
    let say = |id: &str| Say {
        id: id.to_string(),
        parcel: out(id),
        about: About::default(),
    };
    let half_a_minute = NOW + 30_000;
    assert!(store
        .post_later(&say("news:1"), half_a_minute, NOW)
        .unwrap());
    assert!(!store.post_later(&say("news:1"), NOW, NOW).unwrap());
    store
        .post("answer:1", &out("yes"), &About::default(), NOW)
        .unwrap();
    let next = |now: i64| store.next_out(now).unwrap().map(|next| next.id);
    assert_eq!(next(NOW).as_deref(), Some("answer:1"));
    store.try_later("answer:1", NOW + 5000).unwrap();
    assert_eq!(next(half_a_minute).as_deref(), Some("news:1"));
    store.sent("answer:1", None, NOW).unwrap();
    assert_eq!(next(NOW), None);
    assert_eq!(store.next_at(NOW).unwrap(), Some(half_a_minute));

    // What belongs to one goes right behind it, in order.
    store
        .post("answer:2", &out("no"), &About::default(), NOW)
        .unwrap();
    store
        .post_first(&[say("file:1"), say("file:2")], NOW)
        .unwrap();
    store.sent("news:1", None, NOW).unwrap();
    for id in ["file:1", "file:2", "answer:2"] {
        assert_eq!(next(NOW).as_deref(), Some(id));
        store.sent(id, None, NOW).unwrap();
    }
    // The clock was set back a day since.
    assert!(store.post_later(&say("news:2"), NOW, NOW).unwrap());
    assert_eq!(next(NOW - 24 * 60 * 60 * 1000).as_deref(), Some("news:2"));
}

#[test]
fn of_the_buttons_of_a_message_one_press_counts() {
    let (store, _dir) = store();
    let choice = |option: &str| PressFor::Request {
        request_id: "perm-1".to_string(),
        option_id: option.to_string(),
    };
    let codes = store.offer(&[choice("yes"), choice("no")], NOW).unwrap();
    let other = store.offer(&[choice("other")], NOW).unwrap();
    assert!(codes.iter().all(|code| code.len() == 16));
    assert_eq!(store.press("made-up").unwrap(), Pressed::Unknown);
    assert_eq!(store.press(&codes[0]).unwrap(), Pressed::Now(choice("yes")));
    assert_eq!(store.press(&codes[0]).unwrap(), Pressed::Before);
    assert_eq!(store.press(&codes[1]).unwrap(), Pressed::Before);

    // The answer could not be given, so the person may press again.
    store.press_again(&codes[0]).unwrap();
    assert_eq!(store.press(&codes[1]).unwrap(), Pressed::Now(choice("no")));
    assert_eq!(
        store.press(&other[0]).unwrap(),
        Pressed::Now(choice("other"))
    );
}

#[test]
fn the_first_who_says_hello_is_the_one() {
    let (store, _dir) = store();
    let mut joko = dina();
    joko.id = PersonId(STRANGER.to_string());
    let theirs = Address(STRANGER.to_string());
    assert!(!store.meet(&joko, &theirs, NOW).unwrap());
    let (person, talk) = store.link().unwrap().unwrap().person.unwrap();
    assert_eq!(person.id, PersonId(DINA.to_string()));
    assert_eq!(talk, self::talk());
}

#[test]
fn a_new_key_for_the_same_contact_goes_on_and_another_contact_begins_anew() {
    let (store, _dir) = store();
    keep(&store, &[came(1, "wait for me")]);
    store.set_state(LinkState::KeyRefused).unwrap();
    let link = store.connect(Kind::Telegram, &contact("1"), NOW).unwrap();
    assert_eq!(link.state, LinkState::On);
    assert_eq!(link.after, Some(Mark(1)));
    assert_eq!(store.new_ones().unwrap().len(), 1);

    let link = store.connect(Kind::Telegram, &contact("2"), NOW).unwrap();
    assert_eq!((link.state, link.person), (LinkState::Hello, None));
    assert_eq!(link.after, None);
    assert!(store.new_ones().unwrap().is_empty());
}

#[test]
fn a_disconnect_leaves_nothing_behind() {
    let (store, dir) = store();
    keep(&store, &[came(1, "a word about the roaster")]);
    store
        .post(
            "turn:1",
            &out("the roaster said yes"),
            &About::default(),
            NOW,
        )
        .unwrap();
    store.disconnect().unwrap();
    assert_eq!(store.link().unwrap(), None);
    assert!(store.new_ones().unwrap().is_empty());
    assert_eq!(store.next_out(NOW).unwrap(), None);
    // The last connection that closes writes everything into the one file.
    drop(store);
    for text in ["about the roaster", "roaster said yes", "Dina Kopi"] {
        assert!(!holds(&dir, text), "{text}");
    }
}

#[test]
fn what_is_old_goes_and_what_waits_stays() {
    let (store, _dir) = store();
    keep(&store, &[came(1, "over"), came(2, "new")]);
    store.finish(Mark(1)).unwrap();
    store
        .post("turn:1", &out("sent"), &About::default(), NOW)
        .unwrap();
    let message = MessageRef("77".to_string());
    store.sent("turn:1", Some(&message), NOW).unwrap();
    store
        .post("turn:2", &out("no line all day"), &About::default(), NOW)
        .unwrap();
    let stop = PressFor::Stop {
        turn_id: "turn-1".to_string(),
    };
    let codes = store.offer(&[stop], NOW).unwrap();

    store.tidy(NOW + WAITS_FOR_MS).unwrap();
    assert!(store.next_out(NOW).unwrap().is_some());
    store.tidy(NOW + WAITS_FOR_MS + 1).unwrap();
    assert!(store.next_out(NOW).unwrap().is_none());
    assert!(store.about(&message).unwrap().is_some());

    store.tidy(NOW + KNOWN_FOR_MS + 1).unwrap();
    assert_eq!(store.about(&message).unwrap(), None);
    assert_eq!(store.press(&codes[0]).unwrap(), Pressed::Unknown);
    assert_eq!(store.new_ones().unwrap().len(), 1);
}

#[test]
fn a_store_from_a_newer_version_is_left_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(DB_FILE_NAME);
    let newer = Connection::open(&path).unwrap();
    newer.execute_batch("CREATE TABLE later (x)").unwrap();
    newer
        .pragma_update(None, "user_version", MIGRATIONS.len() + 1)
        .unwrap();
    drop(newer);
    let before = std::fs::read(&path).unwrap();
    assert_eq!(
        MessengerStore::open(dir.path()).err(),
        Some(StoreError::Newer)
    );
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[cfg(unix)]
#[test]
fn only_its_user_reads_the_store_and_no_file_route_does() {
    use std::os::unix::fs::PermissionsExt;
    let (_store, dir) = store();
    let mut files = 0;
    for file in std::fs::read_dir(dir.path()).unwrap() {
        let path = file.unwrap().path();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "{path:?}");
        assert!(host_secrets::exposed(&path), "{path:?}");
        files += 1;
    }
    assert!(files >= 1);
}

/// What stands in an error could be logged by whoever gets it.
#[test]
fn no_text_shows_in_what_can_be_logged() {
    let (store, _dir) = store();
    let mut one = came(1, "the secret recipe");
    if let What::Message(written) = &mut one.what {
        written.quoted = Some("quoted words".into());
    }
    keep(&store, std::slice::from_ref(&one));
    let mut parcel = out("the answer");
    if let Parcel::Message(out) = &mut parcel {
        out.buttons.push(Button {
            words: "Send".to_string(),
            does: Does::Press("the code".into()),
        });
    }
    let shown = format!(
        "{one:?} {parcel:?} {:?} {:?}",
        store.link().unwrap(),
        store.new_ones().unwrap()
    );
    for text in [
        "recipe",
        "quoted words",
        "the answer",
        "the code",
        "Dina",
        "dina",
        "Mia",
        "4001",
    ] {
        assert!(!shown.contains(text), "{text} in {shown}");
    }
}

#[test]
fn of_our_messages_the_newest_five_thousand_are_known() {
    let (store, _dir) = store();
    for id in ["first", "second"] {
        store
            .post(id, &out("hello"), &About::default(), NOW)
            .unwrap();
        let message = MessageRef(id.to_string());
        store.sent(id, Some(&message), NOW).unwrap();
    }
    // One by one through `sent` this takes minutes on a slow disk.
    let many = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 4999)
                INSERT INTO shown (message, at, about) SELECT 'm' || i, ?1, '{}' FROM n";
    store.db.lock().execute(many, [NOW]).unwrap();
    store.tidy(NOW).unwrap();
    let is_known = |id: &str| {
        let message = MessageRef(id.to_string());
        store.about(&message).unwrap().is_some()
    };
    assert!(!is_known("first"));
    assert!(is_known("second"));
    assert!(is_known("m4999"));
}
