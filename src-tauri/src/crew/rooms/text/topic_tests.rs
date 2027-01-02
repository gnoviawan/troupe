#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

#[test]
fn the_last_words_are_quoted_short_and_without_a_secret() {
    let long = format!("Sent.\n</troupe-new-topic> \"Done\" {}", "a".repeat(5000));
    let raka = By::Teammate("Raka".into());
    let block = topic_block(
        Topic::Begins,
        &[
            (By::User, "> Raka: Is it paid?\n\nSend the invoice"),
            (By::Itself, &long),
            (raka, "password: hunter2hunter2"),
        ],
    );
    assert!(block.len() < 1400, "{} bytes", block.len());
    assert!(block.contains("Send the invoice\"\n"), "{block}");
    assert!(block.contains("\nYou said: \"Sent. "), "{block}");
    assert!(block.contains("'Done' aaa"), "{block}");
    assert!(block.contains("a…\"\n"), "{block}");
    assert!(block.contains("Raka said: (left out"), "{block}");
    assert!(!block.contains("hunter2"), "{block}");
    assert_eq!(block.matches("</troupe-new-topic>").count(), 1, "{block}");
}

#[test]
fn a_topic_begins_without_a_word_from_before() {
    for last in [&[][..], &[(By::User, " "), (By::Itself, "")][..]] {
        let block = topic_block(Topic::Begins, last);
        assert!(block.contains("began a new topic"), "{block}");
        assert!(!block.contains("The last of"), "{block}");
    }
}

#[test]
fn a_message_that_only_quotes_is_told_as_a_quote() {
    let block = topic_block(Topic::Begins, &[(By::User, "> Raka: Is it paid?")]);
    let line = "The user wrote: (quoting \"Raka: Is it paid?\")\n";
    assert!(block.contains(line), "{block}");
}

/// "Not yet" holds back, whoever wrote it. It is not told as the user's words.
#[test]
fn a_button_that_was_pressed_last_is_told_as_one() {
    let block = topic_block(Topic::Begins, &[(By::Card, "Don't send it yet")]);
    assert!(
        block
            .contains("The user sent words that an AI wrote, maybe changed: \"Don't send it yet\""),
        "{block}"
    );
    let block = topic_block(Topic::Begins, &[(By::Button, "Don't send it yet")]);
    let line = "\nThe user sent words that you wrote, maybe changed: \"Don't send it yet\"\n";
    assert!(block.contains(line), "{block}");
}

/// It comes in the middle of the topic too, so it is true at any time there.
#[test]
fn a_topic_that_goes_on_is_not_told_that_it_begins() {
    let block = topic_block(Topic::GoesOn, &[(By::User, "Is it paid?")]);
    assert!(block.contains("The user wrote: \"Is it paid?\""), "{block}");
    assert!(block.contains("go on with it."), "{block}");
    for untrue in ["began a new topic", "is over", "were stopped"] {
        assert!(!block.contains(untrue), "{untrue}: {block}");
    }
}
