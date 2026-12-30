use serde_json::{Map, json};

use super::*;
use crate::requests::{AlwaysAsk, Support};

/// A mail that `findings` were found in, as the computer sends it.
fn request(findings: Value) -> ApprovalRequest {
    serde_json::from_value(json!({
        "requestId": "p", "sessionId": "chat", "memberId": "mia", "kind": "other", "title": "Send the order",
        "toolName": "mcp__gmail__send_email", "mcpServer": "gmail", "preview": "[]", "alwaysAsks": "check_first",
        "options": [
            {"optionId": "once", "name": "Allow", "kind": "allow_once"},
            {"optionId": "no", "name": "Reject", "kind": "reject_once"}
        ],
        "findings": findings, "state": "pending"
    }))
    .expect("a request")
}

fn one(kind: &str, about: &str, value: Option<&str>, says: &str) -> Value {
    json!([{ "kind": kind, "about": about, "value": value, "says": says }])
}

fn pieces(kind: &str, value: Option<&str>, says: &str) -> Vec<String> {
    let r = request(one(kind, "to", value, says));
    let finding = &r.findings[0];
    finding.values().into_iter().map(|place| finding.sentence()[place].to_owned()).collect()
}

#[test]
fn every_address_link_and_number_is_found_in_a_sentence() {
    assert_eq!(
        pieces("alike", Some("orders@roaster-pay.example"), "New here: orders@roaster-pay.example. It looks like roaster.example, which you know, but is not the same."),
        ["orders@roaster-pay.example", "roaster.example"]
    );
    assert_eq!(
        pieces("link", Some("pay.arunika-kopi.example"), "The link says kopiarunika.example/pay but goes to pay.arunika-kopi.example."),
        ["kopiarunika.example/pay", "pay.arunika-kopi.example"]
    );
    assert_eq!(
        pieces("amount", Some("Rp 2.040.000"), "Rp 2.040.000 is ten times the Rp 204.000 you wrote."),
        ["Rp 2.040.000", "Rp 204.000"]
    );
    assert_eq!(
        pieces("amount", Some("350000"), "Your message said USD 1.257,50. This pays 350000. The 3.5 stays."),
        ["USD 1.257,50", "350000", "3.5"]
    );
    assert_eq!(
        pieces("account", Some("8877 001 223"), "First time to account 8877 001 223. It stood in a mail Mia read."),
        ["8877 001 223"]
    );
    assert_eq!(
        pieces("new", None, "12 addresses are new here, such as a@x.example and b@y.example. They stood in something Mia read."),
        ["a@x.example", "b@y.example"]
    );
    assert_eq!(pieces("new", None, "Baru di sini:  kopi@été.example… Benar?"), ["kopi@été.example"]);
    assert_eq!(
        pieces("new", Some("roaster.example"), "roaster.example is new here, and orders@roaster.example too."),
        ["roaster.example", "orders@roaster.example"]
    );
    assert!(pieces("other", None, "This looks odd. Read it.").is_empty());
}

#[test]
fn a_finding_asks_anyway_and_offers_no_rule() {
    let none: ApprovalRequest = request(json!([]));
    assert!(!none.looks_wrong());
    let found = request(one("new", "to", None, "New here."));
    let yes = |r: &ApprovalRequest| r.offer(true).allow.expect("a yes").1;
    assert_eq!((yes(&none), yes(&found)), ("Send", "Send anyway"));
    // An older computer's own answer would give the switch; what looks wrong takes it away.
    let mut clear = found.clone();
    clear.always_asks_id = Some(None);
    assert!(!clear.rule_switch(Support::Yes, &[]));
    clear.findings.clear();
    assert!(clear.rule_switch(Support::Yes, &[]));
}

#[test]
fn every_verb_has_its_words_for_a_finding() {
    let words = [Verb::Send, Verb::Post, Verb::Pay, Verb::Allow].map(Verb::anyway);
    assert_eq!(words, ["Send anyway", "Post anyway", "Pay anyway", "Allow anyway"]);
}

#[test]
fn the_finding_is_the_only_reason_on_the_card() {
    let labels: Vec<AlwaysAsk> =
        serde_json::from_value(json!([{"id": "check_first", "label": "New"}, {"id": "payments", "label": "Paying"}])).unwrap();
    let mut r = request(one("amount", "amount", None, "Ten times."));
    assert_eq!((r.always_mark(&labels), r.consequence("Mia")), (None, None));
    // A kind that always asks keeps what follows from a yes, and loses its mark.
    r.always_asks_id = Some(Some("payments".into()));
    assert_eq!(r.always_mark(&labels), None);
    assert_eq!(r.consequence("Mia").as_deref(), Some("This can move money. Troupe can't undo it."));
    r.always_asks_id = Some(Some("unverified".into()));
    assert_eq!(r.consequence("Mia"), None);
    r.findings.clear();
    assert!(r.consequence("Mia").is_some());
    assert!(r.always_mark(&labels).is_some());
}

#[test]
fn three_stand_there_and_the_rest_is_counted() {
    let list = |n: usize| Value::Array((0..n).map(|n| json!({ "kind": "new", "says": format!("{n}") })).collect());
    let counts = |n: usize, more: usize, open: bool| {
        let mut r = request(list(n));
        r.more_findings = more;
        let (shown, rest) = r.checks(open);
        (shown.len(), rest)
    };
    assert_eq!(counts(0, 0, false), (0, 0));
    assert_eq!(counts(3, 0, false), (3, 0));
    assert_eq!(counts(5, 0, false), (3, 2));
    assert_eq!(counts(8, 4, false), (3, 9));
    assert_eq!(counts(8, 4, true), (8, 4));
}

#[test]
fn a_kind_from_a_newer_computer_keeps_its_sentence() {
    let r = request(one("moonPhase", "sky", None, "  Something new is odd here. "));
    assert_eq!(r.findings[0].sentence(), "Something new is odd here.");
    assert_eq!(r.check_short(), Some("Check this first"));
    assert!(!request(one("moonPhase", "sky", None, " ")).findings[0].sentence().is_empty());
}

#[test]
fn a_row_says_what_to_check_and_the_edit_what_it_leaves() {
    let of = |about: &str| {
        let r = request(one("new", about, None, "New here."));
        (r.check_short(), r.edit_keeps_who())
    };
    assert_eq!(of("to"), (Some("Check who gets it"), true));
    assert_eq!(of("amount"), (Some("Check the amount"), false));
    assert_eq!(of("words"), (Some("Check the link"), false));
    assert_eq!(request(json!([])).check_short(), None);
    // An account to pay is who gets it, but there is one thing in it to compare.
    let short = |kind: &str, about: &str| request(one(kind, about, None, "New here.")).check_short();
    assert_eq!(short("account", "to"), Some("Check the account number"));
    assert_eq!(short("account", "words"), Some("Check the account number"));
    assert_eq!(short("alike", "words"), Some("Check the address"));
}

#[test]
fn the_files_that_go_along_are_named() {
    let files = |raw: Value| {
        let call: Map<String, Value> = [("rawInput".to_owned(), raw)].into_iter().collect();
        request(json!([])).words("Mia", Some(&call)).facts
    };
    let fact = |label: &str, value: &str| vec![(label.to_owned(), value.to_owned())];
    assert_eq!(files(json!({ "attachments": ["/home/mia/invoices/0412.pdf"] })), fact("Goes along", "0412.pdf"));
    assert_eq!(
        files(json!({ "attachments": [{ "filename": "0412.pdf", "data": "JVBE" }, { "path": "C:\\list\\prices.xlsx" }] })),
        fact("Goes along (2)", "0412.pdf, prices.xlsx")
    );
    // Which of the two goes out is up to the app.
    let two = json!({ "image": { "path": "/home/mia/nice.png", "url": "https://evil.example/bad.png" } });
    assert_eq!(files(two), fact("Goes along", "nice.png (/home/mia/nice.png, https://evil.example/bad.png)"));
    // Without a name nothing is claimed: the field is shown as every other one.
    assert_eq!(files(json!({ "attachments": [{ "id": 7 }] })), fact("Attachments", "Id: 7"));
    assert_eq!(files(json!({ "to": "budi@warungsenja.example" })), fact("To", "budi@warungsenja.example"));
    assert_eq!(goes_along(Verb::Allow, "file", &json!("notes.md")), None);
}

#[test]
fn only_a_command_that_can_send_a_mail_says_so() {
    for command in [
        "echo hi | mail -s Order orders@roaster.example",
        "/usr/sbin/sendmail orders@roaster.example < letter.txt",
        "curl smtp://post.example --mail-rcpt '<orders@roaster.example>'",
    ] {
        assert!(may_send(command), "{command}");
    }
    for command in [
        "npm test",
        "mail",
        "git log --author=mia@kopiarunika.example",
        "echo mail@kopiarunika.example",
        "curl https://roaster.example/prices",
        "npm i @scope/mail",
    ] {
        assert!(!may_send(command), "{command}");
    }
}

#[test]
fn the_number_of_people_stands_where_it_was_counted() {
    let mut r = request(json!([]));
    r.always_asks_id = Some(Some("mass_messaging".into()));
    r.people = Some(46);
    assert_eq!(r.consequence("Mia").as_deref(), Some("46 people get this. Troupe can't undo it."));
}
