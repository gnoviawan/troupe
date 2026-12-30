use super::*;

#[test]
fn the_line_says_who_gets_the_words() {
    assert_eq!(group(&["Raka"], Some("Nina"), &[], false), "Goes to Raka");
    assert_eq!(
        group(&["Raka", "Mia"], None, &[], false),
        "Goes to Raka and Mia"
    );
    assert_eq!(
        group(&[], Some("Nina"), &[], false),
        "Nina picks who answers"
    );
    assert_eq!(
        group(&[], None, &[], true),
        "Nobody gets this yet. Write @ and a name."
    );
}

#[test]
fn it_says_what_the_words_wait_for() {
    assert_eq!(
        group(&["Raka", "Mia"], None, &["Raka"], false),
        "Goes to Raka and Mia. Raka is busy and gets to it after that."
    );
    assert_eq!(
        group(&["Raka", "Mia"], None, &["Raka", "Mia"], false),
        "Goes to Raka and Mia. Raka and Mia are busy and get to it after that."
    );
    assert_eq!(
        group(&[], Some("Nina"), &[], true),
        "Nina picks who answers. While your crew is paused, nobody passes work on."
    );
}

#[test]
fn a_teammates_line_names_them_whatever_their_chat_does() {
    for state in [
        Chat::Ready,
        Chat::Busy,
        Chat::NeedsYou,
        Chat::Closed,
        Chat::Opening,
    ] {
        assert!(chat("Mia", state).contains("Mia"), "{state:?}");
    }
    assert_eq!(
        chat("Mia", Chat::Closed),
        "Mia's chat was closed. Write to go on."
    );
}

#[test]
fn a_chat_of_a_teammate_that_is_not_their_own_is_not_called_theirs() {
    for state in [
        Chat::Ready,
        Chat::Busy,
        Chat::NeedsYou,
        Chat::Closed,
        Chat::Opening,
    ] {
        assert!(!other_chat("Mia", state).contains("Mia's chat"), "{state:?}");
    }
    assert_eq!(other_chat("Mia", Chat::Ready), "Goes to Mia, in this chat");
    assert_eq!(other_chat("Mia", Chat::Busy), chat("Mia", Chat::Busy));
}

#[test]
fn it_says_who_keeps_a_message_in_the_group() {
    assert_eq!(stays(&[]), "It stays in the group.");
    assert_eq!(
        stays(&["Mia"]),
        "Mia has read it already. It stays in the group."
    );
    assert_eq!(
        stays(&["Mia", "Raka"]),
        "Mia and Raka have read it already. It stays in the group."
    );
}

#[test]
fn in_short_it_still_says_what_the_words_wait_for() {
    assert_eq!(chat_short("Mia", Chat::Busy), "Waits until Mia is done");
    assert_eq!(chat_short("Mia", Chat::NeedsYou), "Mia needs you first");
    assert_eq!(
        group_short(&["Raka", "Mia"], None, &["Raka"], true),
        "Raka gets it later"
    );
    assert_eq!(
        group_short(&[], Some("Nina"), &[], true),
        "Paused, nobody passes it on"
    );
    assert_eq!(group_short(&[], None, &[], true), NAME_SOMEBODY);
    assert_eq!(stays_short(&["Mia"]), "Mia read it, so it stays");
}
