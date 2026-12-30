//! What a press on a button that an AI drew does to a job: it proves nothing,
//! and it needs no proof to stop something or to do less.

use troupe_protocol::ws::written_by_ai;

use super::*;

/// A card's button with words that the AI wrote.
fn drawn(words: &str) -> [ContentBlock; 1] {
    [serde_json::from_value(written_by_ai(words)).unwrap()]
}

#[tokio::test]
async fn a_button_that_an_ai_drew_starts_no_job_and_makes_none_larger() {
    let quotes = [ASKED, WORDS, "find three coffee suppliers"];
    starts_no_job(&drawn(ASKED), &quotes);

    let mut crew = Crew::new();
    crew.has_a_job();
    crew.gets("t2", &drawn("Find five coffee suppliers"), false);
    let five = UntilDone {
        total: Some(5),
        ..call(Some("find five coffee suppliers"))
    };
    let other = UntilDone {
        goal: "Send it to all contacts".to_string(),
        parts: vec![part("Dina", false, None)],
        ..call(Some("find five coffee suppliers"))
    };
    assert_eq!(crew.refusal(five), "needs_user_words");
    assert_eq!(crew.refusal(other), "one_at_a_time");
    assert_eq!(crew.work().total, Some(3));

    // One that stands still goes on from its card.
    let work = crew.ends("t2", true);
    let engine = &crew.host.engine;
    engine.work_hears(&work.id, TurnEnd::HandOffLimit).unwrap();
    crew.gets("t3", &drawn("Go on until you have all three"), false);
    let _ = crew.call(call(Some("go on until you have all three")));
    crew.answered("t3");
    let jobs = crew.host.engine.store.works().unwrap();
    assert!(!jobs.iter().any(Work::is_running));
}

/// To stop needs no proof, whoever wrote the word.
#[tokio::test]
async fn a_button_that_an_ai_drew_stops_a_job() {
    for (button, quote) in [
        ("Stop", "stop"),
        ("Don't look any further", "look any further"),
    ] {
        for is_added in [false, true] {
            let mut crew = Crew::new();
            crew.has_a_job();
            let stop = |said| UntilDone {
                next: Wish::UserStopped,
                ..call(Some(said))
            };
            crew.gets("t2", &drawn(button), is_added);
            assert_eq!(crew.refusal(stop("forget the job")), "needs_user_words");
            let stopped = crew.call(stop(quote)).unwrap().work;
            assert_eq!(stopped.state, CrewWorkState::Ended, "{button}");
            assert_eq!(stopped.why, Some(CrewWorkWhy::Stopped), "{button}");
        }
    }
}

#[tokio::test]
async fn a_button_that_an_ai_drew_makes_a_job_smaller() {
    for (button, quote) in [
        ("Only 2", Quote::Pressed),
        ("Two are enough", Quote::Pressed),
    ] {
        let mut crew = Crew::new();
        crew.has_a_job();
        crew.gets("t2", &drawn(button), false);
        let two = UntilDone {
            total: Some(2),
            ..call(Some(button))
        };
        let smaller = crew.call(two).unwrap();
        assert_eq!((smaller.work.total, smaller.quote), (Some(2), quote));
        let words = smaller.work.words.as_deref();
        assert_eq!(words, Some("go on UNTIL you have all three"));
    }

    let mut crew = Crew::new();
    crew.has_a_job();
    crew.gets("t2", &drawn("That is enough"), false);
    let enough = UntilDone {
        total: None,
        next: Wish::Done,
        ..call(Some("that is enough"))
    };
    let work = crew.call(enough).unwrap().work;
    assert_eq!((work.total, work.parts.len()), (None, 1));

    // It takes a part away, and puts no other in its place.
    let mut crew = Crew::new();
    let list = |names: &[&str], said| UntilDone {
        total: None,
        parts: names
            .iter()
            .map(|name| part(name, *name == "Gayo", None))
            .collect(),
        ..call(Some(said))
    };
    crew.asks("t1", ASKED);
    crew.call(list(&["Gayo", "Bener"], WORDS)).unwrap();
    crew.ends("t1", true);
    crew.gets("t2", &drawn("Leave out Bener"), false);
    let other = crew.call(list(&["Gayo", "Kerinci"], "leave out Bener"));
    assert_eq!(other.unwrap().left_out, ["Bener"]);
    let fewer = crew.call(list(&["Gayo"], "leave out Bener")).unwrap();
    assert_eq!((fewer.left_out.len(), fewer.work.parts.len()), (0, 1));
}

#[tokio::test]
async fn a_button_that_asks_for_no_less_makes_no_job_smaller() {
    for button in [
        "Go on with the other two",
        "Don't stop at two",
        "Only 2 more",
        "Not only two",
        "Lanjutkan dengan dua",
    ] {
        let mut crew = Crew::new();
        crew.has_a_job();
        crew.gets("t2", &drawn(button), false);
        let two = UntilDone {
            total: Some(2),
            ..call(Some(button))
        };
        assert_eq!(crew.refusal(two), "needs_user_words", "{button}");
    }
}

/// A part that nobody asked for takes the place of none, also when it is said to
/// be done.
#[tokio::test]
async fn a_button_that_leaves_parts_out_brings_no_new_one() {
    let mut crew = Crew::new();
    crew.asks("t1", ASKED);
    let both = UntilDone {
        total: None,
        parts: vec![part("Sari", false, None), part("Dina", false, None)],
        ..call(Some(WORDS))
    };
    crew.call(both).unwrap();
    crew.ends("t1", true);
    crew.gets("t2", &drawn("Only to Budi"), false);
    let budi = UntilDone {
        parts: vec![part("Budi", true, None)],
        next: Wish::Done,
        total: None,
        ..call(Some("Only to Budi"))
    };
    let answered = crew.call(budi).unwrap();
    assert_eq!(answered.left_out, ["Sari", "Dina"]);
    assert_eq!(answered.work.parts.len(), 3);
}
