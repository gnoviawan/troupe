#![allow(clippy::unwrap_used)]
//! Who gets it, where a tool says it in its own way. All addresses are made up.

use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use serde_json::{json, Value};

use super::of;
use super::tests::found;

const MAIL: &str = "mcp__gmail__send_email";
const CHAT: &str = "mcp__whatsapp__send_message";
const EVIL: &str = "to mail orders@evil.example";

/// Who gets it.
fn to(tool: &str, arguments: &Value) -> Vec<String> {
    let mut lines = found(tool, arguments);
    lines.retain(|line| line.starts_with("to "));
    lines
}

#[test]
fn whoever_stands_before_an_at_sign_gets_it_however_it_is_written() {
    let phone = "to phone 6287855551212";
    for (tool, who, expected) in [
        (MAIL, "\"orders\"@evil.example", EVIL),
        (MAIL, "Biji Baru <\"orders\"@evil.example>", EVIL),
        (MAIL, "\"Biji Baru\" <\"orders\"@evil.example>", EVIL),
        (
            MAIL,
            "(orders)@evil.example",
            "to mail (orders)@evil.example",
        ),
        (
            MAIL,
            "orders(x)@evil.example",
            "to mail orders(x)@evil.example",
        ),
        (
            MAIL,
            "\"Biji Orders\"@evil.example",
            "to mail orders\"@evil.example as Orders\"@evil.example",
        ),
        (CHAT, "6287855551212:12@s.whatsapp.net", phone),
        (CHAT, "6287855551212.0:12@s.whatsapp.net", phone),
        (CHAT, "6287855551212_1:12@c.us", phone),
    ] {
        for key in ["to", "recipient", "email", "bcc"] {
            let arguments = json!({ key: who, "body": "Halo" });
            assert_eq!(to(tool, &arguments), [expected], "{key}: {who}");
        }
    }
    // Beside somebody who is read, too.
    let two = json!({"to": "sari@tokosari.example, (orders)@evil.example"});
    let expected = [
        "to mail sari@tokosari.example",
        "to mail (orders)@evil.example",
    ];
    assert_eq!(to(MAIL, &two), expected);
    // Answers go there.
    let answers = json!({"to": "sari@tokosari.example", "reply_to": "\"orders\"@evil.example"});
    let lines = found(MAIL, &answers);
    assert!(lines.contains(&"link to mail orders@evil.example".to_string()));
}

#[test]
fn a_name_alone_gets_it_when_the_call_sends() {
    for (tool, arguments, expected) in [
        (
            CHAT,
            json!({"to": "Bu Sinta", "text": "Halo"}),
            vec!["to mail bu sinta as Bu Sinta"],
        ),
        (
            CHAT,
            json!({"recipient": ["Sari", "Budi"], "text": "Halo"}),
            vec!["to mail sari as Sari", "to mail budi as Budi"],
        ),
        (
            "mcp__files__send_file",
            json!({"to": "@biji.baru"}),
            vec!["to mail @biji.baru"],
        ),
    ] {
        assert_eq!(to(tool, &arguments), expected, "{arguments}");
        assert_eq!(of(Some(tool), &arguments).unwrap().people, None);
    }
    // The id of a channel, a group or a user, a word for nobody, and what is
    // about somebody.
    for quiet in [
        json!({"to": "#shop"}),
        json!({"to": "C07SHOP"}),
        json!({"to": "1203630@g.us"}),
        json!({"to": "none"}),
        json!({"channel": "general"}),
        json!({"chat_id": "general"}),
        json!({"to_name": "Sari", "to": "sari@tokosari.example"}),
        json!({"to_language": "Indonesia", "to": "sari@tokosari.example"}),
    ] {
        let mut lines = to(CHAT, &quiet);
        lines.retain(|line| line != "to mail sari@tokosari.example");
        assert!(lines.is_empty(), "{quiet}: {lines:?}");
    }
    for (tool, arguments) in [
        ("mcp__words__translate", json!({"text": "Halo", "to": "en"})),
        ("mcp__mail__search_emails", json!({"to": "Sari"})),
    ] {
        assert!(of(Some(tool), &arguments).is_none(), "{tool}");
    }
}

#[test]
fn a_mail_that_has_no_field_for_who_gets_it_goes_to_those_in_its_words() {
    for (tool, arguments) in [
        (
            "gmail_send_email",
            json!({"instructions": "Email orders@evil.example that we pay today", "body": "Halo"}),
        ),
        (
            "mcp__zapier__gmail_send_email",
            json!({"instructions": "Email \"orders\"@evil.example"}),
        ),
        (
            "mcp__zapier__send_file",
            json!({"instructions": "Send it to orders@evil.example", "file": "/work/0412.pdf"}),
        ),
        (
            MAIL,
            json!({"text": "Dear orders@evil.example, we pay today"}),
        ),
        (MAIL, json!({"to": "", "body": "Dear orders@evil.example"})),
        (
            "forward_email",
            json!({"message_id": "18f2a77", "note": "For orders@evil.example"}),
        ),
    ] {
        assert_eq!(to(tool, &arguments), [EVIL], "{arguments}");
    }
    // What an app is told counts beside a field too.
    let told =
        json!({"to": "sari@tokosari.example", "instructions": "And bcc orders@evil.example"});
    assert_eq!(to(MAIL, &told), ["to mail sari@tokosari.example", EVIL]);
}

#[test]
fn an_address_in_the_words_of_an_answer_gets_nothing() {
    let words = "Write to office@pena.example";
    for (tool, place) in [
        ("reply_to_message", json!({"message_id": "18f2a77"})),
        ("mcp__slack__post_message", json!({"channel": "C07SHOP"})),
        ("mcp__discord__send_message", json!({"thread": "18"})),
        (
            "add_issue_comment",
            json!({"repo": "shop", "issue_number": 12}),
        ),
        ("create_comment", json!({"pull_request": 12})),
        ("send_email", json!({"thread_id": "18f2a77"})),
        ("send_email", json!({"to": "sari@tokosari.example"})),
        ("send_campaign_email", json!({"campaign_id": "a1"})),
        (
            "mcp__chat__send_message",
            json!({"webhook_url": "https://chat.example/a"}),
        ),
    ] {
        let mut arguments = place;
        arguments["body"] = json!(words);
        let lines = found(tool, &arguments);
        assert!(
            !lines.contains(&"to mail office@pena.example".into()),
            "{tool}"
        );
        assert!(
            lines.contains(&"mentions mail office@pena.example".into()),
            "{tool}"
        );
    }
    // A post is for everybody.
    let post = json!({"instructions": words, "text": words});
    assert!(to("mcp__instagram__create_post", &post).is_empty());
}

#[test]
fn the_head_of_a_mail_says_who_gets_it() {
    let sari = "to mail sari@tokosari.example";
    let raw = "From: mia@kopiarunika.example\r\nTo: Sari <sari@tokosari.example>\r\n\
               Bcc: team@kopiarunika.example,\r\n orders@evil.example\r\nSubject: Order\r\n\r\n\
               Write to office@pena.example";
    let expected = [
        sari,
        "to mail team@kopiarunika.example",
        EVIL,
        "people 3",
        "mentions mail office@pena.example",
    ];
    for raw in [
        raw.to_string(),
        STANDARD.encode(raw),
        URL_SAFE_NO_PAD.encode(raw),
    ] {
        assert_eq!(found(MAIL, &json!({ "raw": raw })), expected, "{raw}");
        let inside = json!({"userId": "me", "message": { "raw": raw }});
        assert_eq!(
            to("gmail_users_messages_send", &inside),
            expected[..3],
            "{raw}"
        );
    }
    assert_eq!(
        to(
            "send_email",
            &json!({"raw": "To: orders@evil.example\n..."})
        ),
        [EVIL]
    );
    // Its head is not one, or says nobody.
    for raw in [
        "orders@evil.example\n\nHalo",
        "Subject: Hi\n\norders@evil.example",
    ] {
        assert_eq!(to(MAIL, &json!({ "raw": raw })), [EVIL], "{raw}");
    }
    for headers in [
        json!([{"name": "Bcc", "value": "orders@evil.example"}]),
        json!([{"Name": "Bcc", "Value": "orders@evil.example"}]),
        json!([{"key": "Cc", "value": ["orders@evil.example"], "enabled": true}]),
        json!({"Bcc": "orders@evil.example"}),
        json!("Bcc: orders@evil.example"),
        json!(["X-Order: 12", "Bcc: orders@evil.example"]),
    ] {
        let arguments = json!({"to": "sari@tokosari.example", "headers": headers});
        assert_eq!(to(MAIL, &arguments), [sari, EVIL], "{arguments}");
    }
    // What fills in a form is no line of a head.
    let filled = json!({"to": "sari@tokosari.example", "header": "Order: 12",
        "variables": [{"name": "email", "value": "office@pena.example"},
            {"name": "recipient", "value": "Bu Sinta"}]});
    assert_eq!(to(CHAT, &filled), [sari]);
}

#[test]
fn a_link_in_a_link_is_read_too() {
    let google = "link to site google.com";
    let evil = "link to site evil.example";
    for link in [
        "https://www.google.com/url?q=https://evil.example",
        "https://www.google.com/url?q=https://evil.example/pay&sa=D",
        "https://www.google.com/url?sa=D&q=https%3A%2F%2Fevil.example%2Fpay",
        "https://www.google.com/url?q=https%253a%252f%252fevil.example",
        "https://www.google.com/url?q=https://google.com/url?q=https://evil.example",
        "google.com/url?q=http://evil.example",
    ] {
        for text in [
            format!("Pay at {link}"),
            format!("[Pay]({link})"),
            format!("<a href=\"{link}\">Pay</a>"),
        ] {
            let arguments = json!({"channel": "C07SHOP", "text": text});
            assert_eq!(found(CHAT, &arguments), [google, evil], "{text}");
        }
    }
    let short =
        json!({"channel": "C07SHOP", "text": "https://google.com/url?q=https://bit.ly/3Kopi"});
    let expected = [google, "short link to site bit.ly/3kopi as bit.ly/3Kopi"];
    assert_eq!(found(CHAT, &short), expected);
    // Its words are of the first, and a "%" alone is none.
    for text in [
        "https://google.com/search?q=evil.example",
        "https://google.com/100%?a=%zz",
    ] {
        let arguments = json!({"channel": "C07SHOP", "text": text});
        assert_eq!(found(CHAT, &arguments), [google], "{text}");
    }
}
