//! Which sign puts which emoji on a message, and that nobody reads the sign.

use crate::pass::{Reply, SoFar, may_show, read, shows_nothing, so_far};

fn reply(is_pass: bool, reaction: Option<&str>, text: Option<&str>) -> Reply {
    Reply {
        is_pass,
        reaction: reaction.map(str::to_string),
        text: text.map(str::to_string),
    }
}

#[test]
fn alone_it_is_a_pass_with_a_reaction_however_an_ai_writes_it() {
    for sign in [
        "<react 👍/>",
        "  <react 👍 />\n",
        "<REACT 👍/>",
        "< react 👍/>",
        "<react👍/>",
        "<react 👍>",
        "`<react 👍/>`",
        "**<react 👍/>**",
        "(<react 👍/>)",
        "\"<react 👍/>\".",
        "\\<react 👍/>",
        "&lt;react 👍/&gt;",
        "&lt;react 👍/>",
        "<react>👍</react>",
        "<react>\n👍\n</react>",
        "&lt;react&gt;👍&lt;/react&gt;",
        "<react 👍></react>",
        "<react emoji=\"👍\"/>",
        "<react emoji=&quot;👍&quot;/>",
        "<react: 👍/>",
        "<react \"👍\"/>",
        "```\n<react 👍/>\n```",
        "```xml\n<react 👍/>\n```\n",
        "- <react 👍/>",
        "<react 👍/>\n<pass/>",
        "<pass/>\n<react 👍/>",
        "```\n<react 👍/>\n<pass/>\n```",
        "<react 👍/><react 🎉/>",
        "<react ok/><react 👍/>",
    ] {
        assert_eq!(read(sign), reply(true, Some("👍"), None), "{sign:?}");
    }
}

#[test]
fn before_words_it_is_a_reaction_with_an_answer() {
    for (said, text) in [
        ("<react 🎉/> Great news!", "Great news!"),
        (
            "<react 🎉/>\n\nGreat news!\n\nWhat next?",
            "Great news!\n\nWhat next?",
        ),
        ("**<react 🎉/>** Great news!", "Great news!"),
        ("```\n<react 🎉/>\n```\nGreat news!", "Great news!"),
        ("<react>🎉</react>Great news!", "Great news!"),
        ("<react 🎉/>\n```sh\nls\n```", "```sh\nls\n```"),
        // At the end, too.
        ("Great news!\n<react 🎉/>", "Great news!"),
        ("Great news! <react 🎉/>", "Great news!"),
    ] {
        assert_eq!(read(said), reply(false, Some("🎉"), Some(text)), "{said:?}");
    }
}

#[test]
fn between_words_it_is_left_out_and_counts_for_nothing() {
    for (said, text) in [
        ("One.\n<react 🎉/>\nTwo.", "One.\nTwo."),
        ("One.\n\n<react 🎉/>\n\nTwo.", "One.\n\nTwo."),
        ("I do not write `<react 🎉/>` here.", "I do not write here."),
    ] {
        assert_eq!(read(said), reply(false, None, Some(text)), "{said:?}");
    }
}

#[test]
fn only_one_emoji_counts_and_what_else_a_sign_has_is_not_shown_either() {
    for sign in [
        "<react/>",
        "<react></react>",
        "<react ok/>",
        "<react 👍👍/>",
        "<react 👍 thanks/>",
        "<react 🇮🇩/>",
        "<react 🏳️‍🌈/>",
        "<react :thumbsup:/>",
        "<react https://example.com/a.png/>",
        "<react>thanks a lot</react>",
        "</react>",
        "<react",
        "<react 👍",
    ] {
        assert_eq!(read(sign), reply(true, None, None), "{sign:?}");
        let said = format!("{sign}\nDone.");
        let text = read(&said).text;
        assert_eq!(text.as_deref(), Some("Done."), "{sign:?}");
    }
    assert_eq!(read("<react 👍🏽/>").reaction.as_deref(), Some("👍🏽"));
    assert_eq!(read("<react ❤/>").reaction.as_deref(), Some("❤️"));
    assert_eq!(read("<react 🧑‍🔧/>").reaction.as_deref(), Some("🧑‍🔧"));
}

#[test]
fn a_sign_that_never_ends_takes_no_words_with_it() {
    assert_eq!(
        read("<react 👍 Great news!").text.as_deref(),
        Some("Great news!")
    );
    assert_eq!(
        read("<react>👍 Great news!").text.as_deref(),
        Some("👍 Great news!")
    );
    let long = format!("<react 👍 {}", "Great news! ".repeat(40));
    assert_eq!(so_far(&long).text, "Great news! ".repeat(40));
}

#[test]
fn what_only_looks_like_it_stays() {
    for text in [
        "<React.Fragment>\n  <App />\n</React.Fragment>",
        "<reaction/>",
        "<react-native/>",
        "a < r and r > c",
        "I react 👍 to that.",
    ] {
        assert_eq!(read(text), reply(false, None, Some(text)), "{text:?}");
        assert_eq!(so_far(text).text, text);
        assert_eq!(may_show(text), text.len());
    }
}

/// Every state that somebody could read while the reply grows, wherever the stream cuts it.
#[test]
fn nothing_of_the_sign_shows_while_it_is_written_and_the_words_only_grow() {
    for (said, text) in [
        ("<react 👍/> Great news!", "Great news!"),
        ("  <react 👍/>\n\nGreat news!", "Great news!"),
        ("`<react 👍/>` Great news!", "Great news!"),
        ("**<react 👍/>** Great **news**!", "Great **news**!"),
        ("&lt;react 👍/&gt; Salt &amp; pepper", "Salt &amp; pepper"),
        ("<react>👍</react> Great news!", "Great news!"),
        ("```xml\n<react 👍/>\n```\nGreat news!", "Great news!"),
        ("```\n<react 👍/>\n<pass/>\n```", ""),
        ("<react ok/> Great news!", "Great news!"),
        ("For Ben.\n<react 👍/>\n<pass/>", "For Ben.\n"),
        ("One (<react 👍/>) two", "One two"),
        ("One.\n\n<react 👍/>\n\nTwo.", "One.\n\nTwo."),
        ("<react 👍/><react 🎉/>Great news!", "Great news!"),
        ("<react 👍/>", ""),
    ] {
        let mut before = String::new();
        for (end, _) in said.char_indices().skip(1).chain([(said.len(), ' ')]) {
            // A mark at the end may still turn out to stand around a sign.
            let now = so_far(&said[..end]).text;
            let now = now.trim_end_matches(['`', '*', '(']).to_string();
            assert!(
                now.starts_with(&before),
                "{said:?}: {before:?}, then {now:?}"
            );
            assert!(text.starts_with(&now), "{:?} shows {now:?}", &said[..end]);
            before = now;
        }
        assert_eq!(so_far(said).text, text, "{said:?}");
    }
}

#[test]
fn the_reaction_is_known_as_soon_as_its_sign_is_whole() {
    let reaction = |text: &str| so_far(text).reaction;
    assert_eq!(reaction("<react 👍/"), None);
    assert_eq!(reaction("<react 👍/>").as_deref(), Some("👍"));
    assert_eq!(reaction("```\n<react 👍/>").as_deref(), Some("👍"));
    assert_eq!(reaction("**<react 👍/>").as_deref(), Some("👍"));
    // More may come after it.
    assert_eq!(reaction("Great news! <react 👍/>"), None);
    let is_known = SoFar {
        reaction: Some("👍".to_string()),
        text: "Yes ".to_string(),
    };
    assert_eq!(so_far("<react 👍/> Yes <pas"), is_known);
}

/// A client that reads only how much of the reply it may show stops before the sign.
#[test]
fn a_reply_is_shown_no_further_than_a_sign() {
    assert_eq!(may_show("<react 👍/> Great news!"), 0);
    assert_eq!(may_show("One. `<rea"), "One. ".len());
    assert!(shows_nothing("<react 👍/>"));
    assert!(!shows_nothing("<react 👍/> Great"));
}
