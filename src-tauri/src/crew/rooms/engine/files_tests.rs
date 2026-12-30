//! Pictures and files people send to a group: who gets them, and when they go.

use base64::Engine as _;

use super::*;
use crate::crew::rooms::engine::arriving::MAX_PART_BYTES;
use crate::crew::rooms::engine::files::{waited_since, Removed};
use crate::crew::rooms::files::{copy_path, RoomFile, MAX_FILES};
use crate::crew::rooms::model::Message;

pub(super) const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";

pub(super) fn base64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// Sends all of a file, one part after the other.
pub(super) fn upload(
    host: &Host,
    id: &str,
    name: &str,
    bytes: &[u8],
) -> Result<RoomFile, RoomError> {
    let mut offset = 0;
    loop {
        let rest = &bytes[offset..];
        let part = &rest[..rest.len().min(MAX_PART_BYTES)];
        let received = host.engine.take_part(&Upload {
            group: GROUP,
            id,
            name,
            mime_type: "application/pdf",
            size: bytes.len() as u64,
            offset: offset as u64,
            data: &base64(part),
        })?;
        if let Some(file) = received.file {
            return Ok(file);
        }
        offset += part.len();
        assert_eq!(received.bytes, offset as u64);
    }
}

/// A file that waits to be sent.
pub(super) fn file(host: &Host, name: &str, bytes: &[u8]) -> RoomFile {
    upload(host, &uuid::Uuid::new_v4().to_string(), name, bytes).unwrap()
}

/// Posts `text` with `files` and answers the message and its turns.
pub(super) fn send(
    host: &Host,
    text: &str,
    files: &[&RoomFile],
    to: &[&str],
) -> (Message, Vec<Turn>) {
    let files: Vec<String> = files.iter().map(|file| file.id.clone()).collect();
    let to: Vec<String> = to.iter().map(|id| (*id).to_string()).collect();
    let entries = host.engine.send_message(Wrote {
        group: GROUP,
        text,
        mentions: &to,
        files: &files,
        ..Wrote::default()
    });
    let (mut messages, mut turns) = (Vec::new(), Vec::new());
    for entry in entries.unwrap() {
        match entry {
            Entry::Message(message) => messages.push(*message),
            Entry::Turn(turn) => turns.push(*turn),
        }
    }
    (messages.remove(0), turns)
}

/// Where `member` has its copy of `file`.
fn copy_of(host: &Host, member: &str, file: &RoomFile) -> std::path::PathBuf {
    let home = host
        .crew
        .homes()
        .home_dir(&MemberId::parse(member).unwrap());
    home.join(copy_path(GROUP, &file.copy_name()))
}

fn has_bytes(host: &Host, file: &RoomFile) -> bool {
    host.engine.store.files().has(&file.id)
}

async fn until_gone(host: &Host, file: &RoomFile) {
    for _ in 0..400 {
        if !has_bytes(host, file) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("the file is still there");
}

fn pictures(prompts: &Prompts) -> usize {
    let prompts = prompts.lock();
    let blocks = prompts.iter().flatten();
    blocks
        .filter(|block| matches!(block, ContentBlock::Image(_)))
        .count()
}

#[tokio::test]
async fn a_picture_alone_goes_to_everybody_asked_as_a_picture_or_as_a_file() {
    let host = host(&["ana", "ben"], Some("ana"));
    let (ana, ben) = (host.agent("ana", vec![]), host.agent("ben", vec![]));
    host.acp.let_agent_take_pictures(&agent_of("ana"));
    let photo = file(&host, "../photo.png", PNG);
    assert_eq!(
        (&*photo.name, &*photo.mime_type),
        ("photo.png", "image/png")
    );

    let (message, turns) = send(&host, "  ", &[&photo], &["ana", "ben"]);
    assert_eq!((&*message.text, message.only_files), ("1 picture", true));
    assert_eq!(message.files, std::slice::from_ref(&photo));
    for turn in &turns {
        assert_eq!(host.ended(&turn.id).await.state, TurnState::Done);
    }
    assert_eq!((pictures(&ana), pictures(&ben)), (1, 0));
    let path = copy_path(GROUP, &photo.copy_name());
    for (member, prompts) in [("ana", &ana), ("ben", &ben)] {
        assert_eq!(times(prompts, &path), 1, "{member}");
        assert_eq!(std::fs::read(copy_of(&host, member, &photo)).unwrap(), PNG);
    }
}

/// The service behind an agent refuses a message with a larger picture, and the
/// second try would bring the same again.
#[tokio::test]
async fn a_picture_that_is_too_large_goes_only_as_a_copy_on_every_try() {
    let host = host(&["ana"], Some("ana"));
    let ana = host.agent("ana", vec![FakeTurn::Fail("refused".to_string())]);
    host.acp.let_agent_take_pictures(&agent_of("ana"));
    let mut bytes = PNG.to_vec();
    bytes.resize(3_932_161, 0);
    let (large, small) = (file(&host, "large.png", &bytes), file(&host, "s.png", PNG));

    let (_, turns) = send(&host, "Look", &[&large, &small], &[]);
    let first = host.ended(&turns[0].id).await;
    assert_eq!(first.state, TurnState::Failed);
    let told = "too large to show you here, open it from the folder";
    assert_eq!((pictures(&ana), times(&ana, told)), (1, 1));
    let again = host.engine.retry(&first.id, None).unwrap();
    assert_eq!(host.ended(&again.id).await.state, TurnState::Done);
    assert_eq!((pictures(&ana), times(&ana, told)), (2, 2));
    assert!(copy_of(&host, "ana", &large).exists());
}

#[tokio::test]
async fn who_is_asked_later_finds_the_files_of_what_was_said() {
    let host = host(&["ana", "ben"], Some("ana"));
    host.agent("ana", vec![]);
    let ben = host.agent("ben", vec![]);
    host.acp.let_agent_take_pictures(&agent_of("ben"));
    let photo = file(&host, "photo.png", PNG);
    let (_, turns) = send(&host, "Look", &[&photo], &[]);
    host.ended(&turns[0].id).await;
    assert!(!copy_of(&host, "ben", &photo).exists());

    let next = host.send("What do you think?", &["ben"]).remove(0);
    host.ended(&next.id).await;
    assert_eq!(times(&ben, "with earlier messages here"), 1);
    assert_eq!(times(&ben, &copy_path(GROUP, &photo.copy_name())), 1);
    assert_eq!(pictures(&ben), 0, "it opens the file when it needs it");
    assert!(copy_of(&host, "ben", &photo).exists());
}

#[tokio::test]
async fn a_hand_off_brings_the_files_of_the_message_along() {
    let host = host(&["ana", "ben"], Some("ana"));
    let (running, release, runs) = hold();
    host.agent("ana", vec![running]);
    let ben = host.agent("ben", vec![]);
    host.acp.let_agent_take_pictures(&agent_of("ben"));
    let photo = file(&host, "photo.png", PNG);
    let (message, turns) = send(&host, "Check it", &[&photo], &["ana"]);
    runs.await.unwrap();

    let target = target(&host.crew.state(), "ben").unwrap();
    let work = NewTurn {
        cause: Cause::Handoff,
        ask: Some("Check the numbers".to_string()),
        from_turn_id: Some(turns[0].id.clone()),
        ..NewTurn::on_message(GROUP, &message.id, target)
    };
    let work = host.engine.store.queue(&work, now()).unwrap();
    host.engine.wake();
    host.ended(&work.id).await;
    assert_eq!(pictures(&ben), 1);
    assert!(copy_of(&host, "ben", &photo).exists());
    release.send(()).unwrap();
}

#[tokio::test]
async fn nine_files_and_a_strange_id_are_refused() {
    let host = host(&["ana"], Some("ana"));
    let files: Vec<RoomFile> = (0..=MAX_FILES)
        .map(|n| file(&host, &format!("{n}.png"), PNG))
        .collect();
    let ids: Vec<String> = files.iter().map(|file| file.id.clone()).collect();
    let refused = |ids: &[String]| {
        let sent = host.engine.send_message(Wrote {
            group: GROUP,
            text: "Go",
            files: ids,
            ..Wrote::default()
        });
        sent.unwrap_err().code()
    };
    assert_eq!(refused(&ids), "VALIDATION_ERROR");
    assert_eq!(
        refused(&[ids[0].clone(), ids[0].clone()]),
        "VALIDATION_ERROR"
    );
    let unknown = uuid::Uuid::new_v4().to_string();
    assert_eq!(refused(&[ids[0].clone(), unknown]), "CREW_FILE_NOT_FOUND");
    assert!(host
        .engine
        .store
        .page(GROUP, None, 10)
        .unwrap()
        .entries
        .is_empty());
    // Nothing of it was used up.
    let eight: Vec<&RoomFile> = files.iter().take(MAX_FILES).collect();
    assert_eq!(send(&host, "Go", &eight, &[]).0.files.len(), MAX_FILES);

    assert_eq!(
        upload(&host, "../crew", "a", PNG).unwrap_err().code(),
        "VALIDATION_ERROR"
    );
}

#[tokio::test]
async fn a_send_without_an_answer_sent_again_stores_its_files_once() {
    let host = host(&["ana"], Some("ana"));
    let id = uuid::Uuid::new_v4().to_string();
    let first = upload(&host, &id, "photo.png", PNG).unwrap();
    assert_eq!(upload(&host, &id, "photo.png", PNG).unwrap(), first);
    let ids = [id.clone()];
    let send = || {
        host.engine.send_message(Wrote {
            group: GROUP,
            text: "Go",
            files: &ids,
            command: Some("send-1"),
            ..Wrote::default()
        })
    };
    let sent = send().unwrap();
    assert_eq!(upload(&host, &id, "photo.png", PNG).unwrap(), first);
    let again = send().unwrap();
    let ids_of = |entries: &[Entry]| -> Vec<String> {
        entries.iter().map(|entry| entry.id().to_string()).collect()
    };
    assert_eq!(ids_of(&again), ids_of(&sent));
    let kept = std::fs::read_dir(host.dir.path().join("crew-room-files"));
    assert_eq!(kept.unwrap().count(), 1);
}

#[tokio::test]
async fn a_message_taken_back_takes_its_files_with_it() {
    let host = host(&["ana"], Some("ana"));
    let (running, _never, runs) = hold();
    host.agent("ana", vec![running]);
    host.send("Go", &[]);
    runs.await.unwrap();
    let photo = file(&host, "photo.png", PNG);
    let (oops, _) = send(&host, "Oops", &[&photo], &[]);

    assert!(host.engine.take_back(GROUP, &oops.id).unwrap().is_empty());
    let served = host.engine.store.sent_file(GROUP, &photo.id).unwrap();
    assert_eq!(served, None, "at once");
    until_gone(&host, &photo).await;
}

/// The queue and every client of this host wait for that thread.
#[tokio::test]
async fn a_file_is_given_and_removed_away_from_the_thread_that_serves_everybody() {
    let host = host(&["ana"], Some("ana"));
    host.agent("ana", vec![]);
    let photo = file(&host, "photo.png", PNG);
    let used_on = || std::mem::take(&mut *host.engine.store.files().used_on.lock());
    let here = std::thread::current().id();
    assert!(used_on().contains(&here), "the test itself sent it");

    let (_, turns) = send(&host, "Go", &[&photo], &[]);
    host.ended(&turns[0].id).await;
    let given_on = used_on();
    assert!(!given_on.is_empty() && !given_on.contains(&here));

    host.engine.store.delete_group(GROUP).unwrap();
    host.engine.wake();
    until_gone(&host, &photo).await;
    let removed_on = used_on();
    assert!(!removed_on.is_empty() && !removed_on.contains(&here));
}

/// It waited in the box of the person for a day. The look of the queue began
/// before it came again and goes on after that.
#[tokio::test]
async fn a_file_that_comes_again_after_a_day_is_there_for_its_message() {
    let host = host(&["ana"], Some("ana"));
    let id = uuid::Uuid::new_v4().to_string();
    let photo = upload(&host, &id, "photo.png", PNG).unwrap();
    let db = rusqlite::Connection::open(host.dir.path().join(DB_FILE_NAME)).unwrap();
    db.execute("UPDATE file SET created_at = 1", []).unwrap();
    let dead = host.engine.store.dead_files(waited_since(), 5).unwrap();
    assert_eq!(dead.len(), 1);

    assert_eq!(upload(&host, &id, "photo.png", PNG).unwrap(), photo);
    let removed = host.engine.remove_file(&dead[0]).unwrap();
    assert_eq!(removed, Removed::CameAgain);
    assert!(host.engine.remove_files());
    assert!(has_bytes(&host, &photo));
    let (message, _) = send(&host, "Look", &[&photo], &[]);
    assert_eq!(message.files, [photo]);
}

/// The copies were looked up when nobody had the id.
#[tokio::test]
async fn who_is_on_the_crew_again_keeps_its_copies() {
    let host = host(&["ana"], Some("ana"));
    host.agent("ana", vec![]);
    let photo = file(&host, "photo.png", PNG);
    let (_, turns) = send(&host, "Go", &[&photo], &[]);
    host.ended(&turns[0].id).await;
    let copies = host.engine.store.copies_for("ana").unwrap();
    assert_eq!(copies.len(), 1);
    assert!(host.engine.remove_copies(&copies).unwrap());
    assert!(copy_of(&host, "ana", &photo).exists());
    assert_eq!(host.engine.store.copies_for("ana").unwrap(), copies);
}

/// What the teammate made of a copy, and what it made itself, stays.
#[tokio::test]
async fn a_deleted_group_takes_its_files_and_leaves_what_a_teammate_made() {
    let host = host(&["ana"], Some("ana"));
    let (running, _never, runs) = hold();
    host.agent("ana", vec![running]);
    let photo = file(&host, "photo.png", PNG);
    let notes = file(&host, "notes.txt", b"as sent");
    send(&host, "Go", &[&photo, &notes], &[]);
    runs.await.unwrap();
    std::fs::write(copy_of(&host, "ana", &notes), b"by ana!").unwrap();
    let copy = copy_of(&host, "ana", &photo);
    let made = copy.parent().unwrap().parent().unwrap().join("made.md");
    std::fs::write(&made, b"mine").unwrap();

    host.crew.delete_group(GROUP).unwrap();
    until_gone(&host, &photo).await;
    until_gone(&host, &notes).await;
    assert!(host.is_free("ana"));
    assert!(!copy.exists());
    assert_eq!(
        std::fs::read(copy_of(&host, "ana", &notes)).unwrap(),
        b"by ana!"
    );
    assert!(made.exists());
}

#[tokio::test]
async fn a_file_a_running_turn_has_stays_until_it_ends() {
    let host = host(&["ana"], Some("ana"));
    let (running, release, runs) = hold();
    host.agent("ana", vec![running]);
    let photo = file(&host, "photo.png", PNG);
    send(&host, "Go", &[&photo], &[]);
    runs.await.unwrap();

    host.engine.store.delete_group(GROUP).unwrap();
    assert!(!host.engine.remove_files(), "one is left to remove");
    assert!(has_bytes(&host, &photo));
    assert!(copy_of(&host, "ana", &photo).exists());
    release.send(()).unwrap();
    until_gone(&host, &photo).await;
    assert!(!copy_of(&host, "ana", &photo).exists());
}

#[tokio::test]
async fn a_let_go_member_leaves_no_copy_behind_and_the_group_keeps_the_file() {
    let host = host(&["ana", "ben"], Some("ana"));
    host.agent("ana", vec![]);
    host.agent("ben", vec![]);
    let photo = file(&host, "photo.png", PNG);
    let (_, turns) = send(&host, "Go", &[&photo], &["ana", "ben"]);
    for turn in &turns {
        host.ended(&turn.id).await;
    }
    host.crew.let_go("ben").unwrap();
    for _ in 0..400 {
        if host.engine.store.copies_for("ben").unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let homes = host.crew.homes();
    let parked = homes.parked_names().unwrap().remove(0);
    let left = homes
        .parked_dir(&parked)
        .join(copy_path(GROUP, &photo.copy_name()));
    assert!(homes.parked_dir(&parked).is_dir());
    assert!(!left.exists());
    assert!(copy_of(&host, "ana", &photo).exists());
    assert!(has_bytes(&host, &photo));
}

#[tokio::test]
async fn who_was_let_go_meanwhile_gets_no_file_and_no_new_folder() {
    let host = host(&["ana", "ben"], Some("ana"));
    host.agent("ana", vec![]);
    let photo = file(&host, "photo.png", PNG);
    let (message, _) = send(&host, "Go", &[&photo], &["ana"]);
    host.crew.let_go("ben").unwrap();
    // A turn of ben that had its text before that.
    let told = host
        .engine
        .files_of_piece("ben", &group_chat_of("ben"), GROUP, message.seq)
        .unwrap();
    assert!(told.contains("photo.png") && told.contains("could not be put in your folder"));
    let ben = MemberId::parse("ben").unwrap();
    assert!(!host.crew.homes().home_dir(&ben).exists());
    assert!(host.engine.store.copies_for("ben").unwrap().is_empty());
}

#[tokio::test]
async fn a_look_that_panicked_does_not_keep_the_next_ones_from_removing() {
    let host = host(&["ana"], Some("ana"));
    host.agent("ana", vec![]);
    let photo = file(&host, "photo.png", PNG);
    let (_, turns) = send(&host, "Go", &[&photo], &[]);
    host.ended(&turns[0].id).await;
    let breaks = &host.engine.store.files().breaks;
    breaks.store(true, Ordering::SeqCst);
    host.engine.store.delete_group(GROUP).unwrap();
    let mut had_panicked = false;
    for _ in 0..400 {
        host.engine.wake();
        tokio::time::sleep(Duration::from_millis(5)).await;
        had_panicked |= !breaks.load(Ordering::SeqCst);
        if !has_bytes(&host, &photo) {
            break;
        }
    }
    assert!(had_panicked && !has_bytes(&host, &photo));
}
