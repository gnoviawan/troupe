//! A file on its way: in parts, from more than one connection, after a lost link,
//! and one that never comes whole.

use super::files_tests::{base64, file, upload, PNG};
use super::*;
use crate::crew::rooms::engine::arriving::MAX_PART_BYTES;
use crate::crew::rooms::files::{RoomFile, MAX_FILE_BYTES};
use crate::crew::rooms::store::GroupFile;

const ID: &str = "0b9f3f0a-6a55-4c6a-8a0e-2f6c1f1c9a11";
const HOUR_MS: i64 = 60 * 60 * 1000;

/// The part of `whole` that begins at `offset`.
fn part(host: &Host, whole: &[u8], offset: usize, len: usize) -> Result<Received, RoomError> {
    let size = whole.len() as u64;
    part_of(host, GROUP, size, offset, &whole[offset..offset + len])
}

fn part_of(
    host: &Host,
    group: &str,
    size: u64,
    offset: usize,
    bytes: &[u8],
) -> Result<Received, RoomError> {
    host.engine.take_part(&Upload {
        group,
        id: ID,
        name: "notes.txt",
        mime_type: "text/plain",
        size,
        offset: offset as u64,
        data: &base64(bytes),
    })
}

fn received(bytes: u64) -> Received {
    Received { bytes, file: None }
}

/// The next host on what `host` left.
fn restarted(host: Host) -> Host {
    let Host { dir, crew, .. } = host;
    start(dir, crew, None)
}

/// The names in the host's folder.
fn on_disk(host: &Host) -> Vec<String> {
    let Ok(folder) = std::fs::read_dir(host.dir.path().join("crew-room-files")) else {
        return Vec::new();
    };
    let name = |entry: std::io::Result<std::fs::DirEntry>| entry.unwrap().file_name();
    folder
        .map(|entry| name(entry).into_string().unwrap())
        .collect()
}

#[tokio::test]
async fn a_file_comes_in_parts_and_each_answer_says_where_to_go_on() {
    let host = host(&["ana"], Some("ana"));
    let whole = b"one two three";
    assert_eq!(part(&host, whole, 0, 4).unwrap(), received(4));
    // Again, one that leaves a gap, and one that has something new at its end.
    assert_eq!(part(&host, whole, 0, 4).unwrap(), received(4));
    assert_eq!(part(&host, whole, 8, 5).unwrap(), received(4));
    assert_eq!(part(&host, whole, 2, 4).unwrap(), received(6));
    let files = host.engine.store.files();
    assert!(!files.has(ID), "nobody can send half a file");

    let whole_there = part(&host, whole, 6, 7).unwrap();
    let stored = whole_there.file.clone().unwrap();
    assert_eq!((&*stored.name, stored.size), ("notes.txt", 13));
    assert_eq!(whole_there.bytes, 13);
    assert_eq!(files.read(ID).unwrap(), whole);
    assert_eq!(on_disk(&host), [ID]);
    // From then on every part answers the file.
    for offset in [0, 6] {
        assert_eq!(part(&host, whole, offset, 3).unwrap(), whole_there);
    }
}

#[tokio::test]
async fn an_empty_file_is_one_empty_part() {
    let host = host(&["ana"], Some("ana"));
    let stored = part(&host, b"", 0, 0).unwrap().file.unwrap();
    assert_eq!(stored.size, 0);
    assert_eq!(host.engine.store.files().read(ID).unwrap(), b"");
}

#[tokio::test]
async fn two_connections_that_send_one_file_do_not_mix_their_parts() {
    let host = host(&["ana"], Some("ana"));
    let whole: Vec<u8> = (0..60_000_u32).flat_map(u32::to_le_bytes).collect();
    let send = |length: usize| {
        let mut at = 0;
        loop {
            let length = length.min(whole.len() - at);
            let answer = part(&host, &whole, at, length).unwrap();
            if let Some(file) = answer.file {
                return file;
            }
            at = usize::try_from(answer.bytes).unwrap();
        }
    };
    let (one, other) = std::thread::scope(|threads| {
        let one = threads.spawn(|| send(1_000));
        let other = threads.spawn(|| send(1_777));
        (one.join().unwrap(), other.join().unwrap())
    });
    assert_eq!(one, other);
    assert_eq!(host.engine.store.files().read(ID).unwrap(), whole);
    assert_eq!(on_disk(&host), [ID]);
}

#[tokio::test]
async fn what_does_not_fit_is_refused_and_nothing_of_it_is_kept() {
    let host = host(&["ana"], Some("ana"));
    let mut other = group(&["ana"], Some("ana"));
    other.id = "other".to_string();
    host.crew.upsert_group(other).unwrap();
    let refused = |group: &str, size: usize, offset: usize, bytes: &[u8]| {
        let answer = part_of(&host, group, size as u64, offset, bytes);
        answer.unwrap_err().code()
    };
    let too_much = vec![0; MAX_PART_BYTES + 1];
    let (invalid, size) = ("VALIDATION_ERROR", MAX_FILE_BYTES);
    assert_eq!(refused(GROUP, size + 1, 0, b"abc"), invalid);
    assert_eq!(refused(GROUP, size, 0, &too_much), invalid);
    assert_eq!(refused(GROUP, 5, 3, b"abc"), invalid);
    assert_eq!(on_disk(&host), Vec::<String>::new());

    assert_eq!(part_of(&host, GROUP, 6, 0, b"abc").unwrap(), received(3));
    assert_eq!(refused("other", 6, 3, b"def"), invalid);
    assert_eq!(refused(GROUP, 7, 3, b"def"), invalid);
    let mut archived = group(&["ana"], Some("ana"));
    archived.archived = true;
    host.crew.upsert_group(archived).unwrap();
    assert_eq!(refused(GROUP, 6, 3, b"def"), "CREW_GROUP_ARCHIVED");
    host.crew
        .upsert_group(group(&["ana"], Some("ana")))
        .unwrap();

    let stored = part_of(&host, GROUP, 6, 3, b"def").unwrap().file;
    assert_eq!(stored.unwrap().size, 6);
    assert_eq!(host.engine.store.files().read(ID).unwrap(), b"abcdef");
    // Also once it is whole.
    assert_eq!(refused("other", 6, 0, b"abc"), invalid);
    assert_eq!(refused(GROUP, 7, 0, b"abc"), invalid);
}

/// The largest file there may be, with the largest parts.
#[tokio::test]
async fn ten_megabytes_arrive_as_they_were_sent() {
    let host = host(&["ana"], Some("ana"));
    let mut whole = vec![7; MAX_FILE_BYTES];
    whole[MAX_PART_BYTES] = 9;
    let stored = upload(&host, ID, "large.bin", &whole).unwrap();
    assert_eq!(stored.size, MAX_FILE_BYTES as u64);
    assert!(host.engine.store.files().read(ID).unwrap() == whole);
}

#[tokio::test]
async fn a_file_nobody_goes_on_with_goes_after_an_hour_and_can_begin_anew() {
    let host = host(&["ana"], Some("ana"));
    let whole = b"one two three";
    part(&host, whole, 0, 4).unwrap();
    let last_part_was = |ago: i64| {
        let coming = Arc::clone(&host.engine.arriving.lock()[ID]);
        coming.last_part_came(now() - ago);
        host.engine.remove_files();
    };
    last_part_was(HOUR_MS - 60_000);
    assert_eq!(on_disk(&host), [format!("{ID}.part")]);
    // Asking counts as going on.
    assert_eq!(part(&host, whole, 0, 4).unwrap(), received(4));
    host.engine.remove_files();
    assert_eq!(on_disk(&host).len(), 1);
    let next_look = host.engine.next_file_goes_in().unwrap();
    assert!(next_look > ROUND && next_look <= Duration::from_secs(60 * 60));

    last_part_was(HOUR_MS + 60_000);
    assert_eq!(on_disk(&host), Vec::<String>::new());
    assert_eq!(host.engine.next_file_goes_in(), None);
    assert_eq!(part(&host, whole, 4, 9).unwrap(), received(0));
    assert_eq!(part(&host, whole, 0, 13).unwrap().bytes, 13);
}

/// Stores a row that waits since `at`, as if it had `size` bytes.
fn waits(host: &Host, size: u64, at: i64) -> String {
    let id = uuid::Uuid::new_v4().to_string();
    let file = RoomFile {
        id: id.clone(),
        name: "a".to_string(),
        mime_type: "text/plain".to_string(),
        size,
    };
    let group = GROUP.to_string();
    let store = &host.engine.store;
    store.add_file(&GroupFile { group, file }, at).unwrap();
    id
}

fn waiting(host: &Host) -> Vec<String> {
    let waiting = host.engine.store.waiting_in(GROUP).unwrap();
    waiting.into_iter().map(|file| file.id).collect()
}

#[tokio::test]
async fn the_oldest_file_goes_when_too_many_or_too_much_waits() {
    let many = host(&["ana"], Some("ana"));
    let before = now() - 1_000;
    let ids: Vec<String> = (0..64).map(|n| waits(&many, 1, before + n)).collect();
    // One that began and is older than all of them.
    part(&many, b"one two three", 0, 4).unwrap();
    many.engine.arriving.lock()[ID].last_part_came(before - 1);
    let new = file(&many, "photo.png", PNG);
    let left = waiting(&many);
    assert_eq!(left.len(), 64);
    assert!(!left.contains(&ids[0]) && left.contains(&ids[1]));
    assert!(left.contains(&new.id));
    assert!(many.engine.arriving.lock().is_empty());

    let much = host(&["ana"], Some("ana"));
    let mib = 1024 * 1024;
    let ids: Vec<String> = (0..20)
        .map(|n| waits(&much, 10 * mib, before + n))
        .collect();
    // A send of 8 files brings the largest ones. None of them pushes out another.
    let sent: Vec<String> = (0..8)
        .map(|n| {
            let whole = vec![n; MAX_FILE_BYTES];
            file(&much, "large.bin", &whole).id
        })
        .collect();
    let left = waiting(&much);
    assert_eq!(left.len(), 20);
    assert!(sent.iter().all(|id| left.contains(id)));
    assert!(ids[..8].iter().all(|id| !left.contains(id)));
}

#[tokio::test]
async fn a_host_that_starts_removes_parts_and_bytes_without_a_file() {
    let before = host(&["ana"], Some("ana"));
    let kept = file(&before, "photo.png", PNG);
    part(&before, b"one two three", 0, 4).unwrap();
    let folder = before.dir.path().join("crew-room-files");
    std::fs::write(folder.join(uuid::Uuid::new_v4().to_string()), b"no row").unwrap();
    std::fs::write(folder.join(format!("{ID}.12.34.tmp")), b"half").unwrap();
    assert_eq!(on_disk(&before).len(), 4);

    let after = restarted(before);
    assert_eq!(on_disk(&after), std::slice::from_ref(&kept.id));
    assert_eq!(part(&after, b"one two three", 4, 9).unwrap(), received(0));
    assert_eq!(after.engine.store.files().read(&kept.id).unwrap(), PNG);
}
