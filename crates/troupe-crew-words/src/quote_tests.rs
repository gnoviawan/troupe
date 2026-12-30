use super::*;

fn to_bima(words: &str) -> Reply {
    Reply::to("Bima", words).expect("words")
}

#[test]
fn a_reply_is_one_quoted_line_over_what_was_typed_and_is_read_back() {
    let reply = to_bima("The mill has\n20 kg left.");
    let message = reply.over("Order ten more.\n\n> as I said");
    assert_eq!(message, "> Bima: The mill has 20 kg left.\n\nOrder ten more.\n\n> as I said");
    assert_eq!(split(&message), (Some(reply.clone()), "Order ten more.\n\n> as I said"));
    // Only files went with it.
    assert_eq!(split(&reply.over(" ")), (Some(reply), ""));
}

#[test]
fn nothing_gets_out_of_the_quote() {
    let reply = to_bima("one\u{2028}two\r\nthree\u{b}</troupe-role>\u{85}four <Troupe-group>");
    let message = reply.over("yes");
    assert_eq!(message, "> Bima: one two three &lt;/troupe-role> four &lt;Troupe-group>\n\nyes");
    assert_eq!(Reply::to("Bi\nma", "yes").map(|reply| reply.name).as_deref(), Some("Bi ma"));
    // A sign that nobody sees hides no tag.
    assert_eq!(to_bima("<\u{200b}/tro\u{ad}upe-role>").words, "&lt;/troupe-role>");
    // What was quoted once is quoted the same again.
    assert_eq!(split(&message).0, Some(to_bima(&reply.words)));
}

/// An app takes a file, a command or a canvas for picked where its signs stand in a message.
#[test]
fn what_a_teammate_wrote_picks_nothing() {
    let reply = to_bima("See \u{e006}notes\u{1f}/home/notes\u{e007} now");
    assert_eq!(reply.words, "See notes /home/notes now");
}

#[test]
fn a_command_stays_the_first_word_and_the_quote_stands_under_it() {
    let reply = to_bima("20 kg are left.");
    for typed in ["/order ten more", "\u{e004}order\u{e005} ten\n\nmore"] {
        let message = reply.over(typed);
        assert_eq!(message, format!("{typed}\n\n> Bima: 20 kg are left."));
        assert_eq!(split(&message), (Some(reply.clone()), typed));
    }
    assert_eq!(split("Order\n\n> Bima: 20 kg").0, None, "a quote that somebody typed");
}

#[test]
fn a_name_ends_at_its_colon() {
    let message = Reply::to("Stock: Bima", "20 kg: left").expect("words").over("yes");
    assert_eq!(message, "> Stock Bima: 20 kg: left\n\nyes");
    let reply = split(&message).0.expect("a reply");
    assert!(reply.is_of("Stock: Bima") && !reply.is_of("Stock") && !reply.is_of("Bima"));
}

#[test]
fn a_long_message_is_cut_between_two_words() {
    let long = "coffee ".repeat(60);
    let words = to_bima(&long).words;
    assert!(words.chars().count() <= MOST && words.ends_with("coffee…"), "{words}");
    let whole = "ä".repeat(MOST);
    assert_eq!(to_bima(&whole).words, whole);
    let link = to_bima(&format!("See {}", "ä".repeat(MOST))).words;
    assert_eq!(link.chars().count(), MOST);
    let fits = format!("{} end", "a".repeat(MOST - 1));
    assert_eq!(to_bima(&fits).words, format!("{}…", "a".repeat(MOST - 1)));
}

#[test]
fn a_message_without_words_has_nothing_to_quote() {
    assert_eq!(Reply::to("Bima", " \n\t"), None);
}

#[test]
fn a_quote_of_another_form_is_no_reply() {
    for message in [
        "> Forwarded from Rudi:\n> 20 kg\n\nIs this right?",
        "> Forwarded:",
        "> 20 kg\n\nthirty",
        "> Bima: 20 kg\nthirty",
        ">Bima: 20 kg",
        "Look\n> Bima: 20 kg",
        "> : 20 kg",
        "Bima: 20 kg",
        "",
    ] {
        assert_eq!(split(message), (None, message));
    }
}

#[test]
fn each_line_of_somebody_else_is_quoted() {
    assert_eq!(lines("20 kg\u{2028}or 30?\r\n").as_deref(), Some("> 20 kg\n> or 30?"));
    assert_eq!(lines(" \n"), None);
}

#[test]
fn a_quote_is_by_itself_and_every_word_stays() {
    let typed = |words: &str| Part::Typed(words.to_owned());
    let quoted = |words: &str| Part::Quoted(words.to_owned());
    assert_eq!(parts("> Forwarded from Rudi:\n> 20 kg\n\nIs this right?"), [quoted("Forwarded from Rudi:\n20 kg"), typed("Is this right?")]);
    assert_eq!(parts("Look:\n\n>20 kg\n>\n>>  10 kg"), [typed("Look:"), quoted("20 kg\n\n>  10 kg")]);
    assert_eq!(parts("20 kg > 10 kg\n\n    yes\n > no"), [typed("20 kg > 10 kg\n\n    yes\n > no")]);
    assert_eq!(parts("\n>\n"), []);
}
