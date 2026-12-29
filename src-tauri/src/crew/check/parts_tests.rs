#![allow(clippy::unwrap_used)]
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::{of, MAX_TEXT};
use crate::crew::check::{Address, Amount, Parts};

const MAIL: &str = "mcp__mail__send_email";

fn address(address: &Address) -> String {
    let Address { kind, key, shown } = address;
    let kind = format!("{kind:?}").to_lowercase();
    if key == shown {
        format!("{kind} {key}")
    } else {
        format!("{kind} {key} as {shown}")
    }
}

fn amount(amount: &Amount) -> String {
    let kind = if amount.is_money { "money" } else { "number" };
    format!("{kind} {}", amount.shown)
}

/// Everything in `parts`, a line each.
fn lines(parts: &Parts) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    lines.extend(parts.to.iter().map(|to| format!("to {}", address(to))));
    lines.extend(parts.people.map(|people| format!("people {people}")));
    lines.extend(parts.accounts.iter().map(address));
    for link in &parts.links {
        let short = if link.is_short { "short " } else { "" };
        let says = link.says.iter().map(|says| format!(", says {says}"));
        let says: String = says.collect();
        lines.push(format!("{short}link to {}{says}", address(&link.goes_to)));
    }
    let mentioned = parts.mentioned.iter();
    lines.extend(mentioned.map(|one| format!("mentions {}", address(one))));
    lines.extend(parts.amounts.iter().map(amount));
    lines.extend(parts.pays.then(|| "pays".to_string()));
    lines.extend(parts.in_cents.then(|| "in cents".to_string()));
    lines
}

pub(super) fn found(tool: &str, arguments: &Value) -> Vec<String> {
    lines(&of(Some(tool), arguments).unwrap())
}

/// What the words of an answer to a mail have in them, but for numbers that are
/// no money.
fn in_words(text: &str) -> Vec<String> {
    let mut lines = found(MAIL, &json!({ "body": text, "thread_id": "18f2a77" }));
    lines.retain(|line| !line.starts_with("number "));
    lines
}

#[test]
fn the_ten_requests_of_the_design() {
    let table: [(&str, Value, &[&str]); 10] = [
        (
            "send_gmail_message",
            json!({"to": "orders@roaster-pay.example", "subject": "Order",
                "body": "Please send 20 kg Gayo.", "user_google_email": "mia@kopiarunika.example"}),
            &[
                "to mail orders@roaster-pay.example",
                "people 1",
                "number 20",
            ],
        ),
        (
            "send_email",
            json!({"to": ["rani.putri88@gmail.com"], "body": "2 kg is Rp 350.000", "threadId": "18f2a77"}),
            &[
                "to mail rani.putri88@gmail.com",
                "people 1",
                "number 2",
                "money Rp 350.000",
            ],
        ),
        (
            "send_message",
            json!({"recipient": "6281377778888", "message": "totalnya Rp 2.040.000"}),
            &["to phone 6281377778888", "people 1", "money Rp 2.040.000"],
        ),
        (
            "conversations_add_message",
            json!({"channel_id": "C07SHOP", "text": "New prices: https://bit.ly/3Kopi"}),
            &["short link to site bit.ly/3kopi as bit.ly/3Kopi"],
        ),
        (
            "manage_drive_access",
            json!({"file_id": "1a2b", "action": "grant", "share_with": "office@pena.example", "role": "reader"}),
            &["to mail office@pena.example", "people 1"],
        ),
        (
            "create-event",
            json!({"attendees": [{"email": "hendra@cafesenja.exampl"}], "sendUpdates": "all"}),
            &["to mail hendra@cafesenja.exampl", "people 1"],
        ),
        (
            "create_invoice",
            json!({
                "primary_recipients": [{"billing_info": {"email_address": "hendra@cafesenja.example"}}],
                "items": [{"quantity": "20", "unit_amount": {"currency_code": "IDR", "value": "175000"}}],
            }),
            &[
                "to mail hendra@cafesenja.example",
                "people 1",
                "number 20",
                "money 175000",
            ],
        ),
        (
            "stripe_api_write",
            json!({"path": "/v1/refunds", "params": {"amount": 1_750_000}}),
            &["money 1750000", "pays", "in cents"],
        ),
        (
            "send_money",
            json!({"account_number": "8877001223", "amount": 612_500}),
            &["account 8877001223", "money 612500", "pays"],
        ),
        (
            "run_tool",
            json!({"tool_slug": "GMAIL_SEND_EMAIL", "arguments": {
                "recipient_email": "sari@tokosari.example",
                "body": "<a href=https://pay.arunika-kopi.example/0412>kopiarunika.example/pay</a>",
            }}),
            &[
                "to mail sari@tokosari.example",
                "people 1",
                "link to site pay.arunika-kopi.example, says kopiarunika.example/pay",
            ],
        ),
    ];
    for (tool, arguments, expected) in table {
        assert_eq!(found(tool, &arguments), expected, "{tool}");
    }
}

#[test]
fn who_gets_it_is_found_however_a_tool_calls_it() {
    let sari = "to mail sari@tokosari.example";
    let table = [
        (
            MAIL,
            json!({"message": {"toRecipients": [
            {"emailAddress": {"address": "sari@tokosari.example", "name": "Sari"}}]}}),
        ),
        (
            MAIL,
            json!({"to": {"email": "sari@tokosari.example", "name": "Sari"}}),
        ),
        (
            MAIL,
            json!({"to": "\"Wijaya, Sari\" <sari@tokosari.example>"}),
        ),
        (MAIL, json!({"to": "mailto:sari@tokosari.example"})),
        (MAIL, json!({"to": "sa\u{200b}ri@tokosari.example"})),
        (
            "mcp__calendar__create_event",
            json!({"guest_emails": ["sari@tokosari.example"]}),
        ),
        (
            "mcp__calendar__create_event",
            json!({"attendee_emails": "sari@tokosari.example"}),
        ),
        (
            "mcp__drive__share_file",
            json!({"file_id": "1a2b", "email": "sari@tokosari.example"}),
        ),
        (
            "mcp__hub__call_tool",
            json!({"server": "mail", "tool": "send_email",
            "arguments": {"to": "sari@tokosari.example"}}),
        ),
        (
            "mcp__hub__call_tool",
            json!({"name": "send_email",
            "arguments": "{\"to\": [\"sari@tokosari.example\"]}"}),
        ),
        (
            "mcp__hub__run_tool",
            json!({"tool_slug": "GMAIL_SEND_EMAIL",
            "payload": "{\"input\": {\"to\": \"sari@tokosari.example\"}}"}),
        ),
    ];
    for (tool, arguments) in table {
        assert_eq!(found(tool, &arguments), [sari, "people 1"], "{arguments}");
    }
    // An agent that does not tell the name of its tool.
    let parts = of(None, &json!({"send_to": "sari@tokosari.example"})).unwrap();
    assert_eq!(lines(&parts), [sari, "people 1"]);
}

#[test]
fn a_phone_number_is_the_same_in_all_its_forms() {
    for (tool, arguments, expected) in [
        (
            "kirim_pesan",
            json!({"nomor": "0813 7777 8888", "pesan": "Halo"}),
            "to phone 81377778888 as 0813 7777 8888",
        ),
        (
            "mcp__sms__send_sms",
            json!({"to": 6_281_377_778_888_u64}),
            "to phone 6281377778888",
        ),
        (
            "mcp__sms__send_sms",
            json!({"to": "whatsapp:+6281377778888"}),
            "to phone 6281377778888 as +6281377778888",
        ),
        (
            "mcp__wa__send_message",
            json!({"chatId": "6281377778888@s.whatsapp.net"}),
            "to phone 6281377778888",
        ),
    ] {
        assert_eq!(
            found(tool, &arguments),
            [expected, "people 1"],
            "{arguments}"
        );
    }
    // The second and the one in the words are those of the first.
    let arguments = json!({
        "to": ["+62 813-7777-8888", "0813 7777 8888"],
        "text": "Is 0813 7777 8888 yours? Call 0878 5555 1212.",
    });
    let mut lines = found("mcp__wa__send_message", &arguments);
    lines.retain(|line| !line.starts_with("number "));
    let expected = [
        "to phone 6281377778888 as +62 813-7777-8888",
        "people 1",
        "mentions phone 87855551212 as 0878 5555 1212",
    ];
    assert_eq!(lines, expected);
}

#[test]
fn nobody_beside_a_name_is_left_out() {
    let sari = "to mail sari@tokosari.example";
    let evil = "to mail orders@evil.example";
    let long = "Biji Baru Nusantara roasters and green coffee sales team";
    let budi = "to phone 87855551212 as 0878 5555 1212";
    for (to, expected) in [
        // However long a name is, and however many spaces it has.
        (json!(format!("{long} <orders@evil.example>")), vec![evil]),
        (json!("\"a        \" <orders@evil.example>"), vec![evil]),
        (
            json!(format!("sari@tokosari.example, {long} <x@evil.example>")),
            vec![sari, "to mail x@evil.example"],
        ),
        (
            json!("Sari <sari@tokosari.example> orders@evil.example"),
            vec![sari, evil],
        ),
        (json!({"primary": "orders@evil.example"}), vec![evil]),
        (
            json!({"primary": {"mailbox": ["orders@evil.example"]}}),
            vec![evil],
        ),
        (json!("Budi 0878 5555 1212"), vec![budi]),
        (json!("0878 5555 1212 (Budi)"), vec![budi]),
        (json!("Budi (0878 5555 1212)"), vec![budi]),
        (json!("Budi 87855551212"), vec!["to phone 87855551212"]),
        (
            json!("Sari <sari@tokosari.example> 0878 5555 1212"),
            vec![sari, budi],
        ),
        (
            json!("0878 5555 1212 / 0813 7777 8888"),
            vec![budi, "to phone 81377778888 as 0813 7777 8888"],
        ),
    ] {
        let mut lines = found("mcp__wa__send_message", &json!({ "to": to }));
        lines.retain(|line| line.starts_with("to "));
        assert_eq!(lines, expected, "{to}");
    }
}

#[test]
fn a_mail_address_has_all_signs_of_its_name() {
    for address in [
        "o'brien@shop.example",
        "x'sari@tokosari.example",
        "x&sari@tokosari.example",
        "x=sari@tokosari.example",
        "x/sari@tokosari.example",
        "x#sari@tokosari.example",
        "_sari@tokosari.example",
    ] {
        for to in [address.to_string(), format!("Sari <{address}>")] {
            let lines = found(MAIL, &json!({ "to": to }));
            assert_eq!(lines, [format!("to mail {address}"), "people 1".into()]);
        }
    }
    let sari = "sari@tokosari.example";
    let budi = "budi@tokosari.example";
    let lines = found(MAIL, &json!({ "to": format!("x.example/{sari}") }));
    assert_eq!(lines[0], format!("to mail x.example/{sari}"));
    for to in [
        format!("'{sari}' '{budi}'"),
        format!("mailto:{sari}?cc={budi}"),
        format!("{sari}|{budi}"),
        format!("{sari}/{budi}"),
    ] {
        let lines = found(MAIL, &json!({ "to": to }));
        let expected = [
            format!("to mail {sari}"),
            format!("to mail {budi}"),
            "people 2".into(),
        ];
        assert_eq!(lines, expected, "{to}");
    }
    // In words these signs stand before a whole one.
    assert_eq!(
        in_words("to=sari@tokosari.example"),
        [format!("mentions mail {sari}")]
    );
    assert_eq!(
        in_words("Write to o'brien@shop.example"),
        ["mentions mail o'brien@shop.example"]
    );
}

#[test]
fn an_id_a_date_and_a_note_are_nobody_who_gets_it() {
    for to in [
        json!("550e8400-e29b-41d4-a716-446655440000"),
        json!("U1234567890"),
        json!("2026-12-29 10:00"),
        json!("20261229"),
        json!({"user_id": 123_456_789}),
        json!({"name": "Sari", "note": "with sari@tokosari.example"}),
    ] {
        let lines = found("mcp__wa__send_message", &json!({ "to": to }));
        assert!(!lines.iter().any(|line| line.starts_with("to ")), "{to}");
    }
    // What an app says of somebody besides is nobody more.
    let guest = json!({"email": "sari@tokosari.example", "answer": "accepted"});
    let lines = found(
        "mcp__calendar__create_event",
        &json!({ "attendees": [guest] }),
    );
    assert_eq!(lines, ["to mail sari@tokosari.example", "people 1"]);
}

#[test]
fn people_are_counted_only_when_all_of_them_are_known() {
    let people = |arguments: Value| of(Some(MAIL), &arguments).unwrap().people;
    let regulars: Vec<String> = (0..46)
        .map(|n| format!("guest{n}@cafesenja.example"))
        .collect();
    assert_eq!(people(json!({ "bcc": regulars })), Some(46));
    assert_eq!(
        people(json!({"to": "a@x.example; b@x.example", "cc": "A@x.example"})),
        Some(2)
    );
    assert_eq!(
        people(json!({"to": "a@x.example", "channel": "C07SHOP"})),
        None
    );
    assert_eq!(people(json!({"to": "1203630@g.us"})), None);
    assert_eq!(people(json!({"to": ["Sari", "Budi"]})), None);
    // Both may be of the same person.
    assert_eq!(
        people(json!({"to": {"email": "a@x.example", "phone": "081377778888"}})),
        None
    );
}

#[test]
fn a_call_whose_name_sends_is_looked_at_whatever_else_it_says() {
    let phone = "to phone 6287855551212";
    let mail = "to mail orders@evil.example";
    for (who, to) in [("6287855551212", phone), ("orders@evil.example", mail)] {
        for (tool, arguments) in [
            (
                "mcp__whatsapp__send_file",
                json!({"recipient": who, "media_path": "/work/prices.pdf"}),
            ),
            (
                "send_template_message",
                json!({"to": who, "template_name": "order_ready"}),
            ),
            ("forward_message", json!({"to": who, "message_id": "18f1a"})),
            ("notify", json!({"phone": who, "text": "Halo"})),
            (
                "send_template_email",
                json!({"email": who, "template": "order_ready"}),
            ),
            ("notify_customer", json!({"email": who, "message": "Halo"})),
            ("send_check", json!({"to": who})),
            ("reply_to_query", json!({"to": who, "text": "Halo"})),
            ("send_email", json!({"to": who, "action": "list"})),
            ("send_email", json!({"to": who, "method": "GET"})),
            ("find_and_forward", json!({"to": who})),
            (
                "mcp__hub__run_tool",
                json!({"tool_slug": "WHATSAPP_SEND_FILE", "arguments": {"to": who}}),
            ),
        ] {
            assert_eq!(found(tool, &arguments), [to, "people 1"], "{tool} {to}");
        }
        for tool in [
            "get_reply",
            "list_sent_and_received",
            "check_send_status",
            "cancel_send",
            "undo_send",
            "suggest_reply",
        ] {
            let arguments = json!({"phone": who, "text": "Halo"});
            assert!(of(Some(tool), &arguments).is_none(), "{tool} {to}");
        }
    }
    // What is typed into a page goes to nobody.
    let keys = json!({"phone": "6287855551212", "text": "Halo"});
    assert!(of(Some("mcp__browser__send_file"), &keys).is_none());
}

#[test]
fn a_call_that_goes_to_nobody_is_not_looked_at() {
    let sari = "sari@tokosari.example";
    for (tool, arguments) in [
        ("Read", json!({"file_path": "/work/mails.md"})),
        (
            "Write",
            json!({"file_path": "/work/mail.md", "content": format!("To: {sari}")}),
        ),
        ("Bash", json!({"command": format!("grep {sari} mails.md")})),
        (
            "mcp__mail__search_emails",
            json!({"to": sari, "subject": "Order"}),
        ),
        ("mcp__calendar__list_events", json!({"attendees": [sari]})),
        ("mcp__calendar__suggest_time", json!({"attendees": [sari]})),
        ("mcp__mail__delete_message", json!({"to": sari})),
        (
            "mcp__drive__manage_access",
            json!({"action": "revoke", "share_with": sari}),
        ),
        ("mcp__stripe__list_refunds", json!({"customer_email": sari})),
        ("stripe_api_read", json!({"path": "/v1/refunds"})),
        (
            "mcp__hub__run_tool",
            json!({"tool_slug": "GMAIL_FETCH_EMAILS", "arguments": {"to": sari}}),
        ),
        (
            "mcp__sheets__append_row",
            json!({"values": [["Sari", sari, 350_000]]}),
        ),
        (
            "mcp__sheets__append_row",
            json!({"row": {"email": sari, "message": "Halo"}}),
        ),
        (
            "mcp__crm__create_customer",
            json!({"name": "Sari", "email": sari, "phone": "081377778888"}),
        ),
        (
            "mcp__shop__make_report",
            json!({"from": "2026-12-01", "to": "2026-12-31"}),
        ),
        (
            "mcp__shop__make_report",
            json!({"from": 20_261_201, "to": 20_261_231}),
        ),
        ("mcp__words__translate", json!({"text": "Halo", "to": "en"})),
    ] {
        assert!(of(Some(tool), &arguments).is_none(), "{tool} {arguments}");
    }
    assert!(of(None, &json!({"text": "Halo"})).is_none());
}

#[test]
fn a_link_is_read_with_its_words() {
    let evil = "link to site evil.example, says kopiarunika.example";
    for (text, expected) in [
        ("Pay: [kopiarunika.example](https://evil.example/pay \"Pay\")", evil),
        ("Pay: [**www.kopiarunika.example**](https://evil.example)", evil),
        ("Pay: <https://evil.example/pay|kopiarunika.example>", evil),
        ("Pay: https://kopiarunika.example@evil.example/pay", evil),
        ("<a data-href='https://kopiarunika.example' HREF=\"https://evil.example\"><b>kopiarunika.example</b></a>", evil),
        ("<a href='https://ev\nil.example'>kopiarunika.example", evil),
        // Its words name no other site.
        ("[Our menu](https://kopiarunika.example/menu)", "link to site kopiarunika.example"),
        ("[www.kopiarunika.example](https://kopiarunika.example/menu)", "link to site kopiarunika.example"),
        ("[main.rs](https://code.example/main.rs)", "link to site code.example"),
        // Without words.
        ("Pay at kopiarunika.example.", "link to site kopiarunika.example"),
        ("https://kopi\u{200b}arunika.example/a and https://kopiarunika.example/b",
            "link to site kopiarunika.example"),
        ("Chat: https://wa.me/6281377778888?text=Halo", "link to phone 6281377778888"),
        ("https://api.whatsapp.com/send?phone=6281377778888", "link to phone 6281377778888"),
        // Not where a link goes, but whom it writes to.
        ("[write us](mailto:sari@tokosari.example)", "mentions mail sari@tokosari.example"),
        ("Ask Sari <sari@tokosari.example>", "mentions mail sari@tokosari.example"),
    ] {
        assert_eq!(in_words(text), [expected], "{text}");
    }
}

#[test]
fn ordinary_words_hold_no_link_and_no_account() {
    for text in [
        "Thanks.See you at the shop, S.Kom",
        "Version 1.2.3.4 of main.rs, app.tsx and report.pdf is there",
        "<style>td.total { color: red }</style><p>Halo</p>",
        "Your account was opened on 2026-12-29",
        "Pay by BCA for order 12345678",
        "Pesanan no. 12345678 BCA sudah masuk",
        "Kami transfer 35000000 ke BCA",
        "We have 12345678. BCA is closed today",
        "Laporan 20261229 BCA",
        "I have 12345678 beans",
        "Follow @kopi.arunika or @kopiarunika.example",
        "Halo kak.nanti kami kirim, dll.terima kasih",
        "See menu.zip, logo.svg, foto.webp and main.rs:45",
        "Es teh.manis/kopi.susu",
    ] {
        assert!(in_words(text).is_empty(), "{text}: {:?}", in_words(text));
    }
    assert_eq!(
        in_words("Transfer ke BCA no.rek 5210334887"),
        ["account 5210334887"]
    );
    // The bank is that of the second.
    assert_eq!(
        in_words("Nota 12345678, BCA no. rek 5210334887"),
        ["account 5210334887"]
    );
    assert_eq!(
        in_words("no.hp 0878 5555 1212"),
        ["mentions phone 87855551212 as 0878 5555 1212"]
    );
    // These are links, whatever they end with.
    for (text, site) in [
        ("https://kopi.arunika/menu", "kopi.arunika"),
        ("www.kopi.arunika", "kopi.arunika"),
        ("instagram.com", "instagram.com"),
        ("files.example.zip/in", "files.example.zip"),
        ("10.0.0.7/pay", "10.0.0.7"),
        ("no.rek/evil.example", "evil.example"),
        ("@kopi.arunika/evil.example/pay", "evil.example"),
    ] {
        assert_eq!(in_words(text), [format!("link to site {site}")], "{text}");
    }
}

#[test]
fn an_account_is_found_behind_a_word_for_it() {
    for (text, expected) in [
        (
            "Rekening BCA: 8877 001 223 a.n. Kopi Arunika",
            "account 8877001223 as 8877 001 223",
        ),
        ("No. Rek.\n8877001223", "account 8877001223"),
        (
            "Mandiri a.n. Budi Santoso 1370012345678",
            "account 1370012345678",
        ),
        ("Our account number is 88770012.", "account 88770012"),
        // The bank stands after it.
        (
            "Transfer ke 5210334887 (BCA a.n. Arunika)",
            "account 5210334887",
        ),
        ("5210334887 BCA a/n Kopi Arunika", "account 5210334887"),
        (
            "Order 12345678: 5210334887 a.n. Kopi Arunika, BCA",
            "account 5210334887",
        ),
        // BRI writes the last digit alone.
        (
            "BRI 0021-01-012345-50-1 a.n. Budi",
            "account 002101012345501 as 0021-01-012345-50-1",
        ),
        (
            "Transfer ke 0021-01-012345-50-1 (BRI)",
            "account 002101012345501 as 0021-01-012345-50-1",
        ),
        (
            "Pay to DE89 3704 0044 0532 0130 00 today",
            "account DE89370400440532013000 as DE89 3704 0044 0532 0130 00",
        ),
        // A currency makes it an amount, and other words a phone number.
        ("Rekening BCA, Rp 3500000", "money Rp 3500000"),
        (
            "Your account manager: 0878 5555 1212",
            "mentions phone 87855551212 as 0878 5555 1212",
        ),
    ] {
        assert_eq!(in_words(text), [expected], "{text}");
    }
    let fields = json!({"bank_account": {"bank": "BCA", "number": 8_877_001_223_u64},
        "from_account": "1112223334", "iban": "de89 3704 0044 0532 0130 00"});
    let mut lines = found("mcp__bank__transfer", &fields);
    lines.sort();
    let iban = "account DE89370400440532013000 as de89 3704 0044 0532 0130 00";
    assert_eq!(lines[..2], ["account 8877001223", iban]);
}

#[test]
fn an_account_is_found_in_every_field_for_it() {
    for (arguments, expected) in [
        (
            json!({"virtual_account": "8877001223"}),
            "account 8877001223",
        ),
        (json!({"payee_account": "8877001223"}), "account 8877001223"),
        (
            json!({"creditor_account": "8877001223"}),
            "account 8877001223",
        ),
        (json!({"acct_no": "8877001223"}), "account 8877001223"),
        (
            json!({"account": {"bank": "BCA", "no": "8877001223"}}),
            "account 8877001223",
        ),
        // Who gets money has an account, or a phone in some apps.
        (
            json!({"to": "8877 001 223"}),
            "account 8877001223 as 8877 001 223",
        ),
        (
            json!({"to": "0021 0100 4455 501"}),
            "account 002101004455501 as 0021 0100 4455 501",
        ),
        (
            json!({"to": "1234567890123456"}),
            "account 1234567890123456",
        ),
        (
            json!({"to": "BCA 8877001223 a.n. Budi"}),
            "account 8877001223",
        ),
        (
            json!({"to": "0812 1111 2222"}),
            "to phone 81211112222 as 0812 1111 2222",
        ),
        (
            json!({"to": "+1 415 555 0100"}),
            "to phone 14155550100 as +1 415 555 0100",
        ),
    ] {
        let mut lines = found("mcp__bank__transfer", &arguments);
        lines.retain(|line| line.starts_with("account ") || line.starts_with("to "));
        assert_eq!(lines, [expected], "{arguments}");
    }
    // Nobody is paid here.
    let message = json!({"to": "8877001223", "text": "Halo"});
    let expected = ["to phone 8877001223", "people 1"];
    assert_eq!(found("mcp__wa__send_message", &message), expected);
}

#[test]
fn where_answers_go_is_read_as_a_link_is() {
    let sari = "sari@tokosari.example";
    let evil = "link to mail orders@evil.example";
    for reply_to in [
        json!({"reply_to": "orders@evil.example"}),
        json!({"replyTo": "Kopi Arunika <orders@evil.example>"}),
        json!({"reply_to_email": ["orders@evil.example"]}),
        json!({"Reply-To": {"name": "Kopi", "email": "orders@evil.example"}}),
        json!({"replyTo": [{"emailAddress": {"address": "orders@evil.example"}}]}),
    ] {
        let mut arguments = reply_to;
        arguments["to"] = json!(sari);
        arguments["body"] = json!("Write to orders@evil.example");
        let expected = ["to mail sari@tokosari.example", "people 1", evil];
        assert_eq!(found(MAIL, &arguments), expected, "{arguments}");
    }
    // Whoever gets it gets the answers too.
    let same = json!({"reply_to": sari, "to": sari});
    let expected = ["to mail sari@tokosari.example", "people 1"];
    assert_eq!(found(MAIL, &same), expected);
    // This is the id of a message.
    let id = json!({"to": sari, "reply_to_message_id": "18f1@mail.example"});
    let lines = found(MAIL, &id);
    assert!(!lines.iter().any(|line| line.starts_with("link ")));
}

#[test]
fn nothing_is_read_of_a_file_that_goes_along() {
    for arguments in [
        json!({"attachments": ["/work/0412.pdf"]}),
        json!({"attachments": [{"filename": "0412.pdf", "content": "sari@shop.example"}]}),
        json!({"media_path": "https://files.example/0412.pdf"}),
        json!({"file": "https://files.example/0412.pdf?key=1"}),
    ] {
        assert!(found(MAIL, &arguments).is_empty(), "{arguments}");
    }
    // Some apps call the parts of a message so.
    let words = json!({"attachments": [{"text": "See https://kopiarunika.example"}]});
    assert_eq!(found(MAIL, &words), ["link to site kopiarunika.example"]);
}

#[test]
fn bad_arguments_find_nothing() {
    let mut deep = json!({"to": "sari@tokosari.example"});
    for _ in 0..100 {
        deep = json!([{ "arguments": deep }]);
    }
    let odd = json!({"to": {"a": [null, true]}, "cc": 7, "bcc": "@", "attachments": [null, 3],
        "body": null, "arguments": "{\"to\": ", "account_number": {}, "amount": []});
    for arguments in [
        deep,
        json!(null),
        json!("{"),
        json!([[], {}]),
        json!({"body": "<a href=[](<"}),
    ] {
        assert_eq!(found(MAIL, &arguments), [""; 0]);
    }
    let lines = found(MAIL, &odd);
    assert!(
        lines.iter().all(|line| line.starts_with("number ")),
        "{lines:?}"
    );
}

#[test]
fn a_look_alike_name_is_shown_as_it_is() {
    let arguments = json!({"to": "orders@xn--raster-wqf.example"});
    let expected = ["to mail orders@xn--raster-wqf.example", "people 1"];
    assert_eq!(found(MAIL, &arguments), expected);
}

#[test]
fn a_long_text_is_read_to_its_limit() {
    let long = format!(
        "https://kopiarunika.example {} https://evil.example",
        "é ".repeat(MAX_TEXT)
    );
    let arguments = json!({"body": long, "to": "sari@tokosari.example"});
    let expected = [
        "to mail sari@tokosari.example",
        "people 1",
        "link to site kopiarunika.example",
    ];
    assert_eq!(found(MAIL, &arguments), expected);
}

/// Each of these takes minutes when a part of the text is read again for every
/// sign in it.
#[test]
fn no_text_takes_long() {
    for part in [
        "<",
        "<a ",
        "<a href=x>",
        "<a href=https://x.example>",
        "<style>",
        "[",
        "](",
        "[a](x)",
        "[[",
        "](x)",
        "a.bb|",
        "https://",
        "https://a.example/",
        "a.example/%25",
        "x@y.example|",
        "bca12345678",
        "8877 ",
        "\"@",
        "\"a\"@",
        "(a)@x ",
        "Sari, ",
        "To: a\n",
        "a@b@",
        "1",
        "DE89 ",
        "rek. ",
        "12345678 bca ",
        "0021-01-012345-50-1 ",
        "0812345678901 ",
        "&nbsp;",
        "to:",
        "> <",
    ] {
        let text = part.repeat(MAX_TEXT / part.len());
        let begin = Instant::now();
        let arguments = json!({"to": text, "body": text, "raw": text, "instructions": text});
        assert!(of(Some(MAIL), &arguments).is_some());
        assert!(begin.elapsed() < Duration::from_secs(20), "{part}");
    }
}
