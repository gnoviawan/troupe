//! A stand-in for Telegram on 127.0.0.1, for the tests of the messenger. It
//! speaks the methods the client uses, keeps what comes in until it is
//! confirmed, and fails in every way when it is told to ([`Fault`]).
//!
//! ```ignore
//! let telegram = StandIn::start().await;
//! let courier = telegram.courier();
//! telegram.writes("Mia, did the roaster answer?");
//! let news = courier.receive(None, Duration::ZERO).await.unwrap();
//! telegram.fail_next("sendMessage", Fault::LineBreaksAfter);
//! ```
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{HashMap, VecDeque};
use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::header::CONNECTION;
use axum::http::{HeaderValue, StatusCode};
use axum::middleware::map_response;
use axum::response::Response;
use axum::routing::{get, post};
use axum::Router;
use parking_lot::Mutex;
use serde_json::{json, Value};
use tokio::task::JoinHandle;

use super::link::CourierMaker;
use super::telegram::Telegram;
use super::{Address, Courier, Key, Kind, PersonId};

/// Made up, and looks like it.
pub(crate) const KEY: &str = "123456789:not-a-real-key-not-a-real-key-xxx";
/// The number of the person who writes, which is that of their talk too.
pub(crate) const DINA: i64 = 4001;
/// Somebody who found the contact.
pub(crate) const STRANGER: i64 = 666;

/// What the next call of a method does instead.
#[derive(Debug, Clone)]
pub(crate) enum Fault {
    /// Refuses with this status and text.
    Refuse(u16, &'static str),
    /// 429 with `retry_after`.
    TooMany(u64),
    /// The line breaks, and nothing was done.
    LineBreaksBefore,
    /// The line breaks after it was done.
    LineBreaksAfter,
    /// What came in is given a second time, although it was confirmed.
    Twice,
    /// Something else answers, that is not Telegram.
    NoTelegram(u16),
    /// Sends the caller to another address.
    Redirect,
}

/// One call that arrived and was done.
#[derive(Debug, Clone)]
pub(crate) struct Call {
    pub method: String,
    /// The fields. Of a form with a file in it the whole body, as text.
    pub fields: Value,
    /// The number of the message that came of it.
    pub message: Option<i64>,
}

struct StoredFile {
    bytes: Vec<u8>,
    claims: Option<u64>,
}

#[derive(Default)]
struct Inner {
    key: String,
    updates: VecDeque<Value>,
    confirmed: Vec<Value>,
    next_update: i64,
    next_message: i64,
    faults: HashMap<String, VecDeque<Fault>>,
    calls: Vec<Call>,
    files: HashMap<String, StoredFile>,
    webhook: String,
    /// Counts who asks for what came in. The newest one is the only one.
    asked: u64,
    /// See [`StandIn::goes_by_the_numbers`].
    goes_by_the_numbers: bool,
}

type Shared = Arc<Mutex<Inner>>;

pub(crate) struct StandIn {
    inner: Shared,
    base: String,
    task: JoinHandle<()>,
}

impl Drop for StandIn {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl StandIn {
    pub(crate) async fn start() -> Self {
        let inner = Shared::default();
        {
            let mut inner = inner.lock();
            inner.key = KEY.to_string();
            inner.next_update = 100;
            inner.next_message = 1;
        }
        let app = Router::new()
            .route("/{bot}/{method}", post(method))
            .route("/file/{bot}/{*path}", get(file))
            .layer(DefaultBodyLimit::disable())
            // One connection for each call, so that `stop` ends them all.
            .layer(map_response(|mut response: Response| async move {
                let close = HeaderValue::from_static("close");
                response.headers_mut().insert(CONNECTION, close);
                response
            }))
            .with_state(inner.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { inner, base, task }
    }

    /// The real client, with [`KEY`].
    pub(crate) fn courier(&self) -> Arc<dyn Courier> {
        self.courier_with(Kind::Telegram.find_key(KEY).unwrap())
    }

    pub(crate) fn courier_with(&self, key: Key) -> Arc<dyn Courier> {
        Arc::new(Telegram::at(key, &self.base).unwrap())
    }

    /// Makes clients that come here, for a messenger that connects by itself.
    pub(super) fn maker(&self) -> Box<CourierMaker> {
        let base = self.base.clone();
        Box::new(move |_: Kind, key: Key| {
            let courier: Arc<dyn Courier> = Arc::new(Telegram::at(key, &base)?);
            Ok(courier)
        })
    }

    /// The only key from now on. The number before its colon says whose it is.
    pub(crate) fn takes_only(&self, key: &str) {
        self.inner.lock().key = key.to_string();
    }

    /// From now on nobody answers here.
    pub(crate) async fn stop(&mut self) {
        self.task.abort();
        // Nobody listens any more only when the task is gone.
        let _ = (&mut self.task).await;
    }

    /// Dina writes `text`. Answers the number of what came in.
    pub(crate) fn writes(&self, text: &str) -> i64 {
        self.writes_with(DINA, json!({ "text": text }))
    }

    /// `who` sends a message with these fields besides the usual ones.
    pub(crate) fn writes_with(&self, who: i64, fields: Value) -> i64 {
        let mut message = self.message(who);
        let more = fields.as_object().unwrap().clone();
        message.as_object_mut().unwrap().extend(more);
        self.comes(json!({ "message": message }))
    }

    /// A message of `who` with nothing in it, under a new number.
    pub(crate) fn message(&self, who: i64) -> Value {
        json!({
            "message_id": self.inner.lock().new_message(),
            "date": 1_800_000_000,
            "chat": { "id": who, "type": "private" },
            "from": person(who),
        })
    }

    /// Dina presses the button with `code` on our message `on`.
    pub(crate) fn presses(&self, code: &str, on: i64) -> i64 {
        self.comes(json!({ "callback_query": {
            "id": format!("press-{code}"),
            "from": person(DINA),
            "message": { "message_id": on, "chat": { "id": DINA, "type": "private" }, "date": 0 },
            "chat_instance": "1",
            "data": code,
        } }))
    }

    /// Any update, with a number of its own if it has none.
    pub(crate) fn comes(&self, mut update: Value) -> i64 {
        let mut inner = self.inner.lock();
        if update["update_id"].is_null() {
            update["update_id"] = json!(inner.next_update);
        }
        let id = update["update_id"].as_i64().unwrap();
        inner.next_update = id + 1;
        inner.updates.push_back(update);
        id
    }

    /// From now on a number that is asked for ends all below it, however far
    /// below that is. Nobody can say what the real one does with a number far
    /// beyond what there is, so nothing may hang on it.
    pub(crate) fn goes_by_the_numbers(&self) {
        self.inner.lock().goes_by_the_numbers = true;
    }

    /// What comes next has the number `next`, as after a quiet week.
    pub(crate) fn numbers_from(&self, next: i64) {
        self.inner.lock().next_update = next;
    }

    /// The next call of `method` does `fault`, or the next fetching of a file
    /// itself for `file`. Several wait in a line.
    pub(crate) fn fail_next(&self, method: &str, fault: Fault) {
        let mut inner = self.inner.lock();
        let faults = inner.faults.entry(method.to_string()).or_default();
        faults.push_back(fault);
    }

    /// A service is told what comes in, so nobody may ask for it.
    pub(crate) fn has_webhook(&self, url: &str) {
        self.inner.lock().webhook = url.to_string();
    }

    /// The person sent a file. `claims` is the size Telegram tells.
    pub(crate) fn has_file(&self, id: &str, bytes: &[u8], claims: Option<u64>) {
        let file = StoredFile {
            bytes: bytes.to_vec(),
            claims,
        };
        self.inner.lock().files.insert(id.to_string(), file);
    }

    /// Everything that was done, in order.
    pub(crate) fn calls(&self) -> Vec<Call> {
        self.inner.lock().calls.clone()
    }

    /// [`Self::calls`] for somebody who outlives a restart of the host.
    pub(super) fn all_calls(&self) -> impl Fn() -> Vec<Call> + Send + Sync + 'static {
        let inner = Arc::clone(&self.inner);
        move || inner.lock().calls.clone()
    }

    /// The fields of every call of `method`.
    pub(crate) fn calls_of(&self, method: &str) -> Vec<Value> {
        let calls = self.calls().into_iter();
        let of_it = calls.filter(|call| call.method == method);
        of_it.map(|call| call.fields).collect()
    }

    /// So much came in and is not confirmed.
    pub(crate) fn unconfirmed(&self) -> usize {
        self.inner.lock().updates.len()
    }
}

/// Dina, as the courier tells of her.
pub(crate) fn dina() -> super::Person {
    super::Person {
        id: PersonId(DINA.to_string()),
        name: "Dina Kopi".into(),
        username: Some("dina_kopi".into()),
    }
}

/// Her talk with the contact.
pub(crate) fn talk() -> Address {
    Address(DINA.to_string())
}

fn person(id: i64) -> Value {
    if id == DINA {
        return json!({ "id": id, "is_bot": false, "first_name": "Dina", "last_name": "Kopi",
            "username": "dina_kopi" });
    }
    json!({ "id": id, "is_bot": false, "first_name": "Joko" })
}

impl Inner {
    fn new_message(&mut self) -> i64 {
        self.next_message += 1;
        self.next_message
    }

    fn has_key(&self, bot: &str) -> bool {
        bot.strip_prefix("bot") == Some(self.key.as_str())
    }

    fn next_fault(&mut self, method: &str) -> Option<Fault> {
        self.faults.get_mut(method).and_then(VecDeque::pop_front)
    }

    fn give_again(&mut self) {
        for update in std::mem::take(&mut self.confirmed).into_iter().rev() {
            self.updates.push_front(update);
        }
    }
}

fn reply(status: u16, body: String) -> Response {
    Response::builder()
        .status(status)
        .header("content-type", "application/json")
        .body(Body::from(body))
        .unwrap()
}

fn taken(result: Value) -> Response {
    reply(200, json!({ "ok": true, "result": result }).to_string())
}

fn refused(status: u16, why: &str) -> Response {
    let body = json!({ "ok": false, "error_code": status, "description": why });
    reply(status, body.to_string())
}

/// An answer of which only `part` arrives before the line breaks.
fn broken(part: &[u8]) -> Response {
    let part = Ok(Bytes::copy_from_slice(part));
    let end = Err(io::Error::from(io::ErrorKind::ConnectionReset));
    Response::new(Body::from_stream(futures::stream::iter([part, end])))
}

impl Fault {
    /// The answer in place of what was asked for, or `None` when it is done
    /// all the same.
    fn answer(&self, bot: &str) -> Option<Response> {
        Some(match self {
            Self::Refuse(status, why) => refused(*status, why),
            Self::TooMany(wait) => {
                let body = json!({ "ok": false, "error_code": 429,
                    "description": "Too Many Requests: retry later",
                    "parameters": { "retry_after": wait } });
                reply(429, body.to_string())
            }
            Self::LineBreaksBefore => broken(b""),
            Self::NoTelegram(status) => {
                reply(*status, "<html>Sign in to the network</html>".to_string())
            }
            Self::Redirect => Response::builder()
                .status(StatusCode::TEMPORARY_REDIRECT)
                .header("location", format!("/{bot}/elsewhere"))
                .body(Body::empty())
                .unwrap(),
            Self::LineBreaksAfter | Self::Twice => return None,
        })
    }
}

async fn method(
    State(inner): State<Shared>,
    Path((bot, method)): Path<(String, String)>,
    body: Bytes,
) -> Response {
    if !inner.lock().has_key(&bot) {
        return refused(401, "Unauthorized");
    }
    let fault = inner.lock().next_fault(&method);
    if let Some(answer) = fault.as_ref().and_then(|fault| fault.answer(&bot)) {
        return answer;
    }
    match fault {
        Some(Fault::Twice) => {
            inner.lock().give_again();
            // Asked without a number it gives all there is.
            do_method(&inner, &method, b"{}").await
        }
        Some(Fault::LineBreaksAfter) => {
            do_method(&inner, &method, &body).await;
            broken(b"")
        }
        _ => do_method(&inner, &method, &body).await,
    }
}

async fn do_method(inner: &Shared, method: &str, body: &[u8]) -> Response {
    let fields = serde_json::from_slice(body)
        .unwrap_or_else(|_| json!(String::from_utf8_lossy(body).into_owned()));
    let sends = matches!(method, "sendMessage" | "sendRichMessage" | "sendDocument");
    let message = {
        let mut inner = inner.lock();
        let message = sends.then(|| inner.new_message());
        inner.calls.push(Call {
            method: method.to_string(),
            fields: fields.clone(),
            message,
        });
        message
    };
    match method {
        "getMe" => {
            let key = inner.lock().key.clone();
            let id: i64 = key.split(':').next().unwrap().parse().unwrap();
            taken(json!({ "id": id, "is_bot": true, "first_name": "Kopi crew",
                "username": "kopi_crew_bot" }))
        }
        "getWebhookInfo" => {
            let url = inner.lock().webhook.clone();
            taken(json!({ "url": url, "pending_update_count": 0 }))
        }
        "getUpdates" => updates(inner, &fields).await,
        "sendMessage" | "sendRichMessage" | "sendDocument" => {
            taken(json!({ "message_id": message, "date": 1_800_000_000 }))
        }
        "editMessageText" => taken(json!({ "message_id": fields["message_id"] })),
        "getFile" => {
            let id = fields["file_id"].as_str().unwrap_or_default();
            match inner.lock().files.get(id) {
                Some(file) => taken(json!({ "file_id": id, "file_size": file.claims,
                    "file_path": format!("documents/{id}") })),
                None => refused(400, "Bad Request: file not found"),
            }
        }
        "answerCallbackQuery"
        | "sendChatAction"
        | "setMyCommands"
        | "setMyDescription"
        | "leaveChat" => taken(json!(true)),
        _ => refused(404, "Not Found: method not found"),
    }
}

/// Forgets what is confirmed and gives the rest, or waits for some. As the real
/// one it ends the call of somebody else who waits.
async fn updates(inner: &Shared, fields: &Value) -> Response {
    let offset = fields["offset"].as_i64().unwrap_or(i64::MIN);
    let limit = usize::try_from(fields["limit"].as_u64().unwrap_or(100)).unwrap();
    let until = Instant::now() + Duration::from_secs(fields["timeout"].as_u64().unwrap_or(0));
    let mine = {
        let mut inner = inner.lock();
        inner.asked += 1;
        inner.asked
    };
    loop {
        {
            let mut inner = inner.lock();
            if inner.asked != mine {
                return refused(409, "Conflict: terminated by other getUpdates request");
            }
            // A number far beyond what there is means that the numbers began
            // anew, and then all of it is given.
            let newest = inner
                .updates
                .back()
                .and_then(|one| one["update_id"].as_i64());
            let is_ahead =
                !inner.goes_by_the_numbers && newest.is_some_and(|newest| offset > newest + 10);
            while !is_ahead
                && inner
                    .updates
                    .front()
                    .is_some_and(|one| one["update_id"].as_i64().unwrap() < offset)
            {
                let done = inner.updates.pop_front();
                inner.confirmed.extend(done);
            }
            if !inner.updates.is_empty() || Instant::now() >= until {
                let given: Vec<_> = inner.updates.iter().take(limit).cloned().collect();
                return taken(json!(given));
            }
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn file(State(inner): State<Shared>, Path((bot, path)): Path<(String, String)>) -> Response {
    let mut inner = inner.lock();
    if !inner.has_key(&bot) {
        return refused(401, "Unauthorized");
    }
    let fault = inner.next_fault("file");
    if let Some(answer) = fault.as_ref().and_then(|fault| fault.answer(&bot)) {
        return answer;
    }
    let file = path
        .strip_prefix("documents/")
        .and_then(|id| inner.files.get(id));
    match file {
        Some(file) if fault.is_some() => broken(&file.bytes[..file.bytes.len() / 2]),
        Some(file) => Response::new(Body::from(file.bytes.clone())),
        None => refused(404, "Not Found"),
    }
}
