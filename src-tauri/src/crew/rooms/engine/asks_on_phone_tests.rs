//! What the crew asks, on Dina's phone: what stands there, what her press or
//! her words do, and what stands there in the end. The agent is one that only
//! notes the answers it gets.

use super::*;
use crate::crew::approvals::{mcp_server, mentions_payment, redact_title, GuardContext};
use crate::crew::check::Found;
use crate::crew::from_phone;
use crate::crew::messenger::test_host::{apps, Phone};
use crate::crew::messenger::{self, Kind};
use crate::crew::requests::ApprovalRequest;
use crate::web::permissions::PermissionRendezvous;
use crate::web::sink::{ClientId, EventSink};

#[path = "just_does_it_on_phone_tests.rs"]
mod just_does_it_on_phone_tests;
#[path = "no_yes_from_phone_tests.rs"]
mod no_yes_from_phone_tests;
#[path = "said_once_on_phone_tests.rs"]
mod said_once_on_phone_tests;
#[path = "typed_on_phone_tests.rs"]
mod typed_on_phone_tests;

const ASKS: &str = "asks-agent";
/// Where the link of the crew's messages goes.
const OPEN: &str = "\n[Open Troupe]";

/// Mia has some apps, and can ask Dina something.
struct Asking {
    shop: Shop,
    phone: Phone,
    /// The answers that the agent got.
    got: Arc<Mutex<Vec<Value>>>,
}

/// What Mia wants to do.
#[derive(Clone)]
struct Wants {
    tool: &'static str,
    kind: &'static str,
    title: String,
    raw: Value,
    options: Value,
    found: Found,
    chat: String,
    turn: Option<String>,
    /// The sub-agent of Mia's that asks, when it is not she.
    child: Option<&'static str>,
}

fn once() -> Value {
    json!([
        { "optionId": "yes", "name": "Allow", "kind": "allow_once" },
        { "optionId": "always", "name": "Always", "kind": "allow_always" },
        { "optionId": "no", "name": "Reject", "kind": "reject_once" }
    ])
}

/// A mail to Budi.
fn mail(text: &str) -> Wants {
    Wants {
        tool: "mcp__gmail__send_email",
        kind: "other",
        title: "Reply to Budi".to_string(),
        raw: json!({ "body": text, "to": "Budi" }),
        options: once(),
        found: Found::default(),
        chat: chat_of("mia"),
        turn: None,
        child: None,
    }
}

/// How [`mail`] is told, without its buttons.
fn told(text: &str) -> String {
    format!("Mia\nwants to reply to Budi\n\"Send email\" in Gmail\n\nTo: Budi\n\n{text}")
}

impl Asking {
    async fn open() -> Self {
        Self::with(vec![]).await
    }

    /// Mia's next turns go like `turns`.
    async fn with(turns: Vec<FakeTurn>) -> Self {
        Self::of(Shop::open(turns).await)
    }

    fn of(shop: Shop) -> Self {
        let mut mia = shop.host.crew.state().member("mia").cloned().unwrap();
        mia.mcp_servers = ["gmail", "instagram", "bank", "notes", "terminal"]
            .map(str::to_string)
            .to_vec();
        shop.host.crew.upsert_member(mia, None).unwrap();
        let acp = &shop.host.acp;
        let got = acp.install_approval_test_agent(AgentId(ASKS.to_string()), "asks-chat");
        let requests = PermissionRendezvous::new(Arc::clone(acp));
        shop.host.relay.set_rendezvous(Arc::new(requests));
        let questions = QuestionRendezvous::new(Arc::clone(acp));
        shop.host.relay.set_question_rendezvous(Arc::new(questions));
        shop.host.crew.requests.on_change(|_| messenger::look());
        let phone = Phone::of(&shop.dina);
        Self { shop, phone, got }
    }

    /// The computer starts again: whatever waited there waits no more.
    async fn starts_again(self, waiting: &[&str], policy: RemotePolicy) -> Self {
        let ids: Vec<String> = waiting.iter().map(|id| (*id).to_string()).collect();
        self.shop.host.crew.requests.expire(&ids).unwrap();
        let acp = &self.shop.host.acp;
        let requests = PermissionRendezvous::new(Arc::clone(acp));
        self.shop.host.relay.set_rendezvous(Arc::new(requests));
        let shop = self.shop.starts_again(policy).await;
        Self { shop, ..self }
    }

    /// Mia's own chat runs `turn` from here on.
    fn runs(&self, turn: &str, origin: TurnOrigin) {
        let sink = &self.shop.host.engine.sink;
        sink.note_prompt_accepted(&chat_of("mia"), Some(turn), origin);
    }

    /// Mia asks for `wants` as the request `id`, the way the driver has it.
    fn wants(&self, id: &str, wants: &Wants) {
        let crew = &self.shop.host.crew;
        let raw = Some(&wants.raw).filter(|raw| !raw.is_null());
        let mut checks = GuardContext::from_raw(raw);
        checks.payment_title = mentions_payment(&wants.title);
        checks.looks_wrong = wants.found.needs_screen();
        let title = redact_title(&wants.title, Some(wants.tool), Some(wants.kind));
        let mut request: ApprovalRequest = serde_json::from_value(json!({
            "requestId": id, "agentId": ASKS, "sessionId": wants.chat, "turnId": wants.turn,
            "memberId": "mia", "createdAt": now(), "toolCallId": format!("call-{id}"),
            "kind": wants.kind, "title": title, "toolName": wants.tool,
            "mcpServer": mcp_server(wants.tool), "options": wants.options,
            "preview": checks.preview, "state": "pending", "answer": null
        }))
        .unwrap();
        request.found = wants.found.clone();
        request.attach_draft(raw);
        let allowed = crew.approve_request(&mut request, &checks, &apps(), true);
        assert_eq!(allowed.unwrap(), None);
        crew.requests.keep_checks(id, checks);
        crew.requests.insert(request).unwrap();
        self.raises(id, wants);
    }

    /// The agent waits for the answer to the request `id`.
    fn raises(&self, id: &str, wants: &Wants) {
        let mut event = json!({
            "agentId": ASKS, "sessionId": wants.chat, "requestId": id,
            "options": wants.options,
            "toolCall": {
                "toolCallId": format!("call-{id}"), "kind": wants.kind, "title": wants.title,
                "rawInput": wants.raw
            }
        });
        if let Some(child) = wants.child {
            event["subagentId"] = json!(child);
        }
        if wants.raw.is_null() {
            event["toolCall"]
                .as_object_mut()
                .unwrap()
                .remove("rawInput");
        }
        self.shop
            .host
            .chat_event(events::EVENT_PERMISSION_REQUEST, event);
        messenger::look();
    }

    /// Mia asks `question` in `chat`, with these answers.
    fn asks(&self, id: &str, chat: &str, question: &str, answers: &[&str], takes_words: bool) {
        let options = answers.iter().map(|label| {
            let value = format!("value of {label}");
            json!({ "value": value, "label": label })
        });
        let event = json!({
            "agentId": ASKS, "sessionId": chat, "questionId": id, "question": question,
            "allowFreeText": takes_words, "multiSelect": false,
            "options": options.collect::<Vec<_>>()
        });
        self.shop
            .host
            .chat_event(events::EVENT_QUESTION_REQUEST, event);
        messenger::look();
    }

    /// Waits until the last message is `text`, and there are `count` of them.
    async fn shows(&self, count: usize, text: &str) {
        let is_so = |talk: &[String]| talk.len() == count && talk[count - 1] == text;
        self.phone.shows(&self.shop.dina, is_so).await;
    }

    /// What stands there after a while in which nothing should change.
    async fn still_shows(&self) -> Vec<String> {
        a_moment().await;
        self.phone.shows(&self.shop.dina, |_| true).await
    }

    fn presses(&self, (code, on): &(String, i64)) {
        self.shop.telegram.presses(code, *on);
    }

    /// The notices on the first `count` presses.
    async fn notices(&self, count: usize) -> Vec<String> {
        let all = || self.shop.telegram.calls_of("answerCallbackQuery");
        until(|| all().len() >= count).await;
        let text = |call: Value| call["text"].as_str().unwrap_or_default().to_string();
        all().into_iter().map(text).collect()
    }

    /// The options that the agent was told, in their order.
    fn told(&self) -> Vec<Value> {
        let got = self.got.lock();
        let option = |one: &Value| one["permission"]["optionId"].clone();
        got.iter().map(option).collect()
    }

    /// Dina writes `text` now.
    async fn hears(&self, text: &str) {
        let fields = json!({ "text": text, "date": now() / 1000 });
        self.shop.telegram.writes_with(DINA, fields);
        self.shop.has_read().await;
    }
}

fn now() -> i64 {
    i64::try_from(crate::crew::store::now_ms()).unwrap()
}

#[tokio::test]
async fn a_mail_goes_after_her_send_and_the_message_says_so() {
    let mia = Asking::open().await;
    mia.wants("r-1", &mail("We take 20 kg."));
    let open = format!("{}\n[Send]\n[Don't send]{OPEN}", told("We take 20 kg."));
    mia.shows(1, &open).await;
    mia.presses(&mia.phone.button(0, "Send"));
    assert_eq!(mia.notices(1).await, ["Allowed to send"]);
    assert_eq!(mia.told(), ["yes"], "this once, and no more");
    mia.shows(1, &format!("{}\n\nAllowed to send", told("We take 20 kg.")))
        .await;
    let ledger = mia.shop.host.crew.requests.view();
    let answer = &ledger["requests"][0]["answer"];
    assert_eq!(answer["deviceId"], "messenger:telegram");
    assert_eq!(answer["deviceName"], "Telegram");
    assert!(mia.shop.host.crew.state().rules.is_empty());
    assert!(mia.shop.mia.lock().is_empty(), "it costs no turn");
}

#[tokio::test]
async fn a_no_is_a_no() {
    let mia = Asking::open().await;
    mia.wants("r-1", &mail("We take 20 kg."));
    mia.phone
        .shows(&mia.shop.dina, |talk| talk.len() == 1)
        .await;
    mia.presses(&mia.phone.button(0, "Don't send"));
    assert_eq!(mia.notices(1).await, ["Not sent"]);
    assert_eq!(mia.told(), ["no"]);
    mia.shows(1, &format!("{}\n\nNot sent", told("We take 20 kg.")))
        .await;
}

#[tokio::test]
async fn a_mail_of_4000_characters_has_send_and_one_that_is_cut_has_not() {
    let mia = Asking::open().await;
    let long = |count: usize| "Coffee ".repeat(count).trim().to_string() + "!";
    let whole = long(571) + &"a".repeat(3);
    assert_eq!(whole.chars().count(), 4000);
    mia.wants("r-1", &mail(&whole));
    let open = format!("{}\n[Send]\n[Don't send]{OPEN}", told(&whole));
    mia.shows(1, &open).await;
    mia.presses(&mia.phone.button(0, "Don't send"));
    mia.notices(1).await;

    mia.wants("r-2", &mail(&long(700)));
    let talk = mia.phone.shows(&mia.shop.dina, |talk| talk.len() == 2);
    let cut = talk.await.remove(1);
    let end =
        format!("…\n\nThis is not all of it.\n\nTo say yes, open Troupe.\n[Don't send]{OPEN}");
    assert!(cut.ends_with(&end), "{cut}");
}

#[tokio::test]
async fn the_first_of_two_presses_counts() {
    let mia = Asking::open().await;
    mia.wants("r-1", &mail("We take 20 kg."));
    mia.phone
        .shows(&mia.shop.dina, |talk| talk.len() == 1)
        .await;
    let (no, yes) = (
        mia.phone.button(0, "Don't send"),
        mia.phone.button(0, "Send"),
    );
    mia.presses(&no);
    mia.presses(&yes);
    mia.presses(&yes);
    let mut notices = mia.notices(3).await;
    notices.sort_unstable();
    assert_eq!(
        notices,
        ["No longer waiting", "No longer waiting", "Not sent"]
    );
    assert_eq!(mia.told(), ["no"]);
}

/// The line broke after Telegram had the message, so it came a second time.
#[tokio::test]
async fn a_request_that_came_twice_is_answered_once_and_both_say_so() {
    let mia = Asking::open().await;
    mia.shop
        .telegram
        .fail_next("sendMessage", Fault::LineBreaksAfter);
    mia.wants("r-1", &mail("We take 20 kg."));
    mia.phone
        .shows(&mia.shop.dina, |talk| talk.len() == 2)
        .await;
    let first = mia.phone.button(0, "Send");
    mia.presses(&first);
    let ended = format!("{}\n\nAllowed to send", told("We take 20 kg."));
    mia.shows(2, &ended).await;
    // The host knows only of the second one, until this one is pressed again.
    mia.presses(&first);
    let both = |talk: &[String]| talk == [ended.as_str(), ended.as_str()];
    mia.phone.shows(&mia.shop.dina, both).await;
    let mut notices = mia.notices(2).await;
    notices.sort_unstable();
    assert_eq!(notices, ["Allowed to send", "No longer waiting"]);
    assert_eq!(mia.told(), ["yes"]);
}

#[tokio::test]
async fn an_answer_on_the_computer_changes_the_message() {
    let mia = Asking::open().await;
    let answers = |id: &'static str, option: &'static str| {
        let host = &mia.shop.host;
        let requests = host.relay.rendezvous().unwrap();
        async move {
            let given = requests.try_respond(ClientId::new(), id, Some(option));
            given.await.unwrap();
        }
    };
    mia.wants("r-1", &mail("We take 20 kg."));
    mia.phone
        .shows(&mia.shop.dina, |talk| talk.len() == 1)
        .await;
    let send = mia.phone.button(0, "Send");
    answers("r-1", "no").await;
    let ledger = &mia.shop.host.crew.requests;
    ledger
        .answer("r-1", Some("no".to_string()), None, None)
        .unwrap();
    let ended = format!("{}\n\nNot sent · on your computer", told("We take 20 kg."));
    mia.shows(1, &ended).await;
    // The phone may still show the old one.
    mia.presses(&send);
    assert_eq!(mia.notices(1).await, ["No longer waiting"]);
    assert_eq!(mia.told(), ["no"]);

    mia.wants("r-2", &mail("And ten bags."));
    mia.phone
        .shows(&mia.shop.dina, |talk| talk.len() == 2)
        .await;
    answers("r-2", "yes").await;
    let chrome = ("web-1".to_string(), Some("Chrome on Linux".to_string()));
    ledger
        .answer("r-2", Some("yes".to_string()), Some(chrome), None)
        .unwrap();
    let ended = format!(
        "{}\n\nAllowed to send · from Chrome on Linux",
        told("And ten bags.")
    );
    mia.shows(2, &ended).await;
}

#[tokio::test]
async fn a_press_after_a_restart_finds_nothing() {
    let mia = Asking::open().await;
    mia.wants("r-1", &mail("We take 20 kg."));
    mia.phone
        .shows(&mia.shop.dina, |talk| talk.len() == 1)
        .await;
    let send = mia.phone.button(0, "Send");
    let mia = mia.starts_again(&["r-1"], RemotePolicy::Unrestricted).await;
    mia.presses(&send);
    assert_eq!(mia.notices(1).await, ["No longer waiting"]);
    mia.shows(
        1,
        &format!("{}\n\nNo longer waiting", told("We take 20 kg.")),
    )
    .await;
    assert!(mia.told().is_empty());
}

#[tokio::test]
async fn a_request_that_a_rule_answers_or_whose_teammate_leaves_is_over() {
    let mia = Asking::open().await;
    mia.wants("r-1", &mail("We take 20 kg."));
    mia.phone
        .shows(&mia.shop.dina, |talk| talk.len() == 1)
        .await;
    mia.shop.host.relay.rendezvous().unwrap().settle("r-1");
    mia.shop.host.crew.requests.let_through("r-1", "rule-1");
    let ended = format!("{}\n\nAllowed without asking", told("We take 20 kg."));
    mia.shows(1, &ended).await;

    mia.wants("r-2", &mail("And ten bags."));
    mia.phone
        .shows(&mia.shop.dina, |talk| talk.len() == 2)
        .await;
    let send = mia.phone.button(1, "Send");
    mia.shop.host.crew.let_go("mia").unwrap();
    mia.presses(&send);
    assert_eq!(mia.notices(1).await, ["No longer waiting"]);
    let is_over = |talk: &[String]| talk[1].ends_with("\n\nNo longer waiting");
    mia.phone.shows(&mia.shop.dina, is_over).await;
    assert!(mia.told().is_empty());
}

#[tokio::test]
async fn of_two_requests_in_one_chat_the_second_comes_after_the_first() {
    let mia = Asking::open().await;
    mia.wants("r-1", &mail("We take 20 kg."));
    mia.wants("r-2", &mail("And ten bags."));
    mia.phone
        .shows(&mia.shop.dina, |talk| talk.len() == 1)
        .await;
    assert_eq!(mia.still_shows().await.len(), 1);
    mia.presses(&mia.phone.button(0, "Send"));
    let open = format!("{}\n[Send]\n[Don't send]{OPEN}", told("And ten bags."));
    mia.shows(2, &open).await;
}

/// It may stay open for as long as the sub-agent works, over many of her turns.
#[tokio::test]
async fn what_a_sub_agent_still_asks_keeps_none_of_her_own_requests_back() {
    let mia = Asking::open().await;
    let childs = Wants {
        child: Some("looks-for-prices"),
        ..mail("What does a bag cost?")
    };
    mia.wants("r-1", &childs);
    mia.phone
        .shows(&mia.shop.dina, |talk| talk.len() == 1)
        .await;
    mia.wants("r-2", &mail("We take 20 kg."));
    let open = format!("{}\n[Send]\n[Don't send]{OPEN}", told("We take 20 kg."));
    mia.shows(2, &open).await;
    mia.presses(&mia.phone.button(1, "Send"));
    assert_eq!(mia.notices(1).await, ["Allowed to send"]);
    assert_eq!(mia.told(), ["yes"]);
    mia.presses(&mia.phone.button(0, "Don't send"));
    mia.notices(2).await;
    assert_eq!(mia.told(), ["yes", "no"]);
}

#[tokio::test]
async fn a_group_that_keeps_to_itself_is_told_once_and_without_a_name() {
    let mia = Asking::open().await;
    let in_group = Wants {
        chat: group_chat_of("mia"),
        ..mail("We take 20 kg.")
    };
    mia.wants("r-1", &in_group);
    let talk = mia.phone.shows(&mia.shop.dina, |talk| talk.len() == 1);
    assert!(talk.await[0].starts_with("Mia in Launch\nwants to reply"));
    let send = mia.phone.button(0, "Send");
    mia.shop.change_group(|group| group.keeps_to_itself = true);
    mia.presses(&send);
    assert_eq!(mia.notices(1).await, ["To say yes, open Troupe."]);

    let private = "Somebody needs you in a group that keeps to itself. Open Troupe.";
    let talk = mia.phone.shows(&mia.shop.dina, |talk| {
        talk.len() == 2 && talk[0] == "The group of this keeps to itself now."
    });
    assert_eq!(talk.await[1], private);
    mia.asks("q-1", &group_chat_of("mia"), "Which plan?", &["Pro"], false);
    assert_eq!(mia.still_shows().await.len(), 2);
    assert!(mia.told().is_empty());
}

#[tokio::test]
async fn with_the_switch_off_only_what_she_began_there_is_told() {
    let mia = Asking::open().await;
    mia.shop.dina.store().set_tells(false).unwrap();
    mia.wants("r-1", &mail("We take 20 kg."));
    assert!(mia.still_shows().await.is_empty());
    mia.shop.host.relay.rendezvous().unwrap().settle("r-1");
    mia.shop
        .host
        .crew
        .requests
        .expire(&["r-1".to_string()])
        .unwrap();
    let from_there = Wants {
        turn: Some(from_phone::turn_id(Kind::Telegram, "1", 5)),
        ..mail("And ten bags.")
    };
    mia.wants("r-2", &from_there);
    let open = format!("{}\n[Send]\n[Don't send]{OPEN}", told("And ten bags."));
    mia.shows(1, &open).await;
}

#[tokio::test]
async fn an_answer_to_a_question_is_a_button() {
    let mia = Asking::open().await;
    mia.asks(
        "q-1",
        &chat_of("mia"),
        "Which plan?",
        &["Basic", "Pro"],
        false,
    );
    mia.shows(1, &format!("Mia asks:\nWhich plan?\n[Basic]\n[Pro]{OPEN}"))
        .await;
    let pro = mia.phone.button(0, "Pro");
    mia.presses(&pro);
    mia.presses(&pro);
    mia.shows(1, "Mia asks:\nWhich plan?\n\nYou answered: Pro")
        .await;
    let mut notices = mia.notices(2).await;
    notices.sort_unstable();
    assert_eq!(notices, ["No longer waiting", "You answered: Pro"]);
    assert_eq!(*mia.got.lock(), [json!({ "answer": ["value of Pro"] })]);
}

#[tokio::test]
async fn her_next_words_answer_what_mia_asks_and_begin_no_turn() {
    let mia = Asking::open().await;
    mia.asks(
        "q-1",
        &chat_of("mia"),
        "Which plan?",
        &["Basic", "Pro"],
        true,
    );
    let open =
        format!("Mia asks:\nWhich plan?\n\nOr just write your answer.\n[Basic]\n[Pro]{OPEN}");
    mia.shows(1, &open).await;
    mia.hears("Mia, the one for a year").await;
    let ended = "Mia asks:\nWhich plan?\n\nYou answered: Mia, the one for a year";
    mia.shows(1, ended).await;
    mia.asks(
        "q-2",
        &chat_of("mia"),
        "And the colour?",
        &["Red", "Blue"],
        true,
    );
    mia.phone
        .shows(&mia.shop.dina, |talk| talk.len() == 2)
        .await;
    mia.hears("Mia, blue").await;
    mia.shows(2, "Mia asks:\nAnd the colour?\n\nYou answered: Mia, blue")
        .await;
    let got = [
        json!({ "answer": ["Mia, the one for a year"] }),
        json!({ "answer": ["value of Blue"] }),
    ];
    assert_eq!(*mia.got.lock(), got);
    a_moment().await;
    assert!(mia.shop.mia.lock().is_empty());
    // The next one is a message again.
    mia.hears("Mia, thank you").await;
    gets(&mia.shop.mia, 1).await;
}

/// The turn she began there runs on while Mia waits for her words.
#[tokio::test]
async fn her_words_also_answer_what_mia_asks_in_the_middle_of_that_work() {
    let (turn, release, runs) = hold();
    let mia = Asking::with(vec![turn]).await;
    mia.hears("Mia, take a plan for us").await;
    runs.await.unwrap();
    let chat = chat_of("mia");
    mia.asks("q-1", &chat, "Which plan?", &["Basic", "Pro"], true);
    let open =
        format!("Mia asks:\nWhich plan?\n\nOr just write your answer.\n[Basic]\n[Pro]{OPEN}");
    mia.shows(1, &open).await;
    mia.hears("The one for a year").await;
    let ended = "Mia asks:\nWhich plan?\n\nYou answered: The one for a year";
    mia.shows(1, ended).await;
    let got = [json!({ "answer": ["The one for a year"] })];
    assert_eq!(*mia.got.lock(), got);
    release.send(()).unwrap();
    a_moment().await;
    assert_eq!(mia.shop.mia.lock().len(), 1, "it is no message of its own");
}

#[tokio::test]
async fn what_the_phone_cannot_answer_says_so() {
    let mia = Asking::open().await;
    let chat = chat_of("mia");
    let in_troupe = format!("To answer, open Troupe.{OPEN}");
    mia.asks("q-1", &chat, "What is the password of the shop?", &[], true);
    let talk = mia
        .phone
        .shows(&mia.shop.dina, |talk| talk.len() == 1)
        .await;
    assert!(!talk[0].contains("shop"), "{talk:?}");
    assert!(talk[0].ends_with(&format!("read it in Troupe.{OPEN}")));

    mia.asks("q-2", &group_chat_of("mia"), "Which one?", &[], true);
    mia.shows(
        2,
        &format!("Mia in Launch asks:\nWhich one?\n\n{in_troupe}"),
    )
    .await;

    let form = json!({
        "agentId": ASKS, "sessionId": teammates_chat_of("mia"), "requestId": "f-1",
        "message": "The address"
    });
    mia.shop
        .host
        .chat_event(events::EVENT_ELICITATION_REQUEST, form);
    // Nothing tells for whom the work in that chat is.
    mia.shows(3, "Somebody on your crew needs you. Open Troupe.")
        .await;
    assert!(mia.got.lock().is_empty());
}

/// She sits at the computer: what she answers there within half a minute never
/// comes to the phone.
#[tokio::test]
async fn a_request_waits_half_a_minute_for_her_at_the_computer() {
    let mia = Asking::open().await;
    mia.shop.dina.is_patient();
    mia.wants("r-1", &mail("We take 20 kg."));
    mia.wants("r-2", &mail("We take 30 kg."));
    assert!(mia.still_shows().await.is_empty());
    let requests = mia.shop.host.relay.rendezvous().unwrap();
    let given = requests.try_respond(ClientId::new(), "r-1", Some("no"));
    given.await.unwrap();
    let ledger = &mia.shop.host.crew.requests;
    ledger
        .answer("r-1", Some("no".to_string()), None, None)
        .unwrap();
    mia.shop.dina.later(30_000);
    let open = format!("{}\n[Send]\n[Don't send]{OPEN}", told("We take 30 kg."));
    mia.shows(1, &open).await;
    assert_eq!(mia.still_shows().await, [open]);
}
