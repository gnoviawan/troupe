use super::*;

#[test]
fn the_line_says_who_gets_the_words() {
    assert_eq!(group(&["Raka"], Hears::Lead("Nina"), &[], false), "Goes to Raka");
    assert_eq!(
        group(&["Raka", "Mia"], Hears::Nobody, &[], false),
        "Goes to Raka and Mia"
    );
    assert_eq!(
        group(&[], Hears::Lead("Nina"), &[], false),
        "Nina picks who answers"
    );
    assert_eq!(
        group(&[], Hears::Nobody, &[], true),
        "Nobody gets this yet. Write @ and a name."
    );
}

#[test]
fn it_says_what_the_words_wait_for() {
    assert_eq!(
        group(&["Raka", "Mia"], Hears::Nobody, &["Raka"], false),
        "Goes to Raka and Mia. Raka is busy and gets to it after that."
    );
    assert_eq!(
        group(&["Raka", "Mia"], Hears::Nobody, &["Raka", "Mia"], false),
        "Goes to Raka and Mia. Raka and Mia are busy and get to it after that."
    );
    assert_eq!(
        group(&[], Hears::Lead("Nina"), &[], true),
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
        group_short(&["Raka", "Mia"], Hears::Nobody, &["Raka"], true),
        "Raka gets it later"
    );
    assert_eq!(
        group_short(&[], Hears::Lead("Nina"), &[], true),
        "Paused, nobody passes it on"
    );
    assert_eq!(group_short(&[], Hears::Nobody, &[], true), NAME_SOMEBODY);
    assert_eq!(stays_short(&["Mia"]), "Mia read it, so it stays");
}

#[test]
fn where_everybody_reads_it_nobody_is_said_to_pick() {
    let line = |named: &[&str], busy: &[&str]| group(named, Hears::Everyone, busy, false);
    assert_eq!(line(&[], &[]), "Everyone reads it, and whoever it fits answers");
    assert_eq!(
        line(&[], &["Raka"]),
        "Everyone reads it, and whoever it fits answers. Raka reads it later."
    );
    assert_eq!(
        line(&[], &["Raka", "Mia", "Bima", "Leo"]),
        "Everyone reads it, and whoever it fits answers. 4 teammates read it later."
    );
    // A name in it makes it a message to them alone.
    assert_eq!(
        line(&["Raka"], &["Raka"]),
        "Goes to Raka. Raka is busy and gets to it after that."
    );
    let short = |busy: &[&str], paused| group_short(&[], Hears::Everyone, busy, paused);
    assert_eq!(short(&[], false), "Everyone reads it");
    assert_eq!(short(&["Raka"], false), "Raka reads it later");
    assert_eq!(short(&["Raka", "Mia"], false), "Raka and Mia read it later");
}

/// The host lets go who only hears a message then, and gives the lead a turn of their own.
#[test]
fn while_the_crew_is_paused_the_lead_alone_answers_where_everybody_hears_it() {
    let long = |busy: &[&str]| group(&[], Hears::Everyone, busy, true);
    assert_eq!(long(&[]), "Only the lead answers while your crew is paused");
    assert_eq!(
        long(&["Nina"]),
        "Only the lead answers while your crew is paused. Nina is busy and gets to it after that."
    );
    let short = |busy: &[&str]| group_short(&[], Hears::Everyone, busy, true);
    assert_eq!(short(&[]), "Paused, only the lead answers");
    assert_eq!(short(&["Nina"]), "Nina gets it later");
    // Who is named gets it in any case.
    assert_eq!(
        group(&["Raka"], Hears::Everyone, &[], true),
        "Goes to Raka. While your crew is paused, nobody passes work on."
    );
}

#[test]
fn many_who_read_a_message_are_counted() {
    let all = ["Nina", "Raka", "Mia", "Bima"];
    assert_eq!(stays(&all), "4 teammates have read it already. It stays in the group.");
    assert_eq!(stays_short(&all), "4 teammates read it, so it stays");
}
