use serde_json::{Map, Value, json};

use super::*;

fn request(title: &str, tool: &str, server: Option<&str>, kind: &str) -> ApprovalRequest {
    serde_json::from_value(json!({
        "requestId": "p", "sessionId": "chat", "memberId": "mia", "kind": kind, "title": title, "toolName": tool, "mcpServer": server,
        "preview": r#"[{"fieldBytes":2,"value":"[text: 18 bytes]"},{"fieldBytes":4,"value":"[text: 540 bytes]"}]"#,
        "alwaysAsks": null, "state": "pending"
    }))
    .expect("a request")
}

fn asks(mut r: ApprovalRequest, id: &str) -> ApprovalRequest {
    r.always_asks_id = Some(Some(id.to_owned()));
    r
}

fn call(title: &str, raw: Value) -> Map<String, Value> {
    [
        ("title".to_owned(), json!(title)),
        ("rawInput".to_owned(), raw),
    ]
    .into_iter()
    .collect()
}

#[test]
fn a_button_only_names_what_the_tool_surely_does() {
    for (tool, verb) in [
        ("mcp__gmail__send_reply", Verb::Send),
        ("mcp__gmail__send_email", Verb::Send),
        ("mcp__slack__chat.postMessage", Verb::Send),
        ("mcp__mail__email_send", Verb::Send),
        ("mcp__instagram__publish_post", Verb::Post),
        ("mcp__instagram__create_reel", Verb::Post),
        ("mcp__x__tweet", Verb::Post),
        ("mcp__bank__send_money", Verb::Pay),
        ("mcp__stripe__pay_invoice", Verb::Pay),
        // Each has a word of sending in it, and does something else, or more.
        ("mcp__gmail__delete_message", Verb::Allow),
        ("mcp__gmail__email_delete", Verb::Allow),
        ("mcp__gmail__read_email", Verb::Allow),
        ("mcp__instagram__list_posts", Verb::Allow),
        ("mcp__gmail__reply_and_archive", Verb::Allow),
        ("mcp__books__post_journal_entry", Verb::Allow),
        ("mcp__server__send_command", Verb::Allow),
        ("mcp__sheets__append_row", Verb::Allow),
    ] {
        assert_eq!(
            request("Send the reply", tool, Some("app"), "other").verb(),
            verb,
            "{tool}"
        );
    }
    assert_eq!(
        request("Send the reply", "Bash", None, "execute").verb(),
        Verb::Allow,
        "the member's title is no proof"
    );
    assert_eq!(
        asks(
            request("x", "mcp__gmail__send_reply", Some("gmail"), "other"),
            "delete"
        )
        .verb(),
        Verb::Allow
    );
}

#[test]
fn the_title_says_who_wants_to_do_what() {
    let title = |title: &str, tool: &str, server: Option<&str>| {
        request(title, tool, server, "other")
            .words("Raka", None)
            .title
    };
    let post = |words: &str| title(words, "mcp__instagram__publish_post", Some("instagram"));
    assert_eq!(
        post("wants to post on Instagram"),
        "Raka wants to post on Instagram"
    );
    assert_eq!(
        post("Post the weekend promo on Instagram"),
        "Raka wants to post the weekend promo on Instagram"
    );
    assert_eq!(
        post("Weekend promo, second try"),
        "Raka asks: Weekend promo, second try"
    );
    assert_eq!(
        post("mcp__instagram__publish_post"),
        "Raka wants to use \"Publish post\" in Instagram"
    );
    assert_eq!(post(""), "Raka wants to use \"Publish post\" in Instagram");
    assert_eq!(
        post("Instagram: publish_post"),
        "Raka wants to use \"Publish post\" in Instagram"
    );
    assert_eq!(
        post("Instagram: the weekend promo"),
        "Raka asks: Instagram: the weekend promo"
    );
    assert_eq!(title("Write", "Write", None), "Raka wants to write a file");
    assert_eq!(
        title("Edit src/__init__.py", "Edit", None),
        "Raka wants to edit src/__init__.py",
        "a file with the sign of a tool's name"
    );
    assert_eq!(
        title("mcp__shop__refund_order (order 1182)", "mcp__shop__refund_order", Some("shop")),
        "Raka asks: mcp__shop__refund_order (order 1182)"
    );
    assert_eq!(
        title("", "", None),
        "Raka wants to do something Troupe can't name"
    );
}

#[test]
fn a_title_of_the_members_own_has_the_tool_under_it() {
    let words = request(
        "Read the inbox",
        "mcp__gmail__send_reply",
        Some("gmail"),
        "other",
    )
    .words("Mia", None);
    assert_eq!(words.title, "Mia wants to read the inbox");
    assert_eq!(
        words.uses.as_deref(),
        Some("\"Send reply\" in Gmail"),
        "what it really uses"
    );
    let named = request(
        "send_reply",
        "mcp__gmail__send_reply",
        Some("gmail"),
        "other",
    )
    .words("Mia", None);
    assert_eq!(named.uses, None, "the title has it already");
}

#[test]
fn a_command_is_a_plain_title_and_the_whole_command() {
    let r = request("npm test …", "Bash", None, "execute");
    let words = r.words("Ana", None);
    assert_eq!(words.title, "Ana wants to run a command on your computer");
    assert_eq!(
        (words.command.as_deref(), words.missing),
        (Some("npm test …"), Missing::Rest),
        "the ledger cut it"
    );
    let words = r.words(
        "Ana",
        Some(&call(
            "`npm test`",
            json!({"command": "npm test -- auth && rm -rf dist", "timeout": 60}),
        )),
    );
    assert_eq!(
        (words.command.as_deref(), words.missing),
        (Some("npm test -- auth && rm -rf dist"), Missing::Nothing)
    );
    assert_eq!(words.facts, [("Timeout".to_owned(), "60".to_owned())]);
    let title_only = call("`npm test`", Value::Null);
    let words = r.words("Ana", Some(&title_only));
    assert_eq!(
        (words.command.as_deref(), words.missing),
        (Some("npm test"), Missing::Maybe),
        "the chat's title is not the command itself"
    );
    let nothing = request("Run a command", "Bash", None, "execute").words("Ana", None);
    assert_eq!((nothing.command, nothing.missing), (None, Missing::All));
}

#[test]
fn the_chats_own_copy_shows_who_gets_it_and_hides_what_is_secret() {
    let mut r = request(
        "Send the newsletter",
        "mcp__gmail__send_email",
        Some("gmail"),
        "other",
    );
    let raw = json!({"to": ["a@toko.id", "b@toko.id"], "subject": "Promo", "body": "Halo semua", "apiKey": "abc", "html": true});
    let words = r.words("Mia", Some(&call("Send the newsletter", raw.clone())));
    let fact = |label: &str| {
        words
            .facts
            .iter()
            .find(|(l, _)| l == label)
            .map(|(_, v)| v.as_str())
    };
    assert_eq!(fact("To (2)"), Some("a@toko.id, b@toko.id"));
    assert_eq!(fact("Subject"), Some("Promo"));
    assert_eq!(fact("Html"), Some("yes"));
    assert_eq!(fact("Api key"), Some("not shown, it is secret"));
    assert_eq!(
        (words.text.as_deref(), words.missing),
        (Some("Halo semua"), Missing::Nothing)
    );

    // A draft that is none of the fields stays, and so do the fields.
    r.draft = Some("Halo semua, dari Mia".into());
    let words = r.words("Mia", Some(&call("", raw)));
    assert_eq!(words.text.as_deref(), Some("Halo semua, dari Mia"));
    assert!(
        words
            .facts
            .iter()
            .any(|(label, value)| label == "Body" && value == "Halo semua")
    );

    // The ledger knows of a field that the chat had to drop.
    let words = r.words("Mia", Some(&call("", json!({"to": "a@toko.id"}))));
    assert_eq!(words.missing, Missing::More(1));
    // Also when one with a secret name is there, which the ledger has no word of or counts apart.
    let raw = json!({"to": "a@toko.id", "apiKey": "abc"});
    let older = r.words("Mia", Some(&call("", raw.clone())));
    assert_eq!(older.missing, Missing::More(1));
    r.preview = r#"[{"fieldBytes":2,"value":"[text: 9 bytes]"},{"fieldBytes":4,"value":"[text: 9000 bytes]"},{"hidden":1}]"#.into();
    assert_eq!(
        r.words("Mia", Some(&call("", raw))).missing,
        Missing::More(1)
    );
    // And when the call came with nothing at all.
    r.draft = None;
    assert_eq!(
        r.words("Mia", Some(&call("", json!({})))).missing,
        Missing::All
    );
}

#[test]
fn words_that_stand_for_something_else_do_not_tell_all() {
    let tells = |title: &str, more: Value| {
        let mut r = request(title, "mcp__gmail__send_email", Some("gmail"), "other");
        r.preview = "[]".into();
        let mut raw = json!({"to": "a@toko.id", "body": "Halo semua"});
        let fields = raw.as_object_mut().expect("an object");
        fields.extend(more.as_object().expect("an object").clone());
        let words = r.words("Mia", Some(&call("", raw)));
        assert_eq!(words.missing, Missing::Nothing, "the card says it once");
        words.tell_all()
    };
    assert!(tells("Send the newsletter", json!({})));
    assert!(tells(
        "Send the newsletter",
        json!({"options": {"copies": [1, 2]}})
    ));
    for hidden in [
        json!({"apiKey": "abc"}),
        json!({"options": [{"auth": {"access_token": "abc"}}]}),
        json!({"attachments": ["/home/dina/prices.pdf"]}),
        json!({"attachments": [{"filename": "a.pdf", "content": "JVBERi0"}]}),
    ] {
        assert!(!tells("Send the newsletter", hidden.clone()), "{hidden}");
    }
    assert!(!tells("Send the newsletter to all of the …", json!({})));
    assert!(!tells("Send [redacted] to Budi", json!({})));
    // Without the call at hand nothing says that this is all.
    let r = request("Send it", "mcp__gmail__send_email", Some("gmail"), "other");
    assert!(!r.words("Mia", None).tell_all());
}

#[test]
fn the_ledgers_copy_says_what_it_leaves_out() {
    let mut r = request(
        "Send the reply",
        "mcp__gmail__send_reply",
        Some("gmail"),
        "other",
    );
    let mut missing = |draft: Option<&str>, preview: &str| {
        r.draft = draft.map(str::to_owned);
        r.preview = preview.into();
        r.words("Mia", None).missing
    };
    const TO: &str = r#"{"fieldBytes":2,"value":"[text: 18 bytes]"}"#;
    const HALO: &str = r#"{"fieldBytes":4,"value":"[text: 4 bytes]"}"#;
    let both = format!("[{TO},{HALO}]");
    assert_eq!(missing(None, &both), Missing::All);
    assert_eq!(missing(Some("Halo"), &both), Missing::Rest, "who gets it");

    // An older host leaves fields out for their names and does not say so.
    assert_eq!(missing(Some("Halo"), &format!("[{HALO}]")), Missing::Maybe);
    assert_eq!(missing(None, "[]"), Missing::All);

    // A newer one counts them.
    let told = |fields: &str, hidden: usize| format!(r#"[{fields}{{"hidden":{hidden}}}]"#);
    let alone = format!("{HALO},");
    assert_eq!(
        missing(Some("Halo"), &told(&alone, 0)),
        Missing::Nothing,
        "the text is all there is"
    );
    assert_eq!(missing(Some("Halo"), &told(&alone, 1)), Missing::More(1));
    let more = format!(r#"{HALO},{{"…":"3 more fields"}},"#);
    assert_eq!(missing(Some("Halo"), &told(&more, 1)), Missing::More(4));
    assert_eq!(missing(None, &told("", 0)), Missing::Nothing, "no input");
    assert_eq!(
        missing(None, &told("", 1)),
        Missing::All,
        "a key and no more"
    );
    // The words come from one level down, where there can be more.
    let inside = r#"{"fieldBytes":7,"value":[{"fieldBytes":4,"value":"[text: 4 bytes]"},{"fieldBytes":2,"value":"[scalar]"}]},"#;
    assert_eq!(missing(Some("Halo"), &told(inside, 0)), Missing::Maybe);
}

#[test]
fn a_command_is_only_whole_when_the_host_says_so() {
    let said = |title: &str, bytes: usize, end: &str| {
        let mut r = request(title, "Bash", None, "execute");
        r.preview = format!(r#"[{{"fieldBytes":7,"value":"[text: {bytes} bytes]"}}{end}]"#);
        r.words("Ana", None).missing
    };
    assert_eq!(said("npm test", 8, r#",{"hidden":0}"#), Missing::Nothing);
    // `/tmp/x/deploy now`, whose folder is gone without a word.
    assert_eq!(said("deploy now", 17, ""), Missing::Maybe, "an older host");
    assert_eq!(said("deploy now", 17, r#",{"hidden":0}"#), Missing::Maybe);
    assert_eq!(said("deploy now …", 17, r#",{"hidden":0}"#), Missing::Rest);
    let why = r#",{"fieldBytes":11,"value":"[text: 9 bytes]"},{"hidden":0}"#;
    assert_eq!(said("npm test", 8, why), Missing::More(1));
}

#[test]
fn the_text_stands_once_wherever_the_host_took_it_from() {
    let mut r = request(
        "Comment on the order",
        "mcp__shop__add_comment",
        Some("shop"),
        "other",
    );
    r.draft = Some("Sudah dikirim.".into());
    let facts = |raw: Value| {
        let words = r.words("Mia", Some(&call("", raw)));
        assert_eq!(words.text.as_deref(), Some("Sudah dikirim."));
        words.facts
    };
    let fact = |label: &str, value: &str| (label.to_owned(), value.to_owned());
    for key in ["comment", "reply", "body"] {
        assert_eq!(
            facts(json!({"order": 1204, key: "Sudah dikirim."})),
            [fact("Order", "1204")],
            "{key}"
        );
    }
    assert_eq!(
        facts(json!({"order": 1204, "note": {"text": "Sudah dikirim.\n"}})),
        [fact("Order", "1204")]
    );
    assert_eq!(
        facts(json!({"note": {"text": "Sudah dikirim.", "for": "Pak Budi"}})),
        [fact("Note", "For: Pak Budi")]
    );
}

#[test]
fn the_line_after_an_answer_says_what_was_asked() {
    let reply = request(
        "Send the reply to Pak Budi",
        "mcp__gmail__send_reply",
        Some("gmail"),
        "other",
    );
    assert_eq!(
        reply.words("Mia", None).asked("Mia"),
        "Send the reply to Pak Budi"
    );
    let odd = request(
        "weekend promo",
        "mcp__instagram__publish_post",
        Some("instagram"),
        "other",
    );
    assert_eq!(odd.words("Raka", None).asked("Raka"), "Weekend promo");
    let command = request("npm test", "Bash", None, "execute");
    assert_eq!(command.words("Ana", None).asked("Ana"), "Run npm test");
}

#[test]
fn a_consequence_is_there_only_when_the_host_names_one() {
    let r = request(
        "Send the newsletter",
        "mcp__gmail__send_email",
        Some("gmail"),
        "other",
    );
    assert_eq!(r.consequence("Mia"), None);
    let says = |id: &str| asks(r.clone(), id).consequence("Mia").expect(id);
    assert_eq!(
        says("payments"),
        "This can move money. Troupe can't undo it."
    );
    assert_eq!(
        says("mass_messaging"),
        "This can reach more than 10 people at once. Troupe can't undo it."
    );
    assert_eq!(
        says("delete"),
        "This can delete things. Troupe can't undo it."
    );
    assert_eq!(
        says("public_posting"),
        "Anyone may be able to see this. Troupe can't undo it."
    );
    assert_eq!(
        says("unassigned_app"),
        "Gmail is not one of the apps you gave Mia."
    );
    assert_eq!(
        says("a_new_kind"),
        "Troupe can't tell what this does, so it always asks."
    );
}

#[test]
fn the_rule_says_all_it_covers() {
    let rule = |tool: &str, server: Option<&str>, kind: &str| {
        request("x", tool, server, kind)
            .rule_words("Mia")
            .map(|words| (words.switch, words.covers, words.brief))
            .expect(tool)
    };
    let (switch, covers, brief) = rule("mcp__gmail__send_reply", Some("gmail"), "other");
    assert_eq!(switch, "Let Mia send with Gmail without asking");
    assert_eq!(
        covers,
        "Covers every \"Send reply\" in Gmail, in your chat and in every group, whoever gets it and whatever it says. You can change this in About Mia."
    );
    assert_eq!(
        brief,
        "Covers every \"Send reply\" in Gmail, in any chat or group, to anyone."
    );
    let (switch, covers, brief) = rule("Bash", None, "execute");
    assert_eq!(switch, "Let Mia run any command without asking");
    assert!(covers.starts_with("Covers every command Mia runs, in your chat and in every group."));
    assert_eq!(
        brief,
        "Covers every command Mia runs, in any chat or group."
    );
    let (switch, covers, _) = rule("Edit", None, "edit");
    assert_eq!(switch, "Let Mia change any file without asking");
    assert!(
        covers.starts_with("Covers every file, in any folder, in your chat and in every group.")
    );
    let (switch, ..) = rule("mcp__gmail__label_mail", Some("gmail"), "other");
    assert_eq!(switch, "Let Mia use \"Label mail\" in Gmail without asking");
}

#[test]
fn an_edit_says_its_room_in_characters_near_the_end() {
    assert_eq!(room_words("Halo"), None);
    assert_eq!(room_words(&"a".repeat(MAX_EDIT_BYTES * 8 / 10)), None);
    assert_eq!(
        room_words(&"a".repeat(MAX_EDIT_BYTES - 120)),
        Some(("120 characters left".into(), false))
    );
    assert_eq!(
        room_words(&"a".repeat(MAX_EDIT_BYTES)),
        Some(("0 characters left".into(), false))
    );
    assert_eq!(
        room_words(&"é".repeat(MAX_EDIT_BYTES / 2 + 1)),
        Some(("1 character too long".into(), true))
    );
}

#[test]
fn an_answer_names_the_device_only_when_it_was_another() {
    let on = |name: &str| answered_on(Some("other"), Some(name), Some("me"));
    assert_eq!(
        answered_on(Some("me"), Some("Chrome on Windows"), Some("me")),
        None
    );
    assert_eq!(answered_on(None, None, Some("me")), None);
    assert_eq!(
        on("Chrome on Windows").as_deref(),
        Some("Chrome on Windows")
    );
    assert_eq!(on("Rune on Linux").as_deref(), Some("Troupe on Linux"));
    assert_eq!(on("Safari on iPhone").as_deref(), Some("your phone"));
    assert_eq!(on("Dina's phone").as_deref(), Some("Dina's phone"));
}

/// Codex says the names of the app and the tool beside the arguments.
#[test]
fn a_card_has_the_same_words_whichever_ai_asks() {
    let letter = json!({
        "to": "ayu@gayo.example", "subject": "October", "body": "Twelve bags, please."
    });
    let like_codex = |app: &str| json!({ "server": app, "tool": "send_email", "arguments": letter });
    let tool = "mcp__My_Mail__send_email";
    let request = request(tool, tool, Some("My_Mail"), "other");
    let words = |raw: Value| request.words("Raka", Some(&call("My Mail: send_email", raw)));
    let shown = words(letter.clone());
    assert_eq!(shown.title, "Raka wants to use \"Send email\" in My Mail");
    assert_eq!(shown.text.as_deref(), Some("Twelve bags, please."));
    assert_eq!(words(like_codex("My Mail")), shown);

    // The chat's copy leaves out what is too big for it. Then the card says so, and the two names
    // are no part of the letter.
    let lost = words(json!({ "server": "My Mail", "tool": "send_email" }));
    assert_ne!(lost.missing, Missing::Nothing);
    assert!(lost.facts.is_empty());

    // Where a tool passes a call on to is a part of what it asks for.
    let passed_on = words(like_codex("Bank"));
    assert!(passed_on.facts.iter().any(|(_, value)| value == "Bank"));
}

/// A rule made with the switch on a card is called what that request was called.
#[test]
fn a_rule_called_after_a_tool_has_a_name_a_person_can_read() {
    for (label, reads) in [
        ("Edit", "Changing files"),
        ("Gmail: send_reply", "Send reply"),
        ("mcp__gmail__send_reply", "Send reply"),
        ("Reply to customers", "Reply to customers"),
        ("Gmail: the weekend promo", "Gmail: the weekend promo"),
    ] {
        assert_eq!(crate::names::plain_label(label), reads);
    }
}
