use serde_json::{json, Value};

use super::super::parts;
use super::*;

const WORDS: &str = "See you on Friday.";

fn around(tool: &str, arguments: &Value) -> Around {
    let parts = parts::of(Some(tool), arguments).expect("it goes to somebody");
    Around::of(&parts, arguments, Some(WORDS))
}

/// Where a call goes, however it says so.
#[test]
fn a_place_is_the_same_in_other_words_and_another_one_never_is() {
    let mail = "mcp__gmail__send_email";
    let slack = "mcp__slack__send_message";
    for (tool, one, other, is_same) in [
        (
            mail,
            json!({"to": "budi@warung.example"}),
            json!({"to": ["Budi <budi@Warung.example>"]}),
            true,
        ),
        (
            mail,
            json!({"to": "a@x.example, b@x.example"}),
            json!({"to": ["b@x.example", "a@x.example"]}),
            true,
        ),
        (
            mail,
            json!({"to": "a@x.example"}),
            json!({"to": "a@x.example", "bcc": "b@x.example"}),
            false,
        ),
        (
            slack,
            json!({"channel": "C01AB"}),
            json!({"channel": "C01AB"}),
            true,
        ),
        (
            slack,
            json!({"channel": "C01AB"}),
            json!({"channel": "C02CD"}),
            false,
        ),
        (
            slack,
            json!({"channel": "C01AB"}),
            json!({"channel": "C01AB", "thread_ts": "17.5"}),
            false,
        ),
    ] {
        let with_words = |mut arguments: Value| {
            arguments["text"] = json!(WORDS);
            around(tool, &arguments)
        };
        let same = with_words(one.clone()).is_same_place(&with_words(other.clone()), false);
        assert_eq!(same, is_same, "{one} {other}");
    }
}

#[test]
fn a_call_that_does_not_say_where_it_goes_is_the_same_only_when_all_of_it_is() {
    let post = |more: Value| {
        let mut arguments = more;
        arguments["message"] = json!(WORDS);
        around("mcp__facebook__create_post", &arguments)
    };
    let one = post(json!({"image": "a.png"}));
    assert!(one.is_same_place(&post(json!({"image": "b.png"})), false));
    assert!(!one.is_same_rest(&post(json!({"image": "b.png"}))));
    let elsewhere = post(json!({"image": "a.png", "wall": "Kopi"}));
    assert!(!one.is_same_place(&elsewhere, false));
    // The turn says that it is the same message.
    assert!(one.is_same_place(&elsewhere, true));
}
