//! Property for the stored MCP sign-in token when a refresh meets other calls and the user
//! (#3489), from 784a94e11 (#1821) and e1d331785 (#1355): an expired token was deleted instead of
//! refreshed, any failed refresh deleted it, and two refreshes at once lost it.
//!
//! Each round starts from a random token, with one to three calls that want a usable one. The
//! first refresh is held at a real token endpoint while the user signs in or out, and then
//! refreshes succeed, are rejected or fail. What should be stored is worked out call by call:
//! - whatever the user did last stands, and the answer to the older token is dropped;
//! - without that, a success replaces the token, a rejection removes it, a failure keeps it;
//! - calls take turns, so each refresh token is sent at most once, unless the request failed.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use axum::http::StatusCode;
use proptest::prelude::*;
use tokio::sync::Notify;

use super::tests::TokenDirGuard;
use super::*;

/// A token the user has after signing in: whether it is expired, and can be refreshed.
type Signed = (bool, bool);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Reply {
    Renewed,
    Rejected,
    Failed,
}

#[derive(Clone, Debug)]
struct Round {
    /// What the user does first; `None` signs out.
    before: Option<Signed>,
    calls: usize,
    /// What the user does while the first refresh is on its way.
    during: Vec<Option<Signed>>,
    reply: Reply,
}

fn round() -> impl Strategy<Value = Round> {
    let user = || prop::option::weighted(0.7, any::<Signed>());
    // Mostly a token that has to be refreshed.
    let before = prop_oneof![4 => Just(Some((true, true))), 1 => user()];
    let reply = prop_oneof![
        2 => Just(Reply::Renewed),
        2 => Just(Reply::Rejected),
        1 => Just(Reply::Failed),
    ];
    let during = prop_oneof![
        1 => Just(Vec::new()),
        2 => proptest::collection::vec(user(), 1..3),
    ];
    (before, 1usize..4, during, reply).prop_map(|(before, calls, during, reply)| Round {
        before,
        calls,
        during,
        reply,
    })
}

/// The token endpoint: it holds one request back when told to, then answers all alike.
struct Endpoint {
    hold: AtomicBool,
    asked: Notify,
    go: Notify,
    reply: Mutex<Reply>,
    renewed: AtomicUsize,
    /// The refresh tokens it was sent.
    sent: Mutex<Vec<String>>,
}

async fn serve() -> (String, Arc<Endpoint>) {
    let endpoint = Arc::new(Endpoint {
        hold: AtomicBool::new(false),
        asked: Notify::new(),
        go: Notify::new(),
        reply: Mutex::new(Reply::Failed),
        renewed: AtomicUsize::new(0),
        sent: Mutex::new(Vec::new()),
    });
    let shared = Arc::clone(&endpoint);
    let token = move |form: String| {
        let endpoint = Arc::clone(&shared);
        async move {
            let mut fields = form.split('&');
            let refresh = fields.find_map(|field| field.strip_prefix("refresh_token="));
            endpoint
                .sent
                .lock()
                .push(refresh.unwrap_or("none").to_owned());
            if endpoint.hold.swap(false, Ordering::SeqCst) {
                endpoint.asked.notify_one();
                endpoint.go.notified().await;
            }
            let reply = *endpoint.reply.lock();
            let (status, body) = match reply {
                Reply::Renewed => {
                    let n = endpoint.renewed.fetch_add(1, Ordering::SeqCst);
                    let body = serde_json::json!({
                        "access_token": format!("renewed-{n}"),
                        "refresh_token": format!("refresh-renewed-{n}"),
                        "token_type": "Bearer",
                        "expires_in": 3600,
                    });
                    (StatusCode::OK, body)
                }
                Reply::Rejected => {
                    let body = serde_json::json!({ "error": "invalid_grant" });
                    (StatusCode::BAD_REQUEST, body)
                }
                Reply::Failed => (StatusCode::INTERNAL_SERVER_ERROR, serde_json::json!({})),
            };
            (status, axum::Json(body))
        }
    };
    let app = axum::Router::new().route("/token", axum::routing::post(token));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a port");
    let url = format!("http://{}/mcp", listener.local_addr().expect("an address"));
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (url, endpoint)
}

/// What the test expects to be stored: the access token's name, and how it was signed.
type Stored = Option<(String, Signed)>;

fn act(url: &str, name: String, action: Option<Signed>) -> Stored {
    let Some((expired, refreshable)) = action else {
        delete_stored_token(url).expect("signed out");
        return None;
    };
    let token = StoredToken {
        access_token: name.clone(),
        refresh_token: refreshable.then(|| format!("refresh-{name}")),
        expires_at: expired.then_some(1),
        client_id: "client".to_owned(),
        issuer: url.to_owned(),
        server_url: url.to_owned(),
    };
    store_token(url, &token).expect("signed in");
    Some((name, (expired, refreshable)))
}

fn usable(stored: &Stored) -> Option<String> {
    let token = stored.as_ref().filter(|(_, (expired, _))| !expired);
    token.map(|(name, _)| name.clone())
}

async fn play(rounds: Vec<Round>) -> Result<(), TestCaseError> {
    let _tokens = TokenDirGuard::new("refresh-props");
    let (url, endpoint) = serve().await;
    let mut signed = 0;
    let mut name = || {
        signed += 1;
        format!("signed-{signed}")
    };
    for round in &rounds {
        let mut stored = act(&url, name(), round.before);
        *endpoint.reply.lock() = round.reply;
        endpoint.sent.lock().clear();
        let mut renewed = endpoint.renewed.load(Ordering::SeqCst);
        let refreshes = |stored: &Stored| matches!(stored, Some((_, (true, true))));

        // The calls start together, so all of them saw the first token.
        let held = refreshes(&stored);
        endpoint.hold.store(held, Ordering::SeqCst);
        let calls = async {
            match round.calls {
                1 => vec![get_valid_token(&url).await],
                2 => {
                    let (a, b) = tokio::join!(get_valid_token(&url), get_valid_token(&url));
                    vec![a, b]
                }
                _ => {
                    let (a, b, c) = tokio::join!(
                        get_valid_token(&url),
                        get_valid_token(&url),
                        get_valid_token(&url)
                    );
                    vec![a, b, c]
                }
            }
        };
        let mut sent = Vec::new();
        let first = stored.clone();
        let mut newest = stored.clone();
        let user = async {
            if held {
                endpoint.asked.notified().await;
                for action in &round.during {
                    newest = act(&url, name(), *action);
                }
                endpoint.go.notify_one();
            }
        };
        let (answers, ()) = tokio::join!(calls, user);

        let mut expected = Vec::new();
        if held {
            stored = newest;
            for call in 0..round.calls {
                let overtaken = call == 0 && !round.during.is_empty();
                let asks = if call == 0 { &first } else { &stored };
                let asks_for = asks.as_ref().filter(|_| refreshes(asks));
                if let Some((asked, _)) = asks_for {
                    sent.push(format!("refresh-{asked}"));
                    let new = format!("renewed-{renewed}");
                    renewed += usize::from(round.reply == Reply::Renewed);
                    match round.reply {
                        _ if overtaken => {}
                        Reply::Renewed => stored = Some((new, (false, true))),
                        Reply::Rejected => stored = None,
                        Reply::Failed => {}
                    }
                }
                expected.push(usable(&stored));
            }
        } else {
            expected = vec![usable(&stored); round.calls];
            // Expired for good.
            stored = stored.filter(|(_, (expired, _))| !expired);
        }
        let mut answers: Vec<Option<String>> = answers
            .into_iter()
            .map(|answer| answer.expect("a readable token"))
            .collect();
        // Which call goes first doesn't matter.
        answers.sort();
        expected.sort();
        prop_assert_eq!(answers, expected, "answers in {:?}", round);
        prop_assert_eq!(&*endpoint.sent.lock(), &sent, "requests in {:?}", round);
        let now = load_stored_token(&url).expect("a readable token");
        let now = now.map(|token| (token.access_token, token.refresh_token));
        let refresh =
            |name: &str, refreshable: bool| refreshable.then(|| format!("refresh-{name}"));
        let stored = stored.map(|(name, (_, again))| (name.clone(), refresh(&name, again)));
        prop_assert_eq!(now, stored, "stored after {:?}", round);
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn a_refresh_never_undoes_what_the_user_did(
        rounds in proptest::collection::vec(round(), 1..5),
    ) {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime")
            .block_on(async {
                // A call that never reaches the endpoint would leave the user's part waiting.
                let limit = std::time::Duration::from_secs(60);
                let played = tokio::time::timeout(limit, play(rounds)).await;
                played.unwrap_or_else(|_| Err(TestCaseError::fail("the rounds never ended")))
            })?;
    }
}

/// A probe that started before the token changed must see that it did, whoever changed it.
#[tokio::test]
async fn every_change_of_the_token_is_counted() {
    let _tokens = TokenDirGuard::new("refresh-count");
    let (url, endpoint) = serve().await;
    let expired = Some((true, true));
    for (reply, changes) in [
        (Reply::Renewed, 1),
        (Reply::Rejected, 1),
        (Reply::Failed, 0),
    ] {
        *endpoint.reply.lock() = reply;
        act(&url, "signed".to_owned(), expired);
        let before = token_generation(&url);
        let _ = get_valid_token(&url).await;
        assert_eq!(token_generation(&url), before + changes, "{reply:?}");
    }
}

/// Read apart, a token could come with the generation before it, and the answer to its refresh
/// would be dropped although nobody changed it since.
#[test]
fn a_token_is_read_with_its_own_generation() {
    let _tokens = TokenDirGuard::new("refresh-snapshot");
    // Once for a server nobody signed in to before, once for one with a token.
    let url = "http://127.0.0.1:9/snapshot";
    for name in ["first", "second"] {
        let mut reads = 0;
        let (token, generation) = with_generation(url, || {
            reads += 1;
            if reads == 1 {
                act(url, name.to_owned(), Some((true, true)));
            }
            load_stored_token(url).expect("a whole file")
        });
        assert_eq!(token.expect("a token").access_token, name);
        assert_eq!(generation, token_generation(url), "{name}");
        assert_eq!(reads, 2);
    }
}

/// A new token takes the place of the whole file, so a reader that has the old one open still
/// gets all of it.
#[cfg(unix)]
#[test]
fn a_token_file_is_replaced_whole() {
    use std::io::Read;
    use std::os::unix::fs::PermissionsExt;

    let _tokens = TokenDirGuard::new("refresh-whole");
    let url = "http://127.0.0.1:9/whole";
    let path = token_file_path(url).expect("a path");
    act(url, "old".to_owned(), Some((false, true)));
    let mut open = std::fs::File::open(&path).expect("the file");
    act(url, "new".to_owned(), Some((false, true)));

    let mut text = String::new();
    open.read_to_string(&mut text).expect("the old file");
    let read: StoredToken = serde_json::from_str(&text).expect("a whole token");
    assert_eq!(read.access_token, "old");
    let stored = load_stored_token(url).expect("a whole file");
    assert_eq!(stored.expect("a token").access_token, "new");
    let mode = std::fs::metadata(&path).expect("the file").permissions();
    assert_eq!(mode.mode() & 0o777, 0o600, "only its owner may read it");
}

/// A new token that is in place counts, though the folder could not be synced: the sign-in worked,
/// and an older refresh must not touch it.
#[cfg(unix)]
#[test]
fn a_token_in_place_counts_even_if_it_is_not_synced() {
    let _tokens = TokenDirGuard::new("refresh-landed");
    let url = "http://127.0.0.1:9/landed";
    act(url, "old".to_owned(), Some((true, true)));
    let before = token_generation(url);
    let path = token_file_path(url).expect("a path");
    let folder = path.parent().expect("a folder");
    crate::acp::atomic_file::sync_fault::during(folder, || {
        act(url, "new".to_owned(), Some((false, true)))
    });
    assert_eq!(token_generation(url), before + 1);
    let late = change_token(url, Some(before), || panic!("an older answer is dropped"));
    assert!(matches!(late, Ok(false)));
    let stored = load_stored_token(url).expect("a whole file");
    assert_eq!(stored.expect("a token").access_token, "new");
}

/// A write that changed nothing doesn't count. The clients take a new generation for a finished
/// sign-in, and a refresh would throw its answer away.
#[test]
fn a_write_that_fails_does_not_count() {
    let tokens = TokenDirGuard::new("refresh-failed");
    let url = "http://127.0.0.1:9/failed";
    let before = token_generation(url);
    // A file where the token folder should be.
    let folder = token_file_path(url).expect("a path");
    let folder = folder.parent().expect("a folder");
    std::fs::write(folder, "in the way").expect("a file");
    let token = StoredToken {
        access_token: "new".to_owned(),
        refresh_token: None,
        expires_at: None,
        client_id: "client".to_owned(),
        issuer: url.to_owned(),
        server_url: url.to_owned(),
    };
    assert!(store_token(url, &token).is_err());
    assert_eq!(token_generation(url), before);
    std::fs::remove_file(folder).expect("the file");
    drop(tokens);
}

/// Slow file access for one server holds up only that server.
#[test]
fn servers_do_not_wait_for_each_other() {
    let _tokens = TokenDirGuard::new("refresh-apart");
    let slow = generation_lock("http://127.0.0.1:9/slow");
    let _held = slow.lock();
    let other = "http://127.0.0.1:9/other";
    let lock = generation_lock(other);
    assert!(lock.try_lock().is_some(), "the other server's lock is free");
    act(other, "signed".to_owned(), Some((false, true)));
    assert_eq!(token_generation(other), 1);
}

/// A client can ask about any URL, so only a stored token may leave something behind.
#[tokio::test]
async fn a_lookup_leaves_nothing_behind() {
    let _tokens = TokenDirGuard::new("refresh-lookup");
    let url = "http://127.0.0.1:9/never-signed-in";
    assert_eq!(token_generation(url), 0);
    assert_eq!(get_valid_token(url).await.expect("no token"), None);
    assert!(!TOKEN_GENERATIONS.lock().contains_key(url));
}

/// The refresh never ends, but the user signs in while it is waiting.
#[tokio::test(start_paused = true)]
async fn a_sign_in_during_a_refresh_that_times_out_is_used() {
    let _tokens = TokenDirGuard::new("refresh-timeout");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a port");
    let url = format!("http://{}/mcp", listener.local_addr().expect("an address"));
    act(&url, "old".to_owned(), Some((true, true)));
    let user = async {
        tokio::time::sleep(REFRESH_TIMEOUT / 2).await;
        act(&url, "new".to_owned(), Some((false, true)));
    };
    let (token, ()) = tokio::join!(get_valid_token(&url), user);
    assert_eq!(token.expect("a readable token").as_deref(), Some("new"));
}
