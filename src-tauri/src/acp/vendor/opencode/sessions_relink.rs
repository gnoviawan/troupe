//! Chats that go on in a new OpenCode session under their old id.
//!
//! When OpenCode no longer has the session of a saved chat, the driver asks
//! for a new one ([`arm`]). [`Relink`] sits between the adapter and the
//! process: it opens that session and swaps the two ids on every frame, so
//! the stages, the driver and the clients keep the chat's id.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Weak};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::super::commands::visible;
use super::super::{list, text, Launch, Live, Out, Role};
use super::fallback::{Fallback, Passed};
use crate::acp::session_persistence::SessionPersistence;
use crate::logging::redact_session_id;

const FILE: &str = "opencode-relinked.json";

/// The OpenCode session a chat goes on in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Link {
    pub(crate) session: String,
    /// The summary the new session has yet to read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) summary: Option<String>,
}

#[derive(Default)]
struct Links {
    by_chat: BTreeMap<String, Link>,
    by_session: HashMap<String, String>,
}

impl Links {
    fn insert(&mut self, chat: &str, link: Link) {
        self.by_session
            .insert(link.session.clone(), chat.to_string());
        if let Some(old) = self.by_chat.insert(chat.to_string(), link) {
            self.by_session.remove(&old.session);
        }
    }

    fn remove(&mut self, chat: &str) -> bool {
        let old = self.by_chat.remove(chat);
        if let Some(old) = &old {
            self.by_session.remove(&old.session);
        }
        old.is_some()
    }
}

/// The links of one chat store.
#[derive(Default)]
struct Book {
    file: Option<PathBuf>,
    links: Mutex<Links>,
}

static BOOKS: LazyLock<Mutex<HashMap<PathBuf, Arc<Book>>>> = LazyLock::new(Mutex::default);

fn book(store: &SessionPersistence) -> Arc<Book> {
    let root = store.root().to_path_buf();
    let mut books = BOOKS.lock();
    Arc::clone(books.entry(root).or_insert_with_key(|root| {
        let file = root.join(FILE);
        let mut links = Links::default();
        let mut stale = false;
        for (chat, link) in read(&file) {
            if store.is_gone(&chat) {
                stale = true;
            } else {
                links.insert(&chat, link);
            }
        }
        let book = Book {
            file: Some(file),
            links: Mutex::new(links),
        };
        if stale {
            book.save(&book.links.lock());
        }
        Arc::new(book)
    }))
}

fn read(file: &Path) -> BTreeMap<String, Link> {
    match std::fs::read(file) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            log::warn!("[acp-opencode] the continued chats could not be read: {error}");
            BTreeMap::new()
        }),
        Err(error) => {
            if error.kind() != std::io::ErrorKind::NotFound {
                log::warn!("[acp-opencode] the continued chats could not be read: {error}");
            }
            BTreeMap::new()
        }
    }
}

impl Book {
    fn save(&self, links: &Links) -> bool {
        let Some(file) = &self.file else {
            return true;
        };
        let saved = serde_json::to_vec(&links.by_chat)
            .map_err(std::io::Error::other)
            .and_then(|bytes| crate::acp::atomic_file::replace_private(file, &bytes));
        if let Err(error) = &saved {
            log::warn!("[acp-opencode] the continued chats could not be saved: {error}");
        }
        saved.is_ok()
    }

    fn get(&self, chat: &str) -> Option<Link> {
        self.links.lock().by_chat.get(chat).cloned()
    }

    fn link(&self, chat: &str, link: Link) -> bool {
        let mut links = self.links.lock();
        let old = links.by_chat.get(chat).cloned();
        links.insert(chat, link);
        if self.save(&links) {
            return true;
        }
        links.remove(chat);
        if let Some(old) = old {
            links.insert(chat, old);
        }
        false
    }

    fn told(&self, chat: &str, session: &str) {
        let mut links = self.links.lock();
        if let Some(link) = links.by_chat.get_mut(chat).filter(|l| l.session == session) {
            link.summary = None;
            self.save(&links);
        }
    }
}

/// Where `chat` goes on, when OpenCode lost its first session.
pub(crate) fn link_of(store: &SessionPersistence, chat: &str) -> Option<Link> {
    book(store).get(chat)
}

/// The OpenCode session behind `chat`.
pub(crate) fn session_of(store: &SessionPersistence, chat: &str) -> String {
    link_of(store, chat).map_or_else(|| chat.to_string(), |link| link.session)
}

/// The chat is gone.
pub(crate) fn forget(store: &SessionPersistence, chat: &str) {
    let book = book(store);
    let mut links = book.links.lock();
    if links.remove(chat) {
        book.save(&links);
    }
}

/// What the driver asks for when OpenCode lost a chat's session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Fresh {
    pub(crate) summary: Option<String>,
    /// The mode the chat ran in.
    pub(crate) mode: Option<String>,
}

/// What one running adapter and its driver share.
pub(crate) struct Shared {
    pub(crate) store: Arc<SessionPersistence>,
    pub(crate) namespace: Option<String>,
    book: Arc<Book>,
    live: Weak<Live>,
    armed: Mutex<HashMap<String, Fresh>>,
    made: Mutex<HashMap<String, Fresh>>,
    /// Chats the host reopens for a message of its own.
    mending: Mutex<HashSet<String>>,
}

static AGENTS: LazyLock<Mutex<HashMap<String, Arc<Shared>>>> = LazyLock::new(Mutex::default);

/// What the chat adapter of `agent_id` shares with its driver.
pub(crate) fn shared(agent_id: &str) -> Option<Arc<Shared>> {
    AGENTS.lock().get(agent_id).cloned()
}

/// [`shared`] of the adapter behind `live`.
pub(crate) fn shared_with(live: &Arc<Live>) -> Option<Arc<Shared>> {
    AGENTS
        .lock()
        .values()
        .find(|shared| std::ptr::eq(shared.live.as_ptr(), Arc::as_ptr(live)))
        .cloned()
}

/// The chat that goes on in the OpenCode session `session` of `live`'s adapter.
pub(crate) fn chat_of(live: &Live, session: &str) -> Option<String> {
    let agents = AGENTS.lock();
    let shared = agents
        .values()
        .find(|shared| std::ptr::eq(shared.live.as_ptr(), live))?;
    let chat = shared.book.links.lock().by_session.get(session).cloned();
    chat
}

impl Shared {
    /// The next reopen of `chat` opens a new session for it.
    pub(crate) fn arm(self: &Arc<Self>, chat: &str, fresh: Fresh) -> Armed {
        self.armed.lock().insert(chat.to_string(), fresh);
        Armed {
            shared: Arc::clone(self),
            chat: chat.to_string(),
        }
    }

    /// The reopen of `chat` mends a model or mode OpenCode no longer has.
    pub(crate) fn mend(self: &Arc<Self>, chat: &str) -> Mending {
        self.mending.lock().insert(chat.to_string());
        Mending {
            shared: Arc::clone(self),
            chat: chat.to_string(),
        }
    }

    /// The new session `chat` just got, once.
    pub(crate) fn take_made(&self, chat: &str) -> Option<Fresh> {
        self.made.lock().remove(chat)
    }
}

/// Takes the request back when the reopen ends without it.
pub(crate) struct Armed {
    shared: Arc<Shared>,
    chat: String,
}

impl Drop for Armed {
    fn drop(&mut self) {
        self.shared.armed.lock().remove(&self.chat);
    }
}

pub(crate) struct Mending {
    shared: Arc<Shared>,
    chat: String,
}

impl Drop for Mending {
    fn drop(&mut self) {
        self.shared.mending.lock().remove(&self.chat);
    }
}

/// The swap of ids on one connection.
pub(crate) struct Relink {
    agent: String,
    shared: Arc<Shared>,
    /// Requests that open a new session, by id.
    opening: HashMap<String, (String, Fresh)>,
    /// Prompts that carry a summary, by id: chat and session.
    telling: HashMap<String, (String, String)>,
    fallback: Fallback,
}

impl Relink {
    pub(crate) fn new(launch: &Launch, live: &Arc<Live>) -> Option<Self> {
        if launch.role != Role::Chat || launch.agent_id.is_empty() {
            return None;
        }
        let store = launch.store.clone()?;
        let shared = Arc::new(Shared {
            book: book(&store),
            store,
            namespace: launch.namespace.clone(),
            live: Arc::downgrade(live),
            armed: Mutex::default(),
            made: Mutex::default(),
            mending: Mutex::default(),
        });
        AGENTS
            .lock()
            .insert(launch.agent_id.clone(), Arc::clone(&shared));
        Some(Self {
            agent: launch.agent_id.clone(),
            shared,
            opening: HashMap::new(),
            telling: HashMap::new(),
            fallback: Fallback::default(),
        })
    }

    /// Frames for the process.
    pub(crate) fn out(&mut self, out: &mut Out) {
        for frame in &mut out.agent {
            self.outgoing(frame);
        }
    }

    fn outgoing(&mut self, frame: &mut Value) {
        let id = frame.get("id").map(Value::to_string);
        let method = text(frame, "method").unwrap_or_default().to_string();
        let Some(params) = frame.get_mut("params") else {
            return;
        };
        let chat = text(params, "sessionId").unwrap_or_default().to_string();
        if matches!(method.as_str(), "session/resume" | "session/load") {
            let fresh = self.shared.armed.lock().remove(&chat);
            if let (Some(fresh), Some(id)) = (fresh, &id) {
                if let Some(params) = params.as_object_mut() {
                    params.remove("sessionId");
                    params.entry("mcpServers").or_insert_with(|| json!([]));
                }
                frame["method"] = json!("session/new");
                if fresh.mode.as_deref() == Some(super::super::ASK_MODE) {
                    self.fallback.guard(id.clone());
                }
                self.opening.insert(id.clone(), (chat, fresh));
                return;
            }
            let on = self
                .shared
                .live
                .upgrade()
                .is_some_and(|live| !live.version().is_empty());
            if let (true, Some(id)) = (on && self.shared.mending.lock().contains(&chat), &id) {
                let links = self.shared.book.links.lock();
                let session = links.by_chat.get(&chat).map_or(&chat, |l| &l.session);
                let cwd = text(params, "cwd").unwrap_or_default();
                self.fallback.watch(id.clone(), session, cwd);
            }
        }
        let links = self.shared.book.links.lock();
        if links.by_chat.is_empty() {
            return;
        }
        if let (true, Some(id), Some(link)) =
            (method == "session/prompt", id, links.by_chat.get(&chat))
        {
            if let Some(summary) = &link.summary {
                if add_summary(params, summary) {
                    self.telling.insert(id, (chat, link.session.clone()));
                }
            }
        }
        swap(params, &|chat| {
            links.by_chat.get(chat).map(|link| link.session.clone())
        });
    }

    /// A frame from the process: what goes on to the adapter, and what goes
    /// back to the process.
    pub(crate) fn take(&mut self, frame: Value) -> (Option<Value>, Vec<Value>) {
        let Passed {
            mut host,
            mut agent,
        } = self.fallback.pass(frame);
        if let Some(frame) = host.as_mut() {
            agent.extend(self.incoming(frame));
        }
        (host, agent)
    }

    /// Returns one more frame for the process when a new session could not
    /// be kept.
    fn incoming(&mut self, frame: &mut Value) -> Option<Value> {
        let reply = frame
            .get("id")
            .filter(|_| frame.get("method").is_none())
            .map(Value::to_string);
        if let Some(id) = reply {
            if let Some((chat, fresh)) = self.opening.remove(&id) {
                return self.opened(frame, chat, fresh);
            }
            if let Some((chat, session)) = self.telling.remove(&id) {
                if text(&frame["result"], "stopReason") == Some("end_turn") {
                    self.shared.book.told(&chat, &session);
                    log::info!(
                        "[acp-opencode] chat {} passed its summary on",
                        redact_session_id(&chat)
                    );
                }
            }
        }
        let links = self.shared.book.links.lock();
        if !links.by_session.is_empty() {
            swap(frame, &|session| links.by_session.get(session).cloned());
        }
        None
    }

    fn opened(&mut self, frame: &mut Value, chat: String, fresh: Fresh) -> Option<Value> {
        let session = text(&frame["result"], "sessionId")?.to_string();
        let link = Link {
            session: session.clone(),
            summary: fresh.summary.clone(),
        };
        if !self.shared.book.link(&chat, link) {
            *frame = super::super::fail(
                frame["id"].clone(),
                super::super::INTERNAL,
                "Troupe could not save the new session of this chat.",
            );
            return Some(super::super::call(
                json!("troupe-opencode-relink"),
                "session/delete",
                json!({ "sessionId": session }),
            ));
        }
        if let Some(result) = frame["result"].as_object_mut() {
            result.remove("sessionId");
        }
        log::info!(
            "[acp-opencode] chat {} goes on in a new session (summary={})",
            redact_session_id(&chat),
            fresh.summary.is_some()
        );
        self.shared.made.lock().insert(chat, fresh);
        None
    }
}

impl Drop for Relink {
    fn drop(&mut self) {
        AGENTS.lock().remove(&self.agent);
    }
}

/// Add `summary` for the model alone. A compaction would only fold it away.
fn add_summary(params: &mut Value, summary: &str) -> bool {
    let words = visible(&params["prompt"]);
    let command = words.trim().strip_prefix('/');
    if command.and_then(|c| c.split_whitespace().next()) == Some("compact")
        || list(params, "prompt").is_empty()
    {
        return false;
    }
    let Some(prompt) = params["prompt"].as_array_mut() else {
        return false;
    };
    prompt.push(json!({
        "type": "text",
        "text": summary,
        "annotations": { "audience": ["assistant"] },
    }));
    true
}

fn names_session(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    key.ends_with("sessionid") || key == "parentid"
}

/// Replace every session id in `value` that `to` knows.
fn swap(value: &mut Value, to: &dyn Fn(&str) -> Option<String>) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(|item| swap(item, to)),
        Value::Object(map) => {
            for (key, item) in map.iter_mut() {
                match item {
                    Value::String(id) if names_session(key) => {
                        if let Some(other) = to(id) {
                            *id = other;
                        }
                    }
                    Value::String(_) => {}
                    _ if key == "prompt" => {}
                    _ => swap(item, to),
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
#[path = "sessions_relink_tests.rs"]
mod tests;
