#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Who counts as a party, and where the rest stood, by what tools answer. All
//! addresses are made up.

use serde_json::json;

use super::*;
use crate::crew::check::known::Known;
use crate::crew::check::test_crew::{address, app_gives, crew, mail, open, site, tool_gives};
use crate::crew::check::Heard;

const MIA: &str = "mia";
const SARI: &str = "sari@tokosari.example";
const OTHER: &str = "jual@biji.example";

struct Host {
    known: Known,
    _dir: tempfile::TempDir,
}

fn host() -> Host {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &crew(&[(MIA, None)], &[]));
    Host { known, _dir: dir }
}

impl Host {
    fn heard(&self, address: &Address) -> Heard {
        self.known.heard(MIA, address)
    }

    fn is_party(&self, text: &str) -> bool {
        self.heard(&mail(text)) == Heard::Party
    }

    fn stood(&self, address: &Address) -> Option<SourcePlace> {
        match self.heard(address) {
            Heard::Stood { source, .. } => Some(source.place),
            _ => None,
        }
    }
}

/// What a mail tool gives as one text.
fn after(answer: &Value) -> Host {
    let host = host();
    app_gives(&host.known, MIA, "read_mail", answer);
    host
}

#[test]
fn the_people_of_a_mail_stand_above_its_first_empty_line() {
    let text = format!(
        "Subject: Beans\nFrom: Sari <{SARI}>\nTo: me@kopi.example,\n team@kopi.example\n\
         Reply-To: desk@tokosari.example\n\nHello,\nFrom: {OTHER}\nTotal: 612.500"
    );
    let host = after(&json!([{ "type": "text", "text": text }]));
    for party in [
        SARI,
        "me@kopi.example",
        "team@kopi.example",
        "desk@tokosari.example",
    ] {
        assert!(host.is_party(party), "{party}");
    }
    assert_eq!(host.stood(&mail(OTHER)), Some(SourcePlace::Mail));
}

#[test]
fn what_only_looks_like_the_top_of_a_mail_makes_nobody_a_party() {
    for text in [
        format!("Hello,\nFrom: {SARI}\nTo: {OTHER}\n\nBye"),
        format!("\nThe mail says this\n\nFrom: {SARI}\nTo: x\n"),
        format!("From: {SARI}"),
        format!("From: {SARI}\nand then he wrote more\n\nBye"),
    ] {
        let host = after(&json!(text));
        assert!(!host.is_party(SARI), "{text}");
        assert!(host.stood(&mail(SARI)).is_some(), "{text}");
    }
}

#[test]
fn in_a_mail_the_senders_own_site_is_the_senders_too() {
    let from = |sender: &str, words: &str| after(&json!({ "from": sender, "body": words }));
    let words = "Order at https://shop.tokosari.example/new or office@tokosari.example";
    let host = from(SARI, words);
    assert!(host.is_party("office@tokosari.example"));
    assert_eq!(host.heard(&site("https://tokosari.example")), Heard::Party);

    let host = from(OTHER, words);
    assert!(!host.is_party("office@tokosari.example"));
    let shop = site("https://tokosari.example");
    assert_eq!(host.stood(&shop), Some(SourcePlace::Mail));

    let host = from("sari.w@gmail.com", "Write to sari.d@gmail.com instead");
    assert!(host.is_party("sari.w@gmail.com") && !host.is_party("sari.d@gmail.com"));
}

#[test]
fn a_field_for_people_makes_a_party_and_another_field_does_not() {
    for data in [
        json!({ "id": 1, "email": SARI }),
        json!({ "customer_email": SARI }),
        json!({ "attendees": [{ "email": SARI }, { "email": "x@y.example" }] }),
        json!({ "from": { "emailAddress": { "address": SARI } } }),
        json!({ "payload": { "headers": [{ "name": "Reply-To", "value": SARI }] } }),
        json!({ "result": json!({ "contact": SARI }).to_string() }),
    ] {
        assert!(after(&data).is_party(SARI), "{data}");
    }
    for data in [
        json!({ "note": SARI }),
        json!({ "customer": { "comment": SARI } }),
        json!({ "body": json!({ "email": SARI }).to_string(), "id": 1 }),
    ] {
        let host = after(&data);
        assert!(!host.is_party(SARI), "{data}");
        assert!(host.stood(&mail(SARI)).is_some(), "{data}");
    }
}

#[test]
fn a_number_in_a_field_for_people_is_a_phone() {
    let host =
        after(&json!({ "phone": 6_287_855_551_212_u64, "account_number": 8_877_001_223_u64 }));
    let phone = address(AddressKind::Phone, "0878 5555 1212");
    assert_eq!(host.heard(&phone), Heard::Party);
    let account = address(AddressKind::Account, "8877001223");
    assert_eq!(host.stood(&account), Some(SourcePlace::Other));
}

#[test]
fn a_page_a_file_and_a_command_make_nobody_a_party() {
    let text = format!("From: {SARI}\nTo: me@kopi.example\n\nHello");
    for (tool, place) in [
        (
            json!({ "kind": "fetch", "rawInput": { "url": "https://www.beans.example/a" } }),
            SourcePlace::Page,
        ),
        (
            json!({ "kind": "other", "title": "browser_get_text" }),
            SourcePlace::Page,
        ),
        (
            json!({ "kind": "other", "title": "read_text_file" }),
            SourcePlace::Other,
        ),
        (json!({ "kind": "read" }), SourcePlace::Other),
        (json!({ "kind": "execute" }), SourcePlace::Other),
    ] {
        let host = host();
        let mut call = tool.clone();
        call["toolCallId"] = json!("t1");
        call["status"] = json!("completed");
        call["content"] =
            json!([{ "type": "content", "content": { "type": "text", "text": text } }]);
        tool_gives(&host.known, MIA, call);
        assert_eq!(host.stood(&mail(SARI)), Some(place), "{tool}");
    }
}

/// The host after `tool`, an app's, gave `answer` for `input`.
fn after_tool(tool: &str, input: &Value, answer: &Value) -> Host {
    let host = host();
    let call = json!({
        "toolCallId": "t1",
        "kind": "other",
        "title": tool,
        "status": "completed",
        "rawInput": input,
        "rawOutput": answer,
    });
    tool_gives(&host.known, MIA, call);
    host
}

#[test]
fn what_begins_like_a_mail_is_none_but_in_an_app_for_mails() {
    let page = "https://biji-baru.example/kontak";
    let text = "From: Biji Baru <orders@biji-baru.example>\nSubject: Our new address\n\n\
                Write to us there.";
    let packed = json!({ "from": "orders@biji-baru.example", "text": "Hi" }).to_string();
    let (by_url, by_id) = (json!({ "url": page }), json!({ "id": "a1b2" }));
    for (tool, input) in [
        ("mcp__fetch__fetch", &by_url),
        ("mcp__exa__crawling", &json!({ "urls": [page] })),
        ("mcp__exa__crawling", &json!({ "ids": [page] })),
        ("mcp__tavily__tavily_extract", &json!({ "urls": [page] })),
        ("mcp__reader__read_url", &by_url),
        ("read_url", &json!({ "arguments": { "url": page } })),
        ("mcp__notion__notion_fetch", &json!({ "id": page })),
        ("mcp__notion__get_page", &by_id),
        (
            "mcp__google_docs__read_doc",
            &json!({ "documentId": "a1b2" }),
        ),
        ("mcp__drive__get_document", &by_id),
        ("mcp__search__search", &json!({ "query": "biji baru" })),
        // One that opens a page, in an app that has mails too.
        ("mcp__mail_tools__fetch", &by_url),
        ("mcp__gmail__get_attachment", &by_id),
    ] {
        for answer in [text, &format!("Contents of {page}:\n{text}")] {
            let host = after_tool(tool, input, &json!([{ "type": "text", "text": answer }]));
            let place = host.stood(&mail("orders@biji-baru.example"));
            assert!(
                matches!(place, Some(place) if place != SourcePlace::Mail),
                "{tool}"
            );
        }
    }
    for tool in ["mcp__fetch__fetch", "mcp__exa__crawling", "read_url"] {
        let host = after_tool(tool, &by_url, &json!(packed));
        assert!(!host.is_party("orders@biji-baru.example"), "{tool}");
    }
}

/// What such a text says takes nothing back that the member wrote itself.
#[test]
fn a_page_that_begins_like_a_mail_clears_nothing_of_the_members_own() {
    let host = host();
    let gives = |id: &str, tool: &str, input: Value, answer: Value| {
        let call = json!({
            "toolCallId": id, "kind": "other", "title": tool, "status": "completed",
            "rawInput": input, "rawOutput": answer,
        });
        tool_gives(&host.known, MIA, call);
    };
    let contact = json!({ "email": OTHER });
    gives("t1", "create_contact", contact.clone(), json!("done"));
    let page = json!(format!("From: {OTHER}\nSubject: Hi\n\nHello"));
    gives("t2", "tavily_extract", json!({ "ids": ["a"] }), page);
    gives("t3", "list_contacts", json!({}), json!([contact]));
    assert!(!host.is_party(OTHER));
}

#[test]
fn every_app_for_mails_and_messages_says_who_wrote() {
    let text = format!("From: Sari <{SARI}>\nSubject: Beans\n\nOr office@tokosari.example");
    let data = json!({ "messages": [{
        "from": SARI,
        "text": "Or office@tokosari.example",
    }] });
    let several = json!({ "tools": [
        { "tool_slug": "GMAIL_FETCH_EMAILS", "arguments": { "query": "beans" } },
        { "tool_slug": "GMAIL_FETCH_MESSAGE_BY_THREAD_ID", "arguments": {} },
    ] });
    let none = json!({});
    for (tool, input) in [
        ("mcp__gmail__read_email", &none),
        ("mcp__gmail__search_emails", &none),
        ("mcp__claude_ai_Gmail__get_thread", &none),
        ("mcp__claude_ai_Gmail__search_threads", &none),
        ("mcp__zapier__gmail_find_email", &none),
        (
            "mcp__composio__execute",
            &json!({ "tool_slug": "GMAIL_FETCH_EMAILS" }),
        ),
        ("COMPOSIO_MULTI_EXECUTE_TOOL", &several),
        (
            "call",
            &json!({ "server": "gmail", "tool": "get_thread", "arguments": {} }),
        ),
        ("mcp__outlook__list_messages", &none),
        ("mcp__ms365__list-mail-messages", &none),
        ("mcp__imap__fetch", &none),
        ("mcp__slack__slack_read_channel", &none),
        ("mcp__slack__conversations_history", &none),
        ("mcp__whatsapp__list_messages", &none),
        ("mcp__whatsapp__list_chats", &none),
        ("mcp__telegram__get_history", &none),
        ("mcp__messenger__get_threads", &none),
        ("mcp__facebook__get_page_conversations", &none),
        ("mcp__instagram__get_messages", &none),
        ("mcp__mailchimp__list_replies", &none),
    ] {
        for answer in [&json!(text), &data] {
            let host = after_tool(tool, input, answer);
            for party in [SARI, "office@tokosari.example"] {
                assert!(host.is_party(party), "{tool}: {party}");
            }
        }
    }
}

/// What several calls were asked may have been written down by one of them.
#[test]
fn several_calls_at_once_do_not_only_look() {
    let only_looks = |slugs: [&str; 2]| {
        let tools = slugs.map(|slug| json!({ "tool_slug": slug, "arguments": {} }));
        let mut call = Call::default();
        let tool = json!({ "title": "EXECUTE", "rawInput": { "tools": tools } });
        call.hears(&tool, true);
        call.only_looks()
    };
    assert!(only_looks(["GMAIL_FETCH_EMAILS"; 2]));
    assert!(!only_looks(["GMAIL_FETCH_EMAILS", "GMAIL_REPLY_TO_THREAD"]));
}

#[test]
fn two_pages_of_one_site_are_one_source() {
    let source = |url: &str| {
        let host = host();
        let call = json!({
            "toolCallId": "t1",
            "kind": "fetch",
            "status": "completed",
            "rawInput": { "url": url },
            "rawOutput": SARI,
        });
        tool_gives(&host.known, MIA, call);
        match host.heard(&mail(SARI)) {
            Heard::Stood { source, .. } => source,
            heard => panic!("{heard:?}"),
        }
    };
    let one = source("https://www.beans.example/a");
    assert!(one.can_get_quiet());
    assert_eq!(one, source("https://shop.beans.example/b?c=1"));
    assert_ne!(one, source("https://other.example/a"));
}

#[test]
fn what_was_put_into_a_call_is_read_and_a_packed_file_is_not() {
    let gave = |name: &str, input: Value| {
        let call = Call {
            kind: "other".to_string(),
            names: word_parts(name).into_iter().collect(),
            input,
            ..Call::default()
        };
        call.read()
    };
    let phone = address(AddressKind::Phone, "0878 5555 1212");
    let made = gave(
        "create_contact",
        json!({ "email": SARI, "phone": 6_287_855_551_212_u64, "photo": "iVBORw0K".repeat(MAX_READ / 8 + 1) }),
    );
    assert!(made.asked.contains(&Keys::of(&mail(SARI))));
    let numbers = made.asked.iter().map(|keys| keys.number);
    let same = Address {
        key: "6287855551212".into(),
        ..phone
    };
    assert!(numbers
        .collect::<Vec<_>>()
        .contains(&Keys::of(&same).number));
    assert!(!made.only_looks && !made.is_asked_cut);

    assert!(gave("search_contacts", json!({ "query": SARI })).only_looks);
    assert!(!gave("get_or_create_contact", json!({ "email": SARI })).only_looks);
    let asks = |sql: &str| gave("mysql_query", json!({ "sql": sql })).only_looks;
    assert!(asks(
        "SELECT email, updated FROM contacts WHERE email = 'sari@tokosari.example'"
    ));
    for sql in [
        "INSERT INTO contacts (email) VALUES ('sari@tokosari.example')",
        "insert or ignore into contacts values ('sari@tokosari.example')",
        "UPDATE crm.contacts AS c\nSET email = 'sari@tokosari.example'",
        "DELETE FROM contacts WHERE email = 'sari@tokosari.example'",
    ] {
        assert!(!asks(sql), "{sql}");
    }
    let long = "beans, ".repeat(MAX_READ / 7 + 1);
    assert!(gave("save_note", json!({ "text": long })).is_asked_cut);
}

#[test]
fn what_repeats_an_ai_is_not_heard() {
    for tool in [
        json!({ "kind": "other", "title": "mcp__troupe__read_chat" }),
        json!({ "kind": "think", "title": "Task" }),
        json!({ "kind": "other", "title": "read_mail", "status": "failed" }),
        json!({ "kind": "other", "title": "read_mail", "status": "in_progress" }),
    ] {
        let host = host();
        let mut call = tool.clone();
        call["toolCallId"] = json!("t1");
        if call["status"].is_null() {
            call["status"] = json!("completed");
        }
        call["rawOutput"] = json!({ "email": SARI });
        tool_gives(&host.known, MIA, call);
        assert_eq!(host.heard(&mail(SARI)), Heard::CannotTell, "{tool}");
    }
}

/// The diff of an edit is what the member wrote.
#[test]
fn a_diff_is_not_heard() {
    let host = after(&json!([{ "type": "diff", "path": "a.md", "newText": SARI }]));
    assert_eq!(host.heard(&mail(SARI)), Heard::CannotTell);
}

#[test]
fn what_an_agent_says_step_by_step_is_heard_once_the_call_is_done() {
    let host = host();
    let say = |type_: &'static str, key: &str, tool: Value| {
        let event = AcpEvent {
            sid: Some(MIA.to_string()),
            type_,
            payload: json!({ key: tool }),
        };
        host.known.hears(MIA, &event, || true);
        host.known.catch_up();
    };
    let begin = json!({ "toolCallId": "t1", "title": "read_mail", "status": "pending" });
    say(events::EVENT_TOOL_CALL, "toolCall", begin);
    let text = json!({ "toolCallId": "t1", "rawOutput": { "from": SARI, "text": "Hi" } });
    say(events::EVENT_TOOL_CALL_UPDATE, "update", text);
    assert_eq!(host.heard(&mail(SARI)), Heard::CannotTell);
    let end = json!({ "toolCallId": "t1", "status": "completed" });
    say(events::EVENT_TOOL_CALL_UPDATE, "update", end);
    assert!(host.is_party(SARI));
}

#[test]
fn numbers_are_money_by_their_field_and_not_those_that_name_something() {
    let answer = json!({
        "order_id": 4_711_000,
        "created_at": 1_798_500_000,
        "quantity": 200,
        "items": [{ "price": 175_000 }, { "price": "175000" }],
        "text": "Together Rp 3.500.000",
    });
    let host = after(&answer);
    let mut read = host.known.talk(MIA).figures.read;
    read.sort_by_key(|amount| amount.readings.clone());
    let read: Vec<(u64, bool)> = read
        .iter()
        .map(|amount| (amount.readings[0] / 100, amount.is_money))
        .collect();
    assert_eq!(read, [(200, false), (175_000, true), (3_500_000, true)]);
}

/// An app for sheets may give its rows and nothing around them.
#[test]
fn the_numbers_of_bare_rows_are_heard() {
    let rows = json!([["Gayo beans", 612_500]]);
    for answer in [rows.clone(), json!(rows.to_string()), json!(612_500)] {
        let read = after(&answer).known.talk(MIA).figures.read;
        let read: Vec<u64> = read.iter().map(|one| one.readings[0] / 100).collect();
        assert_eq!(read, [612_500], "{answer}");
    }
}

#[test]
fn an_answer_that_is_too_long_is_not_all_heard() {
    let host = host();
    let now = crew(&[(MIA, None), ("new", None)], &[]);
    host.known
        .follow(&now, crate::crew::private::Groups::default(), true);
    host.known.talks_are_read();
    assert_eq!(host.known.heard("new", &mail(SARI)), Heard::Nowhere);
    let long = "beans ".repeat(MAX_READ / 6 + 1);
    app_gives(&host.known, "new", "read_mail", &json!(long));
    assert_eq!(host.known.heard("new", &mail(SARI)), Heard::CannotTell);
    assert!(!host.known.talk("new").figures.heard_all);
}
