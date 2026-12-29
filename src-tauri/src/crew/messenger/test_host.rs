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
use serde_json::json;
use troupe_protocol::ws::{CrewMessengerCode, CrewMessengerState};

use super::link::{Host, Messenger};
use super::store::{MessengerStore, Parcel};
use super::test_server::{StandIn, KEY};
use super::{now, Does, Kind, MessageRef, Out, Words};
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

pub(crate) struct TestHost {
    pub messenger: Arc<Messenger>,
    pub relay: Arc<WsRelaySink>,
    pub keychain: Arc<Chain>,
    pub dir: tempfile::TempDir,
}

impl TestHost {
    /// Nothing is connected.
    pub(crate) fn new(telegram: &StandIn) -> Self {
        Self::with(telegram, RemotePolicy::Unrestricted)
    }

    pub(crate) fn with(telegram: &StandIn, policy: RemotePolicy) -> Self {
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
        }
    }

    /// The contact with [`KEY`] is connected, and Dina said hello.
    pub(crate) async fn with_dina(telegram: &StandIn) -> Self {
        let host = Self::new(telegram);
        let code = host.connects(KEY).await;
        telegram.writes(&format!("/start {}", code.typed));
        host.becomes(CrewMessengerState::On).await;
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
        self.messenger.stop().await;
        let again = Self::made_of(telegram, policy, self.keychain, self.dir);
        again.messenger.go_on();
        again
    }

    pub(crate) fn store(&self) -> &MessengerStore {
        self.messenger.store().unwrap()
    }

    /// What waits to go out, the oldest first. It counts as sent from then on.
    pub(crate) fn sends(&self) -> Vec<Out> {
        let store = self.store();
        let mut all = Vec::new();
        while let Some(next) = store.next_out().unwrap() {
            store.sent(&next.id, None, 0).unwrap();
            match next.parcel {
                Parcel::Message(out) | Parcel::Change(_, out) => all.push(out),
                Parcel::File { .. } => {}
            }
        }
        all
    }

    /// The words of [`Self::sends`].
    pub(crate) fn says(&self) -> Vec<String> {
        let words = self.sends().into_iter().map(|out| match out.words {
            Words::Exact(words) | Words::Markdown(words) => words.to_string(),
        });
        words.collect()
    }

    /// Waits until the crew says something, and answers all of it.
    pub(crate) async fn hears(&self) -> Vec<String> {
        until(|| self.store().next_out().unwrap().is_some()).await;
        self.says()
    }

    /// As if everything that came in had come `ms` earlier.
    pub(crate) fn has_waited(&self, ms: i64) {
        let file = self.dir.path().join(super::store::DB_FILE_NAME);
        let db = rusqlite::Connection::open(file).unwrap();
        let older = "UPDATE inbox SET kept_at = kept_at - ?1";
        db.execute(older, [ms]).unwrap();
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

/// The number of the first message of the crew on Dina's phone.
const FIRST_SHOWN: usize = 9000;

/// The talk on Dina's phone, as far as the crew wrote it.
#[derive(Default)]
pub(crate) struct Phone(Mutex<Vec<Out>>);

impl Phone {
    /// Brings all of it there that waits on `host`.
    fn gets_all(&self, host: &TestHost) {
        let store = host.store();
        let mut shown = self.0.lock();
        while let Some(next) = store.next_out().unwrap() {
            let message = match next.parcel {
                Parcel::Message(out) => {
                    shown.push(out);
                    MessageRef((FIRST_SHOWN + shown.len() - 1).to_string())
                }
                Parcel::Change(message, out) => {
                    let number: usize = message.0.parse().unwrap();
                    shown[number - FIRST_SHOWN] = out;
                    message
                }
                Parcel::File { .. } => panic!("nobody sends a file here"),
            };
            store.sent(&next.id, Some(&message), now()).unwrap();
        }
    }

    /// Each message with who says it, the words and what stands on the buttons.
    fn reads(&self) -> Vec<String> {
        let read = |out: &Out| {
            let (Words::Exact(words) | Words::Markdown(words)) = &out.words;
            let who = out.who.iter().map(|who| format!("{}\n", &**who));
            let who: String = who.collect();
            let buttons = buttons(out).into_iter();
            let buttons = buttons.map(|(name, _)| format!("\n[{name}]"));
            format!("{who}{}{}", &**words, buttons.collect::<String>())
        };
        self.0.lock().iter().map(read).collect()
    }

    /// Waits until the talk is so, and answers it.
    pub(crate) async fn shows(
        &self,
        host: &TestHost,
        is_so: impl Fn(&[String]) -> bool,
    ) -> Vec<String> {
        for _ in 0..500 {
            self.gets_all(host);
            let talk = self.reads();
            if is_so(&talk) {
                return talk;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the talk is {:#?}", self.reads());
    }

    /// The code of the button `name` on the message `at`, and the number of that.
    pub(crate) fn button(&self, at: usize, name: &str) -> (String, i64) {
        let all = buttons(&self.0.lock()[at]);
        let found = all.into_iter().find(|(words, _)| words == name);
        let (_, code) = found.unwrap_or_else(|| panic!("there is no {name}"));
        (code, i64::try_from(FIRST_SHOWN + at).unwrap())
    }
}

/// The buttons of `out`, as what stands on them and what a press on them says.
pub(crate) fn buttons(out: &Out) -> Vec<(String, String)> {
    let buttons = out.buttons.iter().map(|button| match &button.does {
        Does::Press(does) | Does::Open(does) => (button.words.clone(), does.to_string()),
    });
    buttons.collect()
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
