use serde_json::{Value, json};

use super::*;
use crate::request_words::Missing;

fn post(files: Value) -> ApprovalRequest {
    let request = json!({
        "requestId": "p", "memberId": "raka", "kind": "other", "title": "Post the weekend promo on Instagram",
        "toolName": "mcp__instagram__publish_post", "mcpServer": "instagram", "draft": "Weekend beans",
        "options": [{"optionId": "once", "kind": "allow_once"}, {"optionId": "no", "kind": "reject_once"}],
        "preview": "[{\"fieldBytes\":7,\"value\":\"[text: 13 bytes]\"},{\"fieldBytes\":10,\"value\":\"[text: 30 bytes]\"},{\"hidden\":0}]",
        "state": "pending", "files": files
    });
    serde_json::from_value(request).expect("a request")
}

fn file(kind: &str, state: &str, at: Option<&str>) -> Value {
    json!({"id": "f1", "name": "weekend.png", "kind": kind, "state": state, "at": at})
}

fn yes(r: &ApprovalRequest) -> &'static str {
    r.offer(false).allow.expect("a yes").1
}

#[test]
fn each_state_has_its_words_and_its_yes() {
    let online = Some("https://kopiarunika.id/weekend.png");
    let rows = [
        ("reading", None, None, "Post"),
        ("ready", None, None, "Post"),
        ("nameOnly", None, None, "Post"),
        ("unreadable", Some("/a.png"), Some("This picture could not be read. Look at it before you say yes."), "Post anyway"),
        ("online", online, Some("This picture is on the internet: kopiarunika.id/weekend.png. Look at it before you say yes."), "Post anyway"),
        ("online", None, Some("This picture is on the internet. Look at it before you say yes."), "Post anyway"),
        ("tooBig", Some("Pictures/weekend.png"), Some("This picture is too big to show here. It is at Pictures/weekend.png."), "Post anyway"),
        ("one of a newer host", None, Some("This picture could not be read. Look at it before you say yes."), "Post anyway"),
    ];
    for (state, at, says, button) in rows {
        let r = post(json!([file("picture", state, at)]));
        assert_eq!(r.files[0].trouble().as_deref(), says, "{state}");
        assert_eq!(yes(&r), button, "{state}");
    }
    assert!(post(json!([file("pdf", "unreadable", None)])).files[0].trouble().is_some_and(|says| says.starts_with("This PDF")));
}

#[test]
fn only_an_address_on_the_internet_can_be_opened() {
    let address = |state, at| post(json!([file("picture", state, Some(at))])).files[0].address().map(str::to_owned);
    assert_eq!(address("online", "https://a.example/b.png").as_deref(), Some("https://a.example/b.png"));
    assert_eq!(address("tooBig", "/home/dina/b.png"), None);
}

#[test]
fn a_long_address_keeps_its_site_and_its_name() {
    let at = format!("https://kopiarunika.id/{}/weekend.png", "é".repeat(400));
    let place = post(json!([file("picture", "online", Some(&at))])).files[0].place().expect("a place");
    assert!(place.starts_with("kopiarunika.id/") && place.ends_with("/weekend.png"), "{place}");
    assert_eq!(place.chars().count(), 90);
}

#[test]
fn a_new_file_says_so_only_where_it_is_shown() {
    let new = |state: &str| {
        let mut file = file("picture", state, None);
        file["changed"] = json!(true);
        post(json!([file])).files[0].new_words()
    };
    let says = "The picture was changed after it came here. This is the new one. Look at it and answer again.";
    assert_eq!(new("ready").as_deref(), Some(says));
    assert_eq!(new("unreadable"), None);
    assert_eq!(post(json!([file("picture", "ready", None)])).files[0].new_words(), None);
}

#[test]
fn several_say_how_many_were_seen() {
    let picture = || file("picture", "ready", None);
    let pdf = || file("pdf", "ready", None);
    let name = || file("file", "nameOnly", None);
    assert_eq!(post(json!([picture()])).seen_words(0), None);
    assert_eq!(post(json!([picture(), name()])).seen_words(1), None);
    let seen = |files: Value, seen| post(files).seen_words(seen).expect("words");
    assert_eq!(seen(json!([picture(), picture(), picture(), picture()]), 1), "4 pictures. You have seen 1.");
    assert_eq!(seen(json!([pdf(), pdf()]), 0), "2 PDFs. You have seen 0.");
    assert_eq!(seen(json!([pdf(), picture()]), 2), "2 files. You have seen 2.");
}

/// No frame says it, and without a word the yes that did not count would seem lost.
#[test]
fn a_changed_file_that_the_card_only_names_is_told_over_the_buttons() {
    let new = |state: &str| {
        let mut file = file("file", state, None);
        file["changed"] = json!(true);
        file
    };
    let name = post(json!([new("nameOnly")])).files[0].name.clone();
    let says = format!("{name} was changed after it came here. Look at it and answer again.");
    for state in ["nameOnly", "tooBig"] {
        assert_eq!(post(json!([new(state)])).seen_words(0), Some(says.clone()), "{state}");
    }
    let several = post(json!([new("nameOnly"), new("tooBig")])).seen_words(0).expect("words");
    assert!(several.starts_with("2 files were changed after they came here. "), "{several}");
    assert_eq!(post(json!([new("unreadable")])).seen_words(0), None);
}

#[test]
fn files_past_the_ones_that_came_are_counted_and_ask_for_care() {
    let mut r = post(json!([file("picture", "ready", None)]));
    r.more_files = 2;
    assert_eq!(r.seen_words(1).as_deref(), Some("2 more files are not shown here."));
    assert_eq!(yes(&r), "Post anyway");
}

#[test]
fn a_card_without_the_call_names_the_files_and_does_not_count_them_as_missing() {
    let words = post(json!([file("picture", "ready", None)])).words("Raka", None);
    assert_eq!(words.facts, [("Goes along".to_owned(), "weekend.png".to_owned())]);
    // The other field had the file in it, and maybe more.
    assert_eq!(words.missing, Missing::Maybe);
    assert!(!words.tell_all());

    let without = post(json!([])).words("Raka", None);
    assert!(without.facts.is_empty());
    assert_eq!(without.missing, Missing::More(1), "an older host's card is as it was");
}

#[test]
fn content_that_is_all_out_of_sight_stays_so() {
    let mut r = post(json!([file("picture", "unreadable", None)]));
    r.draft = None;
    assert_eq!(r.words("Raka", None).missing, Missing::All);
    r.files[0].state = FileState::Ready;
    assert_eq!(r.words("Raka", None).missing, Missing::Rest);
}
