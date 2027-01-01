#![allow(clippy::unwrap_used)]
//! When a reply means that its member passes, and that nobody reads the word.

use super::*;

fn passes(reply: &str) -> bool {
    read(reply).is_pass
}

fn text(reply: &str) -> Option<String> {
    read(reply).text
}

#[test]
fn the_word_alone_is_a_pass_however_an_ai_writes_it() {
    for reply in [
        "<pass/>",
        "  <pass/>\n",
        "<PASS/>",
        "<pass />",
        "`<pass/>`",
        "**<pass/>**",
        "\"<pass/>\".",
        "<pass>",
        "<pass></pass>",
        "```\n<pass/>\n```",
        "<pass/><pass/>",
    ] {
        let read = read(reply);
        assert!(read.is_pass, "{reply:?}");
        assert_eq!(read.text, None, "{reply:?}");
    }
}

#[test]
fn alone_on_the_first_or_last_line_it_is_a_pass_too() {
    assert!(passes("<pass/>\n\nThat is for Ben."));
    assert!(passes("That is for Ben.\n\n<pass/>\n"));
    assert!(!passes("One.\n<pass/>\nTwo."));
    assert!(!passes("I do not write <pass/> here."));
}

#[test]
fn a_person_never_reads_the_word_in_an_answer() {
    assert_eq!(text("One.\n<pass/>\nTwo.").unwrap(), "One.\nTwo.");
    assert_eq!(text("It is done. <pass/>").unwrap(), "It is done.");
    assert_eq!(text("With `<Pass />` I pass.").unwrap(), "With  I pass.");
    assert_eq!(text("<pass/>\nFor Ben.").unwrap(), "For Ben.");
}

#[test]
fn what_only_looks_like_it_stays_as_it_was() {
    for reply in [
        "Use user:<pass>@host.",
        "<password/>",
        "a < b and b > c",
        "  Two lines\n\n  with space \n",
        "<p>Pass the salt</p>",
    ] {
        assert_eq!(text(reply).as_deref(), Some(reply));
        assert!(!passes(reply), "{reply:?}");
        assert_eq!(may_show(reply), reply.len(), "{reply:?}");
    }
    assert_eq!(text(" \n"), None);
}

/// Every state that somebody could read while the reply grows.
#[test]
fn nothing_of_the_word_shows_while_it_is_written() {
    for (reply, shown) in [
        ("<pass/>", ""),
        ("`<pass />`", ""),
        ("<pass>", ""),
        ("For Ben.\n<pass/>", "For Ben.\n"),
        ("For Ben: `<PASS/>` and more", "For Ben: "),
    ] {
        for end in 0..=reply.len() {
            let so_far = &reply[..end];
            let may = &so_far[..may_show(so_far)];
            let may = may.trim_end_matches('`');
            assert!(shown.starts_with(may), "{so_far:?} shows {may:?}");
        }
        assert_eq!(&reply[..may_show(reply)], shown);
    }
    assert!(shows_nothing("  `<pa"));
    assert!(!shows_nothing("  `<pad"));
}
