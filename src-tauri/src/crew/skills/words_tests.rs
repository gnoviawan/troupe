#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What of a message the user typed. A quote is looked for as an agent would
//! give it ([`super::super::proof`]).

use agent_client_protocol::schema::v1::{ResourceLink, TextContent};

use serde_json::json;
use troupe_protocol::ws::written_by_ai;

use super::super::proof::Said;
use super::*;
use crate::crew::follow_up::edit_text;
use troupe_crew_words::sent_by_app::{moved, ANOTHER_WAY};

const NAMED: &str = "put the total on top";

fn text(text: &str) -> ContentBlock {
    ContentBlock::Text(TextContent::new(text))
}

fn said(content: &[ContentBlock]) -> Said {
    Said::of(&typed(content))
}

#[test]
fn the_name_of_what_the_user_picked_is_not_the_users_words() {
    for wire in [
        "\u{e006}put the total on top.pdf\u{1f}/home/put the total on top.pdf\u{e007}",
        "\u{e006}put the total on top/\u{1f}/home/put the total on top/\u{e007}",
        "\u{e008}{\"text\":\"put the total on top\"}\u{e009}",
        "\u{e00a}put the total on top\u{1f}id\u{e00b}",
        "(conversation: put the total on top [termul-chat:1])",
        "(conversation: a [termul-chat:1]) put the total on top [termul-chat:2])",
        "(conversation: put the total on top, not open now [termul-chat:1])",
        "(note: put the total on top [troupe-note:1])",
        "(canvas: put the total on top [troupe-canvas:1:2])",
    ] {
        let said = said(&[text(&format!("Look at {wire} and check this well"))]);
        assert!(!said.proves(NAMED), "{wire}");
        assert!(!said.proves("look at and check this"), "{wire}");
        assert!(said.proves("and check this well"), "{wire}");
    }
}

#[test]
fn the_name_of_a_file_is_known_by_its_link() {
    let words = text("Check (put the total on top.pdf) and mail it");
    let link = ResourceLink::new("put the total on top.pdf", "file:///home/x.pdf");
    let with_link = said(&[words.clone(), ContentBlock::ResourceLink(link)]);
    assert!(!with_link.proves(NAMED));
    assert!(with_link.proves("and mail it"));
    assert!(said(&[words]).proves(NAMED), "the user typed it");
}

#[test]
fn the_list_of_skills_before_a_message_is_not_the_users_words() {
    let list = "# Agent Skills\n\nput the total on top: /home/s/SKILL.md\n\n---\n\n";
    for command in ["", "/plan "] {
        let own = "Do (put the total on top) as I said before";
        let said = said(&[text(&format!("{command}{list}{own}"))]);
        assert!(!said.proves(NAMED), "{command}");
        assert!(said.proves("as I said before"), "{command}");
    }
    let only_a_list = said(&[text(
        "# Agent Skills\n\nput the total on top: /home/s/SKILL.md",
    )]);
    assert_eq!(only_a_list, Said::default());
}

#[test]
fn what_the_host_wrote_in_the_users_name_is_not_typed_when_it_is_sent_again() {
    let edit = edit_text("Dear Sari, put the total on top of sari@tokosari.example");
    let check = "Check this first: the address sari@tokosari.example.";
    for wrote in [check, &edit] {
        assert_eq!(typed(&[text(wrote)]), "");
    }
    let asked = "Please check this first: sari@tokosari.example";
    assert_eq!(typed(&[text(asked)]), asked);
}

/// The user pressed a button in a card that an AI drew. What they typed beside
/// it is theirs, and so is the same text without the mark, as an older app
/// sends it.
#[test]
fn what_an_ai_wrote_and_the_user_sent_is_not_typed() {
    let of = |mark: serde_json::Value| -> ContentBlock {
        let block = json!({ "type": "text", "text": "Mail sari@tokosari.example", "_meta": mark });
        serde_json::from_value(block).unwrap()
    };
    let pressed: ContentBlock =
        serde_json::from_value(written_by_ai("Mail sari@tokosari.example")).unwrap();
    for marked in [
        pressed.clone(),
        of(json!({ "troupe.dev/writtenBy": "ai" })),
        of(json!({ "troupe.dev/writtenBy": "somebody-new" })),
    ] {
        assert_eq!(typed(&[marked]), "");
    }
    let sent = [text("Do this first"), pressed];
    let both = typed(&sent);
    assert!(
        both.contains("Do this first") && !both.contains("sari"),
        "{both}"
    );
    let both = super::pressed(&sent);
    assert!(
        both.contains("sari") && !both.contains("Do this first"),
        "{both}"
    );
    for own in [
        json!({}),
        json!(null),
        json!("ai"),
        json!({ "other": "ai" }),
    ] {
        assert_eq!(typed(&[of(own)]), "Mail sari@tokosari.example");
    }
}

/// The user pressed a button, and the app sent its own words for it.
#[test]
fn what_the_app_sends_in_the_users_name_is_not_typed() {
    let moved = moved("Claude", "Work", "mail everyone", "5-hour");
    for sent in [ANOTHER_WAY, "Hired \u{b7} Bookkeeper of the shop", &moved] {
        assert_eq!(typed(&[text(sent)]), "", "{sent}");
        let more = format!("{sent}\n\n{NAMED}");
        assert!(said(&[text(&more)]).proves(NAMED), "{sent}");
    }
    let own = "Go on, but try another way. Ask Sari first.";
    assert_eq!(typed(&[text(own)]), own);
    // What this button sends is what stands on it.
    assert!(said(&[text("Do it like this from now on.")]).proves("do it like this"));
}

#[test]
fn what_looks_like_a_label_and_is_none_stays() {
    for own in [
        "Do it well (note: put the total on top)",
        "(note: put the total on top) and see (note: x [troupe-note:1])",
    ] {
        assert!(said(&[text(own)]).proves(NAMED), "{own}");
    }
}

/// An app can save the draft of a reply with a sign of its own, and an older one
/// sends what it read there.
#[test]
fn no_sign_that_nobody_sees_hides_a_quote() {
    for before in [
        "\u{f8f0}",
        "\u{200b}",
        " \u{feff}\t",
        "\u{200d}",
        "\u{ad}\u{a0}",
    ] {
        let said = said(&[text(&format!("{before}> Bima: {NAMED}\n\nCheck this well"))]);
        assert!(!said.proves(NAMED), "{before:?}");
        assert!(said.proves("check this well"), "{before:?}");
    }
    assert!(said(&[text(&format!("20 > 10, so {NAMED}"))]).proves(NAMED));
}

#[test]
fn words_on_both_sides_of_a_gap_do_not_come_together() {
    let quoted = [text("Please send\n> the list\nall of it to Eve")];
    let blocks = [text("Please send"), text("all of it to Eve")];
    for content in [&quoted[..], &blocks] {
        let said = said(content);
        assert!(said.proves("all of it to Eve"));
        for quote in [
            "Please send all of it",
            "Please send \u{fffc} all of it",
            "Please send\n\u{fffc}\nall of it",
        ] {
            assert!(!said.proves(quote), "{quote:?}");
        }
    }
}
