//! Subagents. OpenCode runs each in a child session and, when asked, reports
//! it with `opencode/session/child_update`. This stage turns that into the
//! native subagent form the driver routes. The tool call that started the
//! child is folded into the child's card. A call no child update answers
//! stays the card itself.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde_json::{json, Value};

use super::turns::shells::{self, Shell};
use super::{is_open, object, text, Asked, Ctx, Out, Role, Stage};
use crate::acp::subagents::opencode::CHILD_META;
use crate::acp::vendor::shared;
use crate::logging::redact_session_id as short;

#[path = "children_asks.rs"]
mod asks;
#[path = "children_calls.rs"]
mod calls;

use calls::Launch;

pub(super) const CAPABILITY: &str = "opencode/child-session-updates";
pub(super) const METHOD: &str = "opencode/session/child_update";
pub(super) const META: &str = "opencode/child-session";

/// How long a child that waits on its own children may take to wake.
const WAKE: Duration = Duration::from_secs(5);
/// How long a stopped child may take to say so.
const STOP: Duration = Duration::from_secs(4);
/// Longest result kept, in bytes.
const MAX_RESULT: usize = 16 * 1024;
const MAX_CHILDREN: usize = 512;

thread_local! {
    /// The tracker of the `Children` stage just built, for the `Turns` stage
    /// built right after it.
    static BUILT: RefCell<Option<Shared>> = const { RefCell::new(None) };
}

pub(super) type Shared = Arc<Mutex<Tracker>>;

/// The tracker the `Children` stage of this adapter uses.
pub(super) fn shared() -> Shared {
    BUILT
        .with(|built| built.borrow_mut().take())
        .unwrap_or_default()
}

pub(super) struct Children(Shared);

impl Default for Children {
    fn default() -> Self {
        let shared = Shared::default();
        BUILT.with(|built| *built.borrow_mut() = Some(shared.clone()));
        Self(shared)
    }
}

#[derive(Default)]
pub(super) struct Tracker {
    /// OpenCode reports children on their own channel.
    native: bool,
    /// The chat shows cards. A headless run shows none.
    shown: bool,
    stoppable: bool,
    /// Children OpenCode reports, by child session.
    kids: HashMap<String, Kid>,
    launches: Vec<Launch>,
    /// Open requests of children: request id to child.
    asks: HashMap<String, String>,
    /// `session/close` requests of this stage.
    closing: Vec<Value>,
    shells: Vec<Shell>,
    polled: Option<Instant>,
    /// What happened in each chat since the `Turns` stage looked.
    news: HashMap<String, News>,
    /// Children known from a launch call only.
    unseen: HashMap<String, calls::Unseen>,
}

/// What the children of one chat did.
#[derive(Default, Debug)]
pub(super) struct News {
    pub started: usize,
    /// Children of the chat itself that ended: the chat wakes for each.
    pub ended: usize,
}

struct Kid {
    root: String,
    /// The session that started it.
    parent: String,
    /// The session the driver knows the current run by.
    wire: String,
    /// The session that card hangs under.
    under: String,
    runs: u32,
    title: String,
    order: u64,
    /// OpenCode runs it.
    active: bool,
    /// The card shows it running.
    open: bool,
    /// It ended while its own work goes on. Set when that work ended.
    held: bool,
    wake_by: Option<Instant>,
    stop_by: Option<Instant>,
    asks: usize,
    result: String,
    /// A tool call came after `result`.
    stale: bool,
    message: String,
    joined: bool,
}

impl Stage for Children {
    fn initialize(&mut self, _ctx: &mut Ctx, params: &mut Value) {
        let caps = object(params, "clientCapabilities");
        let meta = caps.entry("_meta").or_insert_with(|| json!({}));
        if !meta.is_object() {
            *meta = json!({});
        }
        meta[CAPABILITY] = json!(true);
    }

    fn initialized(&mut self, ctx: &mut Ctx, _result: &mut Value) {
        let caps = &ctx.init["agentCapabilities"];
        let mut t = self.0.lock();
        t.native = caps["_meta"][CAPABILITY] == json!(true);
        t.shown = ctx.launch.role != Role::Headless;
        t.stoppable = caps["sessionCapabilities"]["close"].is_object();
        log::info!(
            "[acp-opencode] child updates {}",
            if t.native { "on" } else { "not offered" }
        );
    }

    fn host(&mut self, ctx: &mut Ctx, out: &mut Out, method: &str, frame: Value) -> Option<Value> {
        let session = text(&frame["params"], "sessionId")
            .unwrap_or_default()
            .to_string();
        let mut t = self.0.lock();
        match method {
            "session/cancel" => {
                if let Some(child) = t.by_wire(&session) {
                    t.stop(ctx, out, &child);
                    return None;
                }
            }
            "session/close" | "session/delete" => t.forget(&session),
            m if is_open(m) && !session.is_empty() => t.lost(ctx, out, &session),
            _ => {}
        }
        Some(frame)
    }

    fn replied(
        &mut self,
        _ctx: &mut Ctx,
        out: &mut Out,
        asked: &Asked,
        frame: Value,
    ) -> Option<Value> {
        if asked.method == "session/prompt" {
            self.0.lock().release_all(out, &asked.session);
        }
        Some(frame)
    }

    fn own_reply(&mut self, _ctx: &mut Ctx, _out: &mut Out, frame: &Value) -> bool {
        let mut t = self.0.lock();
        let Some(at) = t.closing.iter().position(|id| *id == frame["id"]) else {
            return false;
        };
        t.closing.remove(at);
        if frame.get("error").is_some() {
            log::warn!("[acp-opencode] OpenCode refused to stop a child");
        }
        true
    }

    fn update(
        &mut self,
        ctx: &mut Ctx,
        out: &mut Out,
        session: &str,
        frame: Value,
    ) -> Option<Value> {
        self.0.lock().root_update(ctx, out, session, frame)
    }

    fn request(
        &mut self,
        ctx: &mut Ctx,
        out: &mut Out,
        method: &str,
        frame: Value,
    ) -> Option<Value> {
        Some(self.0.lock().request(ctx, out, method, frame))
    }

    fn answered(&mut self, _ctx: &mut Ctx, out: &mut Out, frame: Value) -> Option<Value> {
        self.0.lock().answered(out, &frame["id"]);
        Some(frame)
    }

    fn notified(
        &mut self,
        ctx: &mut Ctx,
        out: &mut Out,
        method: &str,
        frame: Value,
    ) -> Option<Value> {
        let mut t = self.0.lock();
        match method {
            METHOD => {
                t.notified(ctx, out, &frame["params"]);
                None
            }
            "$/cancel_request" => {
                t.answered(out, &frame["params"]["requestId"]);
                Some(frame)
            }
            _ => Some(frame),
        }
    }

    fn deadline(&self) -> Option<Instant> {
        let t = self.0.lock();
        t.kids
            .values()
            .flat_map(|kid| [kid.wake_by, kid.stop_by])
            .flatten()
            .chain(t.polled)
            .min()
    }

    fn tick(&mut self, ctx: &mut Ctx, out: &mut Out) {
        self.0.lock().tick(ctx, out);
    }
}

impl Tracker {
    pub(super) fn news(&mut self, root: &str) -> News {
        self.news.remove(root).unwrap_or_default()
    }

    fn tell(&mut self, root: &str) -> &mut News {
        self.news.entry(root.to_string()).or_default()
    }

    fn by_wire(&self, wire: &str) -> Option<String> {
        self.kids
            .iter()
            .find(|(_, kid)| kid.wire == wire)
            .map(|(id, _)| id.clone())
    }

    fn count(&self, ctx: &mut Ctx, root: &str) {
        let running = self
            .kids
            .values()
            .filter(|k| k.root == root && k.open)
            .count();
        if let Some(chat) = ctx.chats.get_mut(root) {
            chat.children = running;
        }
    }

    fn notified(&mut self, ctx: &mut Ctx, out: &mut Out, params: &Value) {
        let (Some(root), Some(child)) = (
            text(params, "rootSessionId"),
            text(params, "childSessionId"),
        ) else {
            log::warn!("[acp-opencode] a child update names no session; dropped");
            return;
        };
        if child == root || !ctx.chats.contains_key(root) {
            return;
        }
        let parent = text(params, "parentSessionId").unwrap_or(root);
        ctx.adopt(child, root);
        let title = text(params, "title").unwrap_or_default();
        match (text(params, "type"), text(params, "status")) {
            (Some("status"), Some("created" | "running")) => {
                self.runs(ctx, out, root, parent, child, title)
            }
            (Some("status"), Some(status)) => {
                let error =
                    text(&params["error"], "message").or_else(|| text(&params["error"], "type"));
                self.ends(ctx, out, child, status, error);
            }
            (Some("update"), _) if params["update"].is_object() => {
                if !self.kids.contains_key(child) {
                    self.runs(ctx, out, root, parent, child, title);
                }
                self.child_update(ctx, out, child, params["update"].clone());
            }
            _ => log::debug!("[acp-opencode] unknown child update; dropped"),
        }
    }

    /// The session a card of a child of `parent` hangs under.
    fn under(&self, root: &str, parent: &str) -> String {
        self.kids
            .get(parent)
            .map_or_else(|| root.to_string(), |kid| kid.wire.clone())
    }

    fn runs(
        &mut self,
        ctx: &mut Ctx,
        out: &mut Out,
        root: &str,
        parent: &str,
        child: &str,
        title: &str,
    ) {
        if self.kids.get(child).is_some_and(|kid| !kid.open) {
            if let Some(input) = self.follow_up(child) {
                self.card(ctx, out, root, parent, child, title, Some(input), true);
                return;
            }
        }
        if let Some(kid) = self.kids.get_mut(child) {
            kid.active = true;
            kid.held = false;
            kid.wake_by = None;
            if kid.open {
                return;
            }
            // It woke by itself: the same card runs again.
            kid.open = true;
            kid.stale = true;
            kid.stop_by = None;
            let (under, wire, root) = (kid.under.clone(), kid.wire.clone(), kid.root.clone());
            self.show(out, &under, &wire, json!({ "state": "running" }));
            self.tell(&root).started += 1;
            self.count(ctx, &root);
            return;
        }
        let launch = self.claim(parent, child, title);
        self.card(ctx, out, root, parent, child, title, launch, true);
    }

    #[allow(clippy::too_many_arguments)]
    fn card(
        &mut self,
        ctx: &mut Ctx,
        out: &mut Out,
        root: &str,
        parent: &str,
        child: &str,
        title: &str,
        launch: Option<Value>,
        active: bool,
    ) {
        self.evict();
        let runs = self.kids.get(child).map_or(1, |kid| kid.runs + 1);
        let wire = if runs == 1 {
            child.to_string()
        } else {
            format!("{child}.{runs}")
        };
        if runs > 1 {
            ctx.adopt(&wire, root);
        }
        let under = self.under(root, parent);
        let input = launch.clone().unwrap_or_default();
        let shown = text(&input, "description")
            .or(Some(title).filter(|t| !t.is_empty()))
            .or_else(|| text(&input, "agent"))
            .unwrap_or("Subagent")
            .to_string();
        if self.shown {
            let mut update = json!({
                "sessionUpdate": "subagent_update",
                "sessionId": wire,
                "title": shown,
                "state": { "state": "running" },
                "capabilities": if self.stoppable { json!({ "cancel": {} }) } else { json!({}) },
            });
            update["_meta"] = json!({ CHILD_META: facts(&input) });
            out.update(&under, update);
        }
        log::info!(
            "[acp-opencode] child {} of {} runs",
            short(child),
            short(root)
        );
        let order = self.kids.values().map(|k| k.order + 1).max().unwrap_or(0);
        self.kids.insert(
            child.to_string(),
            Kid {
                root: root.to_string(),
                parent: parent.to_string(),
                wire,
                under,
                runs,
                title: title.to_string(),
                order,
                active,
                open: true,
                held: false,
                wake_by: None,
                stop_by: None,
                asks: 0,
                result: String::new(),
                stale: false,
                message: String::new(),
                joined: launch.is_some(),
            },
        );
        self.tell(root).started += 1;
        self.count(ctx, root);
    }

    fn evict(&mut self) {
        if self.kids.len() < MAX_CHILDREN {
            return;
        }
        let oldest = self
            .kids
            .iter()
            .filter(|(_, kid)| !kid.open)
            .min_by_key(|(_, kid)| kid.order)
            .map(|(id, _)| id.clone());
        if let Some(id) = oldest {
            self.kids.remove(&id);
        }
    }

    fn show(&self, out: &mut Out, under: &str, wire: &str, state: Value) {
        if self.shown {
            shared::settle(out, under, wire, state);
        }
    }

    fn child_update(&mut self, ctx: &mut Ctx, out: &mut Out, child: &str, mut update: Value) {
        let Some(kid) = self.kids.get_mut(child) else {
            return;
        };
        let kind = text(&update, "sessionUpdate")
            .unwrap_or_default()
            .to_string();
        match kind.as_str() {
            "agent_message_chunk" => kid.said(&update),
            "agent_thought_chunk" => {}
            "tool_call" | "tool_call_update" => {
                if kind == "tool_call" {
                    kid.stale = true;
                }
                unprefix(&mut update, &kid.title);
                if let Some((id, pid)) = shells::launched(&update) {
                    let call = text(&update, "toolCallId").unwrap_or_default();
                    self.shells
                        .push(Shell::new(child, &kid.root, call, id, pid, ctx.now));
                    self.polled.get_or_insert(ctx.now + shells::POLL);
                }
            }
            // Retry and compaction of a child have no place in the chat.
            _ => return,
        }
        let Some(kid) = self.kids.get(child) else {
            return;
        };
        let wire = kid.wire.clone();
        let frame = super::note(
            "session/update",
            json!({ "sessionId": wire, "update": update }),
        );
        if let Some(frame) = self.launch_event(ctx, out, child, frame) {
            if self.shown {
                out.host.push(frame);
            }
        }
    }

    /// Whether work `child` started still runs.
    fn waits(&self, child: &str) -> bool {
        self.kids
            .values()
            .any(|kid| kid.parent == child && kid.open)
            || self.shells.iter().any(|shell| shell.session == child)
    }

    fn ends(
        &mut self,
        ctx: &mut Ctx,
        out: &mut Out,
        child: &str,
        status: &str,
        error: Option<&str>,
    ) {
        let waits = self.waits(child);
        let Some(kid) = self.kids.get_mut(child) else {
            return;
        };
        kid.active = false;
        if !kid.open {
            return;
        }
        if status == "completed" && waits && kid.stop_by.is_none() {
            // OpenCode holds the report until that work is done.
            kid.held = true;
            kid.wake_by = None;
            return;
        }
        let state = match status {
            "completed" => shared::ended("completed", None),
            "failed" => shared::ended("failed", error),
            "interrupted" => shared::ended("cancelled", None),
            _ => shared::ended("", None),
        };
        self.settle(ctx, out, child, state, true);
    }

    fn settle(&mut self, ctx: &mut Ctx, out: &mut Out, child: &str, state: Value, reports: bool) {
        let shown = self.shown;
        let Some(kid) = self.kids.get_mut(child).filter(|kid| kid.open) else {
            return;
        };
        kid.open = false;
        kid.active = false;
        kid.held = false;
        kid.wake_by = None;
        kid.stop_by = None;
        kid.asks = 0;
        let (root, parent) = (kid.root.clone(), kid.parent.clone());
        if shown {
            let result = kid.result.trim();
            if !result.is_empty() {
                out.update(
                    &kid.under,
                    json!({ "sessionUpdate": "session_message", "senderSessionId": kid.wire,
                        "recipientSessionId": kid.under,
                        "content": [{ "type": "text", "text": result }] }),
                );
            }
            shared::settle(out, &kid.under, &kid.wire, state);
        }
        self.asks.retain(|_, asker| asker != child);
        self.shells.retain(|shell| shell.session != child);
        if self.shells.is_empty() {
            self.polled = None;
        }
        log::info!(
            "[acp-opencode] child {} of {} ended",
            short(child),
            short(&root)
        );
        if reports {
            if parent == root {
                self.tell(&root).ended += 1;
            } else {
                self.freed(&parent, ctx.now);
            }
        }
        self.count(ctx, &root);
    }

    /// Work `parent` waited on ended.
    fn freed(&mut self, parent: &str, now: Instant) {
        if self.waits(parent) {
            return;
        }
        if let Some(kid) = self.kids.get_mut(parent).filter(|kid| kid.held) {
            kid.wake_by = Some(now + WAKE);
        }
    }

    fn tick(&mut self, ctx: &mut Ctx, out: &mut Out) {
        let now = ctx.now;
        if self.polled.is_some_and(|at| at <= now) {
            let (live, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut self.shells)
                .into_iter()
                .partition(Shell::alive);
            self.shells = live;
            self.polled = (!self.shells.is_empty()).then(|| now + shells::POLL);
            for shell in gone {
                self.freed(&shell.session, now);
            }
        }
        let due: Vec<(String, bool)> = self
            .kids
            .iter()
            .filter_map(|(id, kid)| {
                if kid.stop_by.is_some_and(|at| at <= now) {
                    Some((id.clone(), true))
                } else if kid.wake_by.is_some_and(|at| at <= now) {
                    Some((id.clone(), false))
                } else {
                    None
                }
            })
            .collect();
        for (id, stopped) in due {
            let state = shared::ended(if stopped { "cancelled" } else { "completed" }, None);
            self.settle(ctx, out, &id, state, true);
        }
    }

    /// Stop `child` and what it started. OpenCode ignores `session/cancel`
    /// for a child; `session/close` interrupts it.
    fn stop(&mut self, ctx: &mut Ctx, out: &mut Out, child: &str) {
        let mut tree = vec![child.to_string()];
        let mut at = 0;
        while at < tree.len() {
            let below: Vec<String> = self
                .kids
                .iter()
                .filter(|(_, kid)| kid.parent == tree[at] && kid.open)
                .map(|(id, _)| id.clone())
                .collect();
            tree.extend(below);
            at += 1;
        }
        log::info!(
            "[acp-opencode] stopping child {} ({} in all)",
            short(child),
            tree.len()
        );
        for id in tree.iter().rev() {
            let Some(kid) = self.kids.get_mut(id).filter(|kid| kid.open) else {
                continue;
            };
            kid.stop_by = Some(ctx.now + STOP);
            let request = ctx.ask(out, "session/close", json!({ "sessionId": id }));
            self.closing.push(request);
        }
    }

    /// Stop every child of `root`.
    pub(super) fn stop_all(&mut self, ctx: &mut Ctx, out: &mut Out, root: &str) {
        let top: Vec<String> = self
            .kids
            .iter()
            .filter(|(_, kid)| kid.root == root && kid.parent == root && kid.open)
            .map(|(id, _)| id.clone())
            .collect();
        for id in top {
            self.stop(ctx, out, &id);
        }
    }

    /// OpenCode no longer reports the children of `root`.
    pub(super) fn lost(&mut self, ctx: &mut Ctx, out: &mut Out, root: &str) {
        let mut gone: Vec<(u64, String)> = self
            .kids
            .iter()
            .filter(|(_, kid)| kid.root == root)
            .map(|(id, kid)| (kid.order, id.clone()))
            .collect();
        gone.sort();
        for (_, id) in gone.into_iter().rev() {
            if let Some(kid) = self.kids.get(&id) {
                let state = if kid.stop_by.is_some() {
                    shared::ended("cancelled", None)
                } else {
                    shared::ended("", None)
                };
                self.settle(ctx, out, &id, state, false);
            }
            self.kids.remove(&id);
        }
        self.forget(root);
        self.count(ctx, root);
    }

    fn forget(&mut self, root: &str) {
        self.kids.retain(|_, kid| kid.root != root);
        let kids = &self.kids;
        self.asks.retain(|_, child| kids.contains_key(child));
        self.launches.retain(|launch| launch.root != root);
        self.shells.retain(|shell| shell.root != root);
        if self.shells.is_empty() {
            self.polled = None;
        }
        self.unseen.retain(|_, unseen| unseen.root != root);
        self.news.remove(root);
    }
}

impl Kid {
    fn said(&mut self, update: &Value) {
        let Some(words) = update["content"]["text"].as_str() else {
            return;
        };
        let message = text(update, "messageId").unwrap_or_default();
        if self.stale {
            self.result.clear();
            self.stale = false;
        } else if !self.result.is_empty() && message != self.message {
            self.result.push_str("\n\n");
        }
        self.message = message.to_string();
        if self.result.len() + words.len() <= MAX_RESULT {
            self.result.push_str(words);
        }
    }
}

/// What the launch call says of its child.
fn facts(input: &Value) -> Value {
    let mut facts = json!({});
    for (from, to) in [
        ("agent", "role"),
        ("subagent_type", "role"),
        ("prompt", "prompt"),
        ("model", "model"),
    ] {
        if let Some(value) = text(input, from) {
            facts[to] = json!(value);
        }
    }
    facts
}

/// Drop the `<child title>: ` OpenCode puts before a child's tool titles.
fn unprefix(update: &mut Value, title: &str) {
    if title.is_empty() {
        return;
    }
    let bare = text(update, "title")
        .and_then(|t| t.strip_prefix(title))
        .and_then(|t| t.strip_prefix(": "))
        .filter(|t| !t.is_empty())
        .map(str::to_string);
    if let Some(bare) = bare {
        update["title"] = json!(bare);
    }
}

#[cfg(test)]
#[path = "children_tests.rs"]
mod tests;
