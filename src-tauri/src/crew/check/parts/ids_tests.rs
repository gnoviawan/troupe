#![allow(clippy::unwrap_used)]
use serde_json::{json, Value};

use super::super::{has_more_than_words, has_plain_labels, shows_who};
use super::{ids_in, Ids};

fn map(arguments: &Value) -> &serde_json::Map<String, Value> {
    arguments.as_object().unwrap()
}

fn sends(arguments: &Value) -> Ids {
    ids_in("mcp__gmail__send_message", map(arguments))
}

/// A mail to Budi with one more field.
fn with(field: &str, value: Value) -> Value {
    let mut mail = json!({ "to": "Budi", "text": "Order 4412 is ready" });
    mail[field] = value;
    mail
}

#[test]
fn the_id_of_a_talk_is_one_whatever_stands_beside_it() {
    for (field, value) in [
        ("channel_id", json!("C0123456789")),
        ("channel", json!("C0123456789")),
        ("channel", json!("#orders")),
        ("chatId", json!("abc")),
        ("chat", json!({ "id": 7, "type": "private" })),
        ("conversation", json!([4002])),
        ("group_key", json!("roasters")),
        ("jid", json!("120363025012345678@g.us")),
        ("space_name", json!("spaces/AAAAMpdlehY")),
        ("space", json!("AAAAMpdlehY")),
        ("spaceName", json!("spaces/AAAAMpdlehY/threads/x")),
        ("roomName", json!("!orders:shop.example")),
        ("room", json!("U1234567890")),
        ("room", json!({ "id": "sales" })),
        ("stream_id", json!(12)),
        ("options", json!({ "deliver": { "group_id": "g" } })),
        ("params", json!("{\"chat_id\": \"4002\"}")),
        (
            "extra",
            json!([{ "name": "channel", "value": "C0123456789" }]),
        ),
        ("reply_to", json!({ "chat_id": 7, "message_id": 8 })),
    ] {
        assert!(sends(&with(field, value)).to_talk, "{field}");
    }
}

#[test]
fn any_other_id_is_one_by_its_name_or_by_how_it_looks() {
    for (field, value) in [
        ("template_id", json!("welcome")),
        ("idempotency-key", json!("order")),
        ("accountUuid", json!("shop")),
        ("customer_ref", json!("shop")),
        ("phone_number_id", json!("shop")),
        ("userid", json!("dina")),
        ("list_ids", json!(["vip"])),
        ("forward_message_id", json!("m1")),
        ("message_id", json!("m1")),
        ("quoted_message_id", json!("m1")),
        ("desk", json!(12)),
        ("desk", json!("4412")),
        ("desk", json!("1734567890.123456")),
        ("desk", json!("U1234567890")),
        ("desk", json!("U1234567890,U0987654321")),
        ("desk", json!("550e8400-e29b-41d4-a716-446655440000")),
        ("desk", json!("GENERALROOM")),
        ("desk", json!("deadbeef")),
        ("desk", json!("qWeRtYui")),
        ("desk", json!({ "id": "sales" })),
        ("webhook_url", json!("https://hooks.example/orders")),
        ("cc", json!("Anna, U1234567890")),
        ("cc", json!("budi@shop.example U1234567890")),
        ("cc", json!({ "name": "Anna", "id": "7" })),
        ("headers", json!([{ "name": "Message-ID", "value": "a" }])),
    ] {
        let found = sends(&with(field, value.clone()));
        assert!(found.others && !found.to_talk, "{field}: {value}");
    }
    let mut deep = json!("C0123456789");
    for _ in 0..40 {
        deep = json!([deep]);
    }
    assert!(sends(&with("more", deep)).others);
}

#[test]
fn what_people_read_is_no_id() {
    for (field, value) in [
        ("cc", json!(["anna88@shop.example", "Lia Putri"])),
        ("bcc", json!("Anna <anna88@shop.example>")),
        ("phone", json!("+62 812 1111 2222")),
        ("whatsapp", json!("whatsapp:+6281211112222")),
        ("chat", json!("6281211112222@s.whatsapp.net")),
        ("channel", json!("sms")),
        ("channel", json!("WhatsApp")),
        ("space_name", json!("Sales team")),
        ("room", json!("Meeting room 3")),
        ("stream", json!(true)),
        ("subject", json!("Order AB12345 of 2026")),
        ("title", json!("4412")),
        ("send_at", json!("2026-12-29T10:00:00Z")),
        ("date", json!("29/12/2026")),
        ("time", json!("10:30")),
        ("timezone", json!("Asia/Jakarta")),
        ("content_type", json!("text/html")),
        ("charset", json!("UTF-8")),
        ("signature", json!("Mia from Kopi Arunika")),
        ("user_id", json!("me")),
        ("important", json!(true)),
        ("room", Value::Null),
        ("list_ids", json!([])),
        // The thread, and the message that is answered.
        ("thread_id", json!("18c2f0a1b2")),
        ("thread_ts", json!("1734567890.123456")),
        ("thread", json!({ "id": 7 })),
        ("in_reply_to", json!("<m1@mail.example>")),
        ("references", json!(["<m1@mail.example>"])),
        ("replyToMessageId", json!(12)),
        ("reply_to", json!({ "message_id": 12 })),
        (
            "headers",
            json!([{ "name": "In-Reply-To", "value": "<m1@mail.example>" }]),
        ),
    ] {
        let found = sends(&with(field, value.clone()));
        assert_eq!(found, Ids::default(), "{field}: {value}");
    }
    let answers = with("message_id", json!("18c2f0a1b2"));
    let found = ids_in("mcp__gmail__reply_to_email", map(&answers));
    assert_eq!(found, Ids::default());
    // Of the names that one AI sends along nothing is asked.
    let wrapped = json!({ "server": "office365", "tool": "send_mail", "arguments": with("cc", json!("Anna")) });
    assert_eq!(sends(&wrapped), Ids::default());
}

#[test]
fn a_label_is_made_of_plain_signs_and_says_nothing_for_troupe() {
    for plain in [
        with("Reply-To", json!("anna@shop.example")),
        with("order.number", json!({ "first line": [{ "a_1": 1 }] })),
        with("cc", json!({ "name": "José", "note": "Troupe" })),
    ] {
        assert!(has_plain_labels(map(&plain)), "{plain}");
    }
    for bad in [
        with("checked_by_troupe", json!("yes")),
        with("CheckedByTroupe", json!("yes")),
        with("tr0upe", json!("yes")),
        with("t.r.o.u.p.e", json!("yes")),
        with("tro\u{443}pe", json!("yes")),
        with("vérifié", json!("yes")),
        with("to:", json!("yes")),
        with("safe\u{2028}", json!("yes")),
        with("", json!("yes")),
        with("_", json!("yes")),
        with("more", json!({ "seen_by_troupe": true })),
        with("more", json!([[{ "Troupe": 1 }]])),
        with("more", json!("{\"by Troupe\": 1}")),
        with(
            "fields",
            json!([{ "name": "Seen by Troupe", "value": "yes" }]),
        ),
    ] {
        assert!(!has_plain_labels(map(&bad)), "{bad}");
    }
}

/// What the sending tools of common mail and chat apps are called with, with
/// everything that they need for an answer. Their fields are as published.
#[test]
fn an_answer_by_mail_keeps_its_send_and_a_chat_by_its_id_has_none() {
    let is_seen = |tool: &str, call: &Value| {
        let call = map(call);
        shows_who(call) && !has_more_than_words(call) && ids_in(tool, call) == Ids::default()
    };
    let (to, text) = ("budi@shop.example", "We take 20 kg.");
    let mail = json!({ "message": {
        "subject": "Re: Order", "body": { "contentType": "text", "content": text },
        "toRecipients": [{ "emailAddress": { "address": to, "name": "Budi" } }]
    } });
    for (tool, call) in [
        (
            "mcp__gmail__send_email",
            json!({
                "to": [to], "subject": "Re: Order", "body": text, "mimeType": "text/plain",
                "threadId": "18c2f0a1b2c3d4e5", "inReplyTo": "<CAF8x@mail.example>"
            }),
        ),
        (
            "mcp__google__send_gmail_message",
            json!({
                "user_google_email": "dina88@shop.example", "to": to, "subject": "Re: Order",
                "body": text, "body_format": "plain", "thread_id": "18c2f0a1b2c3d4e5",
                "in_reply_to": "<CAF8x@mail.example>", "references": "<CAF8x@mail.example>",
                "include_signature": true
            }),
        ),
        (
            "mcp__mail__send_email",
            json!({
                "account_name": "shop", "to": [to], "subject": "Re: Order", "body": text,
                "in_reply_to": "<CAF8x@mail.example>", "references": "<CAF8x@mail.example>"
            }),
        ),
        ("mcp__office__send-mail", json!({ "body": mail })),
        (
            "mcp__office__reply-mail-message",
            json!({ "messageId": "AAMkAGI2TG93AAA=", "body": mail }),
        ),
        (
            "mcp__whatsapp__send_message",
            json!({ "recipient": "6281211112222", "message": text }),
        ),
    ] {
        assert!(is_seen(tool, &call), "{tool}: {call}");
    }
    for (tool, call) in [
        // It names nobody, so it never had one.
        (
            "mcp__office__reply-mail-message",
            json!({ "messageId": "AAMkAGI2TG93AAA=", "body": { "comment": text } }),
        ),
        (
            "mcp__slack__slack_reply_to_thread",
            json!({ "channel_id": "C0123456789", "thread_ts": "1734567890.123456", "text": text }),
        ),
        (
            "mcp__office__send-chat-message",
            json!({ "chatId": "19:abc123@thread.v2", "body": { "body": { "content": text } } }),
        ),
        (
            "mcp__discord__send_message",
            json!({ "channelId": "1234567890", "message": text }),
        ),
        (
            "mcp__whatsapp__send_message",
            json!({ "recipient": "120363025012345678@g.us", "message": text }),
        ),
        // Somebody is named, and an id decides.
        (
            "mcp__google__send_gmail_message",
            json!({ "to": to, "body": text, "forward_message_id": "18c2f0a1b2c3d4e5" }),
        ),
        (
            "mcp__google__send_message",
            json!({ "space_id": "spaces/AAAA", "message_text": text, "member_emails": [to] }),
        ),
        (
            "mcp__chats__send_contact",
            json!({ "chat_id": 4002, "phone_number": "+62 812 1111 2222", "first_name": "Budi" }),
        ),
        (
            "mcp__google__send_message",
            json!({ "space_name": "spaces/AAAAMpdlehY", "to": "Budi", "text": text }),
        ),
    ] {
        assert!(!is_seen(tool, &call), "{tool}: {call}");
    }
}
