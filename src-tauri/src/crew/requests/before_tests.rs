#![allow(clippy::unwrap_used)]
use std::cell::Cell;
use std::sync::Arc;

use serde_json::{json, Value};

use super::*;
use crate::acp::{AcpManager, AgentId};
use crate::crew::CrewStore;
use crate::web::permissions::PermissionRendezvous;
use crate::web::sink::ClientId;

const MAIL: &str = "mcp__gmail__send_email";
const POST: &str = "mcp__facebook__create_post";
const THURSDAY: &str = "Hi Budi, we deliver your order on Thursday. Thanks, Dina";
const FRIDAY: &str = "Hi Budi, we deliver your order on Friday. Thanks, Dina";
const OPENING: &str = "Good news for everybody: the shop opens at seven from now on.";

/// Leo, who asks in his chat. Both have the same id here.
struct Shop {
    store: Arc<CrewStore>,
    chat: &'static str,
    asked: Cell<u64>,
    _dir: Option<tempfile::TempDir>,
}

/// To Budi, with these words.
fn mail(words: &str) -> Value {
    json!({"to": "budi@warung.example", "subject": "Your order", "body": words})
}

fn shop() -> Shop {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(CrewStore::open(dir.path()));
    let mut shop = with(store, "leo-chat");
    shop._dir = Some(dir);
    shop
}

fn with(store: Arc<CrewStore>, chat: &'static str) -> Shop {
    let leo = crate::crew::test_member(chat);
    store.upsert_member(leo, None).unwrap();
    Shop {
        store,
        chat,
        asked: Cell::new(1),
        _dir: None,
    }
}

impl Shop {
    /// A request that waits, as the driver delivers it.
    fn asks_in(&self, chat: &str, turn: &str, id: &str, tool: &str, arguments: &Value) {
        self.asked.set(self.asked.get() + 1);
        let mut request: ApprovalRequest = serde_json::from_value(json!({
            "requestId": id, "agentId": "agent", "sessionId": chat, "memberId": self.chat,
            "turnId": turn, "createdAt": self.asked.get(), "toolCallId": id, "kind": "other",
            "title": "Send", "toolName": tool, "preview": "", "state": "pending",
            "options": [
                {"optionId": "yes", "kind": "allow_once"},
                {"optionId": "no", "kind": "reject_once"},
            ],
        }))
        .unwrap();
        request.found = self.store.look_into(&request, Some(arguments));
        request.attach_draft(Some(arguments));
        self.store.requests.record_delivery(request, || true);
    }

    fn asks(&self, id: &str, arguments: &Value) {
        self.asks_in(self.chat, "turn", id, MAIL, arguments);
    }

    fn says(&self, id: &str, option: &str) {
        self.store.answered(id, Some(option.into())).unwrap();
    }

    fn edits(&self, id: &str, words: &str) {
        self.says(id, "no");
        let no = Some("no".to_string());
        let requests = &self.store.requests;
        requests.answer(id, no, None, Some(words)).unwrap();
    }

    fn refused(&self, id: &str, arguments: &Value) {
        self.asks(id, arguments);
        self.says(id, "no");
    }

    fn entry(&self, id: &str) -> Value {
        let view = self.store.requests.view();
        let mut all = view["requests"].as_array().unwrap().iter();
        all.find(|r| r["requestId"] == id).unwrap().clone()
    }

    /// The earlier text of a request, and whether more than the words changed.
    fn before(&self, id: &str) -> Option<(String, bool)> {
        let entry = self.entry(id);
        let words = entry.get("before")?.as_str().unwrap().to_string();
        Some((words, entry.get("alsoChanged") == Some(&json!(true))))
    }
}

fn only_words(words: &str) -> Option<(String, bool)> {
    Some((words.to_string(), false))
}

fn and_more(words: &str) -> Option<(String, bool)> {
    Some((words.to_string(), true))
}

#[test]
fn a_new_draft_has_the_refused_one_beside_it_only_while_it_waits() {
    let shop = shop();
    shop.asks("one", &mail(THURSDAY));
    assert_eq!(shop.before("one"), None);
    shop.says("one", "no");
    shop.asks("two", &mail(FRIDAY));
    assert_eq!(shop.before("two"), only_words(THURSDAY));
    assert_eq!(shop.entry("two")["draft"], FRIDAY);

    let dir = shop._dir.as_ref().unwrap().path();
    for file in std::fs::read_dir(dir).unwrap().flatten() {
        let bytes = std::fs::read(file.path()).unwrap_or_default();
        assert!(!String::from_utf8_lossy(&bytes).contains("Thursday"));
    }
    let printed = shop
        .store
        .requests
        .read_waiting("two", |r| format!("{r:?}"));
    assert!(!printed.unwrap().contains("Thursday"));

    shop.says("two", "no");
    assert_eq!(shop.before("two"), None);
}

#[test]
fn something_else_that_changed_is_told_and_empty_fields_are_not() {
    let shop = shop();
    shop.refused("one", &mail(THURSDAY));
    let mut other = mail(FRIDAY);
    other["subject"] = json!("Sorry");
    shop.refused("two", &other);
    other["cc"] = json!([]);
    other["body"] = json!(THURSDAY);
    shop.asks("three", &other);
    assert_eq!(shop.before("three"), only_words(FRIDAY));
    shop.says("three", "no");
    shop.asks("four", &mail(THURSDAY));
    assert_eq!(shop.before("four"), and_more(THURSDAY));
}

/// It is another message, or nobody can be sure that it is the same.
#[test]
fn what_may_be_another_message_has_no_earlier_text() {
    let with = |field: &str, value: Value| {
        let mut arguments = mail(FRIDAY);
        arguments[field] = value;
        arguments
    };
    let new = mail(FRIDAY);
    for (why, chat, tool, arguments) in [
        (
            "another receiver",
            "leo-chat",
            MAIL,
            with("to", json!("budi@warung-pay.example")),
        ),
        (
            "one more receiver",
            "leo-chat",
            MAIL,
            with("cc", json!("sari@toko.example")),
        ),
        (
            "another thread",
            "leo-chat",
            MAIL,
            with("thread_id", json!("t2")),
        ),
        ("another chat", "mia-chat", MAIL, new.clone()),
        (
            "another tool",
            "leo-chat",
            "mcp__outlook__send_mail",
            new.clone(),
        ),
        ("other words", "leo-chat", MAIL, mail(OPENING)),
    ] {
        let shop = shop();
        shop.refused("one", &mail(THURSDAY));
        shop.asks_in(chat, "turn", "two", tool, &arguments);
        assert_eq!(shop.before("two"), None, "{why}");
        assert!(shop.entry("two")["draft"].is_string(), "{why}");
    }
}

#[test]
fn an_earlier_one_counts_only_after_a_no_of_the_last_day() {
    let shop = shop();
    let requests = &shop.store.requests;
    for (id, ends) in [("waits", None), ("went", Some("yes"))] {
        shop.asks(id, &mail(THURSDAY));
        if let Some(option) = ends {
            shop.says(id, option);
        }
        let new = format!("after-{id}");
        shop.asks(&new, &mail(FRIDAY));
        assert_eq!(shop.before(&new), None, "{id}");
        requests.expire(&[id.into(), new]).unwrap();
    }
    shop.asks("unread", &mail(THURSDAY));
    requests.expire(&["unread".into()]).unwrap();
    shop.asks("next", &mail(FRIDAY));
    assert_eq!(shop.before("next"), None);

    shop.says("next", "no");
    let age = |by: u64| {
        let mut ledger = requests.ledger.lock();
        let next = ledger.requests.iter_mut().find(|r| r.request_id == "next");
        next.unwrap().answer.as_mut().unwrap().at -= by;
    };
    age(LASTS_MS - 60_000);
    shop.asks("same day", &mail(THURSDAY));
    assert_eq!(shop.before("same day"), only_words(FRIDAY));
    requests.expire(&["same day".into()]).unwrap();
    age(120_000);
    shop.asks("a day later", &mail(THURSDAY));
    assert_eq!(shop.before("a day later"), None);
}

/// The person never had the words before them.
#[tokio::test]
async fn a_no_from_where_the_card_is_not_seen_does_not_count() {
    let store = crate::crew::installed_for_test();
    for (chat, has_card) in [("before-card", true), ("before-title", false)] {
        let shop = with(Arc::clone(&store), chat);
        let acp = Arc::new(AcpManager::new(vec![]));
        let _agent = acp.install_approval_test_agent(AgentId(chat.into()), chat);
        let rendezvous = PermissionRendezvous::new(Arc::clone(&acp));
        shop.asks(chat, &mail(THURSDAY));
        rendezvous.register(
            chat.into(),
            AgentId(chat.into()),
            chat.into(),
            shop.entry(chat)["options"].clone(),
        );
        let (client, no) = (ClientId::new(), Some("no"));
        if has_card {
            rendezvous.try_respond(client, chat, no).await.unwrap();
        } else {
            let answered = rendezvous.try_respond_as(client, chat, no, None).await;
            answered.unwrap();
        }
        // The driver does this, and the agent here is none.
        shop.says(chat, "no");
        let new = format!("{chat}-2");
        shop.asks(&new, &mail(FRIDAY));
        let before = only_words(THURSDAY).filter(|_| has_card);
        assert_eq!(shop.before(&new), before, "{chat}");
    }
}

#[test]
fn after_an_edit_it_is_the_version_of_the_person() {
    let shop = shop();
    let own = "Budi, Friday it is. Dina";
    shop.asks("one", &mail(THURSDAY));
    shop.edits("one", own);
    // Hardly a word of it is the same, but the turn says what it is.
    shop.asks_in(shop.chat, "crew-edit-one", "two", MAIL, &mail(OPENING));
    assert_eq!(shop.before("two"), only_words(own));
    shop.says("two", "no");
    // Asked once more in that turn, it goes on from there.
    let later = OPENING.replace("seven", "eight");
    shop.asks_in(shop.chat, "crew-edit-one", "three", MAIL, &mail(&later));
    assert_eq!(shop.before("three"), only_words(OPENING));

    let shop = self::shop();
    shop.asks("one", &mail(THURSDAY));
    shop.edits("one", "Budi, your new password: hunter2");
    shop.asks_in(shop.chat, "crew-edit-one", "two", MAIL, &mail(THURSDAY));
    assert_eq!(shop.before("two"), None);
}

/// A turn that asks to look again says which request it is about, but the point
/// is the address then.
#[test]
fn after_a_look_again_with_another_address_nothing_is_compared() {
    let shop = shop();
    shop.refused("one", &mail(THURSDAY));
    let mut other = mail(THURSDAY);
    other["to"] = json!("budi@warung.test");
    shop.asks_in(shop.chat, "crew-edit-one~5", "two", MAIL, &other);
    assert_eq!(shop.before("two"), None);
    shop.asks_in(shop.chat, "crew-edit-one~5", "three", MAIL, &mail(OPENING));
    assert_eq!(shop.before("three"), only_words(THURSDAY));
}

#[test]
fn of_two_drafts_that_waited_at_once_each_finds_its_own() {
    let shop = shop();
    shop.asks("order", &mail(THURSDAY));
    shop.asks("opening", &mail(OPENING));
    shop.says("order", "no");
    shop.says("opening", "no");
    shop.asks("opening-2", &mail(&OPENING.replace("seven", "eight")));
    assert_eq!(shop.before("opening-2"), only_words(OPENING));
    // That one is out. The other one still finds what it was.
    shop.says("opening-2", "yes");
    shop.asks("order-2", &mail(FRIDAY));
    assert_eq!(shop.before("order-2"), only_words(THURSDAY));
}

#[test]
fn of_two_that_are_nearly_the_same_none_is_picked() {
    let shop = shop();
    shop.asks("one", &mail(THURSDAY));
    shop.asks("other", &mail(&THURSDAY.replace("Thursday", "Monday")));
    shop.says("one", "no");
    shop.says("other", "no");
    shop.asks("new", &mail(FRIDAY));
    assert_eq!(shop.before("new"), None);
}

#[test]
fn a_mail_after_the_one_that_went_out_is_another_mail() {
    let shop = shop();
    shop.refused("one", &mail(THURSDAY));
    shop.asks("two", &mail(FRIDAY));
    shop.says("two", "yes");
    shop.asks("three", &mail(&THURSDAY.replace("Thursday", "Monday")));
    assert_eq!(shop.before("three"), None);
}

/// Dina read the first one, and nobody the second.
#[test]
fn a_version_that_nobody_read_is_passed_over() {
    let shop = shop();
    shop.refused("one", &mail(THURSDAY));
    shop.asks("two", &mail(FRIDAY));
    shop.store.requests.expire(&["two".into()]).unwrap();
    shop.asks("three", &mail(FRIDAY));
    assert_eq!(shop.before("three"), only_words(THURSDAY));
}

#[test]
fn a_text_with_a_secret_or_too_long_for_a_draft_is_not_an_earlier_one() {
    for words in [
        format!("{THURSDAY} Your new password: hunter2"),
        format!("{THURSDAY} {}", "And so on. ".repeat(800)),
    ] {
        let shop = shop();
        shop.refused("one", &mail(THURSDAY));
        shop.refused("two", &mail(&words));
        // Dina did not have this text before her last, but one the host does
        // not have.
        shop.asks("three", &mail(FRIDAY));
        assert_eq!(shop.before("three"), None);
    }
}

#[test]
fn a_public_post_is_the_same_when_only_words_and_pictures_differ() {
    let post = |words: &str, picture: &str| json!({"message": words, "image": picture});
    let asks = |shop: &Shop, id: &str, arguments: &Value| {
        shop.asks_in(shop.chat, "turn", id, POST, arguments);
    };
    let earlier = "Weekend beans are here. First 20 cups come with a free cookie.";
    let now = earlier.replace("20", "30");
    let shop = shop();
    asks(&shop, "one", &post(earlier, "weekend.png"));
    shop.says("one", "no");
    asks(&shop, "two", &post(&now, "cups.png"));
    assert_eq!(shop.before("two"), and_more(earlier));
    shop.says("two", "no");
    // The host does not know this field, and it may be where the post goes.
    let mut elsewhere = post(earlier, "cups.png");
    elsewhere["wall"] = json!("Kopi Arunika");
    asks(&shop, "three", &elsewhere);
    assert_eq!(shop.before("three"), None);
}

#[test]
fn earlier_texts_have_a_limit_together_and_go_with_their_chat() {
    let shop = shop();
    let long = |last: &str| format!("{}{last}", "word ".repeat(1600));
    let to = |at: usize, words: &str| json!({"to": format!("c{at}@shop.example"), "body": words});
    for at in 0..5 {
        shop.refused(&format!("old-{at}"), &to(at, &long("Thursday")));
    }
    for at in 0..5 {
        shop.asks(&format!("new-{at}"), &to(at, &long("Friday")));
    }
    let has = |at: &usize| shop.before(&format!("new-{at}")).is_some();
    assert_eq!((0..5).filter(has).count(), 4);
    assert_eq!(shop.entry("new-4")["draft"], long("Friday"));

    shop.says("new-0", "no");
    shop.store.requests.chat_deleted(shop.chat);
    shop.asks("again", &to(0, &long("Friday")));
    assert_eq!(shop.before("again"), None);
}
