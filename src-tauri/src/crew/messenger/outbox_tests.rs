#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What waits goes out in order, once, and as far as the line and the messenger
//! let it.

use super::super::test_host::{until, TestHost};
use super::super::test_server::{Fault, StandIn};
use super::*;
use crate::web::host_policy::RemotePolicy;

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

fn posts(host: &TestHost, id: &str, at: i64) {
    let parcel = Parcel::Message(plain(id));
    let store = host.store();
    store.post(id, &parcel, &About::default(), at).unwrap();
}

#[tokio::test]
async fn all_goes_out_in_order_and_once() {
    let telegram = StandIn::start().await;
    let host = TestHost::with_dina(&telegram).await;
    let all: Vec<String> = (0..10).map(|at| format!("message {at}")).collect();
    telegram.fail_next("sendMessage", Fault::LineBreaksBefore);
    for id in all.iter().chain(&all) {
        posts(&host, id, now());
    }
    assert_eq!(host.hears().await, all);
    let host = host
        .starts_again(&telegram, RemotePolicy::Unrestricted)
        .await;
    posts(&host, "the last", now());
    assert_eq!(host.hears().await, ["the last"]);
}

/// The host was stopped before it noted that the first one was taken.
#[tokio::test]
async fn one_that_may_have_arrived_goes_again_before_the_next() {
    let telegram = StandIn::start().await;
    let host = TestHost::with_dina(&telegram).await;
    telegram.fail_next("sendMessage", Fault::LineBreaksAfter);
    posts(&host, "one", now());
    posts(&host, "two", now());
    assert_eq!(host.hears().await, ["one", "one", "two"]);
}

/// It could hold up all the others for a day.
#[tokio::test]
async fn one_that_breaks_the_line_each_time_is_left_out() {
    let telegram = StandIn::start().await;
    let host = TestHost::with_dina(&telegram).await;
    for _ in 0..MOST_IN_DOUBT {
        telegram.fail_next("sendMessage", Fault::LineBreaksAfter);
    }
    posts(&host, "one", now());
    posts(&host, "two", now());
    let told = host.hears().await;
    assert_eq!(told[..5], ["one"; 5]);
    assert_eq!(told[5..], ["two"]);
}

#[tokio::test]
async fn what_waited_for_a_day_is_not_sent_any_more() {
    let telegram = StandIn::start().await;
    let host = TestHost::with_dina(&telegram).await;
    posts(&host, "old", now() - DAY_MS - 1000);
    posts(&host, "new", now());
    assert_eq!(host.hears().await, ["new"]);
}

#[tokio::test]
async fn what_is_not_taken_does_not_hold_up_the_next() {
    let telegram = StandIn::start().await;
    let host = TestHost::with_dina(&telegram).await;
    let refused = Fault::Refuse(400, "Bad Request: something is wrong with it");
    telegram.fail_next("sendMessage", refused);
    posts(&host, "one", now());
    posts(&host, "two", now());
    assert_eq!(host.hears().await, ["two"]);
}

/// The words of a teammate are not lost for how they look.
#[tokio::test]
async fn an_answer_that_is_not_taken_with_its_form_goes_without_it() {
    let telegram = StandIn::start().await;
    let host = TestHost::with_dina(&telegram).await;
    let refused = Fault::Refuse(400, "Bad Request: no such block");
    telegram.fail_next("sendRichMessage", refused.clone());
    telegram.fail_next("sendRichMessage", refused);
    let answer = Out {
        words: Words::Markdown("```\ncode\n```".into()),
        ..plain("")
    };
    let store = host.store();
    let posted = store.post(
        "answer:1",
        &Parcel::Message(answer),
        &About::default(),
        now(),
    );
    assert!(posted.unwrap());
    assert_eq!(host.hears().await, ["```\ncode\n```"]);
}

#[tokio::test]
async fn a_key_that_was_taken_back_ends_the_sending_and_loses_nothing() {
    let telegram = StandIn::start().await;
    let host = TestHost::with_dina(&telegram).await;
    telegram.fail_next("sendMessage", Fault::Refuse(401, "Unauthorized"));
    posts(&host, "one", now());
    let refused = troupe_protocol::ws::CrewMessengerState::Refused;
    host.becomes(refused).await;
    assert!(host.says().is_empty());
    host.store().set_state(LinkState::On).unwrap();
    assert_eq!(host.hears().await, ["one"]);
}
