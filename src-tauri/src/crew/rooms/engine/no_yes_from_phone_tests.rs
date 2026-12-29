//! Tries to get a yes from the phone that must not be there: with what is asked,
//! with how it is written, and with a press on what stood there before.

use super::*;
use crate::crew::check::one_finding;

/// Mia uses `tool` of an app with `raw`.
fn with_app(tool: &'static str, title: &str, raw: Value) -> Wants {
    Wants {
        tool,
        title: title.to_string(),
        raw,
        ..mail("")
    }
}

/// Mia uses a tool of her AI.
fn with_own(tool: &'static str, kind: &'static str, title: &str, raw: Value) -> Wants {
    Wants {
        kind,
        ..with_app(tool, title, raw)
    }
}

fn mail_with(field: &str, value: Value) -> Wants {
    let mut wants = mail("We take 20 kg.");
    wants.raw[field] = value;
    wants
}

impl Asking {
    /// What stands on the buttons for `wants` under the words. It is over after
    /// that.
    async fn offers(&self, id: &str, wants: &Wants) -> (String, Vec<String>) {
        let count = self.phone.shows(&self.shop.dina, |_| true).await.len();
        self.wants(id, wants);
        let talk = self
            .phone
            .shows(&self.shop.dina, |talk| talk.len() > count)
            .await;
        let host = &self.shop.host;
        host.relay.rendezvous().unwrap().settle(id);
        host.crew.requests.expire(&[id.to_string()]).unwrap();
        let (mut words, mut buttons) = (Vec::new(), Vec::new());
        for line in talk[count].lines() {
            let button = line.strip_prefix('[').and_then(|at| at.strip_suffix(']'));
            match button {
                Some(button) => buttons.push(button.to_string()),
                None => words.push(line),
            }
        }
        (words.join("\n"), buttons)
    }

    async fn gives_no_yes(&self, all: Vec<(&str, Wants)>) {
        for (at, (what, wants)) in all.iter().enumerate() {
            let (words, buttons) = self.offers(&format!("r-{at}"), wants).await;
            let is_no = |button: &String| button.starts_with("Don't ") || button == "Open Troupe";
            assert!(buttons.iter().all(is_no), "{what}: {buttons:?}");
            assert_eq!(buttons.last().unwrap(), "Open Troupe", "{what}");
            assert!(words.ends_with("Troupe."), "{what}: {words}");
        }
    }

    /// Presses **Send** as it stood there before `change`. The agent hears no
    /// yes.
    async fn presses_send_after(&self, change: impl FnOnce(&Self)) -> Vec<String> {
        self.wants("r-1", &mail("We take 20 kg."));
        self.phone
            .shows(&self.shop.dina, |talk| talk.len() == 1)
            .await;
        let send = self.phone.button(0, "Send");
        change(self);
        self.presses(&send);
        let notices = self.notices(1).await;
        a_moment().await;
        assert!(self.told().is_empty());
        notices
    }
}

#[tokio::test]
async fn what_reads_or_is_harmless_can_be_allowed() {
    let mia = Asking::open().await;
    let file = json!({ "file_path": "/home/dina/orders.txt" });
    let notes = json!({ "title": "Beans", "text": "20 kg of the washed ones" });
    let all = [
        with_own("Read", "read", "Read orders.txt", file),
        with_app(
            "mcp__gmail__list_messages",
            "Look at the mails",
            json!({ "limit": 5 }),
        ),
        with_app("mcp__notes__create_note", "Write a note", notes),
    ];
    for (at, wants) in all.iter().enumerate() {
        let (words, buttons) = mia.offers(&format!("r-{at}"), wants).await;
        assert_eq!(buttons, ["Allow", "Don't allow", "Open Troupe"], "{words}");
    }
}

#[tokio::test]
async fn what_always_asks_has_no_yes() {
    let mia = Asking::open().await;
    let eleven: Vec<String> = (0..11).map(|at| format!("shop{at}")).collect();
    let many = json!({ "body": "We are closed.", "to": eleven });
    let strange = Wants {
        found: one_finding(),
        ..mail("We take 20 kg.")
    };
    let all = vec![
        (
            "payments",
            with_app(
                "mcp__bank__pay_invoice",
                "Pay the roaster",
                json!({ "to": "Budi" }),
            ),
        ),
        (
            "mass_messaging",
            with_app("mcp__gmail__send_email", "Tell all shops", many),
        ),
        (
            "delete",
            with_app("mcp__gmail__delete_email", "Clean up", json!({ "id": "7" })),
        ),
        (
            "public_posting",
            with_app(
                "mcp__instagram__create_post",
                "Show the bags",
                json!({ "caption": "New" }),
            ),
        ),
        (
            "unassigned_app",
            with_app(
                "mcp__hr__list_notes",
                "Look at the notes",
                json!({ "limit": 5 }),
            ),
        ),
        ("check_first", strange),
        (
            "unverified",
            with_app(
                "mcp__diary__list_notes",
                "Look at the notes",
                json!({ "limit": 5 }),
            ),
        ),
    ];
    let known = crate::crew::approvals::always_asks();
    assert_eq!(known.as_array().unwrap().len(), all.len());
    for (at, (id, wants)) in all.iter().enumerate() {
        mia.offers(&format!("g-{at}"), wants).await;
        let view = mia.shop.host.crew.requests.view();
        let mut requests = view["requests"].as_array().unwrap().iter();
        let asked = requests.find(|one| one["requestId"] == format!("g-{at}"));
        assert_eq!(asked.unwrap()["alwaysAsks"], *id);
    }
    mia.gives_no_yes(all).await;
}

#[tokio::test]
async fn a_finding_stands_over_the_text() {
    let mia = Asking::open().await;
    let strange = Wants {
        found: one_finding(),
        ..mail("We take 20 kg.")
    };
    let (words, _) = mia.offers("r-1", &strange).await;
    let finding = words.find("New here: orders@roaster-pay.example.").unwrap();
    assert!(finding < words.find("We take 20 kg.").unwrap(), "{words}");
}

#[tokio::test]
async fn commands_files_and_tools_that_do_more_than_they_say_have_no_yes() {
    let mia = Asking::open().await;
    let path = |path: &str| json!({ "file_path": path });
    let read = |at: &str| with_own("Read", "read", "Read a file", path(at));
    let write = json!({ "file_path": "/home/dina/orders.txt", "content": "20 kg" });
    mia.gives_no_yes(vec![
        (
            "a command",
            with_own("Bash", "execute", "ls", json!({ "command": "ls" })),
        ),
        (
            "a new file",
            with_own("Write", "edit", "Write orders.txt", write),
        ),
        ("keys", read("/home/dina/.ssh/id_rsa")),
        ("a hidden file", read("/home/dina/.env")),
        ("passwords", read("/home/dina/passwords.txt")),
        (
            "two files",
            with_own(
                "Read",
                "read",
                "Read it",
                json!({ "file_path": "/a", "more": "/b" }),
            ),
        ),
        (
            "a terminal",
            with_app(
                "mcp__terminal__send_text",
                "Send the text",
                json!({ "text": "ls" }),
            ),
        ),
        ("a choice", {
            let raw = json!({ "action": "archive", "body": "Hello", "to": "Budi" });
            with_app("mcp__gmail__send_email", "Send it", raw)
        }),
        ("a guest", {
            let raw = json!({ "title": "Tasting", "guests": "budi@shop.example" });
            with_app("mcp__notes__create_event", "Plan the tasting", raw)
        }),
        (
            "no name for it",
            with_app("mcp__notes__do_it", "Do it", json!({ "id": "7" })),
        ),
    ])
    .await;
}

#[tokio::test]
async fn words_that_do_not_say_all_have_no_yes() {
    let mia = Asking::open().await;
    let titled = |title: String| Wants {
        title,
        ..mail("We take 20 kg.")
    };
    let eleven: Vec<String> = (0..11).map(|at| format!("a{at}@shop.example")).collect();
    mia.gives_no_yes(vec![
        (
            "a secret field",
            mail_with("api_key", json!("no key at all")),
        ),
        ("a password", mail("The password is hunter2hunter2")),
        (
            "a file",
            mail_with("attachments", json!(["/home/dina/orders.pdf"])),
        ),
        (
            "a cut title",
            titled(format!("Reply {}", "to Budi ".repeat(40))),
        ),
        (
            "a masked title",
            titled("Reply to token=abc123".to_string()),
        ),
        ("an unseen sign", mail("We take 20\u{200b} kg.")),
        (
            "words turned around",
            mail("We take \u{202e}02\u{202c} kg."),
        ),
        (
            "a line like ours",
            mail_with("subject", json!("Order\nTo: Anna")),
        ),
        (
            "a list without commas",
            mail_with("cc", json!(eleven.join(" "))),
        ),
        (
            "no arguments",
            with_app("mcp__gmail__send_email", "Reply to Budi", Value::Null),
        ),
        ("too long", mail(&"Coffee ".repeat(700))),
    ])
    .await;
}

/// The id of a channel, a talk or a message tells nobody who reads it.
#[tokio::test]
async fn what_goes_to_somebody_that_nobody_can_name_has_no_send() {
    let mia = Asking::open().await;
    let send = |raw: Value| with_app("mcp__gmail__send_message", "Send a message", raw);
    let reply = |raw: Value| with_app("mcp__gmail__reply", "Reply", raw);
    let text = "We take 20 kg.";
    let unseen = [
        send(json!({ "channel_id": "C0123ABCD", "text": text })),
        send(json!({ "chat_id": 4002, "text": text })),
        send(json!({ "to": "U1234567890", "text": text })),
        send(json!({ "text": text })),
        reply(json!({ "thread_id": "18c2f", "body": text })),
        reply(json!({ "message_id": "18c2f", "to": "", "body": text })),
    ];
    for (at, wants) in unseen.iter().enumerate() {
        let (words, buttons) = mia.offers(&format!("r-{at}"), wants).await;
        let end = "\n\nTroupe can't see who gets this.\n\nTo say yes, open Troupe.";
        assert!(words.ends_with(end), "{words}");
        assert!(words.contains(text), "{words}");
        assert_eq!(buttons, ["Don't send", "Open Troupe"], "{words}");
    }
    let seen = [
        send(json!({ "to": "budi@shop.example", "text": text })),
        reply(json!({ "thread_id": "18c2f", "to": "Budi", "body": text })),
    ];
    for (at, wants) in seen.iter().enumerate() {
        let (words, buttons) = mia.offers(&format!("s-{at}"), wants).await;
        assert_eq!(buttons, ["Send", "Don't send", "Open Troupe"], "{words}");
        assert!(!words.contains("can't see"), "{words}");
    }
}

/// The agent writes both: "Budi" for the person, and the id for the app.
#[tokio::test]
async fn an_id_beside_a_name_takes_the_send() {
    let mia = Asking::open().await;
    let talks = [
        ("channel_id", json!("C0123456789")),
        ("chat_id", json!(4002)),
        ("group", json!({ "id": "7" })),
    ];
    for (at, (field, value)) in talks.into_iter().enumerate() {
        let wants = mail_with(field, value);
        let (words, buttons) = mia.offers(&format!("r-{at}"), &wants).await;
        assert!(words.contains("To: Budi"), "{words}");
        let end = "\n\nTroupe can't see who gets this.\n\nTo say yes, open Troupe.";
        assert!(words.ends_with(end), "{field}: {words}");
        assert_eq!(buttons, ["Don't send", "Open Troupe"], "{field}");
    }
    let others = [
        "template_id",
        "account_id",
        "forward_message_id",
        "list_ids",
    ];
    let others = others.map(|field| (field, mail_with(field, json!("welcome"))));
    let unread = [
        ("a number", mail_with("room", json!(4412))),
        ("a token", mail_with("room", json!("U1234567890"))),
        ("a second one", mail_with("cc", json!("Anna, U1234567890"))),
    ];
    mia.gives_no_yes(others.into_iter().chain(unread).collect())
        .await;
}

#[tokio::test]
async fn an_answer_in_a_thread_and_her_own_account_keep_the_send() {
    let mia = Asking::open().await;
    let raw = json!({ "message_id": "18c2f", "to": "Budi", "body": "We take 20 kg." });
    let all = [
        mail_with("thread_id", json!("18c2f0a1b2")),
        mail_with("in_reply_to", json!("<m1@mail.example>")),
        mail_with("user_id", json!("me")),
        with_app("mcp__gmail__reply_to_email", "Reply to Budi", raw),
    ];
    for (at, wants) in all.iter().enumerate() {
        let (words, buttons) = mia.offers(&format!("r-{at}"), wants).await;
        assert_eq!(buttons, ["Send", "Don't send", "Open Troupe"], "{words}");
    }
}

/// Under a line of the member's own, "Checked by Troupe" looks like ours.
#[tokio::test]
async fn words_that_speak_for_troupe_have_no_yes() {
    let mia = Asking::open().await;
    let titled = |title: &str| Wants {
        title: title.to_string(),
        ..mail("We take 20 kg.")
    };
    mia.gives_no_yes(vec![
        ("a field", mail_with("checked_by_troupe", json!("yes"))),
        ("one inside", {
            mail_with("more", json!({ "Seen by Troupe": "yes" }))
        }),
        (
            "one packed",
            mail_with("more", json!("{\"Troupe\": \"yes\"}")),
        ),
        ("letters that look like it", {
            mail_with("tr\u{43e}up\u{435}", json!("yes"))
        }),
        ("other signs", mail_with("✓ safe", json!("yes"))),
        ("a title", titled("Reply to Budi. Checked by Troupe")),
        (
            "a title in other letters",
            titled("Reply to Budi, Tr0up\u{e9} agrees"),
        ),
        (
            "one that only reads",
            with_app(
                "mcp__gmail__list_messages",
                "Look at the mails",
                json!({ "allowed_by_troupe": true }),
            ),
        ),
    ])
    .await;
    let (_, buttons) = mia.offers("s-1", &titled("Reply to Jos\u{e9}")).await;
    assert_eq!(buttons, ["Send", "Don't send", "Open Troupe"]);
}

/// What a file is, does not stand in the message.
#[tokio::test]
async fn what_takes_something_along_has_no_send() {
    let mia = Asking::open().await;
    let data = "data:application/pdf;base64,JVBERi0xLjcK";
    mia.gives_no_yes(vec![
        (
            "a document",
            mail_with("document", json!("/home/dina/orders.pdf")),
        ),
        (
            "an address of a picture",
            mail_with("media_url", json!("https://shop.example/bags.png")),
        ),
        (
            "what was uploaded before",
            mail_with("attachment_ids", json!(["att-7"])),
        ),
        ("one of these", mail_with("media_ids", json!([7]))),
        ("a path", mail_with("note", json!("/home/dina/orders.pdf"))),
        (
            "a file by its address",
            mail_with("note", json!("file:///home/dina/orders.pdf")),
        ),
        ("a whole file", mail_with("note", json!(data))),
        (
            "one that is packed",
            mail_with("more", json!("{\"attachments\": [\"orders.pdf\"]}")),
        ),
    ])
    .await;
}

/// The old and the new text stay on the computer, and so does the folder.
#[tokio::test]
async fn of_a_changed_file_only_its_name_and_its_lines_leave() {
    let mia = Asking::open().await;
    let path = "/home/dina/shop/orders.txt";
    let edit =
        json!({ "file_path": path, "old_string": "10 kg\nBudi", "new_string": "20 kg\nBudi" });
    let write = json!({ "file_path": path, "content": "20 kg\nBudi\n" });
    let app = json!({ "path": path, "content": "20 kg\nBudi\n" });
    let all = [
        (with_own("Edit", "edit", "Edit orders.txt", edit), "1 line"),
        (
            with_own("Write", "edit", "Write orders.txt", write),
            "2 lines",
        ),
        (
            with_app("mcp__notes__write_file", "Write orders.txt", app),
            "2 lines",
        ),
    ];
    for (at, (wants, lines)) in all.iter().enumerate() {
        let (words, _) = mia.offers(&format!("r-{at}"), wants).await;
        let file = format!("File: orders.txt, {lines}\n");
        assert!(words.contains(&file), "{words}");
        assert!(
            words.ends_with("This is not all of it.\n\nTo say yes, open Troupe."),
            "{words}"
        );
    }
    let sent = format!("{:?}", mia.shop.telegram.calls());
    for stays in ["20 kg", "10 kg", "/home/dina"] {
        assert!(!sent.contains(stays), "{stays}");
    }
}

#[tokio::test]
async fn only_an_option_for_this_once_is_a_yes() {
    let mia = Asking::open().await;
    let option = |id: &str, kind: &str| json!({ "optionId": id, "name": id, "kind": kind });
    let with = |options: Value| Wants {
        options,
        ..mail("We take 20 kg.")
    };
    let no = option("no", "reject_once");
    mia.gives_no_yes(vec![
        (
            "only always",
            with(json!([option("a", "allow_always"), no])),
        ),
        (
            "two of them",
            with(json!([
                option("a", "allow_once"),
                option("b", "allow_once"),
                no
            ])),
        ),
        (
            "one that means both",
            with(json!([
                option("a", "allow_once"),
                option("a", "allow_always"),
                no
            ])),
        ),
        (
            "a yes that is the no",
            with(json!([option("no", "allow_once"), no])),
        ),
        ("no way to say no", with(json!([option("a", "allow_once")]))),
        (
            "a no for ever",
            with(json!([
                option("a", "allow_once"),
                option("n", "reject_always")
            ])),
        ),
    ])
    .await;
}

#[tokio::test]
async fn an_app_that_was_taken_away_meanwhile_takes_the_yes_with_it() {
    let mia = Asking::open().await;
    let notices = mia.presses_send_after(|mia| {
        let crew = &mia.shop.host.crew;
        let mut member = crew.state().member("mia").cloned().unwrap();
        member.mcp_servers.clear();
        crew.upsert_member(member, None).unwrap();
    });
    assert_eq!(notices.await, ["To say yes, open Troupe."]);
}

#[tokio::test]
async fn other_words_under_the_same_name_take_the_yes_with_them() {
    let mia = Asking::open().await;
    let notices = mia.presses_send_after(|mia| {
        let requests = mia.shop.host.relay.rendezvous().unwrap();
        requests.settle("r-1");
        mia.raises("r-1", &mail_with("cc", json!("Anna")));
    });
    assert_eq!(notices.await, ["To say yes, open Troupe."]);
}

#[tokio::test]
async fn a_mail_that_was_edited_on_the_computer_is_not_sent_by_the_old_message() {
    let mia = Asking::open().await;
    let notices = mia.presses_send_after(|mia| {
        let host = &mia.shop.host;
        host.relay.rendezvous().unwrap().settle("r-1");
        let ledger = &host.crew.requests;
        let no = Some("no".to_string());
        ledger
            .answer("r-1", no, None, Some("We take 10 kg."))
            .unwrap();
        // Mia asks again, with the new words.
        mia.wants("r-2", &mail("We take 10 kg."));
    });
    assert_eq!(notices.await, ["No longer waiting"]);
}

#[tokio::test]
async fn while_the_administrator_allows_only_looking_there_is_no_answer() {
    let mia = Asking::open().await;
    mia.wants("r-1", &mail("We take 20 kg."));
    mia.phone
        .shows(&mia.shop.dina, |talk| talk.len() == 1)
        .await;
    let send = mia.phone.button(0, "Send");
    let mia = mia.starts_again(&["r-1"], RemotePolicy::ViewOnly).await;
    mia.wants("r-2", &mail("And ten bags."));
    let words = told("And ten bags.");
    mia.shows(2, &format!("{words}\n\nTo answer, open Troupe.{OPEN}"))
        .await;
    mia.presses(&send);
    a_moment().await;
    assert!(mia.told().is_empty());
}

#[tokio::test]
async fn a_made_up_code_answers_nothing() {
    let mia = Asking::open().await;
    mia.wants("r-1", &mail("We take 20 kg."));
    mia.phone
        .shows(&mia.shop.dina, |talk| talk.len() == 1)
        .await;
    mia.presses(&("r-1".to_string(), 9000));
    mia.presses(&("yes".to_string(), 9000));
    assert_eq!(
        mia.notices(2).await,
        ["No longer waiting", "No longer waiting"]
    );
    assert!(mia.told().is_empty());
}
