#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The real client against the stand-in: that nothing which came in is lost or
//! stops the rest, that every way a call can fail is told apart, and that the
//! key is nowhere to be read.

use std::sync::Arc;

use super::super::test_server::{dina, talk, Fault, StandIn, DINA, KEY, STRANGER};
use super::super::{
    Button, Does, FileCame, Forwarded, Kind, Press, Unreadable, What, Words, Written,
};
use super::*;
use crate::web::log_capture::{capture_tracing, logged_lines};

const AT_ONCE: Duration = Duration::ZERO;

fn out(words: &str) -> Out {
    Out {
        who: None,
        words: Words::Exact(words.into()),
        buttons: Vec::new(),
        answers: None,
        silent: false,
    }
}

fn message(id: i64) -> MessageRef {
    MessageRef(id.to_string())
}

fn written(message: MessageRef, text: &str) -> Written {
    Written {
        message,
        text: text.into(),
        forwarded: None,
        quoted: None,
        answers: None,
        files: Vec::new(),
        album: None,
        unreadable: None,
    }
}

async fn look(courier: &Arc<dyn Courier>) -> News {
    courier.receive(None, AT_ONCE).await.unwrap()
}

/// What the only thing that came in is.
async fn what_came(telegram: &StandIn) -> What {
    let mut news = look(&telegram.courier()).await;
    assert_eq!(news.came.len(), 1, "{news:?}");
    news.came.remove(0).what
}

async fn written_came(telegram: &StandIn) -> Written {
    match what_came(telegram).await {
        What::Message(written) => written,
        other => panic!("no message: {other:?}"),
    }
}

fn texts(news: &News) -> Vec<&str> {
    news.came
        .iter()
        .map(|one| match &one.what {
            What::Message(written) => &*written.text,
            other => panic!("no message: {other:?}"),
        })
        .collect()
}

#[tokio::test]
async fn news_comes_again_until_it_is_said_to_be_saved() {
    let telegram = StandIn::start().await;
    let courier = telegram.courier();
    telegram.writes("did the roaster answer?");
    let last = telegram.writes("and the price?");

    let news = look(&courier).await;
    assert_eq!(texts(&news), ["did the roaster answer?", "and the price?"]);
    assert_eq!(news.came[0].from, dina());
    assert_eq!(news.came[0].talk, talk());
    assert_eq!(news.came[0].at, 1_800_000_000_000);
    assert_eq!(news.up_to, Some(Mark(last)));
    // Not saved, since this computer went off: the same again.
    assert_eq!(look(&telegram.courier()).await, news);

    let after = courier.receive(news.up_to, AT_ONCE).await.unwrap();
    assert_eq!(after, News::default());
    assert_eq!(telegram.unconfirmed(), 0);

    telegram.fail_next("getUpdates", Fault::Twice);
    let twice = courier.receive(news.up_to, AT_ONCE).await.unwrap();
    assert_eq!(twice, news);
}

#[tokio::test]
async fn a_look_that_broke_off_loses_nothing() {
    let telegram = StandIn::start().await;
    let courier = telegram.courier();
    telegram.writes("hello?");
    telegram.fail_next("getUpdates", Fault::LineBreaksAfter);
    let broken = courier.receive(None, AT_ONCE).await;
    assert_eq!(broken, Err(Failed::NoLine { maybe_done: true }));
    assert_eq!(texts(&look(&courier).await), ["hello?"]);
}

#[tokio::test]
async fn a_look_brings_twenty_at_once_and_the_rest_with_the_next() {
    let telegram = StandIn::start().await;
    let courier = telegram.courier();
    for _ in 0..21 {
        telegram.writes("hello");
    }
    let first = look(&courier).await;
    assert_eq!(first.came.len(), 20);
    let rest = courier.receive(first.up_to, AT_ONCE).await.unwrap();
    assert_eq!(rest.came.len(), 1);
}

#[tokio::test]
async fn a_look_waits_for_something_to_come_and_never_too_long() {
    let telegram = StandIn::start().await;
    let courier = telegram.courier();
    let writes = async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        telegram.writes("hello");
    };
    let hour = Duration::from_secs(3600);
    let (news, ()) = tokio::join!(courier.receive(None, hour), writes);
    assert_eq!(texts(&news.unwrap()), ["hello"]);
    let asked = &telegram.calls_of("getUpdates")[0];
    assert_eq!(asked["timeout"], 50);
    let kinds = json!([
        "message",
        "edited_message",
        "callback_query",
        "my_chat_member"
    ]);
    assert_eq!(asked["allowed_updates"], kinds);
}

/// News that is too big to read would come again for ever.
#[tokio::test]
async fn news_may_be_bigger_than_any_other_answer() {
    let telegram = StandIn::start().await;
    let long = "a".repeat(2 * 1024 * 1024);
    telegram.writes(&long);
    assert_eq!(texts(&look(&telegram.courier()).await), [long]);
}

#[tokio::test]
async fn what_cannot_be_read_does_not_stop_what_comes_after_it() {
    let telegram = StandIn::start().await;
    telegram.comes(json!({ "message": { "message_id": "not a number" } }));
    telegram.comes(json!({ "something_new": { "a": 1 } }));
    telegram.writes_with(DINA, json!({ "pinned_message": {} }));
    telegram.writes("still here?");
    let last = telegram.comes(json!({ "message": 7 }));
    let news = look(&telegram.courier()).await;
    assert_eq!(texts(&news), ["still here?"]);
    assert_eq!(news.up_to, Some(Mark(last)));
}

#[tokio::test]
async fn a_hello_and_the_commands_are_told_from_a_message() {
    let telegram = StandIn::start().await;
    for text in [
        "/start K7XQ",
        "/start",
        "/stop",
        "/crew@kopi_crew_bot now",
        "/sto",
    ] {
        telegram.writes(text);
    }
    let came = look(&telegram.courier()).await.came;
    let what: Vec<_> = came.into_iter().map(|one| one.what).collect();
    let expected = [
        What::Hello(Some("K7XQ".into())),
        What::Hello(None),
        What::Command(Command::Stop, message(4)),
        What::Command(Command::Crew, message(5)),
        What::Message(written(message(6), "/sto")),
    ];
    assert_eq!(what, expected);
}

/// What somebody else wrote must be known as that, also when it looks like a
/// command.
#[tokio::test]
async fn a_forwarded_message_says_who_wrote_it() {
    let user = json!({ "type": "user",
        "sender_user": { "id": 9, "is_bot": false, "first_name": "Rudi", "last_name": "Beans" } });
    let hidden = json!({ "type": "hidden_user", "sender_user_name": "Somebody" });
    let channel = json!({ "type": "channel", "chat": { "id": -5, "title": "Coffee news" } });
    let unknown = json!({ "type": "something_new" });
    let from = [
        (user, Some("Rudi Beans")),
        (hidden, Some("Somebody")),
        (channel, Some("Coffee news")),
        (unknown, None),
    ];
    for (origin, name) in from {
        let telegram = StandIn::start().await;
        let fields = json!({ "text": "/stop", "forward_origin": origin });
        telegram.writes_with(DINA, fields);
        let forwarded = Some(Forwarded {
            from: name.map(Into::into),
        });
        let expected = Written {
            forwarded,
            ..written(message(2), "/stop")
        };
        assert_eq!(written_came(&telegram).await, expected);
    }
}

#[tokio::test]
async fn an_answer_a_quote_and_a_picture_come_with_the_words() {
    let telegram = StandIn::start().await;
    let fields = json!({
        "caption": "this one",
        "reply_to_message": telegram.message(1),
        "quote": { "text": "which bag?", "position": 0 },
        "media_group_id": "77",
        "photo": [
            { "file_id": "small", "width": 90, "height": 90, "file_size": 1000 },
            { "file_id": "big", "width": 1280, "height": 960, "file_size": 200_000 },
            { "file_id": "middle", "width": 320, "height": 240 },
        ],
    });
    telegram.writes_with(DINA, fields);
    let expected = Written {
        quoted: Some("which bag?".into()),
        answers: Some(message(2)),
        album: Some("77".into()),
        files: vec![FileCame {
            file: FileRef("big".to_string()),
            name: None,
            claimed_type: None,
            bytes: Some(200_000),
        }],
        ..written(message(3), "this one")
    };
    assert_eq!(written_came(&telegram).await, expected);
}

/// Nobody would see the signs in Troupe, and an AI reads what they say.
#[tokio::test]
async fn signs_that_nobody_sees_do_not_come_with_the_words() {
    let hidden: String = "pay"
        .chars()
        .filter_map(|c| char::from_u32(0xe0000 + c as u32))
        .collect();
    let telegram = StandIn::start().await;
    let fields = json!({
        "text": format!("Is this right?{hidden}\u{202e} \u{1f469}\u{200d}\u{1f33e}"),
        "quote": { "text": format!("20{hidden}\u{200b} kg"), "position": 0 },
        "forward_origin": { "type": "hidden_user", "sender_user_name": format!("Rudi{hidden}") },
    });
    telegram.writes_with(DINA, fields);
    telegram.writes_with(DINA, json!({ "text": hidden }));
    let expected = Written {
        quoted: Some("20 kg".into()),
        forwarded: Some(Forwarded {
            from: Some("Rudi".into()),
        }),
        ..written(message(2), "Is this right? \u{1f469}\u{200d}\u{1f33e}")
    };
    assert_eq!(written_came(&telegram).await, expected);
}

#[tokio::test]
async fn a_file_comes_with_what_is_said_of_it() {
    let telegram = StandIn::start().await;
    let file = json!({ "file_id": "f1", "file_name": "prices.pdf",
        "mime_type": "application/pdf", "file_size": 5000 });
    telegram.writes_with(DINA, json!({ "document": file }));
    let expected = FileCame {
        file: FileRef("f1".to_string()),
        name: Some("prices.pdf".into()),
        claimed_type: Some("application/pdf".to_string()),
        bytes: Some(5000),
    };
    let written = written_came(&telegram).await;
    assert_eq!((&*written.text, written.files), ("", vec![expected]));
}

#[tokio::test]
async fn what_nobody_here_can_read_is_said_to_be_that() {
    let kinds = [
        ("voice", Unreadable::Voice),
        ("video", Unreadable::Video),
        ("video_note", Unreadable::Video),
        ("sticker", Unreadable::Other),
        ("location", Unreadable::Other),
        ("contact", Unreadable::Other),
        ("poll", Unreadable::Other),
    ];
    for (kind, expected) in kinds {
        let telegram = StandIn::start().await;
        let mut fields = json!({});
        fields[kind] = json!({ "file_id": "x" });
        telegram.writes_with(DINA, fields);
        let written = written_came(&telegram).await;
        assert_eq!(written.unreadable, Some(expected), "{kind}");
        assert!(written.files.is_empty(), "{kind}");
    }
}

#[tokio::test]
async fn a_changed_message_has_the_number_of_the_first() {
    let telegram = StandIn::start().await;
    let mut changed = telegram.message(DINA);
    changed["text"] = json!("twenty kilos");
    changed["edit_date"] = json!(1_800_000_060);
    telegram.comes(json!({ "edited_message": changed }));
    let news = look(&telegram.courier()).await;
    assert_eq!(news.came[0].at, 1_800_000_060_000);
    let expected = What::Changed(written(message(2), "twenty kilos"));
    assert_eq!(news.came[0].what, expected);
}

/// Changing an old message to "/stop" stops nothing.
#[tokio::test]
async fn a_message_changed_into_a_command_is_none() {
    let telegram = StandIn::start().await;
    let mut changed = telegram.message(DINA);
    changed["text"] = json!("/stop");
    telegram.comes(json!({ "edited_message": changed }));
    assert!(look(&telegram.courier()).await.came.is_empty());
}

#[tokio::test]
async fn a_press_comes_with_its_code_and_its_message() {
    let telegram = StandIn::start().await;
    telegram.presses("K7XQ", 12);
    let press = Press {
        press: PressId("press-K7XQ".to_string()),
        code: "K7XQ".into(),
        on: Some(message(12)),
    };
    assert_eq!(what_came(&telegram).await, What::Pressed(press));
}

#[tokio::test]
async fn blocking_and_taking_it_back_are_told() {
    for (status, expected) in [("kicked", What::Blocked), ("member", What::Unblocked)] {
        let telegram = StandIn::start().await;
        let mut change = telegram.message(DINA);
        change["new_chat_member"] = json!({ "status": status, "user": {} });
        telegram.comes(json!({ "my_chat_member": change }));
        assert_eq!(what_came(&telegram).await, expected);
    }
}

#[tokio::test]
async fn of_a_group_nothing_is_told_but_that_it_is_one() {
    let telegram = StandIn::start().await;
    let mut in_group = telegram.message(DINA);
    in_group["chat"] = json!({ "id": -100_500, "type": "supergroup", "title": "Roasters" });
    in_group["text"] = json!("/crew who is there?");
    telegram.comes(json!({ "message": in_group }));
    let news = look(&telegram.courier()).await;
    assert_eq!(news.came[0].what, What::InAGroup);
    assert_eq!(news.came[0].talk, Address("-100500".to_string()));
    assert_eq!(news.came[0].from.id, PersonId(String::new()));
    assert_eq!(&*news.came[0].from.name, "");
}

/// Who may write is for the caller to say. Another program is nobody.
#[tokio::test]
async fn a_stranger_is_told_apart_and_a_program_is_not_told() {
    let telegram = StandIn::start().await;
    telegram.writes_with(STRANGER, json!({ "text": "hello?" }));
    let mut program = telegram.message(777);
    program["from"]["is_bot"] = json!(true);
    program["text"] = json!("buy this");
    telegram.comes(json!({ "message": program }));
    let news = look(&telegram.courier()).await;
    assert_eq!(texts(&news), ["hello?"]);
    assert_eq!(news.came[0].from.id, PersonId(STRANGER.to_string()));
}

#[tokio::test]
async fn a_key_tells_whose_it_is_and_whether_a_service_reads_there() {
    let telegram = StandIn::start().await;
    let courier = telegram.courier();
    let (contact, reader) = courier.check_key().await.unwrap();
    assert_eq!((&*contact.name, reader), ("Kopi crew", None));
    let link = "https://t.me/kopi_crew_bot?start=K7XQ";
    assert_eq!(courier.hello_link(&contact, "K7XQ"), link);

    telegram.has_webhook("https://service.example/hook");
    let (_, reader) = courier.check_key().await.unwrap();
    assert_eq!(reader, Some(Reader::Service));
}

#[tokio::test]
async fn a_wrong_key_is_refused() {
    let telegram = StandIn::start().await;
    let other = Kind::Telegram.find_key(&KEY.replace("xxx", "yyy")).unwrap();
    let courier = telegram.courier_with(other);
    assert_eq!(courier.check_key().await, Err(Failed::KeyRefused));
    let looked = courier.receive(None, AT_ONCE).await;
    assert_eq!(looked, Err(Failed::KeyRefused));
}

/// The texts are those of Telegram's own server.
#[tokio::test]
async fn every_refusal_is_told_apart() {
    let taken = Failed::NotTaken;
    let cases = [
        (401, "Unauthorized", Failed::KeyRefused),
        (404, "Not Found", Failed::KeyRefused),
        (
            403,
            "Forbidden: bot was blocked by the user",
            Failed::Blocked,
        ),
        (403, "Forbidden: user is deactivated", Failed::Blocked),
        (400, "Bad Request: chat not found", Failed::Blocked),
        (
            409,
            "Conflict: terminated by other getUpdates request; make sure that only one bot \
             instance is running",
            Failed::ReadElsewhere(Reader::Computer),
        ),
        (
            409,
            "Conflict: can't use getUpdates method while webhook is active; use deleteWebhook",
            Failed::ReadElsewhere(Reader::Service),
        ),
        (
            500,
            "Internal Server Error",
            Failed::NoLine { maybe_done: true },
        ),
        (413, "Request Entity Too Large", taken(NotTaken::TooBig)),
        (
            400,
            "Bad Request: message is too long",
            taken(NotTaken::TooLong),
        ),
        (
            400,
            "Bad Request: MESSAGE_TOO_LONG",
            taken(NotTaken::TooLong),
        ),
        (
            400,
            "Bad Request: message to edit not found",
            taken(NotTaken::Gone),
        ),
        (
            400,
            "Bad Request: wrong HTTP URL specified",
            taken(NotTaken::BadLink),
        ),
        (
            400,
            "Bad Request: something new",
            taken(NotTaken::Refused(400)),
        ),
    ];
    let telegram = StandIn::start().await;
    let courier = telegram.courier();
    for (status, why, expected) in cases {
        telegram.fail_next("sendMessage", Fault::Refuse(status, why));
        let sent = courier.send(&talk(), &out("hello")).await;
        assert_eq!(sent, Err(expected), "{status} {why}");
    }
    assert!(telegram.calls_of("sendMessage").is_empty());
}

#[tokio::test]
async fn too_many_says_how_long_to_wait() {
    let telegram = StandIn::start().await;
    let courier = telegram.courier();
    // Nobody waits for days because an answer says so.
    for (says, wait) in [(17, 17), (0, 1), (1_000_000, 3600)] {
        telegram.fail_next("sendMessage", Fault::TooMany(says));
        let sent = courier.send(&talk(), &out("hello")).await;
        assert_eq!(sent, Err(Failed::TooMany(Duration::from_secs(wait))));
    }
    telegram.fail_next("sendMessage", Fault::Refuse(429, "Too Many Requests"));
    let sent = courier.send(&talk(), &out("hello")).await;
    assert_eq!(sent, Err(Failed::TooMany(SOME_TIME)));
}

/// After a break nobody can know whether it arrived; without any line it is
/// sure that it did not.
#[tokio::test]
async fn a_broken_line_says_whether_it_may_have_arrived() {
    let mut telegram = StandIn::start().await;
    let courier = telegram.courier();
    let maybe = Err(Failed::NoLine { maybe_done: true });
    telegram.fail_next("sendMessage", Fault::LineBreaksBefore);
    assert_eq!(courier.send(&talk(), &out("one")).await, maybe);
    assert_eq!(telegram.calls_of("sendMessage").len(), 0);
    telegram.fail_next("sendMessage", Fault::LineBreaksAfter);
    assert_eq!(courier.send(&talk(), &out("two")).await, maybe);
    assert_eq!(telegram.calls_of("sendMessage").len(), 1);

    telegram.stop().await;
    let sent = courier.send(&talk(), &out("three")).await;
    assert_eq!(sent, Err(Failed::NoLine { maybe_done: false }));
}

#[tokio::test]
async fn an_answer_that_is_not_telegrams_is_no_answer() {
    let telegram = StandIn::start().await;
    let courier = telegram.courier();
    telegram.fail_next("sendMessage", Fault::NoTelegram(502));
    let sent = courier.send(&talk(), &out("hello")).await;
    assert_eq!(sent, Err(Failed::NoLine { maybe_done: true }));
    telegram.fail_next("sendMessage", Fault::NoTelegram(200));
    let sent = courier.send(&talk(), &out("hello")).await;
    assert_eq!(sent, Err(Failed::NotTaken(NotTaken::Unclear)));
    let endless: &'static str = String::leak("a".repeat(1024 * 1024));
    telegram.fail_next("sendMessage", Fault::Refuse(400, endless));
    let sent = courier.send(&talk(), &out("hello")).await;
    assert_eq!(sent, Err(Failed::NotTaken(NotTaken::TooBig)));
}

/// The address has the key in it, and so would the next one.
#[tokio::test]
async fn nobody_can_send_the_client_to_another_address() {
    let telegram = StandIn::start().await;
    telegram.fail_next("sendMessage", Fault::Redirect);
    let sent = telegram.courier().send(&talk(), &out("hello")).await;
    assert_eq!(sent, Err(Failed::NoLine { maybe_done: true }));
    assert!(telegram.calls().is_empty());
}

#[tokio::test]
async fn a_message_goes_out_with_what_it_answers_and_its_buttons() {
    let telegram = StandIn::start().await;
    let mut asks = out("Send it?");
    asks.buttons = vec![Button {
        words: "Send".to_string(),
        does: Does::Press("K7XQ".into()),
    }];
    asks.answers = Some(message(3));
    asks.silent = true;
    let courier = telegram.courier();
    let sent = courier.send(&talk(), &asks).await.unwrap();
    assert_eq!(sent, message(2));
    let expected = json!({
        "chat_id": 4001,
        "text": "Send it?",
        "entities": [],
        "link_preview_options": { "is_disabled": true },
        "disable_notification": true,
        "reply_parameters": { "message_id": 3, "allow_sending_without_reply": true },
        "reply_markup": { "inline_keyboard": [[{ "text": "Send", "callback_data": "K7XQ" }]] },
    });
    assert_eq!(telegram.calls_of("sendMessage"), [expected]);

    // The buttons go when it is answered.
    courier.change(&talk(), &sent, &out("Sent.")).await.unwrap();
    let changed = &telegram.calls_of("editMessageText")[0];
    assert_eq!(changed["message_id"], 2);
    assert_eq!(changed["reply_markup"], json!({ "inline_keyboard": [] }));
}

#[tokio::test]
async fn an_answer_with_code_goes_out_as_a_rich_one() {
    let telegram = StandIn::start().await;
    let mut code = out("");
    code.words = Words::Markdown("```\ncode\n```".into());
    telegram.courier().send(&talk(), &code).await.unwrap();
    let sent = &telegram.calls_of("sendRichMessage")[0];
    assert_eq!(sent["rich_message"]["blocks"][0]["text"], "code");
    assert_eq!(sent["chat_id"], 4001);
}

#[tokio::test]
async fn what_does_not_fit_is_not_sent() {
    let telegram = StandIn::start().await;
    let courier = telegram.courier();
    let long = out(&"a".repeat(4097));
    assert_eq!(courier.fits(&long), Err(NotTaken::TooLong));
    let too_long = Err(Failed::NotTaken(NotTaken::TooLong));
    assert_eq!(courier.send(&talk(), &long).await.map(|_| ()), too_long);
    assert_eq!(courier.change(&talk(), &message(2), &long).await, too_long);

    let press = PressId("1".to_string());
    let notice = "a".repeat(201);
    let answered = courier.answer_press(&press, Some(&notice)).await;
    assert_eq!(answered, too_long);
    assert_eq!(courier.introduce(&"a".repeat(513), &[]).await, too_long);
    assert!(telegram.calls().is_empty());
}

#[tokio::test]
async fn doing_it_twice_is_no_failure() {
    let telegram = StandIn::start().await;
    let courier = telegram.courier();
    let same = "Bad Request: message is not modified: specified new message content and reply \
                markup are exactly the same";
    telegram.fail_next("editMessageText", Fault::Refuse(400, same));
    let changed = courier.change(&talk(), &message(2), &out("Sent.")).await;
    assert_eq!(changed, Ok(()));

    let old = "Bad Request: query is too old and response timeout expired or query ID is invalid";
    telegram.fail_next("answerCallbackQuery", Fault::Refuse(400, old));
    let press = PressId("1".to_string());
    assert_eq!(courier.answer_press(&press, None).await, Ok(()));

    let out_already = "Forbidden: bot is not a member of the group chat";
    telegram.fail_next("leaveChat", Fault::Refuse(403, out_already));
    let group = Address("-100".to_string());
    assert_eq!(courier.leave(&group).await, Ok(()));
}

#[tokio::test]
async fn the_small_calls_say_what_they_should() {
    let telegram = StandIn::start().await;
    let courier = telegram.courier();
    let menu = [
        (Command::Stop, "Stop the work"),
        (Command::Crew, "Who is there"),
    ];
    courier.introduce("Your crew.", &menu).await.unwrap();
    courier.busy(&talk()).await.unwrap();
    let press = PressId("9".to_string());
    courier.answer_press(&press, Some("Sent")).await.unwrap();
    courier.leave(&Address("-100".to_string())).await.unwrap();
    let calls: Vec<_> = telegram
        .calls()
        .into_iter()
        .map(|call| (call.method, call.fields))
        .collect();
    let commands = json!({ "commands": [
        { "command": "stop", "description": "Stop the work" },
        { "command": "crew", "description": "Who is there" },
    ] });
    let expected = [
        ("setMyDescription", json!({ "description": "Your crew." })),
        ("setMyCommands", commands),
        (
            "sendChatAction",
            json!({ "chat_id": 4001, "action": "typing" }),
        ),
        (
            "answerCallbackQuery",
            json!({ "callback_query_id": "9", "text": "Sent" }),
        ),
        ("leaveChat", json!({ "chat_id": -100 })),
    ]
    .map(|(method, fields)| (method.to_string(), fields));
    assert_eq!(calls, expected);
}

#[tokio::test]
async fn a_file_goes_out_with_a_name_that_breaks_nothing() {
    let telegram = StandIn::start().await;
    let courier = telegram.courier();
    let answered = message(3);
    let file = FileOut {
        name: "pri\"ces\r\n.pdf",
        bytes: b"the bytes",
        answers: Some(&answered),
        silent: false,
    };
    courier.send_file(&talk(), file).await.unwrap();
    let form = telegram.calls_of("sendDocument").remove(0);
    let form = form.as_str().unwrap();
    for part in [
        "name=\"chat_id\"\r\n\r\n4001\r\n",
        "\"message_id\":3",
        "name=\"document\"; filename=\"prices.pdf\"\r\n",
        "\r\n\r\nthe bytes\r\n--",
    ] {
        assert!(form.contains(part), "{part}");
    }

    let too_big = vec![0; usize::try_from(LIMITS.file_out).unwrap() + 1];
    let file = FileOut {
        bytes: &too_big,
        ..file
    };
    let sent = courier.send_file(&talk(), file).await;
    assert_eq!(sent, Err(Failed::NotTaken(NotTaken::TooBig)));
    assert_eq!(telegram.calls_of("sendDocument").len(), 1);
}

#[tokio::test]
async fn a_file_that_came_in_is_fetched_whole_or_not() {
    let telegram = StandIn::start().await;
    let courier = telegram.courier();
    telegram.has_file("fits", b"12345", Some(5));
    telegram.has_file("honest", b"123456", Some(6));
    telegram.has_file("lies", b"123456", Some(1));
    telegram.has_file("silent", b"123456", None);
    telegram.has_file("huge", b"1", Some(LIMITS.file_in + 1));
    let fetch = |id: &str, up_to: u64| {
        let courier = courier.clone();
        let file = FileRef(id.to_string());
        async move { courier.fetch_file(&file, up_to).await }
    };
    assert_eq!(fetch("fits", 5).await, Ok(b"12345".to_vec()));
    let too_big = Err(Failed::NotTaken(NotTaken::TooBig));
    for id in ["honest", "lies", "silent"] {
        assert_eq!(fetch(id, 5).await, too_big, "{id}");
    }
    assert_eq!(fetch("huge", u64::MAX).await, too_big);
    let gone = Err(Failed::NotTaken(NotTaken::Gone));
    assert_eq!(fetch("never there", 5).await, gone);
    let refusal = "Bad Request: file is too big";
    telegram.fail_next("getFile", Fault::Refuse(400, refusal));
    assert_eq!(fetch("fits", 5).await, too_big);
}

#[test]
fn the_key_is_found_in_the_message_it_came_in() {
    let find = |text: &str| Kind::Telegram.find_key(text);
    let whole = format!(
        "Done! Use this token to access the HTTP API:\n{KEY}\nKeep your token secure, see \
         https://core.telegram.org/bots/api"
    );
    let key = find(&whole).unwrap();
    assert_eq!(key.secret(), KEY);
    assert_eq!(find(&format!("  {KEY}\n")), Some(key));
    for text in [
        "",
        "hello",
        "123456789:too-short",
        &KEY[1..].replace(':', " "),
        &KEY[8..],
    ] {
        assert_eq!(find(text), None, "{text}");
    }
}

/// Every call, and every way one can fail, with all that is logged at its
/// finest.
#[tokio::test]
async fn the_key_and_what_is_written_are_in_no_log_and_no_error() {
    logged_lines();
    let talked = async {
        let mut telegram = StandIn::start().await;
        let courier = telegram.courier();
        let mut said = Vec::new();
        telegram.has_file("f1", b"12345", None);
        telegram.writes("the secret recipe");
        telegram.comes(json!({ "message": "an unreadable secret" }));
        said.push(format!("{:?}", look(&courier).await));
        said.push(format!("{:?}", courier.check_key().await));
        let faults = [
            Fault::Refuse(400, "Bad Request: the secret reason"),
            Fault::Refuse(401, "Unauthorized"),
            Fault::LineBreaksBefore,
            Fault::LineBreaksAfter,
            Fault::NoTelegram(502),
            Fault::NoTelegram(200),
            Fault::Redirect,
        ];
        let file = FileRef("f1".to_string());
        for fault in faults {
            telegram.fail_next("sendMessage", fault.clone());
            telegram.fail_next("getUpdates", fault.clone());
            telegram.fail_next("getFile", fault.clone());
            telegram.fail_next("file", fault);
            let sent = courier.send(&talk(), &out("a secret answer")).await;
            let looked = courier.receive(None, AT_ONCE).await;
            let asked = courier.fetch_file(&file, 100).await;
            // This time the file is found, and fails while it is fetched.
            let fetched = courier.fetch_file(&file, 100).await;
            let asked = asked.map(|bytes| bytes.len());
            let fetched = fetched.map(|bytes| bytes.len());
            said.push(format!("{sent:?} {looked:?} {asked:?} {fetched:?}"));
            said.extend(sent.err().map(|failed| failed.to_string()));
        }
        telegram.stop().await;
        let sent = courier.send(&talk(), &out("a secret answer")).await;
        said.push(format!("{sent:?}"));
        said
    };
    let (mut said, traced) = capture_tracing(talked).await;
    said.push(traced);
    said.extend(logged_lines());
    let secret = KEY.split_once(':').unwrap().1;
    for line in &said {
        // The line is not shown, since it would have the key in it.
        assert!(!line.contains(secret), "the key can be read");
        for text in [
            "secret recipe",
            "secret answer",
            "secret reason",
            "unreadable secret",
        ] {
            assert!(!line.contains(text), "{text}");
        }
    }
}
