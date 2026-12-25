use std::sync::Arc;

use serde_json::json;

use crate::acp::session_persistence::{SessionPersistence, SessionRegistration};
use crate::acp::AcpManager;
use crate::web::sink::{EventSink, WsRelaySink};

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
    record(2);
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
    assert!(!manager.late_records.is_behind("s1"));
    persistence.shutdown().await.unwrap();
}
