//! Launch configuration and folder trust.
//!
//! Every process gets agents of Troupe's own in `OPENCODE_CONFIG_CONTENT`:
//! one that asks first, one without tools for helper sessions, and for a
//! headless run one that has only the allowed tools. Config and the switch
//! for project config hold for the whole process, so a session that needs
//! others starts the process again.
//!
//! Only sessions the driver marks (`OPEN_META`) are held to this.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use agent_client_protocol::v1::schema::McpServerStdio;
use serde_json::{json, Map, Value};

use super::{
    fail, force_env, is_open, list, mode_in, note, notice, object, reply, text, Asked, Ctx, Env,
    Kind, Launch, Out, Restart, Role, Stage, ASK_MODE, INTERNAL, OPEN_META, TOOL_META,
};
use crate::acp::vendor::claude_trust;

mod config;
mod jsonc;
mod plan;
mod probe;
mod project;
mod view;

pub(crate) use config::{server_prefix, Limits, RUN_MODE};
pub(crate) use plan::{confined, offers_ask, plan, strict, Opening, Plan};
pub(crate) use probe::supported;
pub(crate) use project::{needs_trust, Own};

use config::{Setup, HELPER_MODE};
use view::View;

const CONTENT: &str = "OPENCODE_CONFIG_CONTENT";
const PROJECT_OFF: [&str; 2] = [
    "OPENCODE_CONFIG_PROJECT_DISABLE",
    "OPENCODE_DISABLE_PROJECT_CONFIG",
];
const FLAGS: &str = "OPENCODE_FLAGS";
/// `_meta` key on an elicitation of a sub-agent run: the driver asks it as
/// `ask_user` does.
pub(crate) const ASK_META: &str = "troupe/opencodeAsk";

/// What a process runs with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Running {
    setup: Option<Setup>,
    project_off: bool,
}

/// What was decided before the start.
#[derive(Default)]
pub(super) struct Prepared {
    /// The user's own `OPENCODE_CONFIG_CONTENT`; `None` when unreadable.
    base: Option<Map<String, Value>>,
    flags: String,
    /// The user turned project config off.
    pinned_off: bool,
    plan: Option<Plan>,
    running: Running,
    own: Own,
    home: Option<PathBuf>,
}

fn truthy(value: &str) -> bool {
    value == "1" || value.eq_ignore_ascii_case("true")
}

fn first_setup(role: Role, plan: Option<&Plan>, launch: &Launch) -> Setup {
    match (role, plan) {
        (Role::Headless, Some(Plan::Headless(limits))) => Setup::Headless(limits.clone()),
        (Role::Headless, _) => Setup::Headless(Limits {
            tools: launch.allowlist.clone().unwrap_or_default(),
            ..Limits::default()
        }),
        (Role::Orchestrated, Some(Plan::Run { asks: true })) => Setup::Strict { ask_first: true },
        (Role::Orchestrated, _) => Setup::Free,
        (Role::Chat, _) => Setup::Chat,
    }
}

impl Prepared {
    fn env(&self, running: &Running) -> Vec<(String, String)> {
        let mut env = Vec::new();
        if let (Some(base), Some(setup)) = (&self.base, &running.setup) {
            let content = Value::Object(config::build(base, setup)).to_string();
            env.push((CONTENT.to_string(), content));
            if setup.strict() {
                env.push((FLAGS.to_string(), config::no_flags()));
            } else if !self.flags.is_empty() {
                env.push((FLAGS.to_string(), self.flags.clone()));
            }
        }
        let off = if running.project_off { "1" } else { "0" };
        env.extend(PROJECT_OFF.map(|name| (name.to_string(), off.to_string())));
        env
    }
}

pub(super) fn prepare(launch: &Launch, env: &Env, stdio: &mut McpServerStdio) -> Prepared {
    let plan = env.0.get(plan::TICKET).and_then(|key| plan::planned(key));
    stdio.env.retain(|var| var.name != plan::TICKET);
    let base = match env.get(CONTENT) {
        None => Some(Map::new()),
        Some(content) => match jsonc::parse(&content) {
            Some(Value::Object(base)) => Some(base),
            _ => {
                log::warn!("[acp-opencode] {CONTENT} is unreadable; Troupe adds no agents");
                None
            }
        },
    };
    let pinned_off = env
        .get(PROJECT_OFF[0])
        .or_else(|| env.get(PROJECT_OFF[1]))
        .is_some_and(|v| truthy(&v));
    let mut prepared = Prepared {
        base,
        flags: env.get(FLAGS).unwrap_or_default(),
        pinned_off,
        plan,
        running: Running {
            setup: None,
            project_off: pinned_off,
        },
        own: Own::of(env),
        home: env.home(),
    };
    if launch.role == Role::Headless {
        prepared.running.project_off = true;
    }
    if prepared.base.is_some() && probe::known(&stdio.command, &stdio.args) {
        prepared.running.setup = Some(first_setup(launch.role, prepared.plan.as_ref(), launch));
    }
    if prepared.running.setup.is_some() || prepared.running.project_off != pinned_off {
        for (name, value) in prepared.env(&prepared.running) {
            force_env(stdio, &name, &value);
        }
        log::info!(
            "[acp-opencode] launch prepared (agents={}, project config off={})",
            prepared.running.setup.is_some(),
            prepared.running.project_off
        );
    }
    prepared
}

/// A session the gate looks after.
struct Held {
    view: View,
    /// The agent it must stay in.
    pin: Option<&'static str>,
    /// It may not run a prompt.
    mute: bool,
    /// Tell the user that project config is off.
    withheld: bool,
}

/// An open on its way.
struct Pending {
    opening: Opening,
    withheld: bool,
}

pub(super) struct Gate {
    prepared: Prepared,
    shared: Option<plan::Shared>,
    trust: Option<(Arc<claude_trust::Gate>, claude_trust::Registered)>,
    init: Option<Value>,
    /// The `initialize` of a restart and the frames that wait for it.
    restarting: Option<(Value, Vec<Value>)>,
    /// Opens in flight.
    flying: HashSet<String>,
    pending: HashMap<String, Pending>,
    /// Mode switches of the gate's own, with the open they finish.
    switching: HashMap<String, (Asked, Value, &'static str)>,
    sessions: HashMap<String, Held>,
}

fn opens(method: &str) -> bool {
    is_open(method) || method == "session/fork"
}

fn refuse(out: &mut Out, frame: &Value, why: &str) {
    log::warn!("[acp-opencode] refused: {why}");
    if let Some(id) = frame.get("id") {
        out.host.push(fail(id.clone(), INTERNAL, why));
    }
}

impl Gate {
    pub(super) fn new(prepared: Prepared) -> Self {
        Self {
            prepared,
            shared: None,
            trust: None,
            init: None,
            restarting: None,
            flying: HashSet::new(),
            pending: HashMap::new(),
            switching: HashMap::new(),
            sessions: HashMap::new(),
        }
    }

    fn shared(&mut self, ctx: &Ctx) -> &plan::Shared {
        self.shared
            .get_or_insert_with(|| plan::Shared::new(&ctx.launch.agent_id))
    }

    fn can_restart(&self, ctx: &Ctx, opening: &str) -> bool {
        self.init.is_some()
            && self.flying.is_empty()
            && self.switching.is_empty()
            && ctx.chats.keys().all(|id| id == opening)
    }

    fn restart(&mut self, ctx: &mut Ctx, out: &mut Out, running: Running, then: Value) {
        log::info!(
            "[acp-opencode] starts again with other config (project config off={})",
            running.project_off
        );
        let env = self.prepared.env(&running);
        for (name, value) in &env {
            ctx.env.0.insert(name.clone(), value.clone());
        }
        self.prepared.running = running;
        out.restart = Some(Restart {
            args: ctx.args.clone(),
            env,
        });
        let id = ctx.ask(out, "initialize", self.init.clone().unwrap_or_default());
        self.restarting = Some((id, vec![then]));
    }

    fn forward(&mut self, frame: Value) -> Option<Value> {
        // Later stages may answer other requests themselves.
        let open = text(&frame, "method").is_some_and(opens);
        if let Some(id) = frame.get("id").filter(|_| open) {
            self.flying.insert(id.to_string());
        }
        Some(frame)
    }

    /// What the process should run with for this open.
    fn wanted(
        &self,
        ctx: &Ctx,
        opening: &Opening,
        method: &str,
        cwd: &std::path::Path,
    ) -> (Running, bool) {
        let now = &self.prepared.running;
        let usable = self.prepared.base.is_some() && supported(&ctx.version);
        let setup = match ctx.launch.role {
            Role::Headless => Setup::Headless(opening.limits.clone().unwrap_or_default()),
            Role::Orchestrated => {
                let asks = opening.asks || self.prepared.plan == Some(Plan::Run { asks: true });
                if asks {
                    Setup::Strict { ask_first: true }
                } else {
                    Setup::Free
                }
            }
            Role::Chat if opening.crew => Setup::Strict { ask_first: false },
            Role::Chat => match &now.setup {
                Some(strict @ Setup::Strict { .. }) => strict.clone(),
                _ => Setup::Chat,
            },
        };
        let mut withheld = false;
        let project_off = if self.prepared.pinned_off || ctx.headless() {
            true
        } else if opening.helper {
            now.project_off || project::any(cwd, &self.prepared.own)
        } else if let Some((trust, _)) = &self.trust {
            withheld = trust.holds_back(cwd, method == "session/new");
            if withheld {
                trust.withhold(cwd);
            }
            withheld
        } else {
            false
        };
        let running = Running {
            setup: usable.then_some(setup),
            project_off,
        };
        (running, withheld)
    }

    fn open(
        &mut self,
        ctx: &mut Ctx,
        out: &mut Out,
        method: &str,
        mut frame: Value,
    ) -> Option<Value> {
        let mark = frame
            .pointer_mut("/params/_meta")
            .and_then(Value::as_object_mut)
            .and_then(|meta| {
                let mark = meta.remove(OPEN_META);
                if mark.is_some() {
                    // Nothing of Claude's is for OpenCode.
                    meta.remove("claudeCode");
                }
                mark
            });
        let Some(opening) = mark.as_ref().and_then(Opening::of) else {
            return self.forward(frame);
        };
        if let Some(params) = frame["params"].as_object_mut() {
            if params
                .get("_meta")
                .and_then(Value::as_object)
                .is_some_and(Map::is_empty)
            {
                params.remove("_meta");
            }
        }
        let cwd = PathBuf::from(text(&frame["params"], "cwd").unwrap_or_default());
        let session = text(&frame["params"], "sessionId")
            .unwrap_or_default()
            .to_string();
        let (wanted, withheld) = self.wanted(ctx, &opening, method, &cwd);
        if let Some(Setup::Headless(limits)) = &wanted.setup {
            let usable = limits.usable_servers();
            let params = object_params(&mut frame);
            params.remove("additionalDirectories");
            if let Some(Value::Array(servers)) = params.get_mut("mcpServers") {
                servers.retain(|s| text(s, "name").is_some_and(|n| usable.iter().any(|u| u == n)));
            }
        } else if ctx.headless() {
            refuse(out, &frame, "OpenCode cannot limit the tools of this run");
            return None;
        }
        if opening.helper {
            object_params(&mut frame).insert("mcpServers".into(), json!([]));
        }
        let key = frame["id"].to_string();
        if wanted == self.prepared.running {
            self.pending.insert(key, Pending { opening, withheld });
            return self.forward(frame);
        }
        if self.can_restart(ctx, &session) {
            self.pending.insert(key, Pending { opening, withheld });
            self.restart(ctx, out, wanted, frame);
            return None;
        }
        // Other sessions hold the process.
        let now = &self.prepared.running;
        let exposed = withheld && !now.project_off;
        let loose = wanted.setup.as_ref().is_some_and(Setup::strict) && wanted.setup != now.setup;
        if exposed || loose {
            if !self.sessions.contains_key(&session) {
                ctx.chats.remove(&session);
            }
            refuse(
                out,
                &frame,
                "OpenCode is busy with another session; try again",
            );
            return None;
        }
        log::info!("[acp-opencode] session joins a busy process as it is");
        self.pending.insert(
            key,
            Pending {
                opening,
                withheld: false,
            },
        );
        self.forward(frame)
    }

    fn opened(
        &mut self,
        ctx: &mut Ctx,
        out: &mut Out,
        asked: &Asked,
        mut frame: Value,
        pending: Pending,
    ) -> Option<Value> {
        if frame.get("result").is_none() {
            return Some(frame);
        }
        let session = text(&frame["result"], "sessionId")
            .map_or_else(|| asked.session.clone(), str::to_string);
        let current = mode_in(&frame["result"]).unwrap_or_default();
        let offered = view::offered(&frame["result"]);
        let has = |mode: &str| offered.iter().any(|m| m == mode);
        let setup = self.prepared.running.setup.clone();
        let asks = setup
            .as_ref()
            .is_some_and(|s| !matches!(s, Setup::Headless(_)))
            && has(ASK_MODE);
        let strict = setup.as_ref().is_some_and(Setup::strict);
        self.shared(ctx).offers_ask(asks, strict);
        let mut held = Held {
            view: View::Chat { asks },
            pin: None,
            mute: false,
            withheld: pending.withheld,
        };
        match &setup {
            Some(Setup::Headless(_)) => {
                if current != RUN_MODE {
                    return self.give_up(
                        ctx,
                        out,
                        &frame,
                        &session,
                        "OpenCode did not start in the limited mode",
                    );
                }
                held.view = View::Only;
                held.pin = Some(RUN_MODE);
                self.shared(ctx).hold(&session, RUN_MODE);
                log::info!("[acp-opencode] headless run is in its limited mode");
                self.sessions.insert(session, held);
            }
            Some(Setup::Strict { ask_first: true }) => {
                if !asks {
                    return self.give_up(
                        ctx,
                        out,
                        &frame,
                        &session,
                        "OpenCode offers no mode that asks first",
                    );
                }
                self.sessions.insert(session.clone(), held);
                if current != ASK_MODE {
                    return self.switch(ctx, out, asked, frame, &session, ASK_MODE);
                }
            }
            _ if pending.opening.helper => {
                if setup.is_some() && has(HELPER_MODE) {
                    held.view = View::Shown {
                        asks,
                        mode: current,
                    };
                    held.pin = Some(HELPER_MODE);
                    self.sessions.insert(session.clone(), held);
                    return self.switch(ctx, out, asked, frame, &session, HELPER_MODE);
                }
                log::warn!("[acp-opencode] no mode without tools; this helper session may not run");
                held.mute = true;
                self.sessions.insert(session, held);
            }
            _ => {
                self.sessions.insert(session.clone(), held);
            }
        }
        self.show(asked, &mut frame);
        Some(frame)
    }

    fn show(&self, asked: &Asked, frame: &mut Value) {
        let Some(result) = frame.get_mut("result") else {
            return;
        };
        let session = text(result, "sessionId")
            .unwrap_or(&asked.session)
            .to_string();
        if let Some(held) = self.sessions.get(&session) {
            view::apply(result, &held.view);
        }
    }

    fn give_up(
        &mut self,
        ctx: &mut Ctx,
        out: &mut Out,
        frame: &Value,
        session: &str,
        why: &str,
    ) -> Option<Value> {
        self.forget(ctx, session);
        ctx.ask(out, "session/close", json!({ "sessionId": session }));
        ctx.live.closed(session);
        ctx.chats.remove(session);
        refuse(out, frame, why);
        None
    }

    fn forget(&mut self, ctx: &Ctx, session: &str) {
        self.sessions.remove(session);
        self.shared(ctx).release(session);
    }

    fn switch(
        &mut self,
        ctx: &mut Ctx,
        out: &mut Out,
        asked: &Asked,
        frame: Value,
        session: &str,
        mode: &'static str,
    ) -> Option<Value> {
        let params = json!({ "sessionId": session, "configId": "mode", "value": mode });
        let id = ctx.ask(out, "session/set_config_option", params);
        let mut asked = asked.clone();
        asked.session = session.to_string();
        self.switching.insert(id.to_string(), (asked, frame, mode));
        None
    }

    fn switched(
        &mut self,
        ctx: &mut Ctx,
        out: &mut Out,
        answer: &Value,
        asked: Asked,
        mut frame: Value,
        mode: &'static str,
    ) {
        let session = asked.session.clone();
        let took = answer.get("error").is_none()
            && mode_in(&answer["result"]).is_none_or(|now| now == mode);
        if !took {
            self.give_up(
                ctx,
                out,
                &frame,
                &session,
                "OpenCode did not switch to the safe mode",
            );
            return;
        }
        ctx.chat(&session).mode = mode.to_string();
        let result = &mut frame["result"];
        if answer["result"]["configOptions"].is_array() {
            result["configOptions"] = answer["result"]["configOptions"].clone();
        }
        if result["modes"].is_object() {
            result["modes"]["currentModeId"] = json!(mode);
        }
        log::info!("[acp-opencode] session moved to {mode}");
        self.show(&asked, &mut frame);
        out.host.push(frame);
    }

    /// Carry the tool's name past the host, which drops `name`.
    fn name(&self, call: &mut Value) {
        let Some(name) = text(call, "name").map(str::to_string) else {
            return;
        };
        let meta = object(call, "_meta")
            .entry(TOOL_META)
            .or_insert_with(|| json!({}));
        if !meta.is_object() {
            *meta = json!({});
        }
        meta["name"] = json!(name);
    }

    fn describe(&self, call: &mut Value) {
        self.name(call);
        let Some(Setup::Headless(limits)) = &self.prepared.running.setup else {
            return;
        };
        let servers: Vec<String> = limits
            .usable_servers()
            .iter()
            .map(|s| server_prefix(s))
            .collect();
        let meta = object(call, "_meta")
            .entry(TOOL_META)
            .or_insert_with(|| json!({}));
        if !meta.is_object() {
            *meta = json!({});
        }
        if let Some(home) = &self.prepared.home {
            meta["home"] = json!(home.to_string_lossy());
        }
        meta["servers"] = json!(servers);
    }
}

fn object_params(frame: &mut Value) -> &mut Map<String, Value> {
    object(frame, "params")
}

impl Stage for Gate {
    fn sent_init(&mut self, params: &Value) {
        self.init = Some(params.clone());
    }

    fn initialize(&mut self, ctx: &mut Ctx, params: &mut Value) {
        // Without it OpenCode tells the model that nobody can answer, and the
        // turn goes on. A cancelled question would end the turn.
        if ctx.headless() && !ctx.launch.agent_id.is_empty() {
            if let Some(caps) = params
                .get_mut("clientCapabilities")
                .and_then(Value::as_object_mut)
            {
                caps.remove("elicitation");
            }
        }
    }

    fn initialized(&mut self, ctx: &mut Ctx, _result: &mut Value) {
        if ctx.launch.agent_id.is_empty() || ctx.headless() {
            return;
        }
        let trust = Arc::new(claude_trust::Gate::opencode(
            self.prepared.own.clone(),
            ctx.launch.store.clone(),
            ctx.launch.namespace.clone(),
        ));
        let known = claude_trust::Registered::new(&ctx.launch.agent_id, trust.clone());
        self.trust = Some((trust, known));
    }

    fn host(
        &mut self,
        ctx: &mut Ctx,
        out: &mut Out,
        method: &str,
        mut frame: Value,
    ) -> Option<Value> {
        if let Some((_, waiting)) = &mut self.restarting {
            waiting.push(frame);
            return None;
        }
        if opens(method) {
            return self.open(ctx, out, method, frame);
        }
        let session = text(&frame["params"], "sessionId")
            .unwrap_or_default()
            .to_string();
        if matches!(method, "session/close" | "session/delete") {
            self.forget(ctx, &session);
            return self.forward(frame);
        }
        let Some(held) = self.sessions.get_mut(&session) else {
            return self.forward(frame);
        };
        if let Some(target) = view::switch_to(method, &frame["params"]) {
            let hidden = matches!(held.view, View::Chat { asks: false }) && target == ASK_MODE;
            if held.pin.is_some_and(|pin| pin != target) || target == HELPER_MODE || hidden {
                refuse(out, &frame, "This session cannot switch to that mode");
                return None;
            }
        }
        if method == "session/prompt" || method == "_session/steering" {
            if held.mute {
                refuse(
                    out,
                    &frame,
                    "This OpenCode version cannot run a helper without tools. Update OpenCode.",
                );
                return None;
            }
            if held.pin.is_some() && view::no_command(&mut frame["params"]["prompt"]) {
                log::info!("[acp-opencode] a prompt that starts with / runs as plain text");
            }
            if std::mem::take(&mut held.withheld) {
                notice(
                    out,
                    &session,
                    Kind::Info,
                    "Project config is off",
                    "This folder is not trusted, so OpenCode runs without its config. Start a new OpenCode chat here to trust it.",
                );
            }
        }
        self.forward(frame)
    }

    fn replied(
        &mut self,
        ctx: &mut Ctx,
        out: &mut Out,
        asked: &Asked,
        mut frame: Value,
    ) -> Option<Value> {
        let key = frame["id"].to_string();
        self.flying.remove(&key);
        if let Some(pending) = self.pending.remove(&key) {
            return self.opened(ctx, out, asked, frame, pending);
        }
        if asked.method == "session/set_config_option" {
            self.show(asked, &mut frame);
        }
        Some(frame)
    }

    fn own_reply(&mut self, ctx: &mut Ctx, out: &mut Out, frame: &Value) -> bool {
        if let Some((asked, open, mode)) = self.switching.remove(&frame["id"].to_string()) {
            self.switched(ctx, out, frame, asked, open, mode);
            return true;
        }
        match self.restarting.take() {
            Some((id, waiting)) if frame["id"] == id => {
                let version = text(&frame["result"]["agentInfo"], "version").unwrap_or_default();
                if frame.get("error").is_some()
                    || !supported(version) && self.prepared.running.setup.is_some()
                {
                    log::warn!("[acp-opencode] did not start again with other config");
                    self.prepared.running.setup = None;
                    for held in waiting {
                        self.pending.remove(&held["id"].to_string());
                        refuse(out, &held, "OpenCode did not start again");
                    }
                    return true;
                }
                for (at, held) in waiting.into_iter().enumerate() {
                    if at == 0 {
                        out.agent.extend(self.forward(held));
                        continue;
                    }
                    let method = text(&held, "method").unwrap_or_default().to_string();
                    let kept = self.host(ctx, out, &method, held);
                    out.agent.extend(kept);
                }
                true
            }
            other => {
                self.restarting = other;
                false
            }
        }
    }

    fn update(
        &mut self,
        ctx: &mut Ctx,
        out: &mut Out,
        session: &str,
        mut frame: Value,
    ) -> Option<Value> {
        let update = &mut frame["params"]["update"];
        let kind = text(update, "sessionUpdate")
            .unwrap_or_default()
            .to_string();
        match kind.as_str() {
            "tool_call" | "tool_call_update" if self.sessions.contains_key(session) => {
                self.name(update);
            }
            "config_option_update" | "current_mode_update" => {
                let Some(held) = self.sessions.get(session) else {
                    return Some(frame);
                };
                let left = held
                    .pin
                    .zip(mode_in(update))
                    .filter(|(pin, now)| pin != now);
                let waiting = self.switching.values().any(|(a, ..)| a.session == session);
                if let Some((pin, _)) = left.filter(|_| !waiting) {
                    log::warn!("[acp-opencode] a session left {pin}; stopping it");
                    self.shared(ctx).release(session);
                    if let Some(held) = self.sessions.get_mut(session) {
                        held.mute = true;
                    }
                    out.agent
                        .push(note("session/cancel", json!({ "sessionId": session })));
                    return None;
                }
                view::apply(update, &held.view);
            }
            _ => {}
        }
        Some(frame)
    }

    fn request(
        &mut self,
        ctx: &mut Ctx,
        out: &mut Out,
        method: &str,
        mut frame: Value,
    ) -> Option<Value> {
        let session = text(&frame["params"], "sessionId")
            .unwrap_or_default()
            .to_string();
        let helper = self
            .sessions
            .get(&session)
            .is_some_and(|h| h.pin == Some(HELPER_MODE) || h.mute);
        match method {
            "session/request_permission" => {
                if helper {
                    out.agent.push(reply(
                        frame["id"].clone(),
                        json!({ "outcome": { "outcome": "cancelled" } }),
                    ));
                    return None;
                }
                let headless = matches!(self.prepared.running.setup, Some(Setup::Headless(_)));
                if (headless || self.sessions.contains_key(&session))
                    && frame["params"]["toolCall"].is_object()
                {
                    self.describe(&mut frame["params"]["toolCall"]);
                }
            }
            "elicitation/create" => {
                if helper || (ctx.headless() && self.sessions.contains_key(&session)) {
                    let answer = if list(&frame["params"]["requestedSchema"], "required").is_empty()
                    {
                        json!({ "action": "accept", "content": {} })
                    } else {
                        json!({ "action": "cancel" })
                    };
                    out.agent.push(reply(frame["id"].clone(), answer));
                    return None;
                }
                if ctx.launch.role == Role::Orchestrated && self.sessions.contains_key(&session) {
                    object(&mut frame["params"], "_meta").insert(ASK_META.into(), json!(true));
                }
            }
            _ => {}
        }
        Some(frame)
    }
}

#[cfg(test)]
#[path = "launch_tests.rs"]
mod tests;
