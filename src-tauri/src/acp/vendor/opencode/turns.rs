//! Turns. OpenCode works outside ACP prompts: after it answered a slash
//! command, and when background work reports back. This stage holds a
//! command's turn open until that work is done, tells the driver when other
//! such work ends, stops it, and tracks background shells. A run that ends
//! with its prompt also waits for its children and shells.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::children::{self, Shared};
use super::commands::{visible, Slash};
use super::{is_open, notice, signal, tell, text, Asked, Ctx, Kind, Out, Role, Stage};
use crate::acp::session_trace;
use crate::logging::redact_session_id as short;

#[path = "turns_goal.rs"]
mod goal;
#[path = "turns_shells.rs"]
pub(super) mod shells;
#[path = "turns_stop.rs"]
mod stop;
pub(super) use stop::is_direct;
#[path = "turns_watch.rs"]
mod watch;

use shells::Shell;
use stop::Stop;
use watch::{Seen, Sign, Times, Watch};

/// How the id of the trace before follow-up work starts, after its kind.
pub(super) const FOLLOW_UP: &str = "followup-";

/// Longest a run waits for background work after its prompt.
const RUN_LIMIT: Duration = Duration::from_secs(30 * 60);
const HEADLESS_LIMIT: Duration = Duration::from_secs(5 * 60);
/// Longest a run waits for one background shell: a dev server never ends.
const SHELL_LIMIT: Duration = Duration::from_secs(10 * 60);
/// Longest a run waits for a child it cannot watch.
const UNSEEN_LIMIT: Duration = Duration::from_secs(2 * 60);

pub(super) struct Turns {
    kids: Shared,
    times: Times,
    role: Role,
    /// The steer probe works.
    probing: bool,
    /// OpenCode forwards the work of a command (2.7 and later).
    forwards: bool,
    can_stop: bool,
    chats: HashMap<String, Turn>,
    /// Params of opens under way, as the stages before this one left them.
    opening: HashMap<String, Value>,
    /// Requests of this stage, by id.
    own: HashMap<String, Own>,
    shells: Vec<Shell>,
    polled: Option<Instant>,
}

enum Own {
    Probe(String),
    Close(String),
    Resume(String),
}

#[derive(Default)]
struct Turn {
    open: Value,
    /// A prompt reached OpenCode since the session was attached.
    prompted: bool,
    sent: Option<Sent>,
    held: Option<Held>,
    watch: Option<Watch>,
    /// The driver was told that work goes on outside a turn.
    working: bool,
    /// The work came out of a goal turn.
    handed: bool,
    /// The follow-up marker of this stretch is out.
    marked: bool,
    /// Open tool calls of the root session.
    calls: Vec<String>,
    asks: Vec<Value>,
    stop: Option<Stop>,
    /// The last message of the root, and whether the next needs a gap.
    said: bool,
    gap: bool,
    /// Background work ended during the ACP prompt.
    woke: bool,
}

struct Sent {
    command: Option<Command>,
    cancelled: bool,
    /// What came before the reply.
    early: Vec<Sign>,
    /// Work that went on when a goal command came.
    carried: Option<Watch>,
}

struct Command {
    name: String,
    /// It gives no output by design.
    quiet: bool,
    /// A built-in command that always prompts the model.
    prompts: bool,
}

struct Held {
    reply: Value,
    command: Option<Command>,
    /// A run waits for background work until then.
    limit: Option<Instant>,
    /// When to look at that work again, or to let a goal turn go.
    check: Option<Instant>,
}

impl Default for Turns {
    fn default() -> Self {
        Self {
            kids: children::shared(),
            times: Times::default(),
            role: Role::Chat,
            probing: false,
            forwards: false,
            can_stop: false,
            chats: HashMap::new(),
            opening: HashMap::new(),
            own: HashMap::new(),
            shells: Vec::new(),
            polled: None,
        }
    }
}

/// `(major, minor)` of an OpenCode version.
fn version(of: &str) -> (u64, u64) {
    let mut parts = of
        .trim()
        .trim_start_matches('v')
        .split(['.', '-', '+'])
        .map(|p| p.parse().unwrap_or(0));
    (parts.next().unwrap_or(0), parts.next().unwrap_or(0))
}

fn command_of(ctx: &Ctx, session: &str, prompt: &Value) -> Option<Command> {
    let Slash::Command(name) = ctx.chats.get(session)?.slash(prompt)? else {
        return None;
    };
    let words = visible(prompt);
    let args = words
        .trim()
        .split_once(char::is_whitespace)
        .map_or("", |(_, a)| a.trim());
    let args = args.trim_matches(['"', '\'']).to_ascii_lowercase();
    let quiet = name == "goal" && matches!(args.as_str(), "" | "pause" | "clear");
    let prompts = !quiet && matches!(name.as_str(), "init" | "review" | "goal" | "automation");
    Some(Command {
        name,
        quiet,
        prompts,
    })
}

impl Stage for Turns {
    fn initialized(&mut self, ctx: &mut Ctx, _result: &mut Value) {
        let v = version(&ctx.version);
        self.role = ctx.launch.role;
        self.forwards = v >= (2, 7);
        // The probe rests on how OpenCode 2 reads a steer.
        self.probing = v.0 == 2 && ctx.init["_meta"]["steering"]["supported"] == json!(true);
        let caps = &ctx.init["agentCapabilities"]["sessionCapabilities"];
        self.can_stop = caps["close"].is_object() && caps["resume"].is_object();
    }

    fn host(&mut self, ctx: &mut Ctx, out: &mut Out, method: &str, frame: Value) -> Option<Value> {
        let session = text(&frame["params"], "sessionId")
            .unwrap_or_default()
            .to_string();
        if let Some(stop) = self.chats.get_mut(&session).and_then(|t| t.stop.as_mut()) {
            stop.queue(out, method, frame);
            return None;
        }
        self.take(ctx, out, method, &session, frame)
    }

    fn replied(
        &mut self,
        ctx: &mut Ctx,
        out: &mut Out,
        asked: &Asked,
        frame: Value,
    ) -> Option<Value> {
        let method = asked.method.as_str();
        if is_open(method) || method == "session/fork" {
            let params = self.opening.remove(&frame["id"].to_string());
            if frame.get("error").is_none() {
                let session = text(&frame["result"], "sessionId")
                    .unwrap_or(&asked.session)
                    .to_string();
                let turn = self.chats.entry(session).or_default();
                turn.open = params.unwrap_or_else(|| asked.params.clone());
                turn.prompted = false;
            }
            return Some(frame);
        }
        if method != "session/prompt" {
            return Some(frame);
        }
        let session = asked.session.as_str();
        self.hear(ctx, session);
        let pending = self.role != Role::Chat && self.pending(ctx, session);
        let Some(turn) = self.chats.get_mut(session) else {
            return Some(frame);
        };
        let Some(mut sent) = turn.sent.take() else {
            return Some(frame);
        };
        turn.asks.clear();
        let woke = std::mem::take(&mut turn.woke);
        let Some(reason) = text(&frame["result"], "stopReason") else {
            if let Some(watch) = sent.carried.take().filter(|_| !sent.cancelled) {
                self.carry_on(ctx, out, session, watch, sent.early);
            } else {
                turn.calls.clear();
            }
            return Some(frame);
        };
        // A reply with usage means the command ran inside the prompt.
        let command = sent
            .command
            .take()
            .filter(|_| reason == "end_turn" && frame["result"]["usage"].is_null());
        if sent.cancelled || reason == "cancelled" {
            turn.calls.clear();
            if command.is_some() && self.can_stop {
                self.interrupt(ctx, out, session, Some(frame));
                return None;
            }
            return Some(frame);
        }
        let now = ctx.now;
        let limit = match self.role {
            Role::Chat => None,
            Role::Orchestrated => Some(now + RUN_LIMIT),
            Role::Headless => Some(now + HEADLESS_LIMIT),
        };
        let command = command.filter(|c| self.forwards || (self.probing && !c.quiet));
        let command = match command {
            Some(command) if goal::brief(self.role, &command) => {
                return self.goal(ctx, out, session, command, sent, frame);
            }
            other => other,
        };
        if let Some(command) = &command {
            let mut watch = Watch::new(now, &self.times, self.probing, true);
            if command.quiet || !self.forwards {
                watch.expect_none();
            }
            for sign in sent.early {
                watch.saw(sign, now, &self.times);
            }
            turn.watch = Some(watch);
            log::info!(
                "[acp-opencode] holding the turn of {} for its command",
                short(session)
            );
        } else {
            turn.calls.clear();
        }
        if command.is_none() && limit.is_none() {
            if woke {
                self.expect(ctx, session);
            }
            return Some(frame);
        }
        if command.is_none() {
            if !woke && !pending {
                return Some(frame);
            }
            log::info!(
                "[acp-opencode] holding the run in {} for its background work",
                short(session)
            );
        }
        turn.gap = turn.said;
        let follows = command.is_none() && woke;
        turn.held = Some(Held {
            reply: frame,
            command,
            limit,
            check: None,
        });
        if follows {
            self.expect(ctx, session);
        }
        self.step(ctx, out, session);
        None
    }

    fn own_reply(&mut self, ctx: &mut Ctx, out: &mut Out, frame: &Value) -> bool {
        let Some(own) = self.own.remove(&frame["id"].to_string()) else {
            return false;
        };
        match own {
            Own::Probe(session) => {
                let current = self.chats.get(&session).and_then(|t| t.watch.as_ref());
                if !current.is_some_and(|w| w.asks(&frame["id"])) {
                    return true;
                }
                let seen = watch::read_probe(frame);
                if seen == Seen::Unknown {
                    log::warn!("[acp-opencode] the activity probe got an unknown answer; using quiet periods");
                    self.probing = false;
                }
                if let Some(watch) = self.chats.get_mut(&session).and_then(|t| t.watch.as_mut()) {
                    watch.answer(seen, ctx.now, &self.times);
                }
                self.step(ctx, out, &session);
            }
            Own::Close(session) => self.closed(ctx, out, &session, frame),
            Own::Resume(session) => self.resumed(ctx, out, &session, frame),
        }
        true
    }

    fn update(
        &mut self,
        ctx: &mut Ctx,
        out: &mut Out,
        session: &str,
        mut frame: Value,
    ) -> Option<Value> {
        self.hear(ctx, &ctx.root(session));
        let update = &frame["params"]["update"];
        if ctx.roots.contains_key(session)
            || matches!(
                text(update, "sessionUpdate"),
                Some("subagent_update" | "session_message")
            )
            || update["_meta"].get(children::META).is_some()
        {
            return Some(frame);
        }
        if ctx.chats.get(session).is_none_or(|chat| chat.replaying) {
            return Some(frame);
        }
        let Some(turn) = self.chats.get_mut(session) else {
            return Some(frame);
        };
        let sign = Sign::of(update);
        if turn.stop.is_some() {
            return (!sign.works() && sign != Sign::Settled).then_some(frame);
        }
        let call = text(update, "toolCallId").map(str::to_string);
        let mut sign = sign;
        if let Some(call) = &call {
            let known = turn.calls.iter().position(|c| c == call);
            let created = text(update, "sessionUpdate") == Some("tool_call");
            match (text(update, "status"), known) {
                (Some("completed" | "failed"), Some(at)) => {
                    turn.calls.remove(at);
                }
                (Some("completed" | "failed"), None) if !created => sign = Sign::None,
                (None, None) if !created => sign = Sign::None,
                (Some("completed" | "failed"), None) | (_, Some(_)) => {}
                (_, None) => turn.calls.push(call.clone()),
            }
        }
        if sign == Sign::Text {
            if std::mem::take(&mut turn.gap) && self.role == Role::Orchestrated {
                let words = format!(
                    "\n\n{}",
                    update["content"]["text"].as_str().unwrap_or_default()
                );
                frame["params"]["update"]["content"]["text"] = json!(words);
            }
            turn.said = true;
        }
        let now = ctx.now;
        if let Some(sent) = &mut turn.sent {
            if sent.command.is_some() && sign != Sign::None {
                sent.early.push(sign);
            }
            if sign.works() {
                turn.woke = false;
            }
        } else if turn.prompted {
            if turn.watch.is_none() && sign.works() {
                turn.watch = Some(Watch::new(now, &self.times, self.probing, false));
                turn.marked = false;
            }
            if let Some(watch) = &mut turn.watch {
                if sign.works()
                    && !watch.output
                    && turn.held.as_ref().is_none_or(|h| h.command.is_none())
                {
                    self.kids.lock().paid(session, false);
                }
                watch.saw(sign, now, &self.times);
            }
            if sign.works() && self.goal_due(ctx, session) {
                self.hand_over(ctx, out, session);
            }
            let Some(turn) = self.chats.get_mut(session) else {
                return Some(frame);
            };
            if sign.works() && turn.held.is_none() {
                if !turn.marked
                    && self.role == Role::Chat
                    && matches!(sign, Sign::Text | Sign::Thought | Sign::Tool)
                {
                    turn.marked = true;
                    let id = session_trace::id(
                        Kind::Info,
                        &format!("{FOLLOW_UP}{}", uuid::Uuid::new_v4().simple()),
                    );
                    let trace = session_trace::carrier(&id, "Follow-up", "", false, false);
                    signal(out, session, json!({ "trace": trace }));
                }
                self.working(ctx, out, session, true);
            }
        }
        if let (Some(call), Some((id, pid))) = (call, shells::launched(&frame["params"]["update"]))
        {
            let shell = Shell::new(session, session, &call, id, pid, now);
            log::info!(
                "[acp-opencode] tracking a background shell of {}",
                short(session)
            );
            if self.role == Role::Chat {
                shell.mark(&mut frame["params"]["update"]);
            }
            self.shells.push(shell);
            self.polled.get_or_insert(now + shells::POLL);
            self.count(ctx, session);
        }
        Some(frame)
    }

    fn request(
        &mut self,
        _ctx: &mut Ctx,
        _out: &mut Out,
        _method: &str,
        frame: Value,
    ) -> Option<Value> {
        let session = text(&frame["params"], "sessionId").unwrap_or_default();
        if let Some(turn) = self.chats.get_mut(session) {
            turn.asks.push(frame["id"].clone());
        }
        Some(frame)
    }

    fn answered(&mut self, _ctx: &mut Ctx, _out: &mut Out, frame: Value) -> Option<Value> {
        for turn in self.chats.values_mut() {
            turn.asks.retain(|id| *id != frame["id"]);
        }
        Some(frame)
    }

    fn notified(
        &mut self,
        _ctx: &mut Ctx,
        _out: &mut Out,
        method: &str,
        frame: Value,
    ) -> Option<Value> {
        if method == "$/cancel_request" {
            for turn in self.chats.values_mut() {
                turn.asks.retain(|id| *id != frame["params"]["requestId"]);
            }
        }
        Some(frame)
    }

    fn deadline(&self) -> Option<Instant> {
        let mut next = self.polled;
        let mut at = |t: Option<Instant>| {
            if let Some(t) = t {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        };
        for turn in self.chats.values() {
            if let Some(watch) = &turn.watch {
                at(Some(watch.deadline(
                    &self.times,
                    self.probing,
                    turn.blocked(),
                )));
            }
            if let Some(held) = &turn.held {
                at(held.check);
            }
            at(turn.stop.as_ref().map(Stop::deadline));
        }
        next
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
                log::info!(
                    "[acp-opencode] a background shell of {} ended",
                    short(&shell.root)
                );
                if self.role == Role::Chat {
                    out.update(&shell.root, shell.exit());
                }
                self.count(ctx, &shell.root);
                self.woke(ctx, &shell.root);
            }
        }
        let sessions: Vec<String> = self.chats.keys().cloned().collect();
        for session in sessions {
            self.hear(ctx, &session);
            self.stop_due(ctx, out, &session);
            self.step(ctx, out, &session);
        }
    }
}

impl Turn {
    fn blocked(&self) -> bool {
        !self.calls.is_empty() || !self.asks.is_empty()
    }
}

impl Turns {
    fn take(
        &mut self,
        ctx: &mut Ctx,
        out: &mut Out,
        method: &str,
        session: &str,
        frame: Value,
    ) -> Option<Value> {
        match method {
            m if is_open(m) || m == "session/fork" => {
                self.opening
                    .insert(frame["id"].to_string(), frame["params"].clone());
            }
            "session/prompt" => {
                let command = command_of(ctx, session, &frame["params"]["prompt"]);
                self.kids.lock().news(session);
                let brief = command.as_ref().is_some_and(|c| goal::brief(self.role, c));
                let turn = self.chats.entry(session.to_string()).or_default();
                turn.prompted = true;
                let carried = turn.watch.take().filter(|_| brief && turn.working);
                if carried.is_none() {
                    turn.calls.clear();
                }
                turn.sent = Some(Sent {
                    command,
                    cancelled: false,
                    early: Vec::new(),
                    carried,
                });
                turn.working = false;
                turn.handed = false;
                turn.marked = false;
                turn.said = false;
                turn.gap = false;
                turn.woke = false;
                turn.asks.clear();
                if let Some(chat) = ctx.chats.get_mut(session) {
                    chat.working = false;
                }
            }
            "session/cancel" => return self.cancel(ctx, out, session, frame),
            watch::STEER => {
                if let Some(watch) = self.chats.get_mut(session).and_then(|t| t.watch.as_mut()) {
                    watch.nudged(ctx.now, &self.times);
                }
            }
            "session/close" | "session/delete" => {
                self.chats.remove(session);
                self.shells.retain(|shell| shell.root != session);
                if self.shells.is_empty() {
                    self.polled = None;
                }
            }
            _ => {}
        }
        Some(frame)
    }

    fn count(&self, ctx: &mut Ctx, session: &str) {
        if let Some(chat) = ctx.chats.get_mut(session) {
            chat.shells = self.shells.iter().filter(|s| s.root == session).count();
        }
    }

    /// Take in what the children of `session` did.
    fn hear(&mut self, ctx: &mut Ctx, session: &str) {
        let news = self.kids.lock().news(session);
        let Some(turn) = self.chats.get_mut(session) else {
            return;
        };
        if news.started > 0 {
            if let Some(sent) = turn.sent.as_mut().filter(|s| s.command.is_some()) {
                sent.early.push(Sign::Effect);
            }
            if let Some(watch) = &mut turn.watch {
                watch.saw(Sign::Effect, ctx.now, &self.times);
                watch.expect_none();
            }
        }
        if news.ended > 0 {
            self.woke(ctx, session);
        }
    }

    /// Background work of `session` ended, so OpenCode wakes the session.
    fn woke(&mut self, ctx: &Ctx, session: &str) {
        let Some(turn) = self.chats.get_mut(session) else {
            return;
        };
        if turn.sent.is_some() {
            turn.woke = true;
        } else if turn.prompted && turn.stop.is_none() {
            self.expect(ctx, session);
        }
    }

    fn expect(&mut self, ctx: &Ctx, session: &str) {
        let (times, probing) = (self.times, self.probing);
        let Some(turn) = self.chats.get_mut(session) else {
            return;
        };
        match &mut turn.watch {
            Some(watch) => watch.expect(ctx.now, &times, probing),
            None => {
                let mut watch = Watch::new(ctx.now, &times, probing, true);
                watch.expect(ctx.now, &times, probing);
                turn.watch = Some(watch);
                turn.marked = false;
            }
        }
    }

    fn working(&mut self, ctx: &mut Ctx, out: &mut Out, session: &str, on: bool) {
        let Some(turn) = self.chats.get_mut(session) else {
            return;
        };
        if turn.working == on {
            return;
        }
        turn.working = on;
        if let Some(chat) = ctx.chats.get_mut(session) {
            chat.working = on;
        }
        log::info!(
            "[acp-opencode] work outside a turn in {} {}",
            short(session),
            if on { "began" } else { "ended" }
        );
        if on {
            tell(out, session, "turns.working", json!({}));
        } else {
            if std::mem::take(&mut turn.handed) {
                tell(out, session, "turns.rests", json!({}));
            }
            signal(out, session, json!({ "ended": true }));
        }
    }

    /// Whether background work a run should wait for goes on.
    fn pending(&self, ctx: &Ctx, session: &str) -> bool {
        let now = ctx.now;
        ctx.chats.get(session).is_some_and(|chat| chat.children > 0)
            || self
                .shells
                .iter()
                .any(|s| s.root == session && now < s.since + SHELL_LIMIT)
            || self
                .kids
                .lock()
                .owed(session)
                .is_some_and(|at| now < at + UNSEEN_LIMIT)
    }

    /// Move the watch and the held turn of `session` on.
    fn step(&mut self, ctx: &mut Ctx, out: &mut Out, session: &str) {
        let now = ctx.now;
        let times = self.times;
        let pending = self.role != Role::Chat && self.pending(ctx, session);
        let Some(turn) = self.chats.get_mut(session) else {
            return;
        };
        let blocked = turn.blocked();
        let mut over = None;
        let mut busy = false;
        let mut beat = false;
        if let Some(watch) = &mut turn.watch {
            if self.probing && watch.overdue(now, &times) {
                log::warn!("[acp-opencode] the activity probe timed out; using quiet periods");
                self.probing = false;
                watch.forget_probe();
            }
            if watch.beat <= now {
                watch.beat = now + times.beat;
                beat = true;
            }
            if watch.over(now, &times, self.probing, blocked) {
                over = turn.watch.take();
            } else {
                busy = watch.busy;
                if self.probing && watch.due(now) {
                    let id = watch::probe(ctx, out, session);
                    watch.sent(id.clone(), now);
                    self.own
                        .insert(id.to_string(), Own::Probe(session.to_string()));
                }
            }
        }
        let Some(held) = &mut turn.held else {
            if over.is_some() {
                self.working(ctx, out, session, false);
            } else if busy && !turn.working {
                self.working(ctx, out, session, true);
            } else if beat && turn.working {
                tell(out, session, "turns.working", json!({}));
            }
            return;
        };
        if self.role == Role::Chat && over.is_none() && held.check.is_some() {
            if self.goal_due(ctx, session) {
                self.hand_over(ctx, out, session);
            }
            return;
        }
        let expired = held.limit.is_some_and(|limit| limit <= now);
        held.check = held.limit.map(|limit| limit.min(now + shells::POLL));
        if let Some(watch) = over {
            turn.calls.clear();
            turn.asks.clear();
            turn.gap = turn.said;
            if let Some(command) = held.command.take() {
                if !watch.output
                    && !watch.effect
                    && !command.quiet
                    && self.forwards
                    && (command.prompts || watch.busy)
                {
                    log::warn!(
                        "[acp-opencode] a command in {} ended with no output",
                        short(session)
                    );
                    if self.role == Role::Chat {
                        notice(
                            out,
                            session,
                            Kind::Warning,
                            &format!("/{} gave no output", command.name),
                            "OpenCode ended this command without a reply. It may have failed.",
                        );
                    }
                }
            }
        }
        if !expired && (turn.watch.is_some() || (held.limit.is_some() && pending)) {
            return;
        }
        turn.marked = false;
        let Some(held) = turn.held.take() else { return };
        if expired {
            log::warn!(
                "[acp-opencode] the run in {} stopped waiting for background work",
                short(session)
            );
            turn.watch = None;
            turn.calls.clear();
        }
        self.kids.lock().paid(session, true);
        log::info!(
            "[acp-opencode] released the held turn of {}",
            short(session)
        );
        out.host.push(held.reply);
    }
}

#[cfg(test)]
#[path = "turns_tests.rs"]
mod tests;
