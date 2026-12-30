use serde_json::json;
use troupe_crew_words::notices;

use super::{Circles, WENT_IN_CIRCLES};

fn circles(times: Option<u32>) -> Circles {
    Circles::named(Some(WENT_IN_CIRCLES), times).expect("circles")
}

#[test]
fn the_sentence_names_the_number_that_the_host_counted() {
    assert_eq!(circles(Some(5)).stopped("Mia"), "Mia stopped. The same step gave the same answer 5\u{a0}times.");
    for none in [None, Some(0), Some(1)] {
        assert_eq!(circles(none).stopped("Mia"), "Mia stopped. The same step gave the same answer again and again.");
    }
}

/// The host's push and the app's own notice are of one event, so they say one thing.
#[test]
fn a_notice_says_what_the_push_says() {
    assert_eq!(circles(Some(10)).notice("Mia"), notices::in_circles("Mia", 10));
    assert_eq!(circles(Some(10)).notice("Mia").shown, circles(Some(10)).stopped("Mia").replace('\u{a0}', " "));
    let uncounted = circles(None).notice("Mia");
    assert_eq!((uncounted.shown, uncounted.hidden), (circles(None).stopped("Mia"), notices::failed("Mia").hidden));
}

#[test]
fn it_is_read_from_the_code_and_never_from_the_message() {
    let error = json!({"message": "The same step gave the same answer 5 times.", "providerCode": WENT_IN_CIRCLES, "times": 10});
    assert_eq!(Circles::of(&error), Some(circles(Some(10))));
    assert_eq!(Circles::of(&circles(Some(10)).data()), Some(circles(Some(10))), "as the chat keeps it");
    assert_eq!(Circles::of(&circles(None).data()), Some(circles(None)));
    for odd in [json!("five"), json!(-5), json!(2.5), json!(null), json!(9_000_000_000_u64)] {
        assert_eq!(Circles::of(&json!({"providerCode": WENT_IN_CIRCLES, "times": odd})), Some(circles(None)), "{odd}");
    }
    for other in [json!({"message": "The same step gave the same answer 5 times."}), json!({"providerCode": "went_home", "times": 5}), json!(null)] {
        assert_eq!(Circles::of(&other), None, "{other}");
    }
}
