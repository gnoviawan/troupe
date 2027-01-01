#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Connecting, the hello with the code, and the end of it.

use super::super::store::DB_FILE_NAME;
use super::super::test_host::{until, TestHost};
use super::super::test_server::{Fault, StandIn, DINA, KEY, STRANGER};
use super::super::{is_used, look, rings_for, test_install, What};
use super::*;
use crate::web::push::events;

const NOTHING: CrewMessengerState = CrewMessengerState::None;

async fn connect(
    host: &TestHost,
    key: Option<&str>,
) -> Result<(CrewMessenger, Option<CrewMessengerCode>), Refused> {
    host.messenger.connect(Kind::Telegram, key).await
}

/// The texts of what waits for a turn.
fn texts(host: &TestHost) -> Vec<String> {
    let all = host.store().new_ones().unwrap().into_iter();
    all.map(|one| match one.what {
        What::Message(written) => written.text.to_string(),
        other => format!("{other:?}"),
    })
    .collect()
}

#[tokio::test]
async fn whoever_says_the_code_first_is_the_one_who_may_write() {
    let telegram = StandIn::start().await;
    let host = TestHost::new(&telegram);
    telegram.writes("I was here before");
    let (view, code) = connect(&host, Some(KEY)).await.unwrap();
    let code = code.unwrap();
    assert_eq!(view.state, CrewMessengerState::Hello);
    assert_eq!((view.person, view.since), (None, None));
    assert_eq!(code.typed.len(), CODE_LENGTH);
    let link = format!("https://t.me/kopi_crew_bot?start={}", code.typed);
    assert_eq!(code.link, link);

    telegram.writes_with(STRANGER, json!({ "text": "/start K7QM3XPD" }));
    telegram.writes_with(STRANGER, json!({ "text": "hello?" }));
    host.has_read(&telegram).await;
    assert_eq!(host.state(), CrewMessengerState::Hello);

    telegram.writes(&format!("/start {}", code.typed));
    telegram.writes("Mia, what came in today?");
    host.becomes(CrewMessengerState::On).await;
    // The code is used.
    telegram.writes_with(
        STRANGER,
        json!({ "text": format!("/start {}", code.typed) }),
    );
    host.has_read(&telegram).await;
    let person = host.messenger.view().unwrap().person.unwrap();
    assert_eq!(person.name, "Dina Kopi");
    assert_eq!(person.username.as_deref(), Some("dina_kopi"));
    assert_eq!(texts(&host), ["Mia, what came in today?"]);

    // Nobody but her is written to.
    let greeting = host.hears().await;
    assert_eq!(greeting.len(), 1);
    assert!(greeting[0].starts_with("Hi Dina, this is your crew: Mia and Leo."));
    let to = |sent: Value| sent["chat_id"] == DINA;
    assert!(telegram.calls_of("sendMessage").into_iter().all(to));
}

#[tokio::test]
async fn the_code_works_for_ten_minutes_and_a_new_one_ends_it() {
    let telegram = StandIn::start().await;
    let host = TestHost::new(&telegram);
    let before = now();
    let first = host.connects(KEY).await;
    let until = i64::try_from(first.until).unwrap();
    assert!((before + CODE_WORKS_FOR_MS..=now() + CODE_WORKS_FOR_MS).contains(&until));
    assert_eq!(host.messenger.code(until - 1).as_ref(), Some(&first.typed));
    assert_eq!(host.messenger.code(until), None);
    // Nobody could say hello any more, so nothing is read.
    assert_eq!(host.messenger.next_look(until), Ok(None));

    let (_, second) = connect(&host, None).await.unwrap();
    let second = second.unwrap();
    assert_ne!(first.typed, second.typed);
    telegram.writes(&format!("/start {}", first.typed));
    host.has_read(&telegram).await;
    assert_eq!(host.state(), CrewMessengerState::Hello);
    telegram.writes(&format!("/start {}", second.typed));
    host.becomes(CrewMessengerState::On).await;
}

/// Setting the clock back does not make the code work for longer.
#[tokio::test]
async fn the_code_works_for_ten_minutes_whatever_the_clock_says() {
    let telegram = StandIn::start().await;
    let host = TestHost::new(&telegram);
    let code = host.connects(KEY).await;
    if let Some(hello) = host.messenger.hello.lock().as_mut() {
        // Ten minutes went by, and the clock was set back by as much.
        hello.ends = Instant::now();
    }
    assert_eq!(host.messenger.code(now()), None);
    assert_eq!(host.messenger.next_look(now()), Ok(None));
    telegram.writes(&format!("/start {}", code.typed));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(host.state(), CrewMessengerState::Hello);
}

/// After a start nobody can say hello before there is a new code.
#[tokio::test]
async fn the_code_is_gone_when_the_host_is_started_again() {
    let telegram = StandIn::start().await;
    let host = TestHost::new(&telegram);
    host.connects(KEY).await;
    let policy = host.messenger.host.policy;
    let host = host.starts_again(&telegram, policy).await;
    assert_eq!(host.state(), CrewMessengerState::Hello);
    assert_eq!(host.messenger.next_look(now()), Ok(None));
}

#[tokio::test]
async fn what_is_no_key_is_not_asked_about() {
    let telegram = StandIn::start().await;
    let host = TestHost::new(&telegram);
    for pasted in [
        "",
        "123456789:AAF",
        "Use this token to access the HTTP API:",
    ] {
        let refused = connect(&host, Some(pasted)).await.unwrap_err();
        assert_eq!(refused, Refused::NotAKey, "{pasted}");
    }
    assert!(telegram.calls().is_empty());
}

#[tokio::test]
async fn nothing_changes_before_the_messenger_took_the_key() {
    let mut telegram = StandIn::start().await;
    let host = TestHost::with_dina(&telegram).await;
    let other = "987654321:not-a-real-key-not-a-real-key-yyy";
    let refused = connect(&host, Some(other)).await.unwrap_err();
    assert_eq!(refused, Refused::WrongKey);

    telegram.has_webhook("https://example.com/hook");
    let refused = connect(&host, Some(KEY)).await.unwrap_err();
    assert_eq!(refused, Refused::InUse);

    telegram.fail_next("getMe", Fault::TooMany(3));
    let refused = connect(&host, Some(KEY)).await.unwrap_err();
    assert_eq!(refused, Refused::NoLine);
    telegram.stop().await;
    let refused = connect(&host, Some(KEY)).await.unwrap_err();
    assert_eq!(refused, Refused::NoLine);

    assert_eq!(host.state(), CrewMessengerState::On);
    assert_eq!(host.keychain.count(), 1);
}

#[tokio::test]
async fn a_new_key_of_the_same_contact_keeps_the_person_and_another_contact_does_not() {
    let telegram = StandIn::start().await;
    let host = TestHost::with_dina(&telegram).await;
    telegram.writes("Mia, did the roaster answer?");
    host.has_read(&telegram).await;

    let renewed = "123456789:not-a-real-key-not-a-real-key-new";
    telegram.takes_only(renewed);
    let (view, code) = connect(&host, Some(renewed)).await.unwrap();
    assert_eq!((view.state, code), (CrewMessengerState::On, None));
    assert_eq!(texts(&host), ["Mia, did the roaster answer?"]);

    let other = "987654321:not-a-real-key-not-a-real-key-yyy";
    telegram.takes_only(other);
    let (view, code) = connect(&host, Some(other)).await.unwrap();
    assert_eq!((view.state, view.person), (CrewMessengerState::Hello, None));
    assert!(code.is_some());
    assert!(texts(&host).is_empty());
    assert_eq!(host.keychain.count(), 1, "the key before is gone");
}

#[tokio::test]
async fn without_a_key_the_one_that_is_kept_is_used() {
    let telegram = StandIn::start().await;
    let host = TestHost::new(&telegram);
    let refused = connect(&host, None).await.unwrap_err();
    assert_eq!(refused, Refused::NotConnected);

    let host = TestHost::with_dina(&telegram).await;
    host.store().set_state(LinkState::ReadElsewhere).unwrap();
    let (view, code) = connect(&host, None).await.unwrap();
    assert_eq!((view.state, code), (CrewMessengerState::On, None));

    *host.keychain.is_gone.lock() = true;
    let refused = connect(&host, None).await.unwrap_err();
    assert_eq!(refused, Refused::NoKey);
}

#[tokio::test]
async fn a_disconnect_leaves_nothing_and_says_so_there() {
    let telegram = StandIn::start().await;
    let host = TestHost::with_dina(&telegram).await;
    telegram.writes("Mia, did the roaster answer?");
    host.has_read(&telegram).await;

    let gone = host.messenger.disconnect().await.unwrap();
    let view = gone.view;
    assert_eq!((view.state, gone.is_key_left), (NOTHING, false));
    // It waited, and nobody has it.
    assert!(!gone.goes_on);
    assert_eq!((view.kind, view.contact, view.person), (None, None, None));
    assert_eq!(host.keychain.count(), 0);
    assert_eq!(host.store().link().unwrap(), None);
    assert!(texts(&host).is_empty());
    assert_eq!(host.store().next_out(now()).unwrap(), None);
    // The first one was the greeting.
    until(|| telegram.calls_of("sendMessage").len() == 2).await;
    let farewell = &telegram.calls_of("sendMessage")[1];
    assert_eq!(farewell["chat_id"], DINA);

    // Nobody reads any more.
    telegram.writes("Mia?");
    let looks = telegram.calls_of("getUpdates").len();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(telegram.calls_of("getUpdates").len(), looks);

    let again = host.messenger.disconnect().await.unwrap();
    assert_eq!((again.view.state, again.is_key_left), (NOTHING, false));
}

/// Only a new key ends the old one for sure then, and the page says that.
#[tokio::test]
async fn a_key_that_the_keychain_does_not_give_up_is_told() {
    let telegram = StandIn::start().await;
    let host = TestHost::with_dina(&telegram).await;
    *host.keychain.is_gone.lock() = true;
    let gone = host.messenger.disconnect().await.unwrap();
    assert_eq!((gone.view.state, gone.is_key_left), (NOTHING, true));
}

#[tokio::test]
async fn every_change_is_told_with_a_higher_number() {
    let telegram = StandIn::start().await;
    let host = TestHost::with_dina(&telegram).await;
    let mut last = 0;
    let mut newer = |view: CrewMessenger| {
        assert!(view.rev > last, "{} after {last}", view.rev);
        last = view.rev;
        view
    };
    assert!(newer(host.messenger.view().unwrap()).tells);
    assert!(!newer(host.messenger.set_tells(false).unwrap()).tells);
    let policy = host.messenger.host.policy;
    let host = host.starts_again(&telegram, policy).await;
    // The number is the time, and nothing starts again within a millisecond.
    tokio::time::sleep(Duration::from_millis(5)).await;
    assert!(!newer(host.messenger.view().unwrap()).tells);
    newer(host.messenger.disconnect().await.unwrap().view);
    let refused = host.messenger.set_tells(true).unwrap_err();
    assert_eq!(refused, Refused::NotConnected);
}

#[tokio::test]
async fn an_administrator_who_allows_no_writing_from_outside_is_obeyed() {
    let telegram = StandIn::start().await;
    let host = TestHost::with_dina(&telegram).await;
    host.messenger.set_tells(false).unwrap();
    let host = host.starts_again(&telegram, RemotePolicy::ViewOnly).await;
    let refused = connect(&host, Some(KEY)).await.unwrap_err();
    assert_eq!(refused, Refused::Policy(RemotePolicy::ViewOnly));
    let refused = host.messenger.set_tells(true).unwrap_err();
    assert_eq!(refused, Refused::Policy(RemotePolicy::ViewOnly));

    let host = host.starts_again(&telegram, RemotePolicy::Off).await;
    let refused = connect(&host, None).await.unwrap_err();
    assert_eq!(refused, Refused::Policy(RemotePolicy::Off));
    assert_eq!(host.state(), CrewMessengerState::TurnedOff);
    assert_eq!(host.messenger.next_look(now()), Ok(None));
    // Ending it is always allowed, and nothing is sent under this policy.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let sent = telegram.calls().len();
    host.messenger.disconnect().await.unwrap();
    assert_eq!(host.store().link().unwrap(), None);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(telegram.calls().len(), sent);
}

#[tokio::test]
async fn records_of_a_newer_troupe_are_not_touched() {
    let telegram = StandIn::start().await;
    let host = TestHost::new(&telegram);
    host.connects(KEY).await;
    let sent = telegram.calls().len();
    let db = rusqlite::Connection::open(host.dir.path().join(DB_FILE_NAME)).unwrap();
    db.pragma_update(None, "user_version", 99).unwrap();
    let policy = host.messenger.host.policy;
    let host = host.starts_again(&telegram, policy).await;
    assert_eq!(host.messenger.view(), Err(Refused::Unavailable));
    let refused = connect(&host, Some(KEY)).await.unwrap_err();
    assert_eq!(refused, Refused::Unavailable);
    let refused = host.messenger.disconnect().await.unwrap_err();
    assert_eq!(refused, Refused::Unavailable);
    assert_eq!(telegram.calls().len(), sent);
}

/// Every start and every ended turn asks for the messenger, and most people
/// never connect one.
#[tokio::test]
async fn before_somebody_connects_there_is_no_file_and_nothing_to_ask() {
    let telegram = StandIn::start().await;
    let host = TestHost::new(&telegram);
    let is_there = || MessengerStore::is_in(host.dir.path());
    let _installed = test_install::install(Arc::clone(&host.messenger));
    host.messenger.go_on();
    look();
    let ended = events::Event {
        id: "turn-1".to_string(),
        host_id: None,
        state_dir: None,
        chat: Some("chat-1".to_string()),
        chat_title: None,
        kind: events::Kind::TurnFinished,
        created: events::now(),
        excluded_device: None,
        permission: None,
        end: Default::default(),
    };
    assert!(!rings_for(&ended) && !is_used());
    assert_eq!(host.state(), NOTHING);
    let refused = host.messenger.set_tells(true).unwrap_err();
    assert_eq!(refused, Refused::NotConnected);
    let refused = connect(&host, None).await.unwrap_err();
    assert_eq!(refused, Refused::NotConnected);
    let let_go = host.messenger.disconnect().await.unwrap();
    assert!(!let_go.is_key_left && !let_go.goes_on);
    // Nor is one made by a key that does not work.
    let wrong = "987654321:not-a-real-key-not-a-real-key-yyy";
    let refused = connect(&host, Some(wrong)).await.unwrap_err();
    assert_eq!(refused, Refused::WrongKey);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!is_there());

    host.connects(KEY).await;
    assert!(is_there() && is_used());
}
