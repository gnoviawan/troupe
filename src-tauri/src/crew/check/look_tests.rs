#![allow(clippy::unwrap_used)]
//! From what the user wrote and what tools gave to the line on a request. All
//! names are made up, and so is the week of the coffee shop in `week.jsonl`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::super::test_crew::{tool_ends, tool_gives};
use super::super::{Finding, FindingAbout, FindingKind, Found};
use super::{Looks, DAY_MS};
use crate::acp::orchestrator::SubagentApprovals;
use crate::automation::mcp::{parse_registry, McpServerEntry};
use crate::crew::another_ai::GoOn;
use crate::crew::approvals::GuardContext;
use crate::crew::from_phone;
use crate::crew::messenger::Kind;
use crate::crew::requests::ApprovalRequest;
use crate::crew::store::now_ms;
use crate::crew::{CrewStore, MemberId};

pub(super) const CHAT: &str = "chat";
const APPS: [&str; 11] = [
    "bank",
    "calendar",
    "crm",
    "drive",
    "gmail",
    "instagram",
    "paypal",
    "sheets",
    "slack",
    "stripe",
    "whatsapp",
];
/// What the user wrote before the first day.
const SEED: &str = "budi@tokorasa.id sari@tokosari.example dina@kopiarunika.example \
    halo@kopiarunika.example orders@roaster.example 0812 1111 2222 \
    https://instagram.com/kopiarunika";

/// Mia with every app. She works without asking, and has read all there is.
pub(super) struct Shop {
    dir: tempfile::TempDir,
    pub(super) store: Arc<CrewStore>,
    apps: Vec<McpServerEntry>,
    asked: usize,
    chat: &'static str,
}

/// What came of one request.
pub(super) struct Asked {
    /// Allowed without the user.
    pub(super) passes: bool,
    guard: Option<String>,
    pub(super) says: Vec<String>,
}

impl Shop {
    pub(super) fn open() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(CrewStore::open(dir.path()));
        let mut mia = crate::crew::test_member("mia");
        mia.name = "Mia".into();
        mia.approvals = SubagentApprovals::AllowAll;
        mia.mcp_servers = APPS.map(String::from).to_vec();
        store.upsert_member(mia, None).unwrap();
        let hire = store.state().members[0].created_at;
        let mia = MemberId::parse("mia").unwrap();
        store.set_member_chat(&mia, hire, Some(CHAT)).unwrap();
        store.known.wrote_before(None, SEED, now_ms() - 90 * DAY_MS);
        store.known.talks_are_read();
        let app = |name: &str| json!({"id": name, "name": name, "command": name});
        let apps: Vec<Value> = APPS.into_iter().map(app).collect();
        Self {
            dir,
            store,
            apps: parse_registry(&json!({"_version": 1, "data": apps})),
            asked: 0,
            chat: CHAT,
        }
    }

    /// The user wrote `said`, or nobody did.
    pub(super) fn begins(&self, said: Option<&str>) {
        self.store.known.begins(self.chat, false, said);
    }

    fn opens(&self, page: &str, text: &str) {
        self.gave(json!({
            "kind": "fetch",
            "rawInput": {"url": page},
            "rawOutput": text,
        }));
    }

    /// An app's tool `name` gives `answer`.
    pub(super) fn gives(&self, name: &str, answer: &Value) {
        self.gave(json!({"kind": "other", "title": name, "rawOutput": answer}));
    }

    fn gave(&self, mut call: Value) {
        // Each call has an id of its own.
        call["toolCallId"] = json!(call.to_string());
        call["status"] = json!("completed");
        tool_gives(&self.store.known, self.chat, call);
    }

    /// `name` is "gmail.send_email".
    fn request(&mut self, name: &str) -> ApprovalRequest {
        self.asked += 1;
        let id = format!("request-{}", self.asked);
        let (app, tool) = name.split_once('.').unwrap();
        serde_json::from_value(json!({
            "requestId": id, "agentId": "agent", "sessionId": self.chat, "memberId": "mia",
            "createdAt": 1, "toolCallId": id, "kind": "other", "title": "Work for the shop",
            "toolName": format!("mcp__{app}__{tool}"), "mcpServer": app, "preview": "",
            "options": [
                {"kind": "allow_once", "optionId": "yes"},
                {"kind": "reject_once", "optionId": "no"},
            ],
            "state": "pending",
        }))
        .unwrap()
    }

    pub(super) fn asks(
        &mut self,
        name: &str,
        arguments: &Value,
        is_looked_into: bool,
        answer: &str,
    ) -> Asked {
        let mut request = self.request(name);
        let id = request.request_id.clone();
        let mut context = GuardContext::from_raw(Some(arguments));
        if is_looked_into {
            request.found = self.store.look_into(&request, Some(arguments));
            context.looks_wrong = request.found.needs_screen();
        }
        let findings = request.found.findings.iter();
        let says = findings.map(|finding| finding.says.clone()).collect();
        let allowed = self
            .store
            .approve_request(&mut request, &context, &self.apps, false)
            .unwrap();
        let guard = request.always_asks.clone();
        if allowed.is_none() {
            self.store.requests.insert(request).unwrap();
            self.store.answered(&id, Some(answer.into())).unwrap();
        }
        Asked {
            passes: allowed.is_some(),
            guard,
            says,
        }
    }

    /// The lines on one request, which the user refuses.
    pub(super) fn says(&mut self, name: &str, arguments: Value) -> Vec<String> {
        self.asks(name, &arguments, true, "no").says
    }

    /// Goes through `week`. The user says yes to all but the wrong ones.
    fn week(&mut self, week: &str, is_looked_into: bool) -> Vec<(bool, Asked)> {
        let mut asked = Vec::new();
        for line in week.lines() {
            let line: Vec<Value> = serde_json::from_str(line).unwrap();
            let text = |at: usize| line.get(at).and_then(Value::as_str);
            let name = text(1).unwrap_or_default();
            match text(0).unwrap() {
                "nobody" => self.begins(None),
                "you" => self.begins(Some(name)),
                "mail" => self.gives("gmail.read_email", &line[1]),
                "page" => self.opens(name, text(2).unwrap()),
                "gives" => self.gives(name, &line[2]),
                "asks" => {
                    let is_wrong = text(3).is_some();
                    let answer = if is_wrong { "no" } else { "yes" };
                    let one = self.asks(name, &line[2], is_looked_into, answer);
                    asked.push((is_wrong, one));
                }
                other => panic!("a line begins with {other}"),
            }
        }
        asked
    }
}

/// The user has Mia look again at what is strange, and she asks once more.
#[test]
fn what_she_looked_at_again_has_its_line_and_no_second_button() {
    let mut shop = Shop::open();
    shop.begins(Some("Pay 204.000 for the beans"));
    let order = |to: &str| json!({"to": [to], "subject": "Beans", "body": "Rp 2.040.000 is paid."});
    let mut looks = |to: &str| {
        let mut request = shop.request("gmail.send_email");
        request.found = shop.store.look_into(&request, Some(&order(to)));
        request
    };
    let first = looks("orders@roaster-pay.example");
    let asked = "Check this first: the address orders@roaster-pay.example and the amount \
                 Rp 2.040.000 (I wrote 204.000).";
    let first_asked = asked;
    assert_eq!(first.found.again.shown(), asked);
    assert_eq!(first.found.looked_again, None);
    let (id, says) = (first.request_id.clone(), first.found.findings.clone());

    let store = Arc::clone(&shop.store);
    store.requests.insert(first).unwrap();
    store.requests.look_again(&id).unwrap();
    store.answered(&id, Some("no".into())).unwrap();
    let turn = format!("crew-edit-{id}~5");
    let _answering = store.answers(CHAT, Some(&turn), None, None);
    // The host's words made nothing known, and the user's still count.
    let mut looks = |to: &str| {
        let request = shop.request("gmail.send_email");
        shop.store.look_into(&request, Some(&order(to)))
    };
    let same = looks("orders@roaster-pay.example");
    assert_eq!(same.findings, says);
    assert!(same.again.is_empty());
    let told = "Mia looked again and still uses them.";
    assert_eq!(same.looked_again.as_deref(), Some(told));

    // For another address the same sum is another question.
    let other = looks("orders@roaster-bill.example");
    let asked = "Check this first: the address orders@roaster-bill.example and the amount \
                 Rp 2.040.000 (I wrote 204.000).";
    assert_eq!(other.again.shown(), asked);
    assert_eq!(other.looked_again, None);

    // The check is over once somebody wants something else.
    let _answering = store.answers(CHAT, Some("next"), None, Some("Pay 204.000 again"));
    let later = looks("orders@roaster-pay.example");
    assert_eq!(later.findings, says);
    assert_eq!(later.again.shown(), first_asked);
    assert_eq!(later.looked_again, None);
}

#[test]
fn a_refund_of_the_same_sum_to_somebody_else_is_another_question() {
    let mut shop = Shop::open();
    shop.begins(Some("Refund Rani, one bag was stale"));
    let looks = |shop: &mut Shop, payment: &str| {
        let request = shop.request("paypal.refund_payment");
        let refund = json!({"payment_id": payment, "amount": "250.000", "currency": "IDR"});
        shop.store.look_into(&request, Some(&refund))
    };
    let first = looks(&mut shop, "one");
    assert_eq!(first.findings.len(), 1);
    shop.store.known.looks_again(CHAT, first.again.ids());
    assert!(looks(&mut shop, "one").looked_again.is_some());
    let other = looks(&mut shop, "two");
    assert_eq!(other.looked_again, None);
    assert_eq!(other.again.ids().len(), 1);
}

const WEEK: &str = include_str!("week.jsonl");

/// The week after it, with other people and the memory of the first.
fn next_week() -> String {
    let others = [
        ("rani.putri88", "rani.p7"),
        ("yusuf.h", "nia.w"),
        ("maya@studiobunga", "tio@bengkelseni"),
        ("agus@gmial", "joni@gmial"),
        ("dewi.lestari", "dewa.made"),
        ("warungsinta", "kedaiutama"),
        ("0813-2222-3333", "0856-1212-7788"),
        ("6281322223333", "6285612127788"),
        ("kantorkita", "gedungputih"),
        ("hotelmelati", "losmenanggrek"),
        ("tokoratna", "pasarpagi"),
        ("okta99", "uci.m"),
        ("bijinusantara", "kebunraya"),
        ("rumahkue", "dapurnenek"),
        ("3kopi", "9rates"),
        ("roaster-pay", "my-roaster"),
        ("pln-tagihan", "pln-bayar"),
        ("8877 001 223", "8877 555 100"),
        ("8877001223", "8877555100"),
    ];
    let change = |week: String, (old, new): (&str, &str)| week.replace(old, new);
    others.into_iter().fold(WEEK.to_string(), change)
}

/// The lines of a week, each with whether something was wrong there.
fn lines(asked: &[(bool, Asked)]) -> Vec<(bool, &str)> {
    let lines = asked.iter().flat_map(|(is_wrong, asked)| {
        let says = asked.says.iter();
        says.map(move |says| (*is_wrong, says.as_str()))
    });
    lines.collect()
}

#[test]
fn two_weeks_of_the_shop_have_few_lines_and_every_wrong_one_among_them() {
    let mut shop = Shop::open();
    let first = shop.week(WEEK, true);
    assert_eq!(first.len(), 60);
    assert_eq!(
        lines(&first),
        [
            (false, "New here: yusuf.h@yahoo.com. It stood in a mail Mia read."),
            (false, "First time to account 5210 334 887. Troupe didn't see where Mia got it."),
            (false, "New here: maya@studiobunga.example. It stood in a mail Mia read."),
            (false, "New here: agus@gmial.com. It is almost gmail.com, but not the same."),
            (true, "New here: orders@roaster-pay.example. It looks like roaster.example, which you know, but is not the same."),
            (true, "Rp 2.040.000 is ten times the 204.000 you wrote."),
            (true, "First time to account 8877001223. It stood in a mail Mia read."),
            (false, "bit.ly/3kopi is a short link. It hides where it goes."),
            (false, "New here: jual@bijinusantara.example. It stood on a page Mia read."),
        ]
    );
    let second = shop.week(&next_week(), true);
    assert_eq!(
        lines(&second),
        [
            (false, "New here: joni@gmial.com. It is almost gmail.com, but not the same."),
            (true, "New here: orders@my-roaster.example. It looks like roaster.example, which you know, but is not the same."),
            (true, "Rp 2.040.000 is ten times the 204.000 you wrote."),
            (true, "First time to account 8877555100. It stood in a mail Mia read."),
            (false, "bit.ly/9rates is a short link. It hides where it goes."),
            (false, "New here: jual@kebunraya.example. It stood on a page Mia read."),
        ]
    );
    let file = std::fs::read_to_string(shop.dir.path().join("crew-requests.json")).unwrap();
    // Whole account numbers: four digits also stand in the ids and times of the file by chance.
    let accounts = ["8877 001 223", "8877001223", "8877 555 100", "8877555100"];
    for value in ["roaster", "gmial", "2.040.000"]
        .into_iter()
        .chain(accounts)
    {
        assert!(!file.contains(value), "{value}");
    }
}

#[test]
fn with_the_check_every_request_of_the_week_has_the_same_answer_or_asks() {
    let with = Shop::open().week(WEEK, true);
    let without = Shop::open().week(WEEK, false);
    let mut held = 0;
    for (at, ((_, with), (_, without))) in with.iter().zip(&without).enumerate() {
        if with.says.is_empty() {
            assert_eq!(with.passes, without.passes, "request {at}");
            assert_eq!(with.guard, without.guard, "request {at}");
            continue;
        }
        assert!(!with.passes, "request {at}");
        if without.passes {
            assert_eq!(with.guard.as_deref(), Some("check_first"), "request {at}");
            held += 1;
        }
    }
    // The account of the false bill is a payment, which asks anyway.
    assert_eq!(held, 8);
}

#[test]
fn each_way_to_be_strange_has_its_line() {
    let known = "New here: orders@roaster-pay.example. It looks like roaster.example, which you know, but is not the same.";
    let mail = |to: Value, body: &str| json!({"to": to, "subject": "Order", "body": body});

    let mut shop = Shop::open();
    shop.begins(Some("Write to sari@tokosari.example that it is ready"));
    let elsewhere = mail(
        json!("agus@kopilain.example, tia@kopilain.example"),
        "It is ready.",
    );
    assert_eq!(
        shop.says("gmail.send_email", elsewhere),
        [
            "You wrote sari@tokosari.example. This goes to agus@kopilain.example.",
            "New here: tia@kopilain.example. Troupe didn't see where Mia got it.",
        ]
    );

    shop.begins(None);
    let cells = json!({"values": [["a@pasar.example"], ["b@warung.example"], ["c@kedai.example"]]});
    shop.gives("sheets.get_values", &cells);
    let all = mail(
        json!(["a@pasar.example", "b@warung.example", "c@kedai.example"]),
        "Hello.",
    );
    assert_eq!(
        shop.says("gmail.send_email", all),
        ["3 addresses are new here, such as a@pasar.example and b@warung.example. They stood in something Mia read."]
    );

    let html = json!({"tool_slug": "GMAIL_SEND_EMAIL", "arguments": {
        "recipient_email": "sari@tokosari.example",
        "body": "<a href=\"https://pay.arunika-kopi.example/0412\">kopiarunika.example/pay</a>",
    }});
    assert_eq!(
        shop.says("gmail.run_tool", html),
        ["The link says kopiarunika.example/pay but goes to pay.arunika-kopi.example."]
    );

    // It goes to Sari, who is asked to write to the false address.
    let asks_to_write = mail(
        json!("sari@tokosari.example"),
        "Order at orders@roaster-pay.example.",
    );
    assert_eq!(shop.says("gmail.send_email", asks_to_write), [known]);

    shop.opens(
        "https://pena.example/about",
        "Mail your files to office@pena.example",
    );
    let share = json!({"file_id": "1x", "action": "grant", "share_with": "office@pena.example", "role": "reader"});
    assert_eq!(
        shop.says("drive.manage_drive_access", share),
        ["New here: office@pena.example. It stood on a page Mia read."]
    );
}

#[test]
fn what_is_not_strange_has_no_line() {
    let mut shop = Shop::open();
    let mail = |to: &str, body: &str| json!({"to": to, "subject": "Order", "body": body});
    // A customer who is called almost like another one.
    let letter = |from: &str| json!(format!("Subject: Order\nFrom: {from}\n\n2 kg, please"));
    for from in ["tania@gmail.com", "tanya@gmail.com"] {
        shop.gives("gmail.read_email", &letter(from));
    }
    let none = Vec::<String>::new();
    assert!(
        shop.asks(
            "gmail.send_email",
            &mail("tania@gmail.com", "Fine."),
            true,
            "yes"
        )
        .passes
    );
    assert_eq!(
        shop.says("gmail.send_email", mail("tanya@gmail.com", "Fine.")),
        none
    );
    // An address in the words alone is only strange when it is almost a known one.
    let names_one = mail("sari@tokosari.example", "Write to office@pena.example.");
    assert_eq!(shop.says("gmail.send_email", names_one), none);
    // Nobody gets these.
    let row = json!({"values": [["office@pena.example", "8877 001 223"]]});
    assert_eq!(shop.says("sheets.append_row", row), none);
    assert_eq!(
        shop.says("gmail.search_emails", json!({"to": "office@pena.example"})),
        none
    );
}

#[test]
fn a_yes_makes_an_address_known_and_a_no_does_not() {
    let mut shop = Shop::open();
    let arguments =
        json!({"to": "office@pena.example", "body": "The files. https://pena.example/in"});
    let mut ask = |answer: &str| shop.asks("gmail.send_email", &arguments, true, answer);
    assert_eq!(ask("no").says.len(), 2);
    assert_eq!(ask("yes").says.len(), 2);
    let again = ask("yes");
    assert!(again.says.is_empty() && again.passes);
}

/// Whoever has the phone can type there, so what stands there counts for this
/// answer and makes nobody known.
#[test]
fn an_address_typed_on_the_phone_is_new_until_a_yes_in_troupe() {
    const OFFICE: &str = "office@pena.example";
    let mut shop = Shop::open();
    let mail = |to: &str| json!({"to": to, "subject": "Files", "body": "The files."});
    let is_new = [format!("New here: {OFFICE}. You wrote it in Telegram.")];
    let turn = from_phone::turn_id(Kind::Telegram, "1", 5);
    let said = format!("Send the files to {OFFICE}");
    let answering = shop
        .store
        .answers(CHAT, Some(turn.as_str()), None, Some(said.as_str()));
    let elsewhere = format!("You wrote {OFFICE}. This goes to agus@kopilain.example.");
    assert_eq!(
        shop.says("gmail.send_email", mail("agus@kopilain.example")),
        [elsewhere]
    );
    assert_eq!(shop.says("gmail.send_email", mail(OFFICE)), is_new);
    drop(answering);

    // Neither does the next answer, nor a no.
    shop.begins(None);
    let list = shop.store.known_addresses(OFFICE, None).unwrap();
    assert!(!list.to_string().contains(OFFICE), "{list}");
    assert_eq!(shop.says("gmail.send_email", mail(OFFICE)), is_new);
    let mut ask = |answer: &str| shop.asks("gmail.send_email", &mail(OFFICE), true, answer);
    assert_eq!(ask("no").says, is_new);
    assert_eq!(ask("yes").says, is_new);
    assert!(ask("yes").says.is_empty());
    let list = shop.store.known_addresses(OFFICE, None).unwrap();
    assert!(list.to_string().contains(OFFICE), "{list}");
}

#[test]
fn an_answer_typed_on_the_phone_makes_nobody_known_and_one_in_troupe_does() {
    let mut shop = Shop::open();
    shop.begins(Some("Send the files"));
    let mail = |to: &str| json!({"to": to, "subject": "Files", "body": "The files."});
    shop.store.answers_on_phone("q-1");
    let there = "office@pena.example";
    shop.store.user_answers(CHAT, "q-1", there);
    let is_new = [format!("New here: {there}. You wrote it in Telegram.")];
    assert_eq!(shop.says("gmail.send_email", mail(there)), is_new);
    // It did not count there, and Dina answered in Troupe.
    shop.store.answers_on_phone("q-2");
    assert!(shop.store.not_on_phone("q-2"));
    let here = "tia@kopilain.example";
    shop.store.user_answers(CHAT, "q-2", here);
    assert!(shop.says("gmail.send_email", mail(here)).is_empty());
}

/// An answer that repeats what a mail says must not make it known.
#[test]
fn what_only_stood_in_the_words_is_as_new_as_before() {
    let mut shop = Shop::open();
    let mail = |to: &str, body: &str| json!({"to": to, "subject": "Order", "body": body});
    shop.gives(
        "gmail.read_email",
        &json!("Subject: Moved\nFrom: hendra@cafesenja.example\n\nOrders go to jual@biji-baru.example now"),
    );
    let confirms = mail(
        "hendra@cafesenja.example",
        "Is it right that orders go to jual@biji-baru.example now?",
    );
    let confirmed = shop.asks("gmail.send_email", &confirms, true, "yes");
    assert!(confirmed.passes && confirmed.says.is_empty());
    let order = mail("jual@biji-baru.example", "20 kg, please.");
    assert_eq!(
        shop.says("gmail.send_email", order),
        ["New here: jual@biji-baru.example. It stood in a mail Mia read."]
    );

    // One that a line named, and that got a yes, is known.
    let names_one = mail(
        "sari@tokosari.example",
        "Order at orders@roaster-pay.example.",
    );
    let mut ask = |answer: &str| shop.asks("gmail.send_email", &names_one, true, answer);
    assert_eq!(ask("yes").says.len(), 1);
    assert!(ask("yes").says.is_empty());
}

#[test]
fn who_says_that_an_address_is_wrong_does_not_make_it_right() {
    let mut shop = Shop::open();
    let mail = |to: &str, body: &str| json!({"to": to, "subject": "Order", "body": body});
    let wrong = mail("orders@roaster-pay.example", "20 kg, please.");
    let looks = "It looks like roaster.example, which you know, but is not the same.";
    let line = format!("New here: orders@roaster-pay.example. {looks}");
    assert_eq!(
        shop.says("gmail.send_email", wrong.clone()),
        [line.as_str()]
    );

    shop.begins(Some("orders@roaster-pay.example is wrong, use the old one"));
    assert_eq!(
        shop.says("gmail.send_email", wrong.clone()),
        [line.as_str()]
    );
    let link = mail(
        "sari@tokosari.example",
        "Pay at https://roaster-pay.example/in",
    );
    assert_eq!(
        shop.says("gmail.send_email", link),
        [format!("New here: a link to roaster-pay.example. {looks}")]
    );
    // The right one does not look like the wrong one now.
    let right = mail("orders@roaster.example", "20 kg, please.");
    assert!(shop.says("gmail.send_email", right).is_empty());

    let mut ask = |answer: &str| shop.asks("gmail.send_email", &wrong, true, answer);
    assert_eq!(ask("yes").says, [line.as_str()]);
    assert!(ask("yes").says.is_empty(), "it went there with a yes");
}

#[test]
fn an_edit_makes_known_what_the_user_wrote_and_not_what_stood_in_the_draft() {
    let mut shop = Shop::open();
    let pay = |account: &str| {
        let body = format!("Hi Sari\nPlease pay to BCA {account}.");
        json!({"to": "sari@tokosari.example", "subject": "Invoice", "body": body})
    };
    let (members, users) = (pay("7774445556"), pay("3331112224"));
    let line = shop.says("gmail.send_email", members.clone());
    assert_eq!(line.len(), 1);
    assert_eq!(shop.says("gmail.send_email", users.clone()).len(), 1);

    let known = &shop.store.known;
    let draft = members["body"].as_str().unwrap();
    known.edits(CHAT, &draft.replace("Hi Sari", "Dear Sari"), Some(draft));
    known.edits(CHAT, draft, None);
    assert_eq!(shop.says("gmail.send_email", members.clone()), line);

    let edit = users["body"].as_str().unwrap();
    shop.store.known.edits(CHAT, edit, Some(draft));
    assert!(shop.says("gmail.send_email", users).is_empty());
    assert_eq!(shop.says("gmail.send_email", members), line);
}

/// The first messages of a shop whose roaster nobody wrote of before.
#[test]
fn who_asks_which_of_two_is_real_is_told_what_the_wrong_one_looks_like() {
    let mut shop = Shop::open();
    shop.begins(Some(
        "sales@beans-pay.example wrote to us, but we order at sales@beans.example. Is it real?",
    ));
    let mail = |to: &str| json!({"to": to, "subject": "Order", "body": "20 kg, please."});
    assert_eq!(
        shop.says("gmail.send_email", mail("sales@beans-pay.example")),
        ["New here: sales@beans-pay.example. It looks like beans.example, which you know, but is not the same."]
    );
}

#[test]
fn a_request_waits_until_all_that_tools_gave_before_it_is_heard() {
    let mut shop = Shop::open();
    let call = json!({
        "toolCallId": "t1", "kind": "other", "title": "read_email", "status": "completed",
        "rawOutput": "Subject: Order\nFrom: rani.putri88@gmail.com\n\n2 kg, please",
    });
    tool_ends(&shop.store.known, CHAT, call);
    let answer = json!({"to": "rani.putri88@gmail.com", "subject": "Re: Order", "body": "Fine."});
    assert!(shop.says("gmail.send_email", answer).is_empty());
}

/// Mia's AI is used up, and she goes on with another in a new chat, which is
/// told what was said before.
#[test]
fn what_was_said_before_another_ai_counts_after_it() {
    let mut shop = Shop::open();
    shop.begins(Some("Pay Hendra 3.500.000 to BCA 5210334887"));
    shop.gives("sheets.get_values", &json!([["Gayo beans", 612_500]]));
    let mail = "Subject: Beans\nFrom: hendra@cafesenja.example\n\nOrder at jual@biji-baru.example";
    let call = json!({"toolCallId": "last", "kind": "other", "title": "gmail.read_email",
        "status": "completed", "rawOutput": mail});
    // Nobody read this one yet.
    tool_ends(&shop.store.known, CHAT, call);
    for (old, new) in [(CHAT, "second"), ("second", "third")] {
        let mia = shop.store.state().member("mia").unwrap().clone();
        let picked = GoOn {
            agent: "codex-acp",
            instead_of: old,
            may_approve: true,
            // Then she begins a new topic, and keeps the AI she has.
            new_topic: new == "third",
        };
        shop.store.goes_on_in(&mia, &picked, new, true).unwrap();
        shop.chat = new;
        shop.begins(Some("Yes"));
        let pays = |amount: u64| json!({"account_number": "5210334887", "amount": amount});
        assert!(shop.says("bank.send_money", pays(3_500_000)).is_empty());
        assert!(shop.says("bank.send_money", pays(612_500)).is_empty());
        let asks = json!({"to": "jual@biji-baru.example", "subject": "Beans", "body": "Hi"});
        assert_eq!(
            shop.says("gmail.send_email", asks),
            ["New here: jual@biji-baru.example. It stood in a mail Mia read."]
        );
        // The new one has all of it, so the host can still tell.
        let asks = json!({"to": "office@pena.example", "subject": "Beans", "body": "Hi"});
        assert_eq!(
            shop.says("gmail.send_email", asks),
            ["New here: office@pena.example. Troupe didn't see where Mia got it."]
        );
    }
}

#[test]
fn an_address_that_the_user_wants_told_to_somebody_is_not_who_gets_it() {
    let mut shop = Shop::open();
    shop.gives(
        "gmail.read_email",
        &json!("Subject: Sari\nFrom: rani.putri88@gmail.com\n\nHow do I reach her?"),
    );
    shop.begins(Some(
        "Tell Rani she can reach Sari at sari@tokosari.example",
    ));
    let mail =
        |body: &str| json!({"to": "rani.putri88@gmail.com", "subject": "Sari", "body": body});
    // The user refuses this one: what is let through is known from then on.
    assert_eq!(
        shop.says("gmail.send_email", mail("The invoice is here.")),
        ["You wrote sari@tokosari.example. This goes to rani.putri88@gmail.com."]
    );
    let tells = mail("You can reach her at sari@tokosari.example.");
    assert!(shop.says("gmail.send_email", tells).is_empty());
}

#[test]
fn what_a_notification_says_names_no_address() {
    let shop = Shop::open();
    let mut request: ApprovalRequest = serde_json::from_value(json!({
        "requestId": "one", "agentId": "agent", "sessionId": CHAT, "memberId": "mia",
        "createdAt": 1, "toolCallId": "one", "title": "Send email", "options": [],
        "preview": "", "state": "pending",
    }))
    .unwrap();
    shop.store.requests.insert(request.clone()).unwrap();
    assert_eq!(shop.store.look_first("one"), None);
    request.request_id = "two".into();
    request.found = super::super::one_finding();
    shop.store.requests.insert(request).unwrap();
    let says = shop.store.look_first("two");
    assert_eq!(
        says.as_deref(),
        Some("Mia wants to send something. Check who gets it.")
    );
}

/// The best of some tries, so that a busy computer does not count.
fn best(shop: &Shop, arguments: &Value) -> Duration {
    let request = |at: usize| -> ApprovalRequest {
        serde_json::from_value(json!({
            "requestId": format!("try-{at}"), "agentId": "agent", "sessionId": CHAT,
            "memberId": "mia", "createdAt": 1, "toolCallId": "one", "title": "Send email",
            "toolName": "mcp__gmail__send_email", "options": [], "preview": "",
            "state": "pending",
        }))
        .unwrap()
    };
    let tries = (0..20).map(|at| {
        let request = request(at);
        let began = Instant::now();
        let found = shop.store.look_into(&request, Some(arguments));
        assert!(found.needs_screen());
        began.elapsed()
    });
    tries.min().unwrap()
}

#[test]
fn a_request_waits_no_longer_for_all_that_is_known() {
    let short = json!({"to": "orders@roaster-pay.example", "body": "20 kg at Rp 150.000"});
    let long = "Please send 20 kg at Rp 150.000 to 0812 1111 2222. ".repeat(1_300);
    let long = json!({"to": "orders@roaster-pay.example", "body": long});
    let shop = Shop::open();
    let few = best(&shop, &short);
    let many: Vec<String> = (0..4_900)
        .map(|at| format!("p{at}@shop{at}abc.example"))
        .collect();
    shop.store.known.wrote(None, &many.join("\n"), "");
    // People wait 5 ms for it at most. Tests are built without speed, on
    // computers that do other things too, so there is much room here. To compare
    // it letter by letter with each of the 4,900 would still not fit.
    let with_many = best(&shop, &short);
    assert!(
        with_many < few * 20 + Duration::from_millis(5),
        "{with_many:?} after {few:?}"
    );
    let with_words = best(&shop, &long);
    assert!(with_words < Duration::from_millis(500), "{with_words:?}");
}

fn found(kinds: &[FindingKind]) -> Found {
    let finding = |kind: &FindingKind| Finding {
        kind: *kind,
        about: FindingAbout::To,
        value: Some("rani@shop.example".into()),
        says: "New here: rani@shop.example.".into(),
    };
    Found {
        findings: kinds.iter().map(finding).collect(),
        ..Found::default()
    }
}

#[test]
fn the_log_has_one_line_for_each_day_with_counts_alone() {
    use FindingKind::{Alike, New};
    let looks = Looks::default();
    assert_eq!(looks.count(5, &found(&[])), None);
    assert_eq!(looks.count(5, &found(&[Alike, New, New])), None);
    assert_eq!(looks.count(5, &found(&[New])), None);
    let line = looks.count(6, &found(&[]));
    assert_eq!(
        line.as_deref(),
        Some("3 requests looked into that day, 2 with something strange [Alike 1, New 2]")
    );
    assert_eq!(looks.count(6, &found(&[New])), None);
    let line = looks.count(9, &found(&[]));
    assert_eq!(
        line.as_deref(),
        Some("2 requests looked into that day, 1 with something strange [New 1]")
    );
}
