//! A server that others can reach has a token or doesn't start (gh-696).

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};

use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

use super::*;

#[derive(Debug, Clone)]
enum Step {
    /// The server starts, on loopback or not, with the token it was given, if any.
    Start { public: bool, given: Option<String> },
    /// The desktop app shares its host, beyond this computer or not.
    Share { public: bool },
    /// Someone puts something where the token file belongs.
    Put(Thing),
    /// The state folder is gone, or a file has its place.
    Folder { file: bool },
}

#[derive(Debug, Clone)]
enum Thing {
    Nothing,
    File {
        contents: Vec<u8>,
        mode: u32,
    },
    /// A link to a file that would be fine by itself.
    Link,
    Folder,
}

fn text() -> impl Strategy<Value = String> {
    prop_oneof![
        4 => "[ \t\n]{0,2}[a-zA-Z0-9é%#]{1,12}( [a-z]{1,3})?[ \r\n]{0,2}",
        1 => "[ \t\r\n]{0,3}",
    ]
}

fn step() -> impl Strategy<Value = Step> {
    let mode = prop_oneof![
        4 => Just(0o600u32),
        1 => Just(0o400),
        2 => (0..0o100u32).prop_map(|others| 0o600 | others),
    ];
    let contents = prop_oneof![
        8 => text().prop_map(String::into_bytes),
        1 => Just(vec![b'a', 0xff, b'b']),
    ];
    let thing = prop_oneof![
        1 => Just(Thing::Nothing),
        5 => (contents, mode).prop_map(|(contents, mode)| Thing::File { contents, mode }),
        1 => Just(Thing::Link),
        1 => Just(Thing::Folder),
    ];
    prop_oneof![
        5 => (any::<bool>(), prop::option::weighted(0.3, text()))
            .prop_map(|(public, given)| Step::Start { public, given }),
        2 => any::<bool>().prop_map(|public| Step::Share { public }),
        3 => thing.prop_map(Step::Put),
        1 => any::<bool>().prop_map(|file| Step::Folder { file }),
    ]
}

/// What is at the token file's path, without following a link.
#[derive(Debug, Clone, PartialEq)]
enum Found {
    Nothing,
    /// The state folder's own path is a file.
    NoFolder,
    File {
        contents: Vec<u8>,
        mode: u32,
    },
    Link,
    Folder,
}

fn look(state_dir: &Path) -> Found {
    if state_dir.is_file() {
        return Found::NoFolder;
    }
    let path = state_dir.join(WEB_AUTH_TOKEN_FILE);
    let Ok(metadata) = fs::symlink_metadata(&path) else {
        return Found::Nothing;
    };
    if metadata.is_symlink() {
        Found::Link
    } else if metadata.is_dir() {
        Found::Folder
    } else {
        Found::File {
            contents: fs::read(&path).expect("the token file"),
            mode: metadata.permissions().mode() & 0o777,
        }
    }
}

fn clear(path: &Path) {
    if path.is_dir() && !path.is_symlink() {
        fs::remove_dir_all(path).expect("removed");
    } else {
        let _ = fs::remove_file(path);
    }
}

fn put(root: &Path, state_dir: &Path, thing: Thing) {
    if state_dir.is_file() {
        clear(state_dir);
    }
    fs::create_dir_all(state_dir).expect("a state folder");
    let path = state_dir.join(WEB_AUTH_TOKEN_FILE);
    clear(&path);
    let write = |path: &Path, contents: &[u8], mode| {
        clear(path);
        fs::write(path, contents).expect("a file");
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("a mode");
    };
    match thing {
        Thing::Nothing => {}
        Thing::File { contents, mode } => write(&path, &contents, mode),
        Thing::Link => {
            let elsewhere = root.join("elsewhere");
            write(&elsewhere, b"planted", 0o600);
            symlink(elsewhere, path).expect("a link");
        }
        Thing::Folder => fs::create_dir(path).expect("a folder"),
    }
}

/// The token in a file only its owner can use, if there is one.
fn usable(found: &Found) -> Option<String> {
    let Found::File { contents, mode } = found else {
        return None;
    };
    let token = std::str::from_utf8(contents).ok()?.trim();
    (mode & 0o077 == 0 && !token.is_empty()).then(|| token.to_owned())
}

fn check_accepts(auth: &WebAuth, token: &str) -> Result<(), TestCaseError> {
    prop_assert!(!token.is_empty());
    prop_assert!(auth.accepts(token), "its own token is refused");
    let shorter: String = token.chars().skip(1).collect();
    for wrong in [
        "",
        &shorter,
        &format!("{token}x"),
        &format!(" {token}"),
        "planted",
    ] {
        prop_assert!(
            wrong == token || !auth.accepts(wrong),
            "{wrong:?} is accepted"
        );
    }
    Ok(())
}

fn check_start(
    state_dir: &Path,
    public: bool,
    given: Option<&str>,
    result: Result<WebAuthResolution, String>,
    before: &Found,
) -> Result<(), TestCaseError> {
    let after = look(state_dir);
    let given = given.map(str::trim).filter(|token| !token.is_empty());
    let expected = match given {
        Some(token) => Some(token.to_owned()),
        None if !public => {
            prop_assert!(
                matches!(result, Ok(WebAuthResolution::Ungated)),
                "{result:?}"
            );
            prop_assert_eq!(&after, before);
            return Ok(());
        }
        None => usable(before),
    };
    if expected.is_none() && *before == Found::Nothing {
        // The first start makes the token, for its owner only, and the next one finds it.
        let Ok(WebAuthResolution::Gated { auth, origin }) = result else {
            return Err(TestCaseError::fail(format!("{result:?}")));
        };
        prop_assert!(matches!(origin, WebAuthOrigin::Generated(_)), "{origin:?}");
        let token = usable(&after);
        let token = token.ok_or_else(|| TestCaseError::fail(format!("{after:?}")))?;
        prop_assert!(token.len() >= 64, "a short token");
        return check_accepts(&auth, &token);
    }
    // Whatever else is there stays as it is.
    prop_assert_eq!(&after, before);
    let Some(token) = expected else {
        prop_assert!(result.is_err(), "started without a safe token: {result:?}");
        return Ok(());
    };
    let Ok(WebAuthResolution::Gated { auth, origin }) = result else {
        return Err(TestCaseError::fail(format!("{result:?}")));
    };
    let from_file = matches!(origin, WebAuthOrigin::Loaded(_));
    prop_assert_eq!(from_file, given.is_none(), "{:?}", origin);
    check_accepts(&auth, &token)
}

fn check(steps: Vec<Step>) -> Result<(), TestCaseError> {
    let root = tempfile::tempdir().expect("a folder");
    let root = root.path();
    let state_dir = root.join("state");
    for step in steps {
        let before = look(&state_dir);
        match step {
            Step::Start { public, given } => {
                let bind = if public {
                    BindMode::All
                } else {
                    BindMode::Localhost
                };
                let token = given.as_deref().and_then(WebAuthToken::new);
                let result = resolve(Some(bind), token, &state_dir);
                check_start(&state_dir, public, given.as_deref(), result, &before)?;
            }
            Step::Share { public } => {
                let result = resolve_shared_live(public, &state_dir);
                check_start(&state_dir, public, None, result, &before)?;
            }
            Step::Put(thing) => put(root, &state_dir, thing),
            Step::Folder { file } => {
                clear(&state_dir);
                if file {
                    fs::write(&state_dir, "").expect("a file");
                }
            }
        }
        // Reading the token without a start gives the same one. Only a file that isn't there is
        // no token: one that can't be used is an error.
        let found = look(&state_dir);
        let read = load_persisted_token(&state_dir);
        match (usable(&found), read) {
            (Some(token), Ok(Some(read))) => prop_assert_eq!(read.as_str(), token),
            (None, Ok(None)) => prop_assert_eq!(found, Found::Nothing),
            (None, Err(_)) => prop_assert_ne!(found, Found::Nothing),
            (_, read) => prop_assert!(false, "{found:?} read as {read:?}"),
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    /// A server that others can reach takes the token it was given, or the one in a file that
    /// only its owner can use, or makes one. If it can't, it doesn't start. It never replaces
    /// what it finds, and a server on loopback without a token touches nothing.
    #[test]
    fn a_reachable_server_has_a_token_or_does_not_start(
        steps in prop::collection::vec(step(), 1..12),
    ) {
        check(steps)?;
    }
}

/// The second of two servers to write its token must learn that it lost, or the two would accept
/// different ones.
#[test]
fn a_new_token_never_replaces_another_servers() {
    let dir = tempfile::tempdir().expect("a folder");
    let path = dir.path().join(WEB_AUTH_TOKEN_FILE);
    let [first, second] = ["first", "second"].map(|raw| WebAuthToken::new(raw).expect("a token"));
    persist_token(&path, &first).expect("stored");
    let lost = persist_token(&path, &second).expect_err("the file is taken");
    assert_eq!(lost.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(load_persisted_token(dir.path()), Ok(Some(first)));
}

/// Servers that start at the same moment on an empty state folder: at least one starts, and all
/// that do accept the one token in the file. Another may refuse, if it looks before it is written.
#[test]
fn servers_that_start_at_once_share_one_token() {
    for _ in 0..200 {
        let dir = tempfile::tempdir().expect("a folder");
        let start = std::sync::Barrier::new(4);
        let started: Vec<_> = std::thread::scope(|scope| {
            let server = || {
                start.wait();
                resolve(Some(BindMode::All), None, dir.path())
            };
            let servers: Vec<_> = (0..4).map(|_| scope.spawn(server)).collect();
            let results = servers.into_iter().map(|one| one.join().expect("no panic"));
            results.filter_map(Result::ok).collect()
        });
        assert!(!started.is_empty(), "no server started");
        let stored = load_persisted_token(dir.path()).expect("a safe file");
        let stored = stored.expect("a token");
        for server in started {
            let WebAuthResolution::Gated { auth, .. } = server else {
                panic!("a reachable server without a gate");
            };
            assert!(auth.accepts(stored.as_str()), "two servers, two tokens");
        }
    }
}
