//! Cursor subscribe cost: a cursor the ring covers is served from memory, a
//! cursor older than the ring reads only the log tail it needs, and both keep
//! the replay contract (exact events, holes, epochs, stale cursors, the
//! completed-turn watermark).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::json;
use tokio_util::sync::CancellationToken;

use super::*;
use crate::acp::session_persistence::{replay_reads, SessionPersistence, SessionRegistration};

/// A temp directory removed when the test ends.
struct TempRoot(PathBuf);

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn unique(label: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    format!("{label}-{}-{nanos}", std::process::id())
}

/// A relay with a ring of `capacity` over a registered durable session.
async fn durable_relay(
    label: &str,
    capacity: usize,
) -> (Arc<WsRelaySink>, Arc<SessionPersistence>, String, TempRoot) {
    let root = std::env::temp_dir().join(format!("termul-ring-replay-{}", unique(label)));
    let cwd = root.join("cwd");
    std::fs::create_dir_all(&cwd).unwrap();
    let persistence = SessionPersistence::open(root.join("sessions"))
        .await
        .unwrap();
    let sid = unique(label);
    persistence
        .register_session(SessionRegistration {
            session_id: sid.clone(),
            cwd,
            ..Default::default()
        })
        .await
        .unwrap();
    let relay = Arc::new(WsRelaySink::with_persistence(capacity, persistence.clone()));
    (relay, persistence, sid, TempRoot(root))
}

fn emit(relay: &WsRelaySink, sid: &str, type_: &'static str, payload: serde_json::Value) {
    relay.emit(&AcpEvent {
        sid: Some(sid.to_string()),
        type_,
        payload,
    });
}

/// `count` durable tool calls.
fn emit_tool_calls(relay: &WsRelaySink, sid: &str, count: usize) {
    for index in 0..count {
        emit(
            relay,
            sid,
            "acp:tool_call",
            json!({"sessionId": sid, "toolCallId": format!("t{index}")}),
        );
    }
}

fn drain(stream: &mut EventStream) -> Vec<u64> {
    let mut seqs = Vec::new();
    while let Ok(item) = stream.try_recv() {
        match item {
            StreamItem::Event(event) => seqs.push(event.seq),
            StreamItem::Gap(sid) => panic!("unexpected gap frame for {sid}"),
        }
    }
    seqs
}

fn log_bytes(root: &TempRoot) -> u64 {
    fn walk(dir: &std::path::Path) -> u64 {
        std::fs::read_dir(dir).map_or(0, |entries| {
            entries
                .flatten()
                .map(|entry| {
                    let path = entry.path();
                    if path.is_dir() {
                        walk(&path)
                    } else if path.extension().is_some_and(|ext| ext == "jsonl") {
                        entry.metadata().map_or(0, |meta| meta.len())
                    } else {
                        0
                    }
                })
                .sum()
        })
    }
    walk(&root.0)
}

/// The reconnect case: the ring holds every missed event, so the subscribe
/// performs no JSONL read at all and replays exactly cursor+1..=head.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cursor_inside_the_ring_replays_without_reading_the_log() {
    let (relay, persistence, sid, _root) = durable_relay("in-ring", 64).await;
    emit_tool_calls(&relay, &sid, 20);
    persistence.flush_session(&sid).await.unwrap();
    let before = replay_reads(&sid);

    let (_client, mut stream, replay, head) = relay
        .subscribe(&sid, Some(7), None, &CancellationToken::new())
        .await;

    assert_eq!(replay, ReplayResult::Ok(13));
    assert_eq!(drain(&mut stream), (8..=20).collect::<Vec<_>>());
    assert_eq!(head.unwrap().head_seq, 20);
    assert_eq!(
        replay_reads(&sid),
        before,
        "a cursor the ring covers must not read the JSONL log"
    );
}

/// The disk was full while the last events came in, so only the ring has them.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_snapshot_keeps_the_events_a_broken_writer_lost() {
    let (relay, persistence, sid, _root) = durable_relay("broken-writer", 64).await;
    emit_tool_calls(&relay, &sid, 2);
    persistence.flush_session(&sid).await.unwrap();
    let storage_key = persistence.metadata(&sid).unwrap().storage_key;
    let log = persistence
        .root()
        .join(storage_key)
        .join("tool-calls.jsonl");
    let saved = log.with_extension("saved");
    std::fs::rename(&log, &saved).unwrap();
    std::fs::create_dir(&log).unwrap();
    emit_tool_calls(&relay, &sid, 2);
    assert!(persistence.flush_session(&sid).await.is_err());
    std::fs::remove_dir(&log).unwrap();
    std::fs::rename(&saved, &log).unwrap();

    let (_client, _stream, snapshot, _head) = relay
        .subscribe_snapshot(&sid, &CancellationToken::new())
        .await
        .unwrap();
    let seqs: Vec<u64> = snapshot.iter().map(|event| event.seq).collect();
    assert_eq!(seqs, vec![1, 2, 3, 4]);
}

/// A prompt suggestion that arrived while the client was away is not
/// replayed, from the ring or from the log (ACP RFD "Prompt Suggestions"),
/// and its seq does not push the cursor subscribe off the ring.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_prompt_suggestion_is_never_replayed() {
    for (label, capacity) in [("offer-ring", 64), ("offer-log", 2)] {
        let (relay, persistence, sid, _root) = durable_relay(label, capacity).await;
        emit_tool_calls(&relay, &sid, 3);
        emit(
            &relay,
            &sid,
            "acp:prompt_suggestions",
            json!({"agentId": "a", "sessionId": sid, "suggestions": [{"text": "Run the tests"}]}),
        );
        emit_tool_calls(&relay, &sid, 1);
        persistence.flush_session(&sid).await.unwrap();
        let before = replay_reads(&sid);

        let (_client, mut stream, replay, head) = relay
            .subscribe(&sid, Some(1), None, &CancellationToken::new())
            .await;

        assert_eq!(
            head.unwrap().head_seq,
            5,
            "{label}: the offer still took seq 4"
        );
        assert_eq!(replay, ReplayResult::Ok(3), "{label}");
        assert_eq!(drain(&mut stream), vec![2, 3, 5], "{label}: seq 4 skipped");
        if capacity == 64 {
            assert_eq!(
                replay_reads(&sid),
                before,
                "the ring still covers the cursor"
            );
        }
    }
}

/// Caught up (cursor == head): nothing to replay, still no disk read.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn caught_up_cursor_reads_nothing() {
    let (relay, _persistence, sid, _root) = durable_relay("caught-up", 64).await;
    emit_tool_calls(&relay, &sid, 5);
    let before = replay_reads(&sid);

    let (_client, mut stream, replay, _) = relay
        .subscribe(&sid, Some(5), None, &CancellationToken::new())
        .await;

    assert_eq!(replay, ReplayResult::Ok(0));
    assert!(drain(&mut stream).is_empty());
    assert_eq!(replay_reads(&sid), before);
}

/// A cursor older than the ring still replays exactly the missed events,
/// joining the durable log with the ring.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cursor_older_than_the_ring_replays_the_exact_events() {
    let (relay, _persistence, sid, _root) = durable_relay("older", 8).await;
    emit_tool_calls(&relay, &sid, 40);

    let (_client, mut stream, replay, _) = relay
        .subscribe(&sid, Some(5), None, &CancellationToken::new())
        .await;

    assert_eq!(replay, ReplayResult::Ok(35));
    assert_eq!(drain(&mut stream), (6..=40).collect::<Vec<_>>());
    assert!(replay_reads(&sid).reads > 0, "the ring cannot serve seq 6");
}

/// After a restart the ring is empty: the replay comes from disk, and the
/// read covers the missed tail, not the whole log.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restarted_relay_reads_only_the_log_tail() {
    let (relay, persistence, sid, root) = durable_relay("tail", 64).await;
    for index in 0..400 {
        emit(
            &relay,
            &sid,
            "acp:tool_call",
            json!({"sessionId": sid, "toolCallId": format!("t{index}"), "pad": "x".repeat(512)}),
        );
    }
    persistence.flush_session(&sid).await.unwrap();
    let total = log_bytes(&root);
    let restarted = Arc::new(WsRelaySink::with_persistence(64, persistence.clone()));
    let before = replay_reads(&sid);

    let (_client, mut stream, replay, _) = restarted
        .subscribe(&sid, Some(390), None, &CancellationToken::new())
        .await;

    assert_eq!(replay, ReplayResult::Ok(10));
    assert_eq!(drain(&mut stream), (391..=400).collect::<Vec<_>>());
    let read = replay_reads(&sid).bytes - before.bytes;
    assert!(
        read < total / 4,
        "a 10-event catch-up read {read} of {total} log bytes"
    );
}

/// Live-only events take seqs the disk never holds. Once they fall out of
/// the ring, a cursor below the ring skips those holes (issue #836) and
/// still replays every event that exists, as before.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn holes_below_the_ring_are_skipped_as_before() {
    let (relay, _persistence, sid, _root) = durable_relay("holes", 4).await;
    let mut durable = Vec::new();
    for index in 0..12u64 {
        let seq = index + 1;
        if index % 3 == 0 {
            emit(&relay, &sid, "acp:agent_working", json!({"sessionId": sid}));
        } else {
            emit(&relay, &sid, "acp:tool_call", json!({"sessionId": sid}));
            durable.push(seq);
        }
    }

    let (_client, mut stream, replay, _) = relay
        .subscribe(&sid, Some(2), None, &CancellationToken::new())
        .await;

    // Disk holds the durable seqs; the ring holds 9..=12 (10 live-only).
    // Seqs 4 and 7 exist nowhere and are skipped.
    let mut expected: Vec<u64> = durable
        .iter()
        .copied()
        .filter(|seq| *seq > 2 && *seq < 9)
        .collect();
    expected.extend(9..=12);
    assert_eq!(replay, ReplayResult::Ok(expected.len() as u64));
    assert_eq!(drain(&mut stream), expected);
}

/// A cursor under another epoch is stale on the ring path too, and reads
/// nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn foreign_epoch_cursor_is_stale_without_a_read() {
    let (relay, _persistence, sid, _root) = durable_relay("epoch", 64).await;
    emit_tool_calls(&relay, &sid, 6);
    let before = replay_reads(&sid);

    let (_client, _stream, replay, head) = relay
        .subscribe(
            &sid,
            Some(3),
            Some("another-epoch"),
            &CancellationToken::new(),
        )
        .await;

    assert_eq!(replay, ReplayResult::Stale);
    assert!(head.is_none());
    assert_eq!(replay_reads(&sid), before);
}

/// A cursor ahead of the head is stale, and the client is not registered.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cursor_ahead_of_the_head_is_stale() {
    let (relay, _persistence, sid, _root) = durable_relay("ahead", 64).await;
    emit_tool_calls(&relay, &sid, 6);
    let epoch = relay.log_head(&sid).unwrap().log_epoch;

    let (_client, _stream, replay, head) = relay
        .subscribe(&sid, Some(50), Some(&epoch), &CancellationToken::new())
        .await;

    assert_eq!(replay, ReplayResult::Stale);
    assert!(head.is_none());
}

/// The lazy completed-turn restore still runs when the replay comes from a
/// tail read after a restart, so `claim_turn` rejects the finished turn.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tail_replay_restores_completed_turns() {
    let (relay, persistence, sid, _root) = durable_relay("turns", 64).await;
    emit_tool_calls(&relay, &sid, 30);
    emit(
        &relay,
        &sid,
        "acp:prompt_complete",
        json!({"sessionId": sid, "turnId": "turn-done", "stopReason": "end_turn"}),
    );
    emit_tool_calls(&relay, &sid, 2);
    persistence.flush_session(&sid).await.unwrap();
    let restarted = Arc::new(WsRelaySink::with_persistence(64, persistence.clone()));
    assert!(!restarted.turn_watermark().is_completed(&sid, "turn-done"));

    let (_client, mut stream, replay, _) = restarted
        .subscribe(&sid, Some(28), None, &CancellationToken::new())
        .await;

    assert_eq!(replay, ReplayResult::Ok(5));
    assert_eq!(drain(&mut stream), (29..=33).collect::<Vec<_>>());
    assert!(restarted.turn_watermark().is_completed(&sid, "turn-done"));
}

/// Live measurement (run explicitly): a long session after a restart (empty
/// ring), then the same catch-ups served from the ring.
///
/// `CARGO_PROFILE_TEST_DEBUG=line-tables-only cargo test --lib \
///  ring_replay_tests::bench_ -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "benchmark: writes ~100 MB"]
async fn bench_cursor_subscribe_on_a_long_session() {
    let (relay, persistence, sid, root) = durable_relay("bench", 4096).await;
    // ~230k events, ~100 MB: mostly small chunks with periodic large tool
    // outputs, like a long agent chat.
    let events: u64 = 230_000;
    for index in 0..events {
        if index % 10 == 0 {
            emit(
                &relay,
                &sid,
                "acp:tool_call_update",
                json!({"sessionId": sid, "toolCallId": format!("t{index}"),
                       "content": [{"type": "text", "text": "o".repeat(2_400)}]}),
            );
        } else {
            emit(
                &relay,
                &sid,
                "acp:message_chunk",
                json!({"sessionId": sid, "role": "agent",
                       "content": {"type": "text", "text": "w".repeat(40)}}),
            );
        }
        if index % 1_000 == 999 {
            persistence.flush_session(&sid).await.unwrap();
        }
    }
    persistence.flush_session(&sid).await.unwrap();
    let total = log_bytes(&root);
    println!("bench log: {events} events, {} MB", total / 1_000_000);

    let restarted = Arc::new(WsRelaySink::with_persistence(4096, persistence.clone()));
    for (label, relay) in [("restart (disk)", &restarted), ("ring", &relay)] {
        for missed in [13u64, 267] {
            let before = replay_reads(&sid);
            let started = std::time::Instant::now();
            let (_client, _stream, replay, _) = relay
                .subscribe(&sid, Some(events - missed), None, &CancellationToken::new())
                .await;
            let elapsed = started.elapsed();
            assert_eq!(replay, ReplayResult::Ok(missed));
            println!(
                "bench {label}: {missed}-event catch-up {} ms, read {} bytes",
                elapsed.as_millis(),
                replay_reads(&sid).bytes - before.bytes
            );
        }
    }
}
