use super::*;

#[test]
fn a_message_of_the_app_is_known_whole_and_what_a_person_adds_is_theirs() {
    let moved = moved("Claude", "Work", "Home", "5-hour");
    for sent in [ANOTHER_WAY, TIDY_UP, "Hired · Bookkeeper", &moved] {
        assert!(is_sent_by_app(sent) && is_sent_by_app(&format!(" {sent}\n")), "{sent}");
        for own in [format!("{sent}\nCall the shop first"), format!("Please: {sent}")] {
            assert!(!is_sent_by_app(&own), "{own}");
        }
    }
    for own in ["", "Go on", "Try another way", "Tidy up", "You moved this chat from Work to Home", TEACH] {
        assert!(!is_sent_by_app(own), "{own}");
    }
}

#[test]
fn the_press_that_teaches_is_known_whole_and_by_the_name() {
    for sent in [TEACH.to_owned(), format!(" {TEACH}\n"), teach_in_group("Bima Sakti")] {
        assert!(is_teach(&sent, "Bima Sakti"), "{sent}");
    }
    for own in [format!("{TEACH} Then go on."), teach_in_group("Sari"), String::new()] {
        assert!(!is_teach(&own, "Bima Sakti"), "{own}");
    }
}
