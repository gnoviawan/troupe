//! Property test for the warm pool, from cc2755179 (#2320), 272aaf865 (#1204), 46cec5a68 (#792)
//! and bdafe4b47 (#703) (#3012).

use std::collections::{BTreeMap, BTreeSet};

use proptest::prelude::*;
use proptest::sample::Index;
use serde_json::{Value, json};

use super::super::{Effect, Env, Event, State, step};
use crate::Ids;

const CONFIGS: [&str; 2] = ["claude", "gemini"];
/// Two projects share a folder.
const PLACES: [(&str, &str); 3] = [("/c", "p"), ("/c", "q"), ("/d", "r")];

struct Counter(u64);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

#[derive(Clone, Debug)]
enum Step {
    /// The launcher shows the config in the place.
    Warm(usize, usize),
    /// The user picks the config for the launcher there.
    Select(usize, usize),
    /// Send: a chat takes the warm session, if there is one.
    Claim(usize, usize),
    Cancel(usize, usize),
    /// The user closes one of the chats.
    Close(Index),
    /// The app closes a session of the pool, or stops an agent, by itself (#792).
    ClosePooled(Index),
    Kill(Index),
    /// The project gets another account for the config.
    Renew(usize, usize),
    /// An agent dies, or the host stops it.
    Gone(Index, bool),
    /// The host answers one of its commands, or fails it.
    Answer(Index, bool),
}

fn a_step() -> impl Strategy<Value = Step> {
    let at = || (0..CONFIGS.len(), 0..PLACES.len());
    prop_oneof![
        4 => at().prop_map(|(config, place)| Step::Warm(config, place)),
        2 => at().prop_map(|(config, place)| Step::Select(config, place)),
        4 => at().prop_map(|(config, place)| Step::Claim(config, place)),
        1 => at().prop_map(|(config, place)| Step::Cancel(config, place)),
        1 => any::<Index>().prop_map(Step::Close),
        1 => any::<Index>().prop_map(Step::ClosePooled),
        1 => any::<Index>().prop_map(Step::Kill),
        1 => at().prop_map(|(config, place)| Step::Renew(config, place)),
        1 => (any::<Index>(), any::<bool>()).prop_map(|(at, crash)| Step::Gone(at, crash)),
        12 => (any::<Index>(), prop::bool::weighted(0.9)).prop_map(|(at, ok)| Step::Answer(at, ok)),
    ]
}

#[derive(Clone, Debug)]
struct Agent {
    config: String,
    project: String,
    /// The account it was started with.
    account: usize,
    runs: bool,
}

#[derive(Clone, Debug)]
struct Session {
    agent: String,
    cwd: String,
    open: bool,
    promoted: bool,
    /// A chat of the user has it.
    chat: bool,
}

struct World {
    state: State,
    ids: Counter,
    agents: BTreeMap<String, Agent>,
    sessions: BTreeMap<String, Session>,
    accounts: BTreeMap<(String, String), usize>,
    /// The commands the host has carried out and not answered.
    replies: Vec<(Effect, Result<Value, String>)>,
    /// The chats of the agents that the app stopped.
    given_up: Vec<String>,
    /// The sessions that were in the pool.
    pooled: BTreeSet<String>,
    /// The claim that runs: what it asked for.
    claim: Option<(usize, usize)>,
}

fn key(config: usize, place: usize) -> String {
    super::prepare_chat_key(CONFIGS[config], PLACES[place].0, None)
}

impl World {
    fn new() -> Self {
        let state = serde_json::from_value(json!({
            "sessions": {}, "messages": {}, "toolCalls": {}, "plans": {}, "commands": {}, "commandsSeq": {}, "sessionUsage": {},
            "sessionIndex": [], "pendingPermissions": {}, "pendingQuestions": {}, "pendingElicitations": {},
            "pendingBrowserConsents": {}, "agentStatus": {}, "turnEndNotices": {}, "promptQueues": {}, "suppressQueueFlush": {},
            "agentOptionsCache": {}, "configToLiveAgent": {}, "activeSessionId": null, "preparedSessions": {},
            "prepareChatErrors": {}, "agentSwitches": {}, "agents": {}, "pendingSignIn": {}, "autoOpenBrowserUrl": {},
            "launchingSessionIds": {}, "discoveredSessions": {},
            "agentConfigs": CONFIGS.map(|id| json!({ "id": id, "name": id, "command": id })),
            "book": { "seq": 0, "historyWatermarks": {} }
        }))
        .expect("a state");
        let mut world = Self {
            state,
            ids: Counter(0),
            agents: BTreeMap::new(),
            sessions: BTreeMap::new(),
            accounts: BTreeMap::new(),
            replies: Vec::new(),
            given_up: Vec::new(),
            pooled: BTreeSet::new(),
            claim: None,
        };
        let projects = PLACES.map(|(path, id)| json!({ "id": id, "path": path }));
        world.apply(Event::SetProjects(projects.to_vec())).expect("projects");
        world
    }

    fn apply(&mut self, event: Event) -> Result<(), TestCaseError> {
        let mut env = Env { now: 1_000.0, ids: &mut self.ids, server_history: true };
        for effect in step(&mut self.state, event, &mut env) {
            self.carry_out(effect)?;
        }
        Ok(())
    }

    fn account(&self, config: &str, project: &str) -> usize {
        self.accounts.get(&(config.to_owned(), project.to_owned())).copied().unwrap_or_default()
    }

    fn agent_runs(&self, agent: &str) -> bool {
        self.agents.get(agent).is_some_and(|agent| agent.runs)
    }

    /// The host has the session.
    fn lives(&self, id: &str) -> bool {
        self.sessions.get(id).is_some_and(|session| session.open && self.agent_runs(&session.agent))
    }

    fn carry_out(&mut self, effect: Effect) -> Result<(), TestCaseError> {
        let gone = |what: &str| Err(format!("unknown {what}"));
        let reply = match &effect {
            Effect::SpawnAgent { config, project_id, .. } => {
                let id = format!("agent-{}", self.agents.len());
                let config = config["configId"].as_str().expect("a config").to_owned();
                let project = project_id.as_ref().and_then(Value::as_str).unwrap_or_default().to_owned();
                let account = self.account(&config, &project);
                self.agents.insert(id.clone(), Agent { config, project, account, runs: true });
                Ok(json!({ "agentId": id }))
            }
            Effect::KillAgent { agent_id, .. } => {
                let chat = self.sessions.values().find(|session| session.agent == *agent_id && session.chat && session.open);
                prop_assert!(chat.is_none(), "the app stops {} with a chat on it", agent_id);
                if let Some(agent) = self.agents.get_mut(agent_id) {
                    agent.runs = false;
                }
                Ok(Value::Null)
            }
            Effect::NewSession { agent_id, cwd, ephemeral, promotable, .. } => {
                prop_assert!(*ephemeral && *promotable, "a warm session is not saved before a chat has it");
                prop_assert!(!self.state.book.stopping_agents.contains(agent_id), "a session is asked for on {}, which is being stopped", agent_id);
                if self.agent_runs(agent_id) {
                    let id = format!("s{}", self.sessions.len());
                    self.sessions.insert(id.clone(), Session { agent: agent_id.clone(), cwd: cwd.clone(), open: true, promoted: false, chat: false });
                    Ok(json!({ "sessionId": id }))
                } else {
                    gone("agent")
                }
            }
            Effect::DisposeEphemeralSession { session_id, .. } => {
                let session = self.sessions.get_mut(session_id).expect("a session");
                prop_assert!(!session.chat, "the app disposes of {}, which a chat has", session_id);
                session.open = false;
                Ok(Value::Null)
            }
            Effect::PromoteSession { session_id, .. } => {
                if self.lives(session_id) {
                    self.sessions.get_mut(session_id).expect("a session").promoted = true;
                    Ok(Value::Null)
                } else {
                    gone("session")
                }
            }
            Effect::CloseAgentSession { session_id, .. } | Effect::DeleteAgentSession { session_id, .. } => {
                if let Some(session) = self.sessions.get_mut(session_id) {
                    prop_assert!(!session.chat, "the app closes {}, which a chat has", session_id);
                    session.open = false;
                }
                Ok(Value::Null)
            }
            Effect::DeleteSessionPayload { .. } | Effect::ReadComposerOptions { .. } => Ok(Value::Null),
            Effect::ActionResolved { value, .. } => return self.claimed(value.as_str()),
            _ => return Ok(()),
        };
        self.replies.push((effect, reply));
        Ok(())
    }

    /// The chat gets a session of what was asked for, that lives and is nobody else's.
    fn claimed(&mut self, id: Option<&str>) -> Result<(), TestCaseError> {
        let Some((config, place)) = self.claim.take() else { return Ok(()) };
        let Some(id) = id else { return Ok(()) };
        prop_assert!(self.lives(id), "{} is gone", id);
        let session = self.sessions[id].clone();
        prop_assert!(!session.chat, "{} is another chat's", id);
        let agent = self.agents[&session.agent].clone();
        let (cwd, project) = PLACES[place];
        prop_assert_eq!((agent.config.as_str(), session.cwd.as_str(), agent.project.as_str()), (CONFIGS[config], cwd, project));
        prop_assert_eq!(agent.account, self.account(CONFIGS[config], project), "{} is on an old account", id);
        self.sessions.get_mut(id).expect("a session").chat = true;
        Ok(())
    }

    /// One of the agents that run and that the app knows.
    fn known_agent(&self, at: Index) -> Option<String> {
        let running: Vec<String> = self.agents.keys().filter(|id| self.agent_runs(id) && self.state.agent_status.contains_key(*id)).cloned().collect();
        (!running.is_empty()).then(|| at.get(&running).clone())
    }

    fn step(&mut self, step: &Step) -> Result<(), TestCaseError> {
        let event = |name: &str, args: Value| serde_json::from_value::<Event>(json!({ name: args })).expect("an event");
        match step {
            Step::Warm(config, place) => {
                let (cwd, project) = PLACES[*place];
                self.apply(event("prepareChat", json!([CONFIGS[*config], cwd, null, project])))
            }
            Step::Select(config, place) => {
                let (cwd, project) = PLACES[*place];
                self.apply(event("setSelectedAgentConfigId", json!(CONFIGS[*config])))?;
                self.apply(event("retargetWarmPool", json!([CONFIGS[*config], cwd, project])))
            }
            Step::Claim(config, place) => {
                self.claim = Some((*config, *place));
                self.apply(event("claimPreparedChat", json!([key(*config, *place), PLACES[*place].1, 7])))?;
                prop_assert!(self.claim.is_none(), "the claim is answered at once");
                Ok(())
            }
            Step::Cancel(config, place) => self.apply(event("cancelPreparedChat", json!(key(*config, *place)))),
            Step::Close(at) => {
                let chats: Vec<String> = self.sessions.iter().filter(|(_, session)| session.chat && session.open).map(|(id, _)| id.clone()).collect();
                if chats.is_empty() {
                    return Ok(());
                }
                let id = at.get(&chats).clone();
                self.sessions.get_mut(&id).expect("a session").chat = false;
                self.apply(event("closeSession", json!(id)))
            }
            Step::ClosePooled(at) => {
                let pooled: Vec<String> = self.state.prepared_sessions.values().cloned().collect();
                if pooled.is_empty() {
                    return Ok(());
                }
                self.apply(event("closeSession", json!(at.get(&pooled))))?;
                // Nobody can ask for it meanwhile.
                self.answer(self.replies.len() - 1, true)
            }
            Step::Kill(at) => {
                let Some(id) = self.known_agent(*at) else { return Ok(()) };
                // Its chats are given up with it.
                for (session, state) in self.sessions.iter_mut().filter(|(_, session)| session.agent == id) {
                    if std::mem::take(&mut state.chat) {
                        self.given_up.push(session.clone());
                    }
                }
                self.apply(event("killAgent", json!(id)))
            }
            Step::Renew(config, place) => {
                let project = PLACES[*place].1;
                *self.accounts.entry((CONFIGS[*config].to_owned(), project.to_owned())).or_default() += 1;
                self.apply(event("renewAgentCredentials", json!([CONFIGS[*config], project])))
            }
            Step::Gone(at, crash) => {
                let Some(id) = self.known_agent(*at) else { return Ok(()) };
                self.agents.get_mut(&id).expect("an agent").runs = false;
                if *crash {
                    self.apply(event("_onAgentCrashed", json!({ "agentId": id, "message": "it died" })))?;
                }
                let reason = if *crash { "crashed" } else { "reaped" };
                self.apply(event("_onAgentDisconnected", json!({ "agentId": id, "reason": reason })))
            }
            Step::Answer(at, ok) => {
                if self.replies.is_empty() {
                    return Ok(());
                }
                let at = at.index(self.replies.len());
                self.answer(at, *ok)
            }
        }
    }

    fn answer(&mut self, at: usize, ok: bool) -> Result<(), TestCaseError> {
        let (effect, mut reply) = self.replies.remove(at);
        if !ok {
            // What fails at the host has no effect there.
            match (&effect, &reply) {
                (Effect::SpawnAgent { .. }, Ok(agent)) => {
                    self.agents.get_mut(agent["agentId"].as_str().expect("an agent")).expect("an agent").runs = false;
                    reply = Err("it can't start".into());
                }
                (Effect::NewSession { .. }, Ok(session)) => {
                    self.sessions.get_mut(session["sessionId"].as_str().expect("a session")).expect("a session").open = false;
                    reply = Err("no session".into());
                }
                // It runs on, with its chats.
                (Effect::KillAgent { agent_id, .. }, Ok(_)) => {
                    self.agents.get_mut(agent_id).expect("an agent").runs = true;
                    for (id, session) in self.sessions.iter_mut().filter(|(_, session)| session.agent == *agent_id) {
                        session.chat = session.chat || self.given_up.contains(id);
                    }
                    reply = Err("it can't stop".into());
                }
                _ => {}
            }
        }
        let session_command = matches!(effect, Effect::CloseAgentSession { .. } | Effect::DeleteAgentSession { .. } | Effect::DeleteSessionPayload { .. });
        self.apply(match (effect, reply) {
            (effect @ Effect::ReadComposerOptions { .. }, Ok(saved)) => Event::ComposerOptionsRead(effect, saved),
            (effect, Ok(reply)) if session_command => Event::SessionCommandDone(effect, reply),
            (effect, Err(reason)) if session_command => Event::SessionCommandFailed(effect, reason),
            (effect, Ok(reply)) => Event::AgentCommandDone(effect, reply),
            (effect, Err(reason)) => Event::AgentCommandFailed(effect, reason, None),
        })
    }

    /// A slot of the pool never points to a session that the host has not. When it is filled, the
    /// session is on the project's account of now; later the next use sees to that.
    fn check(&mut self) -> Result<(), TestCaseError> {
        for (key, id) in &self.state.prepared_sessions {
            if self.pooled.insert(id.clone()) {
                let agent = &self.agents[&self.sessions[id].agent];
                prop_assert_eq!(agent.account, self.account(&agent.config, &agent.project), "{} enters the pool on an old account", id);
            }
            // It isn't given out while its agent is being stopped (#3721), and goes with it.
            if self.state.book.stopping_agents.contains(&self.sessions[id].agent) {
                continue;
            }
            prop_assert!(self.lives(id), "the slot {:?} holds {}, which is gone", key, id);
            prop_assert!(!self.sessions[id].chat, "the slot {:?} holds {}, which a chat has", key, id);
        }
        Ok(())
    }

    fn settle(&mut self) -> Result<(), TestCaseError> {
        for _ in 0..500 {
            if self.replies.is_empty() {
                break;
            }
            self.answer(0, true)?;
            self.check()?;
        }
        prop_assert!(self.replies.is_empty(), "it never comes to rest");
        prop_assert!(self.state.prepare_keys_in_flight().is_empty(), "{:?} still start", self.state.prepare_keys_in_flight());
        prop_assert!(self.state.preparing_chat_keys.is_empty(), "the launcher still waits");
        prop_assert!(self.state.book.stopping_agents.is_empty(), "an agent is still being stopped");
        for (id, session) in &self.sessions {
            let pooled = self.state.prepared_sessions.values().any(|held| held == id);
            prop_assert!(!self.lives(id) || pooled || session.chat, "{} lives and nobody has it", id);
            prop_assert!(!self.lives(id) || session.promoted == session.chat, "{} is saved: {}, a chat: {}", id, session.promoted, session.chat);
        }
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    /// A warm session goes to one chat at most, of its own agent, folder, project and account, and
    /// is never taken from it. One that no chat takes is in the pool or closed.
    #[test]
    fn a_warm_session_is_one_chats_or_the_pools(steps in prop::collection::vec(a_step(), 1..40)) {
        let mut world = World::new();
        for step in &steps {
            world.step(step)?;
            world.check()?;
        }
        world.settle()?;
    }
}
