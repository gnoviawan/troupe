//! The host starts with every chat it can read (#3674), whichever of their folders it can't write:
//! each chat is there, closed, with its messages, and one that a crash cut off never goes on under
//! its old log epoch. Root may write everywhere, so as root the folders are only ordinary ones.

use std::os::unix::fs::PermissionsExt;

use proptest::prelude::*;
use proptest::test_runner::TestCaseError;
use serde_json::json;

use super::*;

type Checked<T> = std::result::Result<T, TestCaseError>;

#[derive(Clone, Debug)]
struct Chat {
    /// The host crashed while it was open.
    crashed: bool,
    /// Its folder can't be written.
    locked: bool,
    /// From before chats had a project: the first start gives it one.
    no_project: bool,
    events: u64,
    /// The crash was before the counts of its messages were saved.
    uncounted: bool,
    /// Its log file is gone. Only for a chat without events, which loses nothing by it.
    no_log: bool,
}

fn a_chat() -> impl Strategy<Value = Chat> {
    (any::<bool>(), any::<bool>(), any::<bool>(), 0..4u64, any::<bool>(), any::<bool>()).prop_map(
        |(crashed, locked, no_project, events, uncounted, no_log)| Chat {
            crashed,
            locked,
            no_project,
            events,
            uncounted: uncounted && crashed,
            no_log: no_log && events == 0,
        },
    )
}

fn allow_writes(folder: &Path, allowed: bool) {
    fs::set_permissions(folder, fs::Permissions::from_mode(if allowed { 0o755 } else { 0o555 })).unwrap();
}

fn id(at: usize) -> String {
    format!("session-{at}")
}

/// A store with `chats`, as the host left it, and each chat's folder and epoch.
async fn left_behind(root: &Path, chats: &[Chat]) -> Vec<(PathBuf, String)> {
    let store = root.join("store");
    let host = SessionPersistence::open(store.clone()).await.unwrap();
    fs::create_dir_all(root.join("cwd")).unwrap();
    let mut left = Vec::new();
    for (at, chat) in chats.iter().enumerate() {
        let registration = SessionRegistration {
            session_id: id(at),
            cwd: root.join("cwd"),
            project_id: Some("project-1".into()),
            ..Default::default()
        };
        host.register_session(registration).await.unwrap();
        for seq in 1..=chat.events {
            let record = PersistedEventRecord {
                schema_version: SESSION_SCHEMA_VERSION,
                session_id: id(at),
                seq,
                type_: "message_chunk".into(),
                recorded_at: 1,
                payload: json!({ "sessionId": id(at), "role": "agent", "content": { "type": "text", "text": format!("event-{at}-{seq}.") } }),
            };
            host.enqueue_event(record).unwrap();
        }
        host.flush_session(&id(at)).await.unwrap();
        let metadata = host.metadata(&id(at)).unwrap();
        left.push((store.join(&metadata.storage_key), metadata.log_epoch.unwrap()));
    }
    host.shutdown().await.unwrap();
    for (chat, (folder, _)) in chats.iter().zip(&left) {
        let file = folder.join(METADATA_FILE);
        let mut metadata: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        if chat.crashed {
            metadata["status"] = json!("active");
        }
        if chat.uncounted {
            (metadata["messageCount"], metadata["lastSeq"]) = (json!(0), json!(0));
        }
        if chat.no_project {
            metadata.as_object_mut().unwrap().remove("projectId");
        }
        fs::write(&file, serde_json::to_vec(&metadata).unwrap()).unwrap();
        if chat.no_log {
            fs::remove_file(folder.join(MESSAGES_FILE)).unwrap();
        }
    }
    let _ = fs::remove_file(store.join(UNASSIGNED_MIGRATION_MARKER));
    left
}

/// Starts a host, and checks that it has every chat. The epochs it gives them.
async fn start(store: &Path, chats: &[Chat], left: &[(PathBuf, String)], locked: bool) -> Checked<Vec<String>> {
    let host = SessionPersistence::open(store.to_path_buf()).await;
    prop_assert!(host.is_ok(), "the host does not start: {:?}", host.err());
    let host = host.unwrap();
    prop_assert_eq!(host.list_sessions().len(), chats.len());
    let mut epochs = Vec::new();
    for (at, (chat, (_, old))) in chats.iter().zip(left).enumerate() {
        let metadata = host.metadata(&id(at)).unwrap();
        prop_assert_eq!(&metadata.status, &PersistedSessionStatus::Closed);
        prop_assert!(metadata.project_id.is_some(), "chat {} has no project", at);
        // An empty chat may be thrown away, one with messages never.
        prop_assert_eq!(metadata.may_have_messages(), chat.events > 0, "the messages of chat {}", at);
        let epoch = metadata.log_epoch.unwrap();
        prop_assert_eq!(&epoch != old, chat.crashed, "the epoch of chat {}", at);
        // As the clients open it, the whole chat and its end, and as they go on in it.
        let shown = |chat: crate::acp::session_payload::MaterializedSessionPayload| serde_json::to_string(&chat.messages).unwrap();
        let whole = host.session_payload_async(&id(at)).await.map(shown);
        let end = host.session_payload_tail_async(&id(at), 50).await.map(shown);
        let log = host.replay_after(&id(at), 0).map(|log| serde_json::to_string(&log).unwrap());
        for read in [whole, end, log] {
            match read {
                Ok(read) => prop_assert!((1..=chat.events).all(|seq| read.contains(&format!("event-{at}-{seq}."))), "chat {}: {}", at, read),
                // A log that is gone and can't be made anew is not an empty one.
                Err(error) => prop_assert!(locked && chat.locked && chat.no_log, "chat {}: {}", at, error),
            }
        }
        epochs.push(epoch);
    }
    Ok(epochs)
}

async fn run(root: &Path, chats: &[Chat], store_locked: bool) -> Checked<()> {
    let store = root.join("store");
    let left = left_behind(root, chats).await;
    let lock = |locked: bool| {
        for (chat, (folder, _)) in chats.iter().zip(&left) {
            allow_writes(folder, !(locked && chat.locked));
        }
        allow_writes(&store, !(locked && store_locked));
    };
    lock(true);
    let first = start(&store, chats, &left, true).await;
    lock(false);
    first?;
    // The folders are repaired: what could not be saved is made up for, and then it stays.
    let second = start(&store, chats, &left, false).await?;
    prop_assert_eq!(start(&store, chats, &left, false).await?, second);
    for (at, (folder, _)) in left.iter().enumerate() {
        let metadata: Value = serde_json::from_slice(&fs::read(folder.join(METADATA_FILE)).unwrap()).unwrap();
        prop_assert!(metadata["projectId"].is_string(), "chat {} has no project on disk", at);
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, ..ProptestConfig::default() })]

    #[test]
    fn the_host_starts_with_every_chat_it_can_read(
        chats in prop::collection::vec(a_chat(), 1..5),
        store_locked in any::<bool>(),
    ) {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let root = tempfile::tempdir().unwrap();
        runtime.block_on(run(root.path(), &chats, store_locked))?;
    }
}
