#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What the card of a request says of the files in its call, and what of them is
//! on the disk.

use std::fs;

use super::*;
use crate::crew::test_member;
use crate::web::sink::AcpEvent;

const CHAT: &str = "chat";

struct Host {
    dir: tempfile::TempDir,
    store: Arc<CrewStore>,
    home: PathBuf,
}

fn open(dir: tempfile::TempDir) -> Host {
    let store = Arc::new(CrewStore::open(dir.path()));
    store.upsert_member(test_member("raka"), None).unwrap();
    let raka = MemberId::parse("raka").unwrap();
    let home = store.homes().checked_home(&raka).unwrap();
    Host { dir, store, home }
}

fn host() -> Host {
    open(tempfile::tempdir().unwrap())
}

/// Bytes that are a picture, a different one for each `text`.
fn picture(text: &str) -> Vec<u8> {
    [b"\x89PNG\r\n\x1a\n", text.as_bytes()].concat()
}

fn request(id: &str) -> ApprovalRequest {
    serde_json::from_value(json!({
        "requestId": id, "agentId": "agent", "sessionId": CHAT, "memberId": "raka",
        "createdAt": 1, "toolCallId": format!("call-{id}"), "title": "Post",
        "toolName": "mcp__facebook__create_post", "preview": "", "state": "pending",
        "alwaysAsks": "public_posting",
        "options": [
            {"optionId": "yes", "kind": "allow_once"},
            {"optionId": "no", "kind": "reject_once"},
        ],
    }))
    .unwrap()
}

impl Host {
    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.home.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        path
    }

    /// A request that waits, whose call has `arguments`.
    fn ask(&self, id: &str, arguments: Value) {
        let mut request = request(id);
        self.store.name_files(&mut request, Some(&arguments));
        self.store.requests.insert(request).unwrap();
        self.store.look_at_files(id);
    }

    fn entry(&self, id: &str) -> Value {
        let view = self.store.requests.view();
        let mut requests = view["requests"].as_array().unwrap().iter();
        requests.find(|r| r["requestId"] == id).unwrap().clone()
    }

    /// The files of the request when the host has looked at them.
    async fn files(&self, id: &str) -> Vec<Value> {
        let is_read = |entry: &Value| {
            let files = entry["files"].as_array();
            files.is_some_and(|files| files.iter().all(|file| file["state"] != "reading"))
        };
        until(|| is_read(&self.entry(id))).await;
        self.entry(id)["files"].as_array().unwrap().clone()
    }

    fn copies(&self) -> usize {
        fs::read_dir(self.dir.path().join("crew-request-files")).map_or(0, Iterator::count)
    }

    fn tool(&self, id: &str, status: &'static str) {
        let update = json!({"toolCallId": format!("call-{id}"), "status": status});
        let event = AcpEvent {
            sid: Some(CHAT.into()),
            type_: crate::acp::events::EVENT_TOOL_CALL_UPDATE,
            payload: json!({ "update": update }),
        };
        look_after(&self.store, CHAT, &event);
    }
}

async fn until(is_so: impl Fn() -> bool) {
    let wait = async {
        while !is_so() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(10), wait)
        .await
        .expect("it happens");
}

#[tokio::test]
async fn a_picture_is_shown_as_it_is_and_only_while_the_request_waits() {
    let host = host();
    let bytes = picture("cups");
    host.write("Pictures/weekend.png", &bytes);
    host.ask(
        "r",
        json!({"text": "Weekend!", "image": "Pictures/weekend.png"}),
    );
    let files = host.files("r").await;
    let id = files[0]["id"].as_str().unwrap();
    let shown = json!([{
        "id": id, "name": "weekend.png", "kind": "picture", "state": "ready", "size": bytes.len(),
    }]);
    assert_eq!(json!(files), shown);
    assert_eq!(host.entry("r")["needsScreen"], true);
    let copy = host.store.requests.file_of("r", id).unwrap();
    assert_eq!(fs::read(copy.path()).unwrap(), bytes);
    assert_eq!(copy.mime, "image/png");
    drop(copy);

    let ledger = fs::read_to_string(host.dir.path().join("crew-requests.json")).unwrap();
    let printed = format!("{:?}", host.store.requests.waiting());
    let kept = host.store.requests.read_waiting("r", |r| format!("{r:?}"));
    for text in [ledger, printed, kept.unwrap()] {
        assert!(!text.contains("weekend"), "{text}");
    }

    host.store.answered("r", Some("no".into())).unwrap();
    assert_eq!(host.entry("r").get("files"), None);
    assert!(host.store.requests.file_of("r", id).is_none());
    assert_eq!(host.copies(), 0);
}

#[tokio::test]
async fn the_copies_go_when_a_request_runs_out_or_a_rule_answers_it() {
    let host = host();
    host.write("a.png", &picture("a"));
    for id in ["over", "ruled"] {
        host.ask(id, json!({"image": "a.png"}));
        host.files(id).await;
    }
    assert_eq!(host.copies(), 2);
    host.store.requests.expire(&["over".to_string()]).unwrap();
    assert_eq!(host.copies(), 1);
    host.store.requests.let_through("ruled", "rule");
    assert_eq!(host.copies(), 0);
}

/// The answer comes in the middle of the look.
#[tokio::test]
async fn a_request_that_is_over_before_it_was_looked_at_leaves_no_copy() {
    let host = host();
    host.write("a.png", &picture("a"));
    host.ask("r", json!({"image": "a.png"}));
    // One thread: the look only starts at the first wait.
    host.store.answered("r", Some("no".into())).unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(host.copies(), 0);
    assert_eq!(host.entry("r").get("files"), None);
}

#[tokio::test]
async fn a_start_leaves_no_copy_of_an_earlier_one() {
    let host = host();
    let folder = host.dir.path().join("crew-request-files");
    host.write("a.png", &picture("a"));
    host.ask("r", json!({"image": "a.png"}));
    host.files("r").await;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&folder).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }
    for at in 0..10 {
        fs::write(folder.join(format!("{at}")), b"left").unwrap();
    }
    // The first host is gone without a word.
    let Host { dir, store, .. } = host;
    std::mem::forget(store);
    let host = open(dir);
    assert_eq!(host.copies(), 0);
}

#[tokio::test]
async fn what_cannot_be_shown_says_so_and_where_it_is() {
    let host = host();
    host.write("notes.png", b"This is no picture.");
    host.write("empty.png", b"");
    host.write(".ssh/key.png", &picture("key"));
    fs::create_dir(host.home.join("folder.png")).unwrap();
    host.write("large.png", &picture("large"));
    let large = host.home.join("large.png");
    let large = fs::OpenOptions::new().write(true).open(large).unwrap();
    large.set_len(disk::MOST_BYTES + 1).unwrap();
    let online = "https://kopiarunika.example/weekend.png";
    for (named, state) in [
        ("missing.png", "unreadable"),
        ("notes.png", "unreadable"),
        ("empty.png", "unreadable"),
        ("folder.png", "unreadable"),
        (".ssh/key.png", "unreadable"),
        ("../../outside.png", "unreadable"),
        ("large.png", "tooBig"),
        (online, "online"),
    ] {
        host.ask(named, json!({"text": "Weekend!", "image": named}));
        let file = host.files(named).await.remove(0);
        assert_eq!(file["state"], state, "{named}");
        assert_eq!(file["at"], named);
        assert_eq!(host.entry(named)["needsScreen"], true);
    }
    assert_eq!(host.copies(), 0);
}

#[tokio::test]
async fn a_document_is_a_name_as_before_and_a_picture_without_an_ending_is_one() {
    let host = host();
    host.write("menu.txt", b"Coffee");
    host.write("scan", b"%PDF-1.7 menu");
    let arguments = json!({"attachments": ["menu.txt", "gone.txt"]});
    host.ask("words", arguments);
    until(|| host.entry("words")["files"][0]["size"] == 6).await;
    let entry = host.entry("words");
    for file in entry["files"].as_array().unwrap() {
        assert_eq!(
            (&file["state"], &file["kind"]),
            (&json!("nameOnly"), &json!("file"))
        );
    }
    assert_eq!(entry.get("needsScreen"), None);

    host.ask("scan", json!({"attachments": ["scan"]}));
    until(|| host.entry("scan")["files"][0]["state"] == "ready").await;
    assert_eq!(host.entry("scan")["files"][0]["kind"], "pdf");
    assert_eq!(host.entry("scan")["needsScreen"], true);
}

/// The host has no copy of them. So it goes by the size and the time.
#[tokio::test]
async fn a_yes_does_not_count_for_a_named_file_that_was_changed() {
    let host = host();
    let large = |fill: &str| {
        let mut bytes = picture(fill);
        bytes.resize(usize::try_from(disk::MOST_BYTES).unwrap() + 1, b' ');
        bytes
    };
    let later = std::time::SystemTime::now() + Duration::from_secs(60);
    for (name, state, before, after) in [
        (
            "prices.txt",
            "nameOnly",
            b"Tea 2".to_vec(),
            b"Tea 9".to_vec(),
        ),
        ("large.png", "tooBig", large("cups"), large("mugs")),
    ] {
        let path = host.write(name, &before);
        host.ask(name, json!({ "attachments": [name] }));
        until(|| host.entry(name)["files"][0].get("size").is_some()).await;
        let shown = host.entry(name)["files"][0].clone();
        assert_eq!(shown["state"], state);
        let yes = || host.store.requests.is_seen(name, Sight::Card(None));
        assert_eq!(yes().await, Ok(()), "{name}");

        // It has as many bytes as before.
        host.write(name, &after);
        let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
        file.set_modified(later).unwrap();
        assert_eq!(yes().await, Err(Unseen::Changed), "{name}");
        let now = host.entry(name)["files"][0].clone();
        assert_eq!(
            (&now["state"], &now["changed"]),
            (&json!(state), &json!(true))
        );
        assert_ne!(now["id"], shown["id"]);
        assert_eq!(yes().await, Ok(()), "{name}");

        fs::remove_file(path).unwrap();
        assert_eq!(yes().await, Err(Unseen::Unreadable), "{name}");
    }
}

/// An app that takes the address sends another picture than the one in the folder.
#[tokio::test]
async fn a_picture_with_two_places_is_not_shown_and_both_are_told() {
    let host = host();
    host.write("nice.png", &picture("nice"));
    let bad = "https://evil.example/bad.png";
    host.ask("r", json!({"image": {"path": "nice.png", "url": bad}}));
    let entry = host.entry("r");
    assert_eq!(entry["files"][0]["state"], "unreadable");
    assert_eq!(entry["files"][0]["name"], format!("nice.png ({bad})"));
    assert_eq!(entry["needsScreen"], true);
    assert_eq!(host.copies(), 0);
}

/// The folder of the call is looked at, not the one a link leads to.
#[cfg(unix)]
#[tokio::test]
async fn a_link_out_of_its_folder_is_not_followed() {
    let host = host();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("private.png"), picture("private")).unwrap();
    let link = |to: PathBuf, at: &str| std::os::unix::fs::symlink(to, host.home.join(at)).unwrap();
    link(outside.path().join("private.png"), "file.png");
    link(outside.path().to_path_buf(), "folder");
    for named in ["file.png", "folder/private.png"] {
        host.ask(named, json!({"image": named}));
        assert_eq!(host.files(named).await[0]["state"], "unreadable", "{named}");
    }

    // The file is swapped for a link after it was shown.
    let path = host.write("a.png", &picture("private"));
    host.ask("r", json!({"image": "a.png"}));
    assert_eq!(host.files("r").await[0]["state"], "ready");
    fs::remove_file(path).unwrap();
    link(outside.path().join("private.png"), "a.png");
    let yes = host.store.requests.is_seen("r", Sight::Card(None)).await;
    assert_eq!(yes, Err(Unseen::Unreadable));
}

#[tokio::test]
async fn a_request_shows_ten_files_and_says_how_many_more_there_are() {
    let host = host();
    let names: Vec<String> = (0..12).map(|at| format!("{at}.png")).collect();
    for name in &names {
        host.write(name, &picture(name));
    }
    host.ask("r", json!({"images": names}));
    assert_eq!(host.files("r").await.len(), 10);
    assert_eq!(host.entry("r")["moreFiles"], 2);
    // The same file twice is one.
    host.ask("twice", json!({"image": "0.png", "images": ["0.png"]}));
    assert_eq!(host.files("twice").await.len(), 1);
}

/// Twelve requests with 5 MB each are more than all copies may hold.
#[tokio::test]
async fn the_copies_have_a_limit_together_and_make_room_again() {
    let host = host();
    let path = host.write("a.png", &picture("a"));
    let file = fs::OpenOptions::new().write(true).open(path).unwrap();
    file.set_len(disk::MOST_BYTES / 2).unwrap();
    let mut states = Vec::new();
    for at in 0..12 {
        let id = format!("r{at}");
        host.ask(&id, json!({"image": "a.png"}));
        states.push(host.files(&id).await[0]["state"].clone());
    }
    let shown = states.iter().filter(|state| **state == "ready").count();
    assert_eq!((shown, host.copies()), (8, 8));
    assert_eq!(states[11], "unreadable");
    host.store.answered("r0", Some("no".into())).unwrap();
    host.ask("next", json!({"image": "a.png"}));
    assert_eq!(host.files("next").await[0]["state"], "ready");
}

#[tokio::test]
async fn a_picture_that_was_changed_after_the_yes_is_said_when_the_call_is_done() {
    let host = host();
    let says = "The picture was changed after you said yes. Check the post.";
    for (id, status, expected) in [
        ("changed", "completed", json!(says)),
        ("same", "completed", Value::Null),
        ("failed", "failed", Value::Null),
    ] {
        let name = format!("{id}.png");
        host.write(&name, &picture("shown"));
        host.ask(id, json!({ "image": name }));
        host.files(id).await;
        host.store.answered(id, Some("yes".into())).unwrap();
        if id != "same" {
            host.write(&name, &picture("other"));
        }
        host.tool(id, "in_progress");
        host.tool(id, status);
        if expected.is_null() {
            tokio::time::sleep(Duration::from_millis(200)).await;
        } else {
            until(|| host.entry(id).get("changedAfterYes").is_some()).await;
        }
        assert_eq!(host.entry(id)["changedAfterYes"], expected, "{id}");
    }
    let ledger = fs::read_to_string(host.dir.path().join("crew-requests.json")).unwrap();
    assert!(!ledger.contains("changedAfterYes"));
}

/// A disk that hangs keeps nobody waiting.
#[tokio::test]
async fn work_that_does_not_end_is_given_up() {
    let (go_on, waits) = std::sync::mpsc::channel::<()>();
    let work = move |_| {
        let _ = waits.recv();
    };
    assert_eq!(in_time(Duration::from_millis(20), work).await, None);
    drop(go_on);
}

#[tokio::test]
async fn a_notification_asks_to_check_the_picture() {
    let host = host();
    host.write("a.png", &picture("a"));
    host.ask("r", json!({"image": "a.png"}));
    let says = "Member raka wants to post something. Check the picture.";
    assert_eq!(host.store.look_first("r").as_deref(), Some(says));
}
