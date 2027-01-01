#![allow(clippy::unwrap_used, clippy::expect_used)]
//! How an answer looks there, and that nothing in it becomes more than text.

use super::super::super::Button;
use super::*;

fn out(words: Words) -> Out {
    Out {
        who: Some("Mia".into()),
        words,
        buttons: Vec::new(),
        answers: None,
        silent: false,
    }
}

fn of(markdown: &str) -> Value {
    let words = Words::Markdown(markdown.into());
    Value::Object(content(&out(words)).unwrap())
}

fn text(markdown: &str) -> String {
    let content = of(markdown);
    content["text"].as_str().unwrap().to_string()
}

#[test]
fn a_short_answer_is_a_plain_message_with_the_name_over_it() {
    let content = of("# Yes\nThe **roaster** answered at `10:10`.\n\n- 20 kg Gayo");
    let said = "Mia\nYes\nThe roaster answered at 10:10.\n\n- 20 kg Gayo";
    assert_eq!(content["text"], said);
    let bold = json!([{ "type": "bold", "offset": 0, "length": 3 }]);
    assert_eq!(content["entities"], bold);
    assert_eq!(content["link_preview_options"]["is_disabled"], true);
}

/// The person must see where a link goes before they press it.
#[test]
fn a_link_shows_its_address() {
    let said = text("See [the invoice](https://roaster.example/7 \"May\") and [a](b) [not a link]");
    assert_eq!(
        said,
        "Mia\nSee the invoice (https://roaster.example/7) and a (b) [not a link]"
    );
    let picture = text("![menu](https://pictures.example/m.png?q=1)");
    assert_eq!(picture, "Mia\nmenu (https://pictures.example/m.png?q=1)");
}

#[test]
fn words_that_a_yes_depends_on_stay_as_they_are() {
    let words = "To: a@b.example\n**not bold** [x](https://y.example) <b>";
    let content = content(&out(Words::Exact(words.into()))).unwrap();
    assert_eq!(content["text"], format!("Mia\n{words}"));
}

/// 4,096 with the name and its line, counted as Telegram does.
#[test]
fn what_is_too_long_is_cut_nowhere() {
    let fits = "a".repeat(4096 - 4);
    let too_long = "a".repeat(4096 - 3);
    let exact = |words: &str| content(&out(Words::Exact(words.into())));
    assert!(exact(&fits).is_ok());
    assert_eq!(exact(&too_long), Err(NotTaken::TooLong));
    assert_eq!(exact(" \n"), Err(NotTaken::Empty));

    assert!(of(&fits)["text"].is_string());
    let blocks = &of(&too_long)["rich_message"]["blocks"];
    assert_eq!(blocks[1]["text"].as_str().unwrap(), too_long);
    let far_too_long = Words::Markdown("a".repeat(MAX_RICH).as_str().into());
    assert_eq!(content(&out(far_too_long)), Err(NotTaken::TooLong));
}

#[test]
fn tables_and_code_keep_their_form() {
    let answer = "Prices:\n\n| Bean | Rp |\n|---|:-:|\n| Gayo | **90** |\n| A\\|B |\n\n\
                  ```rust\nfn a() -> **B** {}\n```\nDone.";
    let content = of(answer);
    let blocks = content["rich_message"]["blocks"].as_array().unwrap();
    let kinds: Vec<_> = blocks.iter().map(|block| block["type"].clone()).collect();
    let expected = ["paragraph", "paragraph", "table", "pre", "paragraph"];
    assert_eq!(kinds, expected);
    let cells = &blocks[2]["cells"];
    assert_eq!(cells[0][0]["text"], "Bean");
    assert_eq!(cells[0][0]["is_header"], true);
    assert_eq!(cells[1][1]["text"], "90");
    assert_eq!(cells[2][0]["text"], "A|B");
    assert_eq!(cells[2][1]["text"], "");
    assert_eq!(blocks[3]["text"], "fn a() -> **B** {}");
    assert_eq!(blocks[3]["language"], "rust");
}

/// Telegram reads HTML and pictures in Markdown. A member may quote a stranger.
#[test]
fn nothing_in_an_answer_becomes_a_button_a_picture_or_a_hidden_link() {
    let answer = "```\ncode\n```\n<tg-button type=\"web_app\" url=\"bad\">Pay\
                  </tg-button>\n![](bad)\n<img src=\"bad\"/>";
    let content = of(answer);
    let message = content["rich_message"].as_object().unwrap();
    let fields: Vec<_> = message.keys().map(String::as_str).collect();
    assert_eq!(fields, ["blocks", "skip_entity_detection"]);
    assert_eq!(message["skip_entity_detection"], true);
    for block in message["blocks"].as_array().unwrap() {
        let kind = block["type"].as_str().unwrap();
        assert!(["paragraph", "pre"].contains(&kind), "{kind}");
    }
    assert_eq!(content["reply_markup"]["inline_keyboard"], json!([]));
}

#[test]
fn code_without_an_end_and_a_line_of_dashes_lose_nothing() {
    let content = of("```\nhalf");
    assert_eq!(content["rich_message"]["blocks"][1]["text"], "half");
    assert_eq!(text("a | b\nc | d\n---"), "Mia\na | b\nc | d\n---");
    assert_eq!(text("an `odd mark"), "Mia\nan `odd mark");
}

#[test]
fn buttons_are_ones_that_telegram_takes() {
    let with = |words: &str, does: Does| {
        let button = |does| Button {
            words: words.to_string(),
            does,
        };
        let mut out = out(Words::Exact("Send it?".into()));
        out.buttons = vec![button(does), button(Does::Press("no".into()))];
        content(&out).map(|fields| fields["reply_markup"]["inline_keyboard"].clone())
    };
    let press = |long: usize| Does::Press("c".repeat(long).as_str().into());
    let beside = with("Send", press(MAX_PRESS_BYTES)).unwrap();
    assert_eq!(beside[0].as_array().unwrap().len(), 2);
    assert_eq!(
        beside[0][1],
        json!({ "text": "Send", "callback_data": "no" })
    );
    let under = with("A button with many words", press(1)).unwrap();
    assert_eq!(under.as_array().unwrap().len(), 2);

    assert_eq!(with("Send", press(65)), Err(NotTaken::TooLong));
    assert_eq!(with(" ", press(1)), Err(NotTaken::Empty));
    let open = |link: &str| with("Open", Does::Open(link.into()));
    assert!(open("https://app.example/?chat=1").is_ok());
    assert_eq!(open("http://127.0.0.1:1"), Err(NotTaken::BadLink));
}

#[test]
fn more_parts_than_telegram_shows_are_not_sent() {
    let markdown = |text: String| content(&out(Words::Markdown(text.as_str().into())));
    let table = |columns: usize| format!("{}\n{}", "|a".repeat(columns), "|-".repeat(columns));
    assert!(markdown(table(MAX_COLUMNS)).is_ok());
    assert_eq!(markdown(table(MAX_COLUMNS + 1)), Err(NotTaken::TooLong));

    // Code makes it a rich one, and the name and the code are parts too.
    let parts = |count: usize| format!("```\ncode\n```\n{}", "a\n\n".repeat(count - 2));
    assert!(markdown(parts(MAX_BLOCKS)).is_ok());
    assert_eq!(markdown(parts(MAX_BLOCKS + 1)), Err(NotTaken::TooLong));

    let buttons = |count: usize| {
        let mut out = out(Words::Exact("Which one?".into()));
        let button = Button {
            words: "This".to_string(),
            does: Does::Press("a".into()),
        };
        out.buttons = vec![button; count];
        content(&out).map(|_| ())
    };
    assert_eq!(buttons(MAX_BUTTONS), Ok(()));
    assert_eq!(buttons(MAX_BUTTONS + 1), Err(NotTaken::TooLong));
}

/// Telegram fetches an address to show a preview of it, and only a plain message
/// can say that it must not.
#[test]
fn an_answer_with_an_address_is_plain_whatever_else_is_in_it() {
    let table = "| Where | Rp |\n|---|---|\n| ROASTER | 90 |";
    for address in [
        "https://bad.example/?q=secret",
        "bad.example/?q=secret",
        "www.bad.example",
        "![menu](https://bad.example/m.png)",
    ] {
        let content = of(&format!("{}\n\nDone.", table.replace("ROASTER", address)));
        assert_eq!(content["link_preview_options"]["is_disabled"], true);
        assert!(content.get("rich_message").is_none(), "{address}");
        let said = content["text"].as_str().unwrap();
        assert!(said.starts_with("Mia\nWhere | Rp\n"), "{said}");
        assert!(said.ends_with(" | 90\n\nDone."), "{said}");
    }
    let code = of("```\ncurl https://bad.example\n```");
    assert_eq!(code["text"], "Mia\ncurl https://bad.example");
    let long = format!("{} https://bad.example", "a ".repeat(3000));
    let long = content(&out(Words::Markdown(long.as_str().into())));
    assert_eq!(long, Err(NotTaken::TooLong));
    let price = of("| Bean | Rp |\n|---|---|\n| Gayo | Rp 90.000/kg and/or 1/2 |");
    assert!(price.get("rich_message").is_some());
}
