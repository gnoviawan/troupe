#![allow(clippy::unwrap_used, clippy::expect_used)]
//! One wish is one no and one turn, whatever ends the wait and whenever the
//! host stops.
use std::path::Path;
use std::sync::Arc;

use serde_json::{json, Value};
use tokio::runtime::Handle;

use super::*;
use crate::acp::{AcpManager, AgentId};
use crate::crew::check::one_to_check;
use crate::crew::follow_up::{queue_edit, resume_queued};
use crate::crew::CrewStore;
use crate::web::WsRelaySink;

const CHAT: &str = "check-chat";
const THING: &str = "orders@roaster-pay.example";

fn request(id: &str) -> ApprovalRequest {
    let request: ApprovalRequest = serde_json::from_value(json!({
        "requestId": id, "agentId": "agent", "sessionId": CHAT, "turnId": "turn",
        "memberId": "mia", "createdAt": 1, "toolCallId": "call", "title": "Send email",
        "options": [
            {"optionId": "yes", "kind": "allow_once"},
            {"optionId": "no", "kind": "reject_once"},
        ],
        "preview": "", "state": "pending",
    }))
    .unwrap();
    ApprovalRequest {
        found: one_to_check(),
        ..request
    }
}

/// A host in `dir` where a request waits and the user wants it looked at.
fn wanted(dir: &Path) -> Arc<CrewStore> {
    let store = Arc::new(CrewStore::open(dir));
    store.requests.insert(request("r")).unwrap();
    assert_eq!(entry(&store)["canCheck"], true);
    let left = store.requests.look_again("r").unwrap();
    assert_eq!(left.chat, CHAT);
    assert_eq!(left.no.unwrap().option, "no");
    store
}

fn entry(store: &CrewStore) -> Value {
    store.requests.view()["requests"][0].clone()
}

fn follow_up(store: &CrewStore) -> Value {
    entry(store)["answer"]["followUp"].clone()
}

fn no(store: &CrewStore) {
    store.answered("r", Some("no".into())).unwrap();
}

async fn until(store: &CrewStore, state: &str) {
    let began = std::time::Instant::now();
    while follow_up(store) != state {
        assert!(began.elapsed().as_secs() < 20, "it is never {state}");
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
}

fn host() -> (Arc<AcpManager>, Arc<WsRelaySink>) {
    let relay = Arc::new(WsRelaySink::new());
    (Arc::new(AcpManager::new(vec![relay.clone()])), relay)
}

fn on_disk(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("crew-requests.json")).unwrap()
}

#[tokio::test]
async fn the_no_and_the_turn_come_once_and_the_turn_names_the_thing() {
    let dir = tempfile::tempdir().unwrap();
    let store = wanted(dir.path());
    // Another device wants the same before the no is given.
    assert!(store.requests.look_again("r").unwrap().no.is_some());
    no(&store);
    let answered = entry(&store);
    assert_eq!(answered["state"], "answered");
    assert!(answered["answer"]["checkAt"].is_u64() && answered.get("canCheck").is_none());
    assert!(!store.requests.refused_in("turn"), "it is no refusal");
    assert!(!store.requests.asked_in(CHAT)[0].was_let);

    let (acp, relay) = host();
    let sent = acp.install_approval_test_agent(AgentId("check-agent".into()), CHAT);
    queue_edit(&acp, &relay, &store, CHAT);
    // And once more after it.
    assert!(store.requests.look_again("r").unwrap().no.is_none());
    queue_edit(&acp, &relay, &store, CHAT);
    until(&store, "delivered").await;
    assert!(store.requests.look_again("r").unwrap().no.is_none());
    queue_edit(&acp, &relay, &store, CHAT);
    tokio::time::sleep(std::time::Duration::from_millis(600)).await;
    assert_eq!(sent.lock().len(), 1);
    let text = sent.lock()[0]["prompt"][0]["text"].clone();
    let text = text.as_str().unwrap();
    assert!(text.starts_with(&format!(
        "The user has not allowed this yet. Check this first: the address {THING}. Look"
    )));
    assert!(!on_disk(dir.path()).contains("\"checks\""));
}

/// The host stops after each of the three steps, and the next one has no value
/// to name.
#[tokio::test]
async fn a_host_that_stops_in_between_makes_the_turn_once() {
    for is_answered in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let store = wanted(dir.path());
        if is_answered {
            no(&store);
        }
        drop(store);
        let kept = on_disk(dir.path());
        assert!(!kept.contains("roaster"));

        let store = Arc::new(CrewStore::open(dir.path()));
        assert_eq!(entry(&store)["state"], "answered");
        assert_eq!(entry(&store)["answer"]["optionId"], "no");
        let (acp, relay) = host();
        let sent = acp.install_approval_test_agent(AgentId("check-agent".into()), CHAT);
        resume_queued(&acp, &relay, &store, &Handle::current());
        until(&store, "delivered").await;
        let text = sent.lock()[0]["prompt"][0]["text"].clone();
        let text = text.as_str().unwrap().to_string();
        assert!(
            text.contains("Check this first: the address. Look"),
            "{text}"
        );

        // The chat had taken it, and the ledger did not say so yet.
        std::fs::write(dir.path().join("crew-requests.json"), kept).unwrap();
        let store = Arc::new(CrewStore::open(dir.path()));
        resume_queued(&acp, &relay, &store, &Handle::current());
        until(&store, "delivered").await;
        assert_eq!(sent.lock().len(), 1);
    }
}

#[test]
fn only_a_yes_ends_the_wish_and_an_agent_that_is_gone_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let store = wanted(dir.path());
    store.answered("r", Some("yes".into())).unwrap();
    assert!(!store.requests.is_looked_at_again("r"));
    assert_eq!(entry(&store)["answer"]["optionId"], "yes");
    assert_eq!(follow_up(&store), Value::Null);
    assert!(store.requests.look_again("r").is_err());

    let dir = tempfile::tempdir().unwrap();
    let store = wanted(dir.path());
    store.requests.expire(&["r".into()]).unwrap();
    assert!(store.requests.is_looked_at_again("r"));
    assert_eq!(follow_up(&store), "queued");

    let dir = tempfile::tempdir().unwrap();
    let store = wanted(dir.path());
    store.requests.drop_check("r");
    no(&store);
    assert_eq!(follow_up(&store), Value::Null);
    assert!(store.requests.refused_in("turn"));
}

#[test]
fn the_users_own_version_goes_out_instead() {
    let dir = tempfile::tempdir().unwrap();
    let store = wanted(dir.path());
    no(&store);
    let (check, _) = store.requests.next_edit(CHAT).unwrap();
    let option = Some("no".to_string());
    store
        .requests
        .answer("r", option, None, Some("Hi"))
        .unwrap();
    // The turn of the check says nothing about the edit any more.
    assert!(!store.requests.is_still_queued(&check));
    store.requests.set_follow_up(&check, FollowUp::Delivered);
    assert_eq!(follow_up(&store), "queued");
    let (_, prompt) = store.requests.next_edit(CHAT).unwrap();
    assert!(prompt.told.ends_with("Hi"));
}

/// A stopped turn is over for its chat, so the next try is another one.
#[test]
fn a_member_that_could_not_be_asked_is_asked_again_with_the_same_words() {
    let dir = tempfile::tempdir().unwrap();
    let store = wanted(dir.path());
    no(&store);
    let (first, _) = store.requests.next_edit(CHAT).unwrap();
    store.requests.set_follow_up(&first, FollowUp::NotDelivered);
    assert_eq!(follow_up(&store), "not_delivered");
    assert!(store.requests.next_edit(CHAT).is_none());

    assert!(store.requests.look_again("r").unwrap().no.is_none());
    assert_eq!(follow_up(&store), "queued");
    let (second, prompt) = store.requests.next_edit(CHAT).unwrap();
    assert!(prompt.told.contains(THING));
    assert!(!second.is_same_follow_up(&first));
}

#[test]
fn a_request_without_anything_to_look_at_has_no_button() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    let plain = ApprovalRequest {
        found: Default::default(),
        ..request("plain")
    };
    let mut no_way = request("no-way-to-refuse");
    no_way.options.truncate(1);
    let nobodys = ApprovalRequest {
        member_id: None,
        ..request("nobodys")
    };
    for request in [plain, no_way, nobodys] {
        let id = request.request_id.clone();
        store.requests.insert(request).unwrap();
        assert!(store.requests.look_again(&id).is_err(), "{id}");
        assert!(store.requests.pending(&id).is_ok(), "{id}");
    }
    assert!(!store.requests.view().to_string().contains("canCheck"));
    assert!(store.requests.look_again("gone").is_err());
}
