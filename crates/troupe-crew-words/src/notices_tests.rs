use super::*;

fn both(says: &Says) -> (&str, &str) {
    (says.on(false), says.on(true))
}

fn work(fields: Value) -> CrewWork {
    let mut work = json!({
        "id": "w", "rev": 3, "memberId": "bima", "chatId": "c", "turnId": "t", "goal": "Five suppliers for Gayo beans",
        "parts": [], "state": "working", "rounds": 3, "roundsMax": 10, "roundTurns": [], "workedMs": 0, "answers": [], "createdAt": 1,
    });
    work.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
    serde_json::from_value(work).unwrap()
}

fn asked(fields: Value) -> ApprovalRequest {
    let mut request = json!({
        "requestId": "r", "kind": "other", "title": "Send reply to Pak Budi", "toolName": "mcp__gmail__send_reply", "mcpServer": "gmail",
    });
    request.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
    serde_json::from_value(request).unwrap()
}

#[test]
fn an_answer_is_told_by_its_first_words() {
    let says = answer("Mia", "# Weekly report\n\nSales went **up**.").unwrap();
    assert_eq!(both(&says), ("Weekly report: Sales went up.", "Mia answered."));
    let only_code = answer("Mia", "```\nls\n```").unwrap();
    assert_eq!(both(&only_code), ("Mia answered.", "Mia answered."));
    assert_eq!(answer("Mia", " \n"), None);
}

#[test]
fn a_password_in_an_answer_is_read_in_troupe() {
    let hidden = "Mia answered.";
    for said in ["Here it is.\n\nPassword: hunter2", "The pass\u{200b}word: hunter2", "pass**word**: hunter2"] {
        let says = answer("Mia", said).unwrap();
        assert_eq!(both(&says), ("There is something like a password in Mia's answer. Read it in Troupe.", hidden));
    }
}

/// The host keeps only the opening, and the app has the whole answer: both say the same.
#[test]
fn a_password_far_down_changes_no_word() {
    let whole = format!("The shop is open. {}\n\nPassword: hunter2", "All is well. ".repeat(400));
    let says = answer("Mia", &whole);
    assert_eq!(says, answer("Mia", opening(whole.trim())));
    assert!(says.unwrap().shown.starts_with("The shop is open."));
}

#[test]
fn what_was_made_is_named_and_only_counted_where_it_is_hidden() {
    let rows = [many(12, Some("Photos")), "menu.txt".to_owned(), many(1, None)];
    let says = made("Mia", &rows, 14, false).unwrap();
    assert_eq!(both(&says), ("Mia made 12 files in Photos, menu.txt and 1 more file", "Mia made 14 files."));
    let says = made("Mia", &rows[1..2], 1, true).unwrap();
    assert_eq!(both(&says), ("Mia changed menu.txt", "Mia changed a file."));
    assert_eq!(made("Mia", &[], 0, false), None);
}

#[test]
fn a_turn_without_an_answer_says_what_became_of_it() {
    assert_eq!(both(&silent("Mia")), ("Is done, but wrote no answer.", "Mia is done."));
    assert_eq!(both(&unknown("Mia")), ("Mia is done.", "Mia is done."));
    assert_eq!(both(&failed("Mia")), ("Something went wrong while Mia was working.", "Mia couldn't answer."));
    assert_eq!(both(&at_limit("Mia")), ("The AI's limit is reached.", "Mia couldn't answer."));
    let circles = "Mia stopped. The same step gave the same answer 10 times.";
    assert_eq!(both(&in_circles("Mia", 10)), (circles, "Mia couldn't answer."));
}

#[test]
fn a_job_says_how_it_stands() {
    let of = |fields: Value| job("Bima", &work(fields));
    let goal = "“Five suppliers for Gayo beans”";
    let needs = "Bima needs you.";
    for (fields, shown, hidden) in [
        (json!({ "state": "ended", "why": "done" }), format!("Finished {goal}"), "Bima finished a job."),
        (json!({ "state": "ended", "why": "chat_gone" }), format!("{goal} didn't finish"), "Bima couldn't finish a job."),
        (json!({ "state": "halted", "why": "asks", "said": "Which size?" }), format!("Has a question about {goal}: Which size?"), needs),
        (json!({ "state": "halted", "why": "asks" }), format!("Has a question about {goal}"), needs),
        (json!({ "state": "halted", "why": "limit", "rounds": 10 }), format!("Needs your answer on {goal}: 10 rounds used."), needs),
        (json!({ "state": "halted", "why": "ai_limit" }), format!("Needs your answer on {goal}: The AI's limit is reached."), needs),
        (json!({ "state": "halted", "why": "stuck" }), format!("Is stuck on {goal}: 3 rounds brought nothing new."), needs),
        (
            json!({ "state": "halted", "why": "stuck", "inCircles": true }),
            format!("Is stuck on {goal}: The same step gave the same answer again and again."),
            needs,
        ),
        (json!({ "phase": "needs_you" }), format!("Needs your answer on {goal}"), needs),
        (json!({}), format!("Is working on {goal}"), "Bima works on a job."),
    ] {
        assert_eq!(both(&of(fields)), (shown.as_str(), hidden));
    }
    let long = of(json!({ "state": "halted", "why": "asks", "goal": "beans ".repeat(30), "said": "size ".repeat(100) }));
    assert!(long.shown.chars().count() <= MOST);
    assert!(long.shown.contains("…”: size"), "the question has room");
    assert_eq!(both(&of(json!({ "state": "ended", "why": "done", "goal": "Password: hunter2" }))), ("Bima finished a job.", "Bima finished a job."));
}

#[test]
fn a_routine_of_a_group_stands_before_what_it_brought() {
    let plan = |says: Says| routine("Plan for the week", says);
    let says = plan(answer("Nina", "**Monday:** the shop window.\n\nTuesday: beans.").unwrap());
    assert_eq!(both(&says), ("Plan for the week: Monday: the shop window. Tuesday: beans.", "Nina answered."));
    assert_eq!(both(&plan(silent("Nina"))), ("Plan for the week: Is done, but wrote no answer.", "Nina is done."));
    assert_eq!(both(&plan(failed("Nina"))), ("Plan for the week: Something went wrong while Nina was working.", "Nina couldn't answer."));
    assert_eq!(both(&plan(answer("Nina", "The plan is ready.").unwrap()).kept()), ("Nina answered.", "Nina answered."));
    let long = routine(&"beans ".repeat(30), answer("Nina", &"plan ".repeat(200)).unwrap());
    assert!(long.shown.chars().count() <= MOST && long.shown.contains("…: plan"), "{}", long.shown);
    assert_eq!(both(&routine("Password: hunter2", silent("Nina"))), ("Nina is done.", "Nina is done."));
}

#[test]
fn a_question_begins_with_its_own_words() {
    assert_eq!(both(&question("Raka", Some("Which **size**?"))), ("Which size?", "Raka needs you."));
    assert_eq!(both(&question("Raka", None)), ("Has a question.", "Raka needs you."));
    assert_eq!(question("Raka", Some("Is the password: hunter2 right?")).shown, "Raka needs you.");
}

#[test]
fn a_request_says_what_a_yes_allows() {
    let says = request("Leo", &asked(json!({})), None);
    assert_eq!(both(&says), ("Leo wants to send reply to Pak Budi", "Leo needs you."));
    assert!(!says.is_all, "what it would say is not there");
    let nameless = request("Leo", &asked(json!({ "title": "gmail: send_reply" })), None);
    assert_eq!(nameless.shown, "Leo wants to use \"Send reply\" in Gmail");

    let runs = |title: &str, live: &str| {
        let size = live.trim_matches('`').len();
        let preview = format!(r#"[{{"fieldBytes":7,"value":"[text: {size} bytes]"}},{{"hidden":0}}]"#);
        request("Leo", &asked(json!({ "kind": "execute", "title": title, "toolName": "Bash", "mcpServer": null, "preview": preview })), Some(live))
    };
    let command = runs("npm …", "`npm run build`");
    assert_eq!((command.shown.as_str(), command.is_all), ("Leo wants to run a command on your computer: npm run build", true));
    for part in ["npm run …", "npm\u{200b} run build", "npm test\nrm -rf build", "npm  test", "Bash", &"npm run build ".repeat(20)] {
        assert!(!runs("npm …", part).is_all, "{part}");
    }
    // The computer keeps how long the command is, and this is not all of it.
    let longer = json!({ "kind": "execute", "title": "npm test", "toolName": "Bash", "mcpServer": null, "preview": r#"[{"fieldBytes":7,"value":"[text: 90 bytes]"},{"hidden":0}]"# });
    assert!(!request("Leo", &asked(longer), None).is_all);
    let secret = runs("curl …", "curl --token abcdef example.com");
    assert_eq!((secret.shown.as_str(), secret.is_all), ("Leo needs you.", false));
    let masked = request("Leo", &asked(json!({ "title": "Send [redacted] to Pak Budi" })), None);
    assert!(!masked.is_all);
}

#[test]
fn a_request_names_the_file_and_the_thing_that_its_title_names() {
    // Called with nothing else.
    let says = |title: &str, tool: &str, server: Value| {
        let fields = json!({ "title": title, "toolName": tool, "mcpServer": server, "preview": r#"[{"hidden":0}]"# });
        request("Leo", &asked(fields), None)
    };
    let file = says("Edit src/__init__.py", "Edit", Value::Null);
    assert_eq!(file.shown, "Leo wants to edit src/__init__.py");
    let refund = says("mcp__shop__refund_order (order 1182)", "mcp__shop__refund_order", json!("shop"));
    assert_eq!(refund.shown, "Leo asks: mcp__shop__refund_order (order 1182)");
    let bare = says("mcp__shop__refund_order", "mcp__shop__refund_order", json!("shop"));
    assert_eq!((bare.shown.as_str(), bare.is_all), ("Leo wants to use \"Refund order\" in Shop", true));
    let masked = says("mcp__shop__refund_order ([redacted])", "mcp__shop__refund_order", json!("shop"));
    assert!(!masked.is_all);
    let nothing = says("", "", Value::Null);
    assert_eq!((nothing.shown.as_str(), nothing.is_all), ("Leo wants to do something Troupe can't name", false));
}

#[test]
fn a_request_to_look_at_first_says_what_to_check() {
    let finding = json!([{ "kind": "new", "about": "to", "says": "New here: ani@shop.example.com." }]);
    let says = request("Mia", &asked(json!({ "findings": finding })), None);
    assert_eq!(both(&says), ("Mia wants to send something. Check who gets it.", "Mia needs you."));
    assert!(!says.is_all);
    let files = json!([{ "id": "1", "name": "a.csv", "kind": "file", "state": "nameOnly" }, { "id": "2", "name": "b.png", "kind": "picture", "state": "ready" }]);
    let says = request("Mia", &asked(json!({ "files": files, "alwaysAsks": "public_posting" })), None);
    assert_eq!(says.shown, "Mia wants to post something. Check the picture.");
    let more = request("Mia", &asked(json!({ "moreFiles": 3, "alwaysAsks": "payments" })), None);
    assert_eq!(more.shown, "Mia wants to pay something. Check the files.");
}

#[test]
fn nothing_prints_the_words() {
    let says = answer("Mia", "The beans cost 90.").unwrap();
    let printed = format!("{says:?} {:?}", Some(&says));
    assert!(!printed.contains("beans") && !printed.contains("Mia"));
}
