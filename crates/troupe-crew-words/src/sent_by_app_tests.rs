use super::*;

#[test]
fn a_message_of_the_app_is_known_whole_and_what_a_person_adds_is_theirs() {
    let moved = moved("Claude", "Work", "Home", "5-hour");
    for sent in [ANOTHER_WAY, "Hired · Bookkeeper", &moved] {
        assert!(is_sent_by_app(sent) && is_sent_by_app(&format!(" {sent}\n")), "{sent}");
        for own in [format!("{sent}\nCall the shop first"), format!("Please: {sent}")] {
            assert!(!is_sent_by_app(&own), "{own}");
        }
    }
    for own in ["", "Go on", "Try another way", "You moved this chat from Work to Home", "Do it like this from now on."] {
        assert!(!is_sent_by_app(own), "{own}");
    }
}
