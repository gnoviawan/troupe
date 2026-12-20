use std::sync::Arc;

use super::super::install;
use super::*;
use crate::web::WsRelaySink;

#[test]
fn a_shared_reopen_place_stays_until_its_last_holder_lets_go() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![]));
    let chats = install(&acp, &relay, runtime.handle());
    let parent = SessionId("parent".to_string());
    let child = SessionId("child".to_string());
    let mut held: Vec<_> = (1..MAX_LIVE_CHILDREN)
        .map(|_| chats.reserve(&acp, &parent).expect("a place is free"))
        .collect();

    // Two sends reopen the same stopped worker: one place, two holders.
    let first = chats.reserve_reopen(&acp, &parent, &child).unwrap();
    let second = chats.reserve_reopen(&acp, &parent, &child).unwrap();
    assert!(matches!(
        chats.reserve(&acp, &parent),
        Err(WorkerChatError::CapReached)
    ));

    // The first send fails: the second still reopens, so the place stays.
    drop(first);
    assert!(
        matches!(
            chats.reserve(&acp, &parent),
            Err(WorkerChatError::CapReached)
        ),
        "a failed sharer must not free a place another send still holds"
    );

    drop(second);
    held.push(
        chats
            .reserve(&acp, &parent)
            .expect("the last holder lets go of the place"),
    );
}

#[test]
fn a_sharer_that_finishes_first_counts_the_reopened_chat_once() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![]));
    let chats = install(&acp, &relay, runtime.handle());
    let parent = SessionId("parent".to_string());
    let child = SessionId("child".to_string());

    let first = chats.reserve_reopen(&acp, &parent, &child).unwrap();
    let second = chats.reserve_reopen(&acp, &parent, &child).unwrap();
    second.started(child.clone());
    first.started(child.clone());
    let children = chats.children.lock();
    assert_eq!(
        children.by_parent[&parent],
        vec![Slot::Started(child.clone())]
    );
}
