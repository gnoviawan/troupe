#![allow(clippy::unwrap_used, clippy::expect_used)]
//! An edited message across a host restart: its text waits on disk until the
//! chat took it, and no longer.
use std::path::Path;

use serde_json::{json, Value};

use super::*;
use crate::crew::requests::RequestState;

const TEXT: &str = "Hello Mia, the invoice is attached.";
const FILE: &str = "crew-requests.json";

/// A host that died right after `text` was accepted as the edit of `id`.
fn died_with_a_queued_edit(dir: &Path, id: &str, chat: &str, text: &str) {
    let store = CrewStore::open(dir);
    store
        .requests
        .insert(ApprovalRequest {
            request_id: id.into(),
            agent_id: "agent-gone".into(),
            session_id: chat.into(),
            member_id: Some("ana".into()),
            created_at: now_ms(),
            tool_call_id: "call".into(),
            kind: Some("other".into()),
            title: "Send mail".into(),
            tool_name: None,
            mcp_server: None,
            options: vec![json!({"kind":"reject_once", "optionId":"no"})],
            preview: String::new(),
            draft: None,
            always_asks: None,
            state: RequestState::Pending,
            answer: None,
            resolved_at: None,
        })
        .unwrap();
    store
        .requests
        .answer(id, Some("no".into()), None, Some(text))
        .unwrap();
    assert_eq!(follow_up(&store), "queued");
    assert!(
        !store.requests.view().to_string().contains(text),
        "clients never see the kept text"
    );
}

fn follow_up(store: &CrewStore) -> String {
    store.requests.view()["requests"][0]["answer"]["followUp"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

fn on_disk(dir: &Path) -> String {
    std::fs::read_to_string(dir.join(FILE)).unwrap()
}

/// Rewrite the ledger file as `change` leaves it.
fn rewrite(dir: &Path, change: impl FnOnce(&mut Value)) {
    let mut file: Value = serde_json::from_str(&on_disk(dir)).unwrap();
    change(&mut file);
    std::fs::write(dir.join(FILE), file.to_string()).unwrap();
}

async fn until_delivered(store: &CrewStore) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while follow_up(store) != "delivered" {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the edit is delivered");
}

#[tokio::test]
async fn an_edit_a_crash_left_queued_is_sent_once_when_its_chat_opens() {
    let dir = tempfile::tempdir().unwrap();
    died_with_a_queued_edit(dir.path(), "resumed-edit", "resumed-edit-chat", TEXT);
    let still_queued = on_disk(dir.path());
    assert!(still_queued.contains(TEXT));

    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    let handle = tokio::runtime::Handle::current();
    let store = Arc::new(CrewStore::open(dir.path()));
    resume_queued(&acp, &relay, &store, &handle);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(follow_up(&store), "queued", "the edit waits for its chat");
    assert!(acp.list_agents().is_empty(), "no chat is opened for it");

    let sent = acp.install_approval_test_agent(
        crate::acp::AgentId("resumed-agent".into()),
        "resumed-edit-chat",
    );
    until_delivered(&store).await;
    assert_eq!(sent.lock().len(), 1);
    assert_eq!(
        sent.lock()[0]["prompt"][0]["text"],
        format!("Use this version instead of what you drafted:\n\n{TEXT}")
    );
    assert!(
        !on_disk(dir.path()).contains(TEXT),
        "a delivered text leaves the disk"
    );

    // The host died after the chat took the edit and before the ledger said so.
    std::fs::write(dir.path().join(FILE), still_queued).unwrap();
    let store = Arc::new(CrewStore::open(dir.path()));
    resume_queued(&acp, &relay, &store, &handle);
    until_delivered(&store).await;
    assert_eq!(sent.lock().len(), 1, "the chat took this turn once");
}

#[test]
fn an_edit_without_a_kept_text_is_not_delivered_after_a_restart() {
    // A text that may hold a secret is never written.
    let secret = "-----BEGIN PRIVATE KEY----- abc";
    let dir = tempfile::tempdir().unwrap();
    died_with_a_queued_edit(dir.path(), "secret-edit", "secret-edit-chat", secret);
    assert!(!on_disk(dir.path()).contains(secret));
    let store = CrewStore::open(dir.path());
    assert_eq!(follow_up(&store), "not_delivered");
    assert!(
        on_disk(dir.path()).contains("not_delivered"),
        "the outcome is saved"
    );

    // An older host kept no text at all.
    let dir = tempfile::tempdir().unwrap();
    died_with_a_queued_edit(dir.path(), "old-edit", "old-edit-chat", TEXT);
    rewrite(dir.path(), |file| {
        file.as_object_mut().unwrap().remove("edits").unwrap();
    });
    assert_eq!(follow_up(&CrewStore::open(dir.path())), "not_delivered");
}

#[test]
fn an_edit_older_than_a_day_is_given_up_and_its_text_dropped() {
    let dir = tempfile::tempdir().unwrap();
    died_with_a_queued_edit(dir.path(), "stale-edit", "stale-edit-chat", TEXT);
    let day_ago = now_ms() - 24 * 60 * 60 * 1000 - 1;
    rewrite(dir.path(), |file| {
        file["requests"][0]["answer"]["at"] = day_ago.into()
    });
    let store = CrewStore::open(dir.path());
    assert_eq!(follow_up(&store), "not_delivered");
    assert!(!on_disk(dir.path()).contains(TEXT));
}

#[tokio::test]
async fn a_text_whose_chat_never_opens_is_given_up_at_its_deadline() {
    let dir = tempfile::tempdir().unwrap();
    died_with_a_queued_edit(dir.path(), "closed-edit", "closed-edit-chat", TEXT);
    let almost = now_ms() - 24 * 60 * 60 * 1000 + 1_500;
    rewrite(dir.path(), |file| {
        file["requests"][0]["answer"]["at"] = almost.into()
    });
    let store = Arc::new(CrewStore::open(dir.path()));
    assert_eq!(follow_up(&store), "queued");
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    resume_queued(&acp, &relay, &store, &tokio::runtime::Handle::current());
    tokio::time::timeout(Duration::from_secs(10), async {
        while follow_up(&store) != "not_delivered" {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the edit is given up");
    assert!(!on_disk(dir.path()).contains(TEXT));
}
