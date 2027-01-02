//! The `subagent` tool calls that start children.

use std::time::Instant;

use serde_json::{json, Value};

use super::{facts, unprefix, Tracker, CHILD_META, META};
use crate::acp::vendor::opencode::{list, object, text, text_content, Ctx, Out};

/// What a card says in place of OpenCode's launch receipt, which speaks to
/// the model.
pub(super) const RECEIPT: &str = "Started in the background. The result comes later in this chat.";
const REPLAYED: &str = "Ran in the background.";

/// One `subagent` call.
pub(super) struct Launch {
    pub(super) root: String,
    /// The session that made the call.
    session: String,
    call: String,
    input: Value,
    /// Frames kept back until the child shows.
    frames: Vec<Value>,
    /// The child this call was matched with.
    child: Option<String>,
}

impl Launch {
    fn new(root: &str, session: &str, call: &str) -> Self {
        Self {
            root: root.to_string(),
            session: session.to_string(),
            call: call.to_string(),
            input: Value::Null,
            frames: Vec::new(),
            child: None,
        }
    }
}

/// A child known from its launch call only.
pub(super) struct Unseen {
    pub(super) root: String,
    /// The launch call, when it is the card.
    call: Option<String>,
    /// When it was launched, while a follow-up is owed.
    owed: Option<Instant>,
}

fn is_tool(update: &Value) -> bool {
    matches!(
        text(update, "sessionUpdate"),
        Some("tool_call" | "tool_call_update")
    )
}

fn is_launch(update: &Value) -> bool {
    if let Some(name) = text(update, "name") {
        return matches!(name.to_ascii_lowercase().as_str(), "subagent" | "task");
    }
    let input = &update["rawInput"];
    text(update, "kind") == Some("think")
        && text(input, "prompt").is_some()
        && (text(input, "agent").is_some() || text(input, "subagent_type").is_some())
}

/// The child a launch call names, and whether it left that child running.
fn outcome(update: &Value) -> (Option<String>, bool) {
    let meta = &update["rawOutput"]["metadata"];
    let child = text(meta, "sessionID").or_else(|| text(meta, "sessionId"));
    let running = child.is_some()
        && text(meta, "status") == Some("running")
        && text(update, "status") == Some("completed");
    (child.map(str::to_string), running)
}

fn replace_receipt(update: &mut Value, with: &str) {
    if !list(update, "content").is_empty() {
        update["content"] = json!([text_content(with)]);
    }
}

impl Tracker {
    fn at(&self, session: &str, call: &str) -> Option<usize> {
        self.launches
            .iter()
            .position(|l| l.session == session && l.call == call)
    }

    pub(super) fn root_update(
        &mut self,
        ctx: &mut Ctx,
        out: &mut Out,
        session: &str,
        frame: Value,
    ) -> Option<Value> {
        let update = &frame["params"]["update"];
        if update["_meta"][META].is_object() {
            return self.projected(ctx, session, frame);
        }
        if !is_tool(update) {
            return Some(frame);
        }
        if ctx.chats.get(session).is_some_and(|chat| chat.replaying) {
            return Some(self.replayed(ctx, session, frame));
        }
        self.launch_event(ctx, out, session, frame)
    }

    fn replayed(&mut self, ctx: &mut Ctx, session: &str, mut frame: Value) -> Value {
        let update = &mut frame["params"]["update"];
        let call = text(update, "toolCallId").unwrap_or_default().to_string();
        let known = self.at(session, &call);
        if known.is_none() && !is_launch(update) {
            return frame;
        }
        let (child, running) = outcome(update);
        let done = matches!(text(update, "status"), Some("completed" | "failed"));
        match (known, done) {
            (None, false) => self.launches.push(Launch::new(session, session, &call)),
            (Some(at), true) => {
                self.launches.remove(at);
            }
            _ => {}
        }
        if let Some(child) = child.filter(|c| c != session) {
            ctx.adopt(&child, session);
        }
        if running {
            replace_receipt(update, REPLAYED);
        }
        frame
    }

    /// One tool event of `session`, a chat or a child.
    pub(super) fn launch_event(
        &mut self,
        ctx: &mut Ctx,
        out: &mut Out,
        session: &str,
        mut frame: Value,
    ) -> Option<Value> {
        let update = &frame["params"]["update"];
        let Some(call) = text(update, "toolCallId")
            .filter(|_| is_tool(update))
            .map(str::to_string)
        else {
            return Some(frame);
        };
        let at = match self.at(session, &call) {
            Some(at) => at,
            None if is_launch(update) => {
                self.launches
                    .push(Launch::new(&ctx.root(session), session, &call));
                self.launches.len() - 1
            }
            None => return Some(frame),
        };
        let done = matches!(text(update, "status"), Some("completed" | "failed"));
        let (child, running) = outcome(update);
        let launch = &mut self.launches[at];
        if update["rawInput"]
            .as_object()
            .is_some_and(|i| !i.is_empty())
        {
            launch.input = update["rawInput"].clone();
        }
        if running {
            replace_receipt(&mut frame["params"]["update"], RECEIPT);
        }
        if self.native {
            launch.frames.push(frame.clone());
        }
        if !done {
            return (!self.native).then_some(frame);
        }
        let launch = self.launches.remove(at);
        let child = child
            .or_else(|| launch.child.clone())
            .filter(|c| *c != launch.root);
        if let Some(child) = &child {
            ctx.adopt(child, &launch.root);
            if self.kids.contains_key(child) {
                self.join(ctx, out, child, &launch, running);
                return None;
            }
            if running {
                self.owe(ctx.now, &launch, child);
            }
        }
        if !self.native {
            return Some(frame);
        }
        self.pass(out, launch);
        None
    }

    fn pass(&self, out: &mut Out, launch: Launch) {
        if self.shown || launch.session == launch.root {
            out.host.extend(launch.frames);
        }
    }

    fn owe(&mut self, now: Instant, launch: &Launch, child: &str) {
        log::info!("[acp-opencode] no child updates for a launch; its call is the card");
        let top = launch.session == launch.root;
        self.unseen.insert(
            child.to_string(),
            Unseen {
                root: launch.root.clone(),
                call: top.then(|| launch.call.clone()),
                owed: top.then_some(now),
            },
        );
        if top {
            self.tell(&launch.root).started += 1;
        }
    }

    /// Children of `root` that were launched with no way to watch them.
    pub(in crate::acp::vendor::opencode) fn owed(&self, root: &str) -> Option<Instant> {
        self.unseen
            .values()
            .filter(|u| u.root == root)
            .filter_map(|u| u.owed)
            .max()
    }

    /// `root` did follow-up work: one unwatched child is taken as done.
    pub(in crate::acp::vendor::opencode) fn paid(&mut self, root: &str, all: bool) {
        let mut owed: Vec<&mut Unseen> = self
            .unseen
            .values_mut()
            .filter(|u| u.root == root && u.owed.is_some())
            .collect();
        owed.sort_by_key(|u| u.owed);
        let n = if all { owed.len() } else { 1 };
        for unseen in owed.into_iter().take(n) {
            unseen.owed = None;
        }
    }

    /// The input of the held call that most likely started `child`.
    pub(super) fn claim(&mut self, parent: &str, child: &str, title: &str) -> Option<Value> {
        let free: Vec<usize> = (0..self.launches.len())
            .filter(|&at| {
                let l = &self.launches[at];
                l.session == parent && l.child.is_none() && text(&l.input, "sessionID").is_none()
            })
            .collect();
        let exact = free.iter().copied().find(|&at| {
            !title.is_empty() && text(&self.launches[at].input, "description") == Some(title)
        });
        // Without a match only a lone candidate is safe to take.
        let at = exact.or(if free.len() == 1 { Some(free[0]) } else { None })?;
        let launch = &mut self.launches[at];
        launch.child = Some(child.to_string());
        Some(launch.input.clone())
    }

    /// The input of a held call that gives `child` more to do.
    pub(super) fn follow_up(&mut self, child: &str) -> Option<Value> {
        let launch = self
            .launches
            .iter_mut()
            .find(|l| l.child.is_none() && text(&l.input, "sessionID") == Some(child))?;
        launch.child = Some(child.to_string());
        Some(launch.input.clone())
    }

    fn join(&mut self, ctx: &mut Ctx, out: &mut Out, child: &str, launch: &Launch, running: bool) {
        let shown = self.shown;
        let Some(kid) = self.kids.get_mut(child) else {
            return;
        };
        let follow_up = text(&launch.input, "sessionID").is_some();
        if follow_up && running && !kid.open && launch.child.is_none() {
            // A new task for an idle child gets a card in this turn.
            let title = kid.title.clone();
            let input = Some(launch.input.clone());
            self.card(
                ctx,
                out,
                &launch.root,
                &launch.session,
                child,
                &title,
                input,
                false,
            );
            if let Some(kid) = self.kids.get_mut(child) {
                // It should start soon; if it never does, the card ends.
                kid.held = true;
                kid.wake_by = Some(ctx.now + super::WAKE);
            }
            return;
        }
        if kid.joined || follow_up {
            return;
        }
        kid.joined = true;
        if shown {
            let mut update = json!({ "sessionUpdate": "subagent_update", "sessionId": kid.wire,
                "_meta": { CHILD_META: facts(&launch.input) } });
            if let Some(title) = text(&launch.input, "description") {
                update["title"] = json!(title);
            }
            out.update(&kid.under, update);
        }
    }

    /// Show the calls of `root` that are still held when its prompt ends.
    pub(super) fn release_all(&mut self, out: &mut Out, root: &str) {
        let (now, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.launches)
            .into_iter()
            .partition(|l| l.session == root);
        self.launches = later;
        for launch in now {
            if launch.child.is_none() {
                self.pass(out, launch);
            }
        }
    }

    /// The input of a held call, for a request about it.
    pub(super) fn held_input(&self, session: &str, call: &str) -> Option<&Value> {
        let launch = &self.launches[self.at(session, call)?];
        launch.input.is_object().then_some(&launch.input)
    }

    /// Child traffic OpenCode sent on the chat's own session.
    fn projected(&mut self, ctx: &mut Ctx, session: &str, mut frame: Value) -> Option<Value> {
        let update = &mut frame["params"]["update"];
        let meta = update["_meta"][META].clone();
        let child = text(&meta, "id").filter(|c| *c != session)?;
        ctx.adopt(child, session);
        let kind = text(update, "sessionUpdate").unwrap_or_default();
        if !self.shown
            || !matches!(
                kind,
                "agent_message_chunk" | "agent_thought_chunk" | "tool_call" | "tool_call_update"
            )
        {
            return None;
        }
        let title = text(&meta, "title").unwrap_or_default();
        unprefix(update, title);
        if !self.unseen.contains_key(child) {
            let parent = text(&meta, "parentID").unwrap_or(session);
            let taken = |call: &str| {
                self.unseen
                    .values()
                    .any(|u| u.root == session && u.call.as_deref() == Some(call))
            };
            let call = self
                .launches
                .iter()
                .filter(|l| parent == session && l.session == session && !taken(&l.call))
                .find(|l| title.is_empty() || text(&l.input, "description") == Some(title))
                .map(|l| l.call.clone());
            self.unseen.insert(
                child.to_string(),
                Unseen {
                    root: session.to_string(),
                    call,
                    owed: None,
                },
            );
        }
        let call = self.unseen.get(child)?.call.clone()?;
        object(update, "_meta").insert("claudeCode".into(), json!({ "parentToolUseId": call }));
        Some(frame)
    }
}
