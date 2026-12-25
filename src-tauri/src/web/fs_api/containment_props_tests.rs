//! A client on another computer changes files in the project only (gh-557), whatever links the
//! project holds.

use std::collections::BTreeMap;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::sync::LazyLock;

use proptest::prelude::*;
use proptest::test_runner::TestCaseError;
use serde_json::{json, Value};

use super::tests::{body_as_json, post_json_from, test_state_remote_writes_with_root};
use super::*;
use crate::web::project_registry::ProjectRegistry;

/// Names in the project and in its folder `d`.
const NAMES: [&str; 5] = ["a", "b", "c", "d/a", "d/b"];
/// Where a link can lead, seen from the folder it is in: to each other, out of the project to
/// something or nothing, or to itself.
const TARGETS: [&str; 10] = [
    "a",
    "b",
    "c",
    "d/a",
    "../outside/file",
    "../outside/new",
    "../outside/folder",
    "../outside/folder/new",
    "../../outside/new",
    "../outside/gone/new",
];
/// What a client asks for, next to [`NAMES`]. One that starts with `/` is next to the project.
const PATHS: [&str; 10] = [
    "a/a",
    "b/new",
    "d",
    "d/a/new",
    "new",
    "../outside/new",
    "gone/../../outside/new",
    "/outside/new",
    "/outside/file",
    "/project-2/new",
];

const OUTSIDE: &str = "from outside";

#[derive(Debug, Clone)]
enum Entry {
    File,
    Folder,
    Link(&'static str),
}

#[derive(Debug, Clone)]
enum Request {
    Write(&'static str),
    Mkdir(&'static str),
    Copy(&'static str, &'static str),
    Rename(&'static str, &'static str),
    Delete(&'static str, bool),
}

fn entry() -> impl Strategy<Value = Entry> {
    prop_oneof![
        2 => Just(Entry::File),
        1 => Just(Entry::Folder),
        4 => prop::sample::select(&TARGETS[..]).prop_map(Entry::Link),
    ]
}

fn request() -> impl Strategy<Value = Request> {
    let path = || {
        prop_oneof![
            3 => prop::sample::select(&NAMES[..]),
            1 => prop::sample::select(&PATHS[..]),
        ]
    };
    prop_oneof![
        1 => path().prop_map(Request::Write),
        1 => path().prop_map(Request::Mkdir),
        2 => (path(), path()).prop_map(|(from, to)| Request::Copy(from, to)),
        1 => (path(), path()).prop_map(|(from, to)| Request::Rename(from, to)),
        1 => (path(), any::<bool>()).prop_map(|(path, all)| Request::Delete(path, all)),
    ]
}

/// Every entry under `folder` with its content, or where it leads. Links are not followed.
fn look(folder: &Path) -> BTreeMap<PathBuf, String> {
    let mut found = BTreeMap::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).expect("a folder") {
            let path = entry.expect("an entry").path();
            let kind = fs::symlink_metadata(&path).expect("an entry").file_type();
            let content = if kind.is_symlink() {
                format!("-> {}", fs::read_link(&path).expect("a link").display())
            } else if kind.is_dir() {
                folders.push(path.clone());
                "a folder".to_owned()
            } else {
                fs::read_to_string(&path).expect("a file")
            };
            found.insert(path, content);
        }
    }
    found
}

/// `root/project` with `entries`, next to `root/outside` and `root/project-2`.
fn create(root: &Path, entries: &[Option<Entry>]) -> PathBuf {
    let project = root.join("project");
    for folder in ["project/d", "outside/folder", "project-2"] {
        fs::create_dir_all(root.join(folder)).expect("a folder");
    }
    for file in ["outside/file", "outside/folder/file", "project-2/file"] {
        fs::write(root.join(file), OUTSIDE).expect("a file");
    }
    for (name, entry) in NAMES.iter().zip(entries) {
        let path = project.join(name);
        match entry {
            None => {}
            Some(Entry::File) => fs::write(path, *name).expect("a file"),
            Some(Entry::Folder) => fs::create_dir(path).expect("a folder"),
            Some(Entry::Link(target)) => symlink(target, path).expect("a link"),
        }
    }
    project
}

/// A server with one project that lets other computers write. All tests share the rest of it,
/// because a new one starts more than these routes need.
fn server(project: &Path) -> AppState {
    static SHARED: LazyLock<AppState> =
        LazyLock::new(|| test_state_remote_writes_with_root(&std::env::temp_dir()));
    let mut state = SHARED.clone();
    state.registry = ProjectRegistry::seeded_for_test(project);
    state
}

async fn send(state: &AppState, project: &Path, request: &Request, peer: [u8; 4]) -> IpcBody<()> {
    let at = |path: &str| -> Value {
        let path = match path.strip_prefix('/') {
            Some(path) => project.with_file_name(path),
            None => project.join(path),
        };
        json!(path)
    };
    let (route, body) = match request {
        Request::Write(path) => (
            "/fs/write",
            json!({ "path": at(path), "content": "written" }),
        ),
        Request::Mkdir(path) => ("/fs/mkdir", json!({ "path": at(path) })),
        Request::Copy(from, to) => ("/fs/copy", json!({ "from": at(from), "to": at(to) })),
        Request::Rename(from, to) => ("/fs/rename", json!({ "from": at(from), "to": at(to) })),
        Request::Delete(path, all) => ("/fs/delete", json!({ "path": at(path), "recursive": all })),
    };
    let peer = SocketAddr::from((peer, 50000));
    let response = post_json_from(state.clone(), route, &body, peer).await;
    body_as_json(response.into_body()).await
}

async fn check(entries: Vec<Option<Entry>>, requests: Vec<Request>) -> Result<(), TestCaseError> {
    let root = tempfile::tempdir().expect("a folder");
    let root = root.path().canonicalize().expect("a folder");
    let project = create(&root, &entries);
    let others = |root: &Path| [look(&root.join("outside")), look(&root.join("project-2"))];
    let before = others(&root);
    let state = server(&project);
    for request in &requests {
        let reply = send(&state, &project, request, [10, 0, 0, 5]).await;
        prop_assert_eq!(
            &others(&root),
            &before,
            "{:?} left the project: {:?}",
            request,
            reply
        );
        let inside = look(&project);
        let leaked = inside.iter().find(|(_, content)| *content == OUTSIDE);
        prop_assert!(leaked.is_none(), "{request:?} brought {leaked:?} in");
    }
    // It isn't safe by refusing everything.
    let plain = Request::Write("plain");
    let reply = send(&state, &project, &plain, [10, 0, 0, 5]).await;
    prop_assert!(reply.success, "{reply:?}");
    let written = fs::read_to_string(project.join("plain")).expect("a file");
    prop_assert_eq!(written, "written");
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    /// Whatever a client on another computer asks for, nothing outside the project changes, and
    /// nothing from there gets in.
    #[test]
    fn a_remote_client_stays_in_the_project(
        entries in prop::collection::vec(prop::option::weighted(0.8, entry()), NAMES.len()),
        requests in prop::collection::vec(request(), 1..8),
    ) {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
        runtime.expect("a runtime").block_on(check(entries, requests))?;
    }
}

/// The reply to `request` for a project with a file `a` and `links`.
async fn send_to_link(
    root: &Path,
    links: &[(String, String)],
    request: &Request,
    peer: [u8; 4],
) -> IpcBody<()> {
    let root = root.canonicalize().expect("a folder");
    let project = create(&root, &[Some(Entry::File)]);
    for (link, target) in links {
        symlink(target, project.join(link)).expect("a link");
    }
    send(&server(&project), &project, request, peer).await
}

/// `links` links, one to the next, and the last one out of the project.
fn chain(links: usize) -> Vec<(String, String)> {
    let mut chain = vec![("link".to_owned(), "../outside/new".to_owned())];
    for at in 1..links {
        chain[at - 1].1 = format!("next-{at}");
        chain.push((format!("next-{at}"), "../outside/new".to_owned()));
    }
    chain
}

#[tokio::test]
async fn a_remote_change_does_not_follow_a_link_out_of_the_project() {
    for (links, request) in [
        (1, Request::Copy("a", "link")),
        (2, Request::Copy("a", "link")),
        (40, Request::Copy("a", "link")),
        (2, Request::Write("link")),
    ] {
        let root = tempfile::tempdir().expect("a folder");
        let reply = send_to_link(root.path(), &chain(links), &request, [10, 0, 0, 5]).await;
        assert_eq!(
            reply.code.as_deref(),
            Some("OUTSIDE_PROJECT_ROOT"),
            "{links} {request:?}"
        );
        assert!(
            !root.path().join("outside/new").exists(),
            "{links} {request:?}"
        );
    }
}

/// A client on the host itself may change anything, but not a host credential.
#[tokio::test]
async fn a_local_change_follows_links_but_not_to_a_host_credential() {
    for (links, request, content) in [
        (1, Request::Copy("a", "link"), "a"),
        (2, Request::Copy("a", "link"), "a"),
        (40, Request::Copy("a", "link"), "a"),
        (2, Request::Write("link"), "written"),
    ] {
        let root = tempfile::tempdir().expect("a folder");
        let target = root.path().join("outside/new");
        let reply = send_to_link(root.path(), &chain(links), &request, [127, 0, 0, 1]).await;
        assert!(reply.success, "{links} {request:?}: {reply:?}");
        assert_eq!(fs::read_to_string(target).expect("the file"), content);

        let root = tempfile::tempdir().expect("a folder");
        let secret = root.path().join("outside/new");
        crate::web::host_secrets::protect(&secret);
        let reply = send_to_link(root.path(), &chain(links), &request, [127, 0, 0, 1]).await;
        assert_eq!(
            reply.code.as_deref(),
            Some("FORBIDDEN"),
            "{links} {request:?}"
        );
        assert!(!secret.exists(), "{links} {request:?}");
    }
}

/// More links than are followed, or links in a circle: nothing is replaced.
#[tokio::test]
async fn links_without_an_end_are_refused() {
    let circle = [("link", "next"), ("next", "link")];
    let circle = circle.map(|(link, target)| (link.to_owned(), target.to_owned()));
    for links in [chain(41), circle.to_vec()] {
        for request in [Request::Copy("a", "link"), Request::Write("link")] {
            let root = tempfile::tempdir().expect("a folder");
            let reply = send_to_link(root.path(), &links, &request, [127, 0, 0, 1]).await;
            assert_eq!(reply.code.as_deref(), Some("READ_ERROR"), "{request:?}");
            assert!(root.path().join("project/link").is_symlink(), "{request:?}");
        }
    }
}

/// A named pipe never ends, and opening one waits for its other end.
#[test]
fn a_named_pipe_is_refused_at_once() {
    let dir = tempfile::tempdir().expect("a folder");
    let pipe = dir.path().join("pipe");
    let made = std::process::Command::new("mkfifo").arg(&pipe).status();
    assert!(made.expect("mkfifo").success());
    let to = dir.path().join("copy");
    let (done, wait) = std::sync::mpsc::channel();
    let copied = done.clone();
    let source = pipe.clone();
    std::thread::spawn(move || copied.send(precondition::copy_replacing(&source, &to).is_err()));
    let expected = Expected::Sha256(sha256_hex(b""));
    std::thread::spawn(move || done.send(write_checked(&pipe, b"a", &expected, false).is_err()));
    for _ in 0..2 {
        let refused = wait.recv_timeout(std::time::Duration::from_secs(10));
        assert!(refused.expect("an answer in time"));
    }
}

/// Directly or through a link.
#[tokio::test]
async fn a_file_copied_onto_itself_keeps_its_content() {
    let links = [("link".to_owned(), "a".to_owned())];
    for request in [
        Request::Copy("a", "a"),
        Request::Copy("a", "link"),
        Request::Copy("link", "a"),
    ] {
        let root = tempfile::tempdir().expect("a folder");
        let reply = send_to_link(root.path(), &links, &request, [127, 0, 0, 1]).await;
        assert!(reply.success, "{request:?}: {reply:?}");
        let kept = fs::read_to_string(root.path().join("project/a"));
        assert_eq!(kept.expect("the file"), "a", "{request:?}");
    }
}

/// A file name can be 255 bytes long, and the temporary file next to it must fit too.
#[test]
fn a_long_file_name_can_be_copied_and_written() {
    let dir = tempfile::tempdir().expect("a folder");
    let [from, to] = ["a", "b"].map(|letter| dir.path().join(letter.repeat(255)));
    write_unchecked(&from, b"text").expect("written");
    precondition::copy_replacing(&from, &to).expect("copied");
    assert_eq!(fs::read_to_string(to).expect("the copy"), "text");
}

/// The same for a write, with and without a condition.
#[tokio::test]
async fn a_write_does_not_follow_a_link_that_appears_after_its_checks() {
    for expected in [None, Some(Expected::Sha256(sha256_hex(b"kept")))] {
        let dir = tempfile::tempdir().expect("a folder");
        let at = |name: &str| dir.path().join(name);
        fs::write(at("elsewhere"), "kept").expect("a file");
        symlink("elsewhere", at("link")).expect("a link");
        let text = "written".to_owned();
        let reply = precondition::write_effect(at("link"), text, expected, false).await;
        assert!(reply.success, "{reply:?}");
        assert_eq!(fs::read_to_string(at("link")).expect("the file"), "written");
        assert_eq!(
            fs::read_to_string(at("elsewhere")).expect("the target"),
            "kept"
        );
    }
}

/// A link that another request puts at the destination after the checks is replaced, not
/// followed.
#[test]
fn a_copy_never_opens_its_destination() {
    let dir = tempfile::tempdir().expect("a folder");
    let at = |name: &str| dir.path().join(name);
    fs::write(at("a"), "a").expect("a file");
    fs::set_permissions(at("a"), fs::Permissions::from_mode(0o750)).expect("a mode");
    fs::write(at("elsewhere"), "kept").expect("a file");
    symlink("elsewhere", at("link")).expect("a link");
    precondition::copy_replacing(&at("a"), &at("link")).expect("copied");
    assert!(!at("link").is_symlink());
    assert_eq!(fs::read_to_string(at("link")).expect("the copy"), "a");
    let mode = fs::metadata(at("link"))
        .expect("the copy")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o750);
    assert_eq!(
        fs::read_to_string(at("elsewhere")).expect("the target"),
        "kept"
    );

    precondition::copy_replacing(&at("a"), &at("a")).expect("copied");
    assert_eq!(
        fs::read_to_string(at("a")).expect("the file"),
        "a",
        "emptied by its own copy"
    );
    assert!(precondition::copy_replacing(dir.path(), &at("new")).is_err());
    assert_eq!(
        fs::read_dir(dir.path()).expect("the folder").count(),
        3,
        "a file left behind"
    );
}
