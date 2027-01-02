#![allow(clippy::unwrap_used)]
//! What may be shown of an answer that is not finished, and what the watchers
//! are told when it does not count any more.

use super::*;

const CHAT: &str = "ana-launch";
const TURN: &str = "a-turn";
const GROUP: &str = "launch";

fn say(live: &Live, text: &str) {
    live.add(CHAT, TURN, text, |_| Some(GROUP.to_string()));
}

/// The words somebody reads who begins to watch now.
fn shown(live: &Live) -> String {
    live.check();
    let all = live.all(GROUP);
    all[0]["text"].as_str().unwrap_or_default().to_string()
}

/// What `text` shows after each of its letters came as a chunk of its own.
fn letter_by_letter(text: &str) -> Vec<String> {
    let live = Live::default();
    let after = |letter: char| {
        say(&live, &letter.to_string());
        shown(&live)
    };
    text.chars().map(after).collect()
}

#[test]
fn the_last_word_waits_until_it_is_whole() {
    let cases = [
        ("", ""),
        ("Two", ""),
        ("Two bags", "Two "),
        ("Two bags\n", "Two bags\n"),
        // No space between words.
        ("在庫は十四キロ", "在庫は十四キロ"),
        ("在庫は14kg", "在庫は"),
        // A password may hold such a letter.
        ("See https://ana:庫", "See "),
    ];
    for (text, whole) in cases {
        assert_eq!(&text[..whole_words(text)], whole, "{text}");
    }
}

#[test]
fn the_word_to_pass_is_held_back_with_all_that_can_still_become_it() {
    for (text, most) in [
        ("<pass/> ", ""),
        (
            "That is for Ben. `<PASS />` So I pass. ",
            "That is for Ben. ",
        ),
        ("a < b, and <p>x</p> ", "a < b, and <p>x</p> "),
    ] {
        let seen = letter_by_letter(text);
        assert!(seen.iter().all(|shown| most.starts_with(shown.as_str())));
        assert_eq!(seen.last().unwrap(), most);
    }
}

/// It stays when a tool call takes the words away.
#[test]
fn the_sign_of_a_reaction_is_held_back_and_its_emoji_told_once() {
    for (text, most) in [
        ("<react 👍/> ", ""),
        ("`<React 👍 />` Two bags. ", "Two bags. "),
    ] {
        let seen = letter_by_letter(text);
        assert!(seen.iter().all(|shown| most.starts_with(shown.as_str())));
        assert_eq!(seen.last().unwrap(), most);

        let live = Live::default();
        say(&live, text);
        let told = [(TURN.to_string(), "👍".to_string())];
        assert_eq!(live.check().reacted, told, "{text}");
        live.clear(CHAT);
        say(&live, "<react 🎉/> Three ");
        assert!(live.check().reacted.is_empty());
        assert_eq!(live.reaction(TURN).as_deref(), Some("👍"));
    }
    let live = Live::default();
    say(&live, "<react 👍/>");
    live.clear(CHAT);
    assert_eq!(live.reaction(TURN).as_deref(), Some("👍"));
}

/// More may follow, and a sign between words is no reaction. The whole reply
/// tells.
#[test]
fn a_sign_behind_the_words_is_held_back_and_not_told_yet() {
    let seen = letter_by_letter("Two bags.\n\n<react 👍/> ");
    assert!(seen.iter().all(|shown| !shown.contains('<')));
    assert_eq!(seen.last().unwrap().trim_end(), "Two bags.");
    let live = Live::default();
    say(&live, "Two bags.\n\n<react 👍/> ");
    assert!(live.check().reacted.is_empty());
}

/// Only what somebody could read is told, and that once for a turn.
#[test]
fn a_turn_has_spoken_once_its_first_words_may_be_read() {
    let live = Live::default();
    say(&live, "Two");
    assert!(live.check().spoke.is_empty());
    say(&live, " bags ");
    assert_eq!(live.check().spoke, [TURN]);
    live.clear(CHAT);
    say(&live, "Three ");
    assert!(live.check().spoke.is_empty());
}

/// Wherever the chunks of a secret are cut and however often the words are
/// sent, no part of it shows: here they are checked after each letter.
#[test]
fn no_part_of_a_secret_shows_while_it_is_written() {
    let far = format!("{}The key is ", "Nothing here. ".repeat(1000));
    let cases = [
        ("The key is ", "sk-live-a1B2c3D4e5F6g7H8", ", keep it. "),
        ("The password: ", "hunter2", " and nothing else. "),
        ("パスワード password：", "hunter2", "です。 "),
        ("Go to ", "https://ana:pässwörd庫@shop.id", " now. "),
        ("", "-----BEGIN", " PRIVATE KEY----- MIIB "),
        ("Password\n", "kopisusu", " \n"),
        ("API key\n", "f00dBabe1234cafe99", "\n"),
        ("Kata sandi WiFi: ", "kopisusu88", " ya. "),
        ("The PIN is ", "4821", " for now. "),
        ("Send it with Bearer ", "a1B2c3D4e5F6g7H8", " in it. "),
        (far.as_str(), "sk-live-a1B2c3D4e5F6g7H8", " is it. "),
    ];
    for (before, secret, after) in cases {
        let texts: Vec<String> = if before.len() > 1000 {
            // The start as one chunk, or this takes long.
            let live = Live::default();
            say(&live, before);
            let rest = format!("{secret}{after}");
            let shows = |letter: char| {
                say(&live, &letter.to_string());
                shown(&live)
            };
            rest.chars().map(shows).collect()
        } else {
            letter_by_letter(&format!("{before}{secret}{after}"))
        };
        for text in &texts {
            assert!(before.starts_with(text.as_str()), "{secret}: {text}");
        }
        assert_eq!(texts.last().unwrap(), before, "{secret}: the rest waits");
    }
}

#[test]
fn what_comes_after_a_tool_call_is_a_new_text_also_behind_a_secret() {
    let live = Live::default();
    say(&live, "The password: hunter2 is old. ");
    assert_eq!(shown(&live), "");
    live.clear(CHAT);
    say(&live, "\n");
    say(&live, "All done. ");
    assert_eq!(shown(&live), "All done. ");
}

/// The saved answer has only the words behind the thinking, too.
#[test]
fn words_stay_while_the_member_thinks_and_go_with_the_next_ones() {
    let live = Live::default();
    say(&live, "Let me see. ");
    live.pause(CHAT);
    assert_eq!(shown(&live), "Let me see. ");
    say(&live, " \n");
    assert_eq!(shown(&live), "Let me see. ");
    say(&live, "Two bags. ");
    assert_eq!(shown(&live), "Two bags. ");
    let news = live.take_news(GROUP);
    assert_eq!(
        news,
        json!([{ "turnId": TURN, "from": 0, "text": "Two bags. " }])
    );
}

#[test]
fn a_delta_has_only_what_is_new_and_none_is_sent_for_nothing() {
    let live = Live::default();
    say(&live, "Zwölf 🫘 und ");
    assert_eq!(live.check().groups.len(), 1);
    live.take_news(GROUP);
    say(&live, "mehr");
    assert!(live.check().groups.is_empty(), "the word may go on");
    say(&live, " Kaffee ");
    assert_eq!(live.check().groups.len(), 1);
    // Counted as a JavaScript or Kotlin string is.
    let news = live.take_news(GROUP);
    assert_eq!(
        news,
        json!([{ "turnId": TURN, "from": 13, "text": "mehr Kaffee " }])
    );
    assert!(live.check().groups.is_empty());
    assert_eq!(live.take_news("another-group"), json!([]));
}

/// Somebody began to watch after the words were checked and before they were
/// sent, so only the first state had them.
#[test]
fn words_that_only_a_first_state_had_are_taken_back_too() {
    let live = Live::default();
    say(&live, "Let me see. ");
    assert_eq!(shown(&live), "Let me see. ");
    live.clear(CHAT);
    assert_eq!(live.check().groups.len(), 1);
    let news = live.take_news(GROUP);
    assert_eq!(news, json!([{ "turnId": TURN, "from": 0, "text": "" }]));
}

/// The host moved the chat to another account and goes on with the same entry.
#[test]
fn the_next_turn_of_a_chat_starts_with_no_words() {
    let live = Live::default();
    say(&live, "Half of ");
    live.check();
    live.take_news(GROUP);
    live.began(CHAT);
    live.check();
    let news = live.take_news(GROUP);
    assert_eq!(news, json!([{ "turnId": TURN, "from": 0, "text": "" }]));
    say(&live, "All of it. ");
    assert_eq!(shown(&live), "All of it. ");
}

#[test]
fn an_entry_that_is_over_gets_no_more_words() {
    let live = Live::default();
    say(&live, "Half of ");
    live.check();
    live.end(TURN);
    say(&live, "it is done. ");
    assert!(live.check().groups.is_empty());
    assert_eq!(live.all(GROUP), json!([]));

    // It ended before its first words came.
    let live = Live::default();
    live.add(CHAT, TURN, "Too late. ", |_| None);
    say(&live, "Much too late. ");
    assert!(live.check().groups.is_empty());

    live.began(CHAT);
    live.add(CHAT, "next-turn", "Hello. ", |_| Some(GROUP.to_string()));
    assert_eq!(shown(&live), "Hello. ");
}

#[test]
fn a_very_long_answer_stops_where_the_saved_one_does() {
    let live = Live::default();
    let line = "é ".repeat(1000);
    for _ in 0..40 {
        say(&live, &line);
    }
    let text = shown(&live);
    assert!(text.len() <= MAX_REPLY_BYTES && text.len() > MAX_REPLY_BYTES - 8);
}
