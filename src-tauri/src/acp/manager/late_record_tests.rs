use std::sync::{Arc, Mutex, OnceLock};

use serde_json::json;

use super::LateRecords;
use crate::acp::session_persistence::{
    PersistedSessionStatus, SessionPersistence, SessionRegistration,
};
use crate::acp::AcpManager;
use crate::web::sink::{AcpEvent, EventSink, WsRelaySink};

/// The first record still waits when a writer appears. The second one must not
/// overtake it.
#[tokio::test]
async fn a_record_waits_behind_an_earlier_one_of_its_session() {
    let root = tempfile::tempdir().unwrap();
    let persistence = SessionPersistence::open(root.path().join("sessions"))
        .await
        .unwrap();
    persistence
        .register_session(SessionRegistration {
            session_id: "s1".to_string(),
            cwd: root.path().to_path_buf(),
            ..Default::default()
        })
        .await
        .unwrap();
    persistence
        .finalize_session(
            "s1",
            crate::acp::session_persistence::PersistedSessionStatus::Closed,
        )
        .await
        .unwrap();
    let relay = Arc::new(WsRelaySink::with_persistence(64, Arc::clone(&persistence)));
    let manager =
        AcpManager::with_persistence(vec![relay as Arc<dyn EventSink>], Arc::clone(&persistence));
    let record = |n: u8| {
        let payload = json!({ "sessionId": "s1", "action": "failed", "reason": n });
        manager.record_session_event("s1", "acp:claude_limit_action", &payload);
    };

    let turn = manager.late_records.turn.lock().await;
    record(1);
    persistence.reopen_writer_for("s1", None).await.unwrap();
    // From a thread with no runtime: it needs none to wait its turn.
    std::thread::scope(|scope| {
        scope.spawn(|| record(2));
    });
    drop(turn);

    let mut reasons = Vec::new();
    for _ in 0..200 {
        let _ = persistence.flush_session("s1").await;
        let records = persistence.replay_after("s1", 0).unwrap_or_default();
        reasons = records
            .iter()
            .filter_map(|record| record.payload.get("reason")?.as_u64())
            .collect();
        if reasons.len() == 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(reasons, [1, 2]);
    assert!(manager.late_records.waiting.lock().of_session.is_empty());
    persistence.shutdown().await.unwrap();
}

/// Sees, for each event, whether the queue of late records was locked.
#[derive(Default)]
struct QueueProbe {
    records: OnceLock<Arc<LateRecords>>,
    locked: Mutex<Vec<bool>>,
}

impl EventSink for QueueProbe {
    fn emit(&self, _event: &AcpEvent) {
        let records = self.records.get().expect("set before the first record");
        self.locked
            .lock()
            .unwrap()
            .push(records.waiting.is_locked());
    }
}

/// The look at the queue and the direct write are one step. Between them an
/// earlier record could otherwise get a writer and close it, and the direct
/// one would be accepted by a writer that never writes it.
#[tokio::test]
async fn no_late_record_starts_during_a_direct_write() {
    let root = tempfile::tempdir().unwrap();
    let persistence = SessionPersistence::open(root.path().join("sessions"))
        .await
        .unwrap();
    persistence
        .register_session(SessionRegistration {
            session_id: "s1".to_string(),
            cwd: root.path().to_path_buf(),
            ..Default::default()
        })
        .await
        .unwrap();
    let relay = Arc::new(WsRelaySink::with_persistence(64, Arc::clone(&persistence)));
    let probe = Arc::new(QueueProbe::default());
    let manager = AcpManager::with_persistence(
        vec![
            relay as Arc<dyn EventSink>,
            Arc::clone(&probe) as Arc<dyn EventSink>,
        ],
        Arc::clone(&persistence),
    );
    assert!(probe.records.set(Arc::clone(&manager.late_records)).is_ok());

    let payload = json!({ "sessionId": "s1", "action": "failed", "reason": 1 });
    manager.record_session_event("s1", "acp:claude_limit_action", &payload);
    assert_eq!(*probe.locked.lock().unwrap(), [true]);
    persistence.shutdown().await.unwrap();
}

async fn stopped_chat(
    root: &std::path::Path,
    status: PersistedSessionStatus,
) -> (Arc<SessionPersistence>, AcpManager) {
    let persistence = SessionPersistence::open(root.join("sessions"))
        .await
        .unwrap();
    let chat = SessionRegistration {
        session_id: "s1".to_string(),
        cwd: root.to_path_buf(),
        ..Default::default()
    };
    persistence.register_session(chat).await.unwrap();
    persistence.finalize_session("s1", status).await.unwrap();
    let relay = Arc::new(WsRelaySink::with_persistence(64, Arc::clone(&persistence)));
    let sinks = vec![relay as Arc<dyn EventSink>];
    let manager = AcpManager::with_persistence(sinks, Arc::clone(&persistence));
    (persistence, manager)
}

async fn all_written(manager: &AcpManager) {
    while !manager.late_records.waiting.lock().of_session.is_empty() {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
}

#[tokio::test]
async fn a_record_for_a_crashed_chat_leaves_it_crashed() {
    let root = tempfile::tempdir().unwrap();
    let (persistence, manager) = stopped_chat(root.path(), PersistedSessionStatus::Error).await;
    let payload = json!({ "sessionId": "s1", "action": "failed", "reason": 1 });
    manager.record_session_event("s1", "acp:claude_limit_action", &payload);
    all_written(&manager).await;
    assert_eq!(persistence.replay_after("s1", 0).unwrap().len(), 1);
    let status = persistence.metadata("s1").unwrap().status;
    assert_eq!(status, PersistedSessionStatus::Error);
    persistence.shutdown().await.unwrap();
}

/// The chat is deleted and imported again under its id while a record waits.
#[tokio::test]
async fn a_record_does_not_go_to_a_log_that_replaced_its_own() {
    let root = tempfile::tempdir().unwrap();
    let (persistence, manager) = stopped_chat(root.path(), PersistedSessionStatus::Closed).await;
    let turn = manager.late_records.turn.lock().await;
    let payload = json!({ "sessionId": "s1", "action": "failed", "reason": 1 });
    manager.record_session_event("s1", "acp:claude_limit_action", &payload);
    persistence.delete_session("s1").await.unwrap();
    let chat = SessionRegistration {
        session_id: "s1".to_string(),
        cwd: root.path().to_path_buf(),
        ..Default::default()
    };
    persistence.register_session(chat).await.unwrap();
    drop(turn);
    all_written(&manager).await;
    let _ = persistence.flush_session("s1").await;
    assert!(persistence
        .replay_after("s1", 0)
        .unwrap_or_default()
        .is_empty());
    persistence.shutdown().await.unwrap();
}
