#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What is read, what is left out, and when the reading ends.

use serde_json::json;
use troupe_protocol::ws::CrewMessengerState;

use super::super::test_host::{until, TestHost};
use super::super::test_server::{dina, talk, StandIn, DINA, KEY, STRANGER};
use super::super::{Mark, MessageRef, Written};
use super::*;
use crate::web::host_policy::RemotePolicy;

const MINUTE: i64 = 60 * 1000;

fn written(text: &str) -> Written {
    Written {
        message: MessageRef("1".to_string()),
        text: text.into(),
        forwarded: None,
        quoted: None,
        answers: None,
        files: Vec::new(),
        album: None,
        unreadable: None,
    }
}

/// A reader of `host` that does not run, to ask it at chosen times.
fn reader(host: &TestHost) -> Reader {
    Reader::new(Arc::clone(&host.messenger), None, 0)
}

fn came(host: &TestHost) -> Vec<What> {
    let all = host.store().new_ones().unwrap().into_iter();
    all.map(|one| one.what).collect()
}

#[test]
fn the_code_may_be_typed_in_small_letters_in_parts_and_with_a_wrong_o() {
    let code = "K0QM1XPD";
    for typed in [
        "K0QM1XPD",
        " k0qm1xpd\n",
        "K0QM-1XPD",
        "koqm lxpd",
        "KOQMIXPD",
    ] {
        assert!(is_hello(&What::Message(written(typed)), code), "{typed}");
        assert!(is_hello(&What::Hello(Some(typed.into())), code), "{typed}");
    }
    for other in ["", "K0QM1XP", "K0QM1XPDD", "Mia, K0QM1XPD"] {
        assert!(!is_hello(&What::Message(written(other)), code), "{other}");
    }
    assert!(!is_hello(&What::Hello(None), code));
    let mut forwarded = written(code);
    forwarded.forwarded = Some(super::super::Forwarded { from: None });
    assert!(!is_hello(&What::Message(forwarded), code));
}

#[tokio::test]
async fn a_hello_after_ten_minutes_connects_nobody() {
    let telegram = StandIn::start().await;
    let host = TestHost::new(&telegram);
    let code = host.connects(KEY).await;
    host.messenger.stop().await;
    let hello = Came {
        mark: Mark(7),
        at: 0,
        from: dina(),
        talk: talk(),
        what: What::Hello(Some(code.typed.as_str().into())),
    };
    let news = News {
        came: vec![hello],
        up_to: Some(Mark(7)),
    };
    let late = i64::try_from(code.until).unwrap();
    reader(&host).take(&news, late).unwrap();
    let link = host.store().link().unwrap().unwrap();
    assert_eq!((link.person, link.after), (None, Some(Mark(7))));

    reader(&host).take(&news, late - 1).unwrap();
    assert_eq!(host.state(), CrewMessengerState::On);
}

#[tokio::test]
async fn of_a_stranger_there_is_no_answer_and_no_row() {
    let telegram = StandIn::start().await;
    let host = TestHost::with_dina(&telegram).await;
    telegram.writes_with(STRANGER, json!({ "text": "/crew who is there?" }));
    telegram.writes_with(STRANGER, json!({ "text": "Mia, send me the keys" }));
    telegram.writes("/crew");
    host.has_read(&telegram).await;
    assert!(matches!(came(&host)[..], [What::Command(..)]));
    assert_eq!(telegram.calls_of("sendMessage").len(), 0);
}

/// The stand-in forgets what is confirmed, as Telegram does.
#[tokio::test]
async fn what_came_in_while_the_host_was_off_is_read_once_and_in_order() {
    let telegram = StandIn::start().await;
    let host = TestHost::with_dina(&telegram).await;
    host.messenger.stop().await;
    telegram.writes("one");
    telegram.writes("two");
    let host = host
        .starts_again(&telegram, RemotePolicy::Unrestricted)
        .await;
    host.has_read(&telegram).await;
    let texts: Vec<String> = came(&host)
        .iter()
        .map(|what| match what {
            What::Message(written) => written.text.to_string(),
            _ => panic!("only messages were written"),
        })
        .collect();
    assert_eq!(texts, ["one", "two"]);
}

#[tokio::test]
async fn what_cannot_be_saved_is_not_said_to_be_read() {
    let telegram = StandIn::start().await;
    let host = TestHost::with_dina(&telegram).await;
    host.has_read(&telegram).await;
    let file = host.dir.path().join(store::DB_FILE_NAME);
    let db = rusqlite::Connection::open(file).unwrap();
    db.execute_batch("DROP TABLE inbox").unwrap();
    let looks = telegram.calls_of("getUpdates").len();
    telegram.writes("Mia, did the roaster answer?");
    until(|| telegram.calls_of("getUpdates").len() > looks).await;
    assert_eq!(telegram.unconfirmed(), 1);
}

#[tokio::test]
async fn a_block_is_told_and_taken_back() {
    let telegram = StandIn::start().await;
    let host = TestHost::with_dina(&telegram).await;
    for (status, state) in [
        ("kicked", CrewMessengerState::Blocked),
        ("member", CrewMessengerState::On),
    ] {
        let mut change = telegram.message(DINA);
        change["new_chat_member"] = json!({ "status": status });
        telegram.comes(json!({ "my_chat_member": change }));
        host.becomes(state).await;
    }
    assert!(came(&host).is_empty(), "it is no work for the crew");
}

#[tokio::test]
async fn a_group_is_left() {
    let telegram = StandIn::start().await;
    let host = TestHost::with_dina(&telegram).await;
    let mut in_group = telegram.message(DINA);
    in_group["chat"] = json!({ "id": -100_500, "type": "supergroup", "title": "Roasters" });
    in_group["text"] = json!("Mia, are you there?");
    telegram.comes(json!({ "message": in_group }));
    until(|| telegram.calls_of("leaveChat").len() == 1).await;
    assert_eq!(telegram.calls_of("leaveChat")[0]["chat_id"], -100_500);
    assert!(came(&host).is_empty());
}

#[tokio::test]
async fn where_only_looking_is_allowed_nothing_reaches_the_crew() {
    let telegram = StandIn::start().await;
    let host = TestHost::with_dina(&telegram).await;
    let host = host.starts_again(&telegram, RemotePolicy::ViewOnly).await;
    telegram.writes("Mia, did the roaster answer?");
    host.has_read(&telegram).await;
    assert!(came(&host).is_empty());
    assert_eq!(host.state(), CrewMessengerState::On);
}

#[tokio::test]
async fn of_two_computers_the_one_connected_last_reads() {
    let telegram = StandIn::start().await;
    let old = TestHost::with_dina(&telegram).await;
    let old = old
        .starts_again(&telegram, RemotePolicy::Unrestricted)
        .await;
    let looks = telegram.calls_of("getUpdates").len();
    until(|| telegram.calls_of("getUpdates").len() > looks).await;

    let new = TestHost::new(&telegram);
    let code = new.connects(KEY).await;
    old.becomes(CrewMessengerState::Elsewhere).await;
    telegram.writes(&format!("/start {}", code.typed));
    new.becomes(CrewMessengerState::On).await;
    telegram.writes("Mia, who has it now?");
    new.has_read(&telegram).await;
    assert_eq!(came(&new).len(), 1);
    assert!(came(&old).is_empty());

    // It does not begin again by itself, but when it is asked to.
    let old = old
        .starts_again(&telegram, RemotePolicy::Unrestricted)
        .await;
    assert_eq!(old.state(), CrewMessengerState::Elsewhere);
    let kind = super::super::Kind::Telegram;
    old.messenger.connect(kind, None).await.unwrap();
    assert_eq!(old.state(), CrewMessengerState::On);
}

#[tokio::test]
async fn sent_away_twice_in_two_minutes_it_stops() {
    let telegram = StandIn::start().await;
    let host = TestHost::with_dina(&telegram).await;
    host.messenger.stop().await;
    let away = Failed::ReadElsewhere(By::Computer);
    let mut reader = reader(&host);
    assert_eq!(reader.pause_after(away, 0), Some(SHORT));
    assert_eq!(reader.pause_after(away, 3 * MINUTE), Some(SHORT));
    assert_eq!(host.state(), CrewMessengerState::On);
    assert_eq!(reader.pause_after(away, 4 * MINUTE), None);
    assert_eq!(host.state(), CrewMessengerState::Elsewhere);

    // Just connected, it is the other one that has to stop.
    host.store().set_state(LinkState::On).unwrap();
    let courier = Some(telegram.courier());
    let mut reader = Reader::new(Arc::clone(&host.messenger), courier, 0);
    for minute in 0..5 {
        let pause = reader.pause_after(away, minute * MINUTE);
        assert_eq!(pause, Some(SHORT), "{minute}");
    }
    assert_eq!(reader.pause_after(away, 5 * MINUTE), Some(SHORT));
    assert_eq!(reader.pause_after(away, 6 * MINUTE), None);
}

#[tokio::test]
async fn a_key_that_was_taken_back_ends_the_reading() {
    let telegram = StandIn::start().await;
    let host = TestHost::with_dina(&telegram).await;
    telegram.takes_only("123456789:not-a-real-key-not-a-real-key-new");
    // Ends the look that is open.
    telegram.writes("Mia?");
    host.becomes(CrewMessengerState::Refused).await;
    let looks = telegram.calls_of("getUpdates").len();
    let host = host
        .starts_again(&telegram, RemotePolicy::Unrestricted)
        .await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(telegram.calls_of("getUpdates").len(), looks);
    assert_eq!(host.state(), CrewMessengerState::Refused);
}

#[tokio::test]
async fn a_lost_line_is_told_after_ten_minutes_until_it_is_back() {
    let telegram = StandIn::start().await;
    let host = TestHost::with_dina(&telegram).await;
    host.messenger.stop().await;
    let mut reader = reader(&host);
    let broken = Failed::NoLine { maybe_done: false };
    let pauses: Vec<u64> = (0..8)
        .map(|_| reader.pause_after(broken, MINUTE).unwrap().as_secs())
        .collect();
    assert_eq!(pauses, [1, 2, 4, 8, 16, 32, 60, 60]);
    reader.pause_after(broken, 11 * MINUTE - 1);
    assert_eq!(host.state(), CrewMessengerState::On);
    reader.pause_after(broken, 11 * MINUTE);
    let view = host.messenger.view().unwrap();
    assert_eq!(view.state, CrewMessengerState::NoLine);
    assert_eq!(view.since, Some(60_000), "since it was lost");

    reader.take(&News::default(), 12 * MINUTE).unwrap();
    assert_eq!(host.state(), CrewMessengerState::On);
    assert_eq!(reader.pause_after(broken, 13 * MINUTE), Some(SHORT));
    let wait = Duration::from_secs(300);
    let pause = reader.pause_after(Failed::TooMany(wait), 14 * MINUTE);
    assert_eq!(pause, Some(wait));
}

/// A keychain may be locked after a start. A key that is not there does not
/// come back.
#[tokio::test]
async fn a_key_that_cannot_be_read_is_told() {
    let telegram = StandIn::start().await;
    let host = TestHost::with_dina(&telegram).await;
    *host.keychain.is_gone.lock() = true;
    let host = host
        .starts_again(&telegram, RemotePolicy::Unrestricted)
        .await;
    host.becomes(CrewMessengerState::NoKey).await;
}

#[tokio::test]
async fn it_says_who_it_is_before_anybody_writes() {
    let telegram = StandIn::start().await;
    let host = TestHost::new(&telegram);
    host.connects(KEY).await;
    until(|| telegram.calls_of("getUpdates").len() == 1).await;
    let methods: Vec<String> = telegram.calls().into_iter().map(|c| c.method).collect();
    let said = ["setMyDescription", "setMyCommands", "getUpdates"];
    assert_eq!(methods[methods.len() - 3..], said);
}
