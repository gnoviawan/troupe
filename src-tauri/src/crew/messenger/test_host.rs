//! A host for the tests of the messenger: its records in a folder of its own, a
//! keychain in memory, and a messenger that writes to the stand-in.
//!
//! ```ignore
//! let telegram = StandIn::start().await;
//! let host = TestHost::with_dina(&telegram).await;
//! telegram.writes("Mia, did the roaster answer?");
//! host.has_read(&telegram).await;
//! ```
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use serde_json::{json, Value};
use troupe_protocol::ws::{CrewMessengerCode, CrewMessengerState};

use super::link::{Host, Messenger};
use super::store::MessengerStore;
use super::test_server::{Call, StandIn, KEY};
use super::{clock, now, words, Kind};
use crate::automation::mcp::{parse_registry, McpServerEntry};
use crate::secrets::{ProjectSecretStore, SecretError};
use crate::web::host_policy::RemotePolicy;
use crate::web::WsRelaySink;

/// Where Dina opens Troupe on her phone.
pub(crate) const TROUPE: &str = "https://troupe.example/c/shop";

/// The apps of this computer, each with its name as its id.
pub(crate) fn apps() -> Vec<McpServerEntry> {
    let app = |name: &str| json!({ "id": name, "name": name, "command": "app" });
    let apps = ["gmail", "instagram", "bank", "notes", "terminal", "hr"].map(app);
    parse_registry(&json!({ "_version": 1, "data": apps }))
}

/// A keychain that can be taken away.
#[derive(Default)]
pub(crate) struct Chain {
    kept: Mutex<HashMap<String, String>>,
    pub(crate) is_gone: Mutex<bool>,
}

impl Chain {
    fn kept(&self) -> Result<parking_lot::MutexGuard<'_, HashMap<String, String>>, SecretError> {
        if *self.is_gone.lock() {
            return Err(SecretError::Unavailable);
        }
        Ok(self.kept.lock())
    }

    /// So many keys are in it.
    pub(crate) fn count(&self) -> usize {
        self.kept.lock().len()
    }
}

impl ProjectSecretStore for Chain {
    fn set(&self, account: &str, value: &str) -> Result<(), SecretError> {
        self.kept()?.insert(account.to_string(), value.to_string());
        Ok(())
    }
    fn get(&self, account: &str) -> Result<Option<String>, SecretError> {
        Ok(self.kept()?.get(account).cloned())
    }
    fn delete(&self, account: &str) -> Result<(), SecretError> {
        self.kept()?.remove(account);
        Ok(())
    }
}

/// A message on Dina's phone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Shown {
    /// Its number there.
    pub id: i64,
    /// What stands over it in bold.
    pub who: Option<String>,
    /// Its words, or the name of the file.
    pub text: String,
    /// What stands on each button, and what a press on it says.
    pub buttons: Vec<(String, String)>,
    /// The number of the message it answers.
    pub answers: Option<i64>,
    pub silent: bool,
    /// It took the place of an earlier one.
    pub is_changed: bool,
    /// What is in it, for a file.
    pub file: Option<String>,
}

impl Shown {
    fn of(call: &Call) -> Option<Self> {
        let fields = &call.fields;
        let number = |field: &Value| field.as_i64();
        let is_changed = match call.method.as_str() {
            "editMessageText" => true,
            "sendMessage" | "sendRichMessage" => false,
            "sendDocument" => return Some(Self::file(call)),
            _ => return None,
        };
        let (who, text) = match fields.get("rich_message") {
            Some(rich) => in_blocks(rich),
            None => in_text(fields),
        };
        let lines = fields["reply_markup"]["inline_keyboard"].as_array();
        let buttons = lines.into_iter().flatten();
        let buttons = buttons.filter_map(Value::as_array).flatten();
        let words = |button: &Value, field: &str| button[field].as_str().map(str::to_string);
        Some(Self {
            id: call.message.or_else(|| number(&fields["message_id"]))?,
            who,
            text,
            buttons: buttons
                .filter_map(|button| {
                    let does = words(button, "callback_data").or_else(|| words(button, "url"));
                    words(button, "text").zip(does)
                })
                .collect(),
            answers: number(&fields["reply_parameters"]["message_id"]),
            silent: fields["disable_notification"] == true,
            is_changed,
            file: None,
        })
    }

    fn file(call: &Call) -> Self {
        let body = call.fields.as_str().unwrap();
        let between = |from: &str, to: &str| {
            let (_, rest) = body.split_once(from).unwrap();
            rest.split_once(to).unwrap().0.to_string()
        };
        const REPLY: &str = "name=\"reply_parameters\"\r\n\r\n";
        let answers = || {
            let reply = body.contains(REPLY).then(|| between(REPLY, "\r\n"))?;
            let reply: Value = serde_json::from_str(&reply).unwrap();
            reply["message_id"].as_i64()
        };
        Self {
            id: call.message.unwrap(),
            who: None,
            text: between("filename=\"", "\""),
            buttons: Vec::new(),
            answers: answers(),
            silent: between("name=\"disable_notification\"\r\n\r\n", "\r\n") == "true",
            is_changed: false,
            file: Some(between("octet-stream\r\n\r\n", "\r\n--")),
        }
    }

    fn has_stop(&self) -> bool {
        self.buttons.iter().any(|(on_it, _)| on_it == words::STOP)
    }
}

/// The name over a plain message, and its words.
fn in_text(fields: &Value) -> (Option<String>, String) {
    let text = fields["text"].as_str().unwrap();
    if fields["entities"][0]["type"] != "bold" {
        return (None, text.to_string());
    }
    let (who, text) = text.split_once('\n').unwrap();
    (Some(who.to_string()), text.to_string())
}

/// The same of one that is made of blocks, with a line for each row.
fn in_blocks(rich: &Value) -> (Option<String>, String) {
    let row = |cells: &Value| {
        let cells = cells.as_array().unwrap().iter();
        let cells: Vec<&str> = cells.map(|cell| cell["text"].as_str().unwrap()).collect();
        cells.join(" | ")
    };
    let block = |block: &Value| match block["cells"].as_array() {
        Some(rows) => rows.iter().map(row).collect::<Vec<_>>().join("\n"),
        None => block["text"].as_str().unwrap().to_string(),
    };
    let blocks = rich["blocks"].as_array().unwrap();
    let who = blocks[0]["text"]["text"].as_str().map(str::to_string);
    let rest = &blocks[usize::from(who.is_some())..];
    let text: Vec<String> = rest.iter().map(block).collect();
    (who, text.join("\n\n"))
}

pub(crate) struct TestHost {
    pub messenger: Arc<Messenger>,
    pub relay: Arc<WsRelaySink>,
    pub keychain: Arc<Chain>,
    pub dir: tempfile::TempDir,
    calls: Arc<dyn Fn() -> Vec<Call> + Send + Sync>,
    /// So many of the calls were looked at.
    seen: Mutex<usize>,
}

impl TestHost {
    /// Nothing is connected.
    pub(crate) fn new(telegram: &StandIn) -> Self {
        Self::with(telegram, RemotePolicy::Unrestricted)
    }

    pub(crate) fn with(telegram: &StandIn, policy: RemotePolicy) -> Self {
        clock::test::begins();
        let dir = tempfile::tempdir().unwrap();
        Self::made_of(telegram, policy, Arc::default(), dir)
    }

    fn made_of(
        telegram: &StandIn,
        policy: RemotePolicy,
        keychain: Arc<Chain>,
        dir: tempfile::TempDir,
    ) -> Self {
        let relay = Arc::new(WsRelaySink::new());
        let host = Host {
            keychain: keychain.clone(),
            policy,
            relay: Arc::clone(&relay),
            crew: Box::new(|| vec!["Mia".to_string(), "Leo".to_string()]),
            courier: telegram.maker(),
            runtime: tokio::runtime::Handle::current(),
            apps: Box::new(apps),
            opens_at: Box::new(|| Some(TROUPE.to_string())),
        };
        Self {
            messenger: Messenger::open(dir.path(), host),
            relay,
            keychain,
            dir,
            calls: Arc::new(telegram.all_calls()),
            seen: Mutex::default(),
        }
    }

    /// The contact with [`KEY`] is connected, Dina said hello, and was greeted.
    pub(crate) async fn with_dina(telegram: &StandIn) -> Self {
        let host = Self::new(telegram);
        let code = host.connects(KEY).await;
        telegram.writes(&format!("/start {}", code.typed));
        host.becomes(CrewMessengerState::On).await;
        host.hears().await;
        host
    }

    /// Connects a contact that nobody said hello to.
    pub(crate) async fn connects(&self, key: &str) -> CrewMessengerCode {
        let connected = self.messenger.connect(Kind::Telegram, Some(key)).await;
        connected.unwrap().1.unwrap()
    }

    /// The same computer, started again under `policy`. What is read is read
    /// from now on.
    pub(crate) async fn starts_again(self, telegram: &StandIn, policy: RemotePolicy) -> Self {
        self.was_off_for(0, telegram, policy).await
    }

    /// [`Self::starts_again`] after `ms`. Only the messenger knows of that time.
    pub(crate) async fn was_off_for(
        self,
        ms: i64,
        telegram: &StandIn,
        policy: RemotePolicy,
    ) -> Self {
        self.messenger.stop().await;
        self.change("UPDATE link SET heard_at = heard_at - ?1", ms);
        let again = Self::made_of(telegram, policy, self.keychain, self.dir);
        *again.seen.lock() = *self.seen.lock();
        again.messenger.go_on();
        again
    }

    fn change(&self, how: &str, ms: i64) {
        let file = self.dir.path().join(super::store::DB_FILE_NAME);
        let db = rusqlite::Connection::open(file).unwrap();
        db.execute(how, [ms]).unwrap();
    }

    pub(crate) fn store(&self) -> &MessengerStore {
        self.messenger.store().unwrap()
    }

    /// What came to Dina's phone since the last look, in order. Without the line
    /// that somebody still works and what it becomes: that is there or not as
    /// fast as this computer is. See [`Self::line`].
    fn shows(&self) -> Vec<Shown> {
        let calls = (self.calls)();
        let before = std::mem::replace(&mut *self.seen.lock(), calls.len());
        without_lines(&calls, before)
    }

    /// The words of [`Self::shows`], with the name before those of a teammate.
    pub(crate) fn says(&self) -> Vec<String> {
        let words = self.shows().into_iter().map(|one| match one.who {
            Some(who) => format!("{who}: {}", one.text),
            None => one.text,
        });
        words.collect()
    }

    /// Whether something came that nobody looked at, and all went out.
    fn has_news(&self) -> bool {
        let new = without_lines(&(self.calls)(), *self.seen.lock());
        !new.is_empty() && self.store().next_out(now()).unwrap().is_none()
    }

    /// Waits until the crew says something, and answers all of it.
    pub(crate) async fn hears(&self) -> Vec<String> {
        until(|| self.has_news()).await;
        self.says()
    }

    /// [`Self::hears`] with all there is to see.
    pub(crate) async fn sees(&self) -> Vec<Shown> {
        until(|| self.has_news()).await;
        self.shows()
    }

    /// The newest line with a button to stop somebody.
    pub(crate) async fn line(&self) -> Shown {
        let newest = || {
            let calls = (self.calls)();
            let mut shown = calls.iter().rev().filter_map(Shown::of);
            shown.find(Shown::has_stop)
        };
        until(|| newest().is_some()).await;
        newest().unwrap()
    }

    /// Waits until the message `id` was changed, and answers what it says now.
    pub(crate) async fn turns_into(&self, id: i64) -> Shown {
        let changed = || {
            let calls = (self.calls)();
            let mut shown = calls.iter().rev().filter_map(Shown::of);
            shown.find(|one| one.is_changed && one.id == id)
        };
        until(|| changed().is_some()).await;
        changed().unwrap()
    }

    /// News wait as long as in a real Troupe. In a test they do not without this.
    pub(crate) fn is_patient(&self) {
        clock::test::waits(clock::PATIENCE_MS);
    }

    /// It is `ms` later, and this computer was on all that time. After more than
    /// ten minutes nothing may be written there any more, or it finds out.
    pub(crate) fn later(&self, ms: i64) {
        clock::test::goes_on(ms);
        self.store().heard(now()).unwrap();
        self.store().post_all(&[], now()).unwrap();
        self.messenger.queue.look();
    }

    /// As if everything that came in had come `ms` earlier.
    pub(crate) fn has_waited(&self, ms: i64) {
        self.change("UPDATE inbox SET kept_at = kept_at - ?1", ms);
    }

    pub(crate) fn state(&self) -> CrewMessengerState {
        self.messenger.view().unwrap().state
    }

    pub(crate) async fn becomes(&self, state: CrewMessengerState) {
        until(|| self.state() == state).await;
    }

    /// Waits until all that came in was saved, and the messenger was told so.
    pub(crate) async fn has_read(&self, telegram: &StandIn) {
        until(|| telegram.unconfirmed() == 0).await;
    }
}

/// What came of the calls behind the first `before`, see [`TestHost::shows`].
fn without_lines(calls: &[Call], before: usize) -> Vec<Shown> {
    let all = calls.iter().filter_map(Shown::of);
    let lines: Vec<i64> = all.filter(Shown::has_stop).map(|one| one.id).collect();
    let new = calls[before..].iter().filter_map(Shown::of);
    new.filter(|one| !lines.contains(&one.id)).collect()
}

/// The talk on Dina's phone as it stands there now, from what the crew wrote
/// after [`Phone::of`]. A message that was changed is there once.
pub(crate) struct Phone {
    before: usize,
    talk: Mutex<Vec<Shown>>,
}

impl Phone {
    pub(crate) fn of(host: &TestHost) -> Self {
        Self {
            before: (host.calls)().len(),
            talk: Mutex::default(),
        }
    }

    /// Looks at it. Answers each message with who says it, the words and what
    /// stands on the buttons.
    fn reads(&self, host: &TestHost) -> Vec<String> {
        let mut talk: Vec<Shown> = Vec::new();
        for one in (host.calls)()[self.before..].iter().filter_map(Shown::of) {
            match talk.iter_mut().find(|before| before.id == one.id) {
                Some(before) => *before = one,
                None => talk.push(one),
            }
        }
        let read = |one: &Shown| {
            let who = one.who.iter().map(|who| format!("{who}\n"));
            let buttons = one.buttons.iter().map(|(name, _)| format!("\n[{name}]"));
            let around = (who.collect::<String>(), buttons.collect::<String>());
            format!("{}{}{}", around.0, one.text, around.1)
        };
        let all = talk.iter().map(read).collect();
        *self.talk.lock() = talk;
        all
    }

    /// Waits until the talk is so and nothing is on its way, and answers it.
    pub(crate) async fn shows(
        &self,
        host: &TestHost,
        is_so: impl Fn(&[String]) -> bool,
    ) -> Vec<String> {
        for _ in 0..1000 {
            let is_all = host.store().next_out(now()).unwrap().is_none();
            let talk = self.reads(host);
            if is_all && is_so(&talk) {
                return talk;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the talk is {:#?}", self.reads(host));
    }

    /// The code of the button `name` on the message `at`, and the number of that.
    pub(crate) fn button(&self, at: usize, name: &str) -> (String, i64) {
        let talk = self.talk.lock();
        let one = &talk[at];
        let found = one.buttons.iter().find(|(words, _)| words == name);
        let (_, code) = found.unwrap_or_else(|| panic!("there is no {name}"));
        (code.clone(), one.id)
    }
}

/// Waits a few seconds for `is_so`, and fails when it does not come.
pub(crate) async fn until(is_so: impl Fn() -> bool) {
    for _ in 0..1000 {
        if is_so() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("it did not come to that");
}
