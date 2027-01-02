//! Native subagent sessions (Claude Agent ACP `subagents` capability).
//!
//! The adapter runs each subagent in its own ACP session and sends that
//! session's traffic (updates, permission requests, questions) under the
//! child session id. Troupe shows a subagent inside its parent chat, so the
//! driver maps every child session to its root chat session and to the
//! dispatch card that the host synthesizes for it.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::acp::subagents::{stop_plan, StopPlan};
use crate::acp::work_turn::{WorkTurn, Works};
use crate::crew::rooms::{at_work_in, helper_works, reported_in, reports_to};

/// Children kept per connection. A long chat can spawn many subagents; past
/// this bound the oldest ended routes go first.
const MAX_CHILD_ROUTES: usize = 1024;

/// Where one child session's traffic goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ChildRoute {
    /// The chat session the user sees (never itself a child session).
    pub root_session_id: String,
    /// The session that spawned the child: the chat or another child.
    pub parent_session_id: String,
    /// The synthesized dispatch tool call that represents the child.
    pub dispatch_id: String,
    /// The dispatch of the child that spawned this one (nested subagents).
    pub parent_dispatch_id: Option<String>,
    /// The child reported an end state, or can no longer be observed.
    pub ended: bool,
    /// It was done when it was last observed. So when it runs again, it got
    /// more to do. Otherwise the host cannot tell whether it did.
    pub done: bool,
    /// The chat turns the child works for. A child of another child shares the
    /// first one with that one.
    pub work: Works,
    /// It runs inside the chat's own agent and uses the chat's MCP servers.
    pub in_chat: bool,
    pub handed: Handed,
    /// An orchestrated run's own session, not a native subagent.
    pub seeded: bool,
}

/// Who gave a child that was done the work it runs again for. Its agent tells
/// that apart from its state, and either may come first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum Handed {
    /// Nothing is open.
    #[default]
    Settled,
    /// The child does not run yet. What its sender works for.
    Early(Works),
    /// The child runs, and its agent has not named the sender.
    Unnamed {
        /// What the child worked for until then.
        before: Works,
        /// What else it heard of since.
        heard: Vec<Works>,
    },
}

#[derive(Default)]
pub(super) struct SubagentRoutes {
    children: HashMap<String, ChildRoute>,
    /// Registration order, for eviction.
    order: Vec<String>,
    /// Each child's tool calls that have no terminal status yet, in arrival
    /// order, so its settle can close them.
    open_calls: HashMap<String, Vec<String>>,
    evicted: Option<String>,
    /// What the running children in the chat's own agent work for, for
    /// [`helper_works`].
    at_work: HashMap<String, Vec<Arc<WorkTurn>>>,
}

/// The dispatch tool call id for a child session.
pub(crate) fn dispatch_id_for(child_session_id: &str) -> String {
    format!("termul-subagent:{child_session_id}")
}

/// The sub-agent of `route` told its chat something, which may go on with it.
fn tell_chat(route: &ChildRoute) {
    for turn in route.work.all().filter_map(WorkTurn::get) {
        reports_to(&route.root_session_id, &turn);
    }
}

impl SubagentRoutes {
    pub(super) fn route(&self, session_id: &str) -> Option<&ChildRoute> {
        self.children.get(session_id)
    }

    /// Insert the route of an orchestrated child session, built entirely
    /// from `origin` (the engine supplies every id; no parent walk, unlike
    /// [`Self::register`]). A repeated seed for the same child is a no-op
    /// that returns the existing route.
    pub(super) fn seed(
        &mut self,
        origin: &crate::acp::manager::ChildOrigin,
        child: &str,
    ) -> ChildRoute {
        if let Some(existing) = self.children.get(child) {
            return existing.clone();
        }
        let route = ChildRoute {
            root_session_id: origin.root_session_id.clone(),
            parent_session_id: origin.parent_session_id.clone(),
            dispatch_id: origin.dispatch_id.clone(),
            parent_dispatch_id: origin.parent_dispatch_id.clone(),
            ended: false,
            done: false,
            work: origin.work.clone().into(),
            in_chat: false,
            handed: Handed::Settled,
            seeded: true,
        };
        self.evict_if_full();
        self.children.insert(child.to_string(), route.clone());
        self.order.push(child.to_string());
        route
    }

    /// The chat session for `session_id`: its root when it is a child,
    /// otherwise itself.
    pub(super) fn root_of<'a>(&'a self, session_id: &'a str) -> &'a str {
        self.children
            .get(session_id)
            .map_or(session_id, |route| route.root_session_id.as_str())
    }

    /// Record `child` as spawned from `parent` (a chat session or another
    /// child). Returns the new route, or the existing one when the child is
    /// already known. A child that names itself as parent is rejected.
    pub(super) fn register(&mut self, parent: &str, child: &str) -> Option<ChildRoute> {
        if parent == child || child.is_empty() {
            return None;
        }
        if let Some(existing) = self.children.get(child) {
            return Some(existing.clone());
        }
        let (root_session_id, parent_dispatch_id, work, in_chat) = match self.children.get(parent) {
            Some(parent_route) => (
                parent_route.root_session_id.clone(),
                Some(parent_route.dispatch_id.clone()),
                parent_route.work.clone(),
                parent_route.in_chat,
            ),
            None => (parent.to_string(), None, Works::of_chat(parent), true),
        };
        let route = ChildRoute {
            root_session_id,
            parent_session_id: parent.to_string(),
            dispatch_id: dispatch_id_for(child),
            parent_dispatch_id,
            ended: false,
            done: false,
            work,
            in_chat,
            handed: Handed::Settled,
            seeded: false,
        };
        self.evict_if_full();
        self.note_at_work(child, &route);
        self.children.insert(child.to_string(), route.clone());
        self.order.push(child.to_string());
        Some(route)
    }

    /// Mark a running `child` ended. Its route stays so a late request still
    /// reaches the right chat. Returns the route when the child was known and
    /// running; a repeated end report changes nothing.
    pub(super) fn mark_ended(&mut self, child: &str) -> Option<ChildRoute> {
        let route = self.children.get_mut(child)?;
        let was_lost = route.ended && !route.done;
        route.done = true;
        if was_lost {
            self.tell_end(child);
        }
        self.mark_lost(child)
    }

    /// The same for a `child` that can no longer be observed: whether it is
    /// done is not known.
    pub(super) fn mark_lost(&mut self, child: &str) -> Option<ChildRoute> {
        let route = self.children.get_mut(child).filter(|route| !route.ended)?;
        route.ended = true;
        let route = route.clone();
        self.at_work.remove(child);
        self.tell_end(child);
        Some(route)
    }

    /// The agent tells whoever started `child` that it is done, or may do so
    /// when the host lost sight of it.
    fn tell_end(&mut self, child: &str) {
        let Some(route) = self.children.get(child).filter(|route| route.in_chat) else {
            return;
        };
        let parent = route.parent_session_id.clone();
        let runs = self.children.get(&parent).is_some_and(|to| !to.ended);
        if runs {
            self.hears_from(&parent, child, false);
        } else {
            tell_chat(route);
        }
    }

    fn note_at_work(&mut self, child: &str, route: &ChildRoute) {
        if route.in_chat {
            let works = route.work.all().map(|work| Arc::new(work.clone()));
            let works: Vec<_> = works.collect();
            for work in &works {
                helper_works(&route.root_session_id, work);
            }
            self.at_work.insert(child.to_string(), works);
        }
    }

    /// The running children inside the agent of `root` whose work, as far as the
    /// host can tell, is of one of `turns`.
    fn children_in(&self, root: &str, turns: &HashSet<String>) -> Vec<String> {
        let is_its = |route: &ChildRoute| {
            let runs = route.in_chat && !route.ended && route.root_session_id == root;
            let turn = route.work.first().get().filter(|_| runs);
            turn.is_some_and(|turn| turns.contains(&turn))
        };
        let children = self.children.iter().filter(|(_, route)| is_its(route));
        children.map(|(child, _)| child.clone()).collect()
    }

    /// Mark an ended `child` running again (the RFD form reuses an idle
    /// child). Returns the route when the child was known and had ended.
    pub(super) fn mark_running(&mut self, child: &str) -> Option<ChildRoute> {
        let route = self.children.get(child).filter(|route| route.ended)?;
        let (work, handed) = match &route.handed {
            Handed::Early(given) => (route.work.then(given), Handed::Settled),
            _ if route.done && route.in_chat => {
                let before = route.work.clone();
                let heard = Vec::new();
                (self.work_again(route), Handed::Unnamed { before, heard })
            }
            _ => (self.work_again(route), Handed::Settled),
        };
        let route = self.children.get_mut(child)?;
        route.ended = false;
        route.done = false;
        route.work = work;
        route.handed = handed;
        let route = route.clone();
        self.note_at_work(child, &route);
        Some(route)
    }

    /// `sender`, the chat or another sub-agent inside its agent, wrote to the
    /// session `to`. Answers whether the host knows that one.
    ///
    /// A sub-agent that still runs may do the work of both. When it was done
    /// and `gives` says that it runs again for this message, the host knows
    /// whose work it does and guesses no longer. The chat may go on with what a
    /// sub-agent tells it. The work of `sender` stays as it is.
    pub(super) fn hears_from(&mut self, to: &str, sender: &str, gives: bool) -> bool {
        let from = self.children.get(sender).filter(|from| from.in_chat);
        if let Some(from) = from.filter(|from| from.root_session_id == to) {
            tell_chat(from);
            return true;
        }
        let Some(route) = self.children.get(to).filter(|route| route.in_chat) else {
            return false;
        };
        let root = &route.root_session_id;
        let (given, reports) = if sender == root {
            (Works::of_chat(root), false)
        } else {
            let Some(from) = from.filter(|from| from.root_session_id == *root) else {
                return true;
            };
            (from.work.clone(), from.parent_session_id == to)
        };
        // One that reports to the sub-agent that started it gives it no work.
        let gives = gives && !reports;
        let mut work = route.work.clone();
        let mut handed = route.handed.clone();
        match &mut handed {
            Handed::Unnamed { before, heard } if gives && !route.ended => {
                work = before.then(&given);
                for other in heard.iter() {
                    work.add_all(other);
                }
                handed = Handed::Settled;
            }
            Handed::Early(other) if gives => other.add_all(&given),
            _ if gives && route.ended && route.done => handed = Handed::Early(given),
            Handed::Unnamed { heard, .. } => {
                work.add_all(&given);
                heard.push(given);
            }
            _ => work.add_all(&given),
        }
        let is_new = work != route.work;
        let Some(route) = self.children.get_mut(to) else {
            return true;
        };
        route.work = work;
        route.handed = handed;
        if is_new && !route.ended {
            let route = route.clone();
            self.note_at_work(to, &route);
        }
        true
    }

    /// `sender` wrote to somebody inside the chat's agent, and the host cannot
    /// tell to whom: it may be the chat or any sub-agent that is not known to
    /// be done.
    pub(super) fn one_hears_from(&mut self, sender: &str) {
        let root = self.root_of(sender).to_string();
        let others = self.children.iter().filter(|(child, route)| {
            !route.done && route.root_session_id == root && *child != sender
        });
        let mut others: Vec<String> = others.map(|(child, _)| child.clone()).collect();
        others.push(root);
        for other in others {
            self.hears_from(&other, sender, false);
        }
    }

    /// The turns beside its own that a request of `session` may be for.
    /// Whoever works in the same agent may have given a native sub-agent more
    /// to do, and its request can come before the message that says so.
    /// `goes_on` says that the chat works outside a turn. The chat itself may
    /// go on with what a sub-agent reported to it. A sub-agent on an agent of
    /// its own has nobody beside it.
    pub(super) fn works_beside(
        &self,
        session: &str,
        goes_on: impl Fn(&str) -> bool,
    ) -> Vec<String> {
        let Some(route) = self.children.get(session) else {
            return reported_in(session);
        };
        if !route.in_chat {
            return Vec::new();
        }
        let root = &route.root_session_id;
        let mut turns = at_work_in(root);
        turns.extend(route.work.all().filter_map(WorkTurn::get));
        if goes_on(root) {
            turns.extend(WorkTurn::of_chat(root).get());
        }
        turns
    }

    /// What the child of `route` works for once it runs again and the host has
    /// not heard who gave it the work.
    ///
    /// Inside the chat's own agent the chat can give work to every sub-agent,
    /// also to one that another sub-agent started. Then the stricter work
    /// counts: a question too many is better than one too few. A sub-agent of a
    /// `subagent_start` run is out of the chat's reach.
    fn work_again(&self, route: &ChildRoute) -> Works {
        let own = &route.work;
        let is_nested = route.parent_session_id != route.root_session_id;
        let parent = self.children.get(&route.parent_session_id);
        let parent = parent.map(|parent| &parent.work);
        if !route.in_chat {
            let given = parent.filter(|_| route.done);
            return given.map_or_else(|| own.clone(), |given| own.then(given));
        }
        let chat = Works::of_chat(&route.root_session_id);
        if !route.done {
            // It may still do what it did, or have got more unseen.
            let mut seen = own.clone();
            for other in parent.into_iter().chain([&chat]) {
                seen.add_all(other);
            }
            return seen;
        }
        if is_nested {
            own.then(&parent.unwrap_or(own).or_of(&chat))
        } else {
            own.then(&chat)
        }
    }

    /// Children that have not reported an end.
    pub(super) fn running_count(&self) -> usize {
        self.children.values().filter(|route| !route.ended).count()
    }

    /// Whether a sub-agent inside the agent of the chat `root` still runs.
    pub(super) fn runs_in_chat(&self, root: &str) -> bool {
        let mut routes = self.children.values();
        routes.any(|route| route.in_chat && !route.ended && route.root_session_id == root)
    }

    /// Drop every child of `root` (the chat session closed or reloaded).
    pub(super) fn forget_root(&mut self, root: &str) -> Vec<String> {
        let mut removed = Vec::new();
        self.children.retain(|id, route| {
            if route.root_session_id == root { removed.push(id.clone()); false } else { true }
        });
        let children = &self.children;
        self.order.retain(|id| children.contains_key(id));
        self.open_calls.retain(|id, _| children.contains_key(id));
        self.at_work.retain(|id, _| children.contains_key(id));
        removed
    }

    pub(super) fn take_evicted(&mut self) -> Option<String> { self.evicted.take() }

    /// Track a tool event of `child`: a call without a terminal status is
    /// open; `completed` or `failed` closes it.
    pub(super) fn note_tool_event(
        &mut self,
        child: &str,
        call: &str,
        status: Option<&str>,
        created: bool,
    ) {
        if !self.children.contains_key(child) {
            return;
        }
        let open = match status {
            Some("completed" | "failed") => false,
            Some(_) => true,
            None if created => true,
            None => return,
        };
        let calls = self.open_calls.entry(child.to_string()).or_default();
        let known = calls.iter().position(|id| id == call);
        match (open, known) {
            (true, None) => calls.push(call.to_string()),
            (false, Some(index)) => {
                calls.remove(index);
            }
            _ => {}
        }
        if calls.is_empty() {
            self.open_calls.remove(child);
        }
    }

    /// The children with open tool calls and their routes, in registration
    /// order.
    pub(super) fn with_open_calls(&self) -> Vec<(String, ChildRoute)> {
        self.order
            .iter()
            .filter(|id| self.open_calls.contains_key(*id))
            .filter_map(|id| Some((id.clone(), self.children.get(id)?.clone())))
            .collect()
    }

    /// Take `child`'s open tool calls, in arrival order.
    pub(super) fn take_open_calls(&mut self, child: &str) -> Vec<String> {
        self.open_calls.remove(child).unwrap_or_default()
    }

    fn evict_if_full(&mut self) {
        if self.children.len() < MAX_CHILD_ROUTES {
            return;
        }
        let victim = self
            .order
            .iter()
            .position(|id| self.children.get(id).is_some_and(|route| route.ended))
            .unwrap_or(0);
        let id = self.order.remove(victim);
        self.evicted = Some(id.clone());
        self.children.remove(&id);
        self.at_work.remove(&id);
        self.open_calls.remove(&id);
        log::warn!(
            "[acp] native subagent routes full ({MAX_CHILD_ROUTES}); dropped the oldest route"
        );
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.children.len()
    }
}

impl super::DriverState {
    /// Record a native subagent session spawned from `parent`.
    pub(crate) fn register_subagent(&mut self, parent: &str, child: &str) -> Option<ChildRoute> {
        let route = self.subagents.register(parent, child);
        if let Some(evicted) = self.subagents.take_evicted() {
            self.tool_policies.forget_crew(&evicted);
            self.inherited_calls.forget(&evicted);
            self.child_stopped(&evicted);
        }
        route
    }

    /// Seed the route of an orchestrated child session from the origin the
    /// engine supplied at `session/new` time.
    pub(crate) fn seed_child_route(
        &mut self,
        origin: &crate::acp::manager::ChildOrigin,
        session_id: &str,
    ) -> ChildRoute {
        let route = self.subagents.seed(origin, session_id);
        if let Some(evicted) = self.subagents.take_evicted() {
            self.tool_policies.forget_crew(&evicted);
            self.inherited_calls.forget(&evicted);
            self.child_stopped(&evicted);
        }
        route
    }

    /// Mark a running native subagent session ended.
    pub(crate) fn end_subagent(&mut self, child: &str) -> Option<ChildRoute> {
        self.child_stopped(child);
        self.subagents.mark_ended(child)
    }

    /// Mark a running native subagent session as one that can no longer be
    /// observed.
    pub(crate) fn lose_subagent(&mut self, child: &str) -> Option<ChildRoute> {
        self.subagents.mark_lost(child)
    }

    /// Track a tool event a subagent session sent (see
    /// [`SubagentRoutes::note_tool_event`]).
    pub(crate) fn note_subagent_tool_event(
        &mut self,
        child: &str,
        call: &str,
        status: Option<&str>,
        created: bool,
    ) {
        self.subagents.note_tool_event(child, call, status, created);
    }

    /// The subagent sessions with open tool calls and their routes.
    pub(crate) fn subagent_routes_with_open_calls(&self) -> Vec<(String, ChildRoute)> {
        self.subagents.with_open_calls()
    }

    /// Take the tool calls subagent session `child` left open.
    pub(crate) fn take_subagent_open_calls(&mut self, child: &str) -> Vec<String> {
        self.subagents.take_open_calls(child)
    }

    /// Mark an ended native subagent session running again.
    pub(crate) fn resume_subagent(&mut self, child: &str) -> Option<ChildRoute> {
        self.subagents.mark_running(child)
    }

    /// The chat or the native subagent session `sender` wrote to `to` (see
    /// [`SubagentRoutes::hears_from`]).
    pub(crate) fn subagent_message(&mut self, to: &str, sender: &str, gives: bool) -> bool {
        self.subagents.hears_from(to, sender, gives)
    }

    /// The same for one that the host cannot tell for whom it was.
    pub(crate) fn subagent_message_to_someone(&mut self, sender: &str) {
        self.subagents.one_hears_from(sender);
    }

    /// See [`SubagentRoutes::works_beside`]. The chat, and a sub-agent it may
    /// have told, can also go on with what a background command brings.
    pub(crate) fn works_beside(&self, session_id: &str) -> Vec<String> {
        let mut turns = self
            .subagents
            .works_beside(session_id, |chat| self.unprompted.is_working(chat));
        let route = self.subagents.route(session_id);
        if route.is_none_or(|route| route.in_chat) {
            let chat = self.subagents.root_of(session_id);
            turns.extend(self.background_commands.works_of(chat));
        }
        turns
    }

    /// The subagent records of every chat on this connection.
    pub(crate) fn subagent_records(&mut self) -> &mut crate::acp::subagents::SubagentRecords {
        &mut self.subagent_records
    }

    /// The native subagents of the chat `root` that work in one of its turns
    /// `turns` and take a stop.
    pub(crate) fn stoppable_in(&self, root: &str, turns: &HashSet<String>) -> Vec<String> {
        let mut children = self.subagents.children_in(root, turns);
        children.retain(|child| {
            let plan = stop_plan(self.subagent_records.find(root, child));
            matches!(plan, Ok(StopPlan::CancelSession(_)))
        });
        children
    }

    /// The route of a native subagent session, `None` for a chat session.
    pub(crate) fn subagent_route(&self, session_id: &str) -> Option<ChildRoute> {
        self.subagents.route(session_id).cloned()
    }

    /// The chat turn the subagent `session_id` works for, `None` for a chat.
    pub(crate) fn subagent_work(&self, session_id: &str) -> Option<String> {
        self.subagents.route(session_id)?.work.first().get()
    }

    /// The chat session that owns `session_id`: the root of a native
    /// subagent session, otherwise `session_id` itself. Permission requests,
    /// questions, and elicitations from a subagent use this so the prompt
    /// appears in the chat the user sees.
    pub(crate) fn chat_session_for(&self, session_id: &str) -> String {
        self.subagents.root_of(session_id).to_string()
    }

    /// The chats whose Crew member `session_id` may act for, nearest first:
    /// its chat, then, for a native or orchestrated (`subagent_start`)
    /// child, its parent session and root chat, then the session itself. A
    /// member's delegates so stay under the member's always-asks guard.
    pub(crate) fn crew_chat_candidates(&self, session_id: &str) -> Vec<String> {
        let mut chats = vec![self.chat_session_for(session_id)];
        if let Some(route) = self.subagents.route(session_id) {
            for chat in [&route.parent_session_id, &route.root_session_id] {
                if !chats.contains(chat) { chats.push(chat.clone()); }
            }
        }
        if !chats.iter().any(|chat| chat == session_id) { chats.push(session_id.to_string()); }
        chats
    }

    /// Whether a prompt parked under `parked` belongs to `session_id`. An
    /// orchestrated child's prompts are parked under its chat, which lives
    /// on another connection; on its own private connection that chat key
    /// names this child alone, so draining the child drains them too.
    pub(crate) fn parked_for(&self, session_id: &str, parked: &str) -> bool {
        if parked == session_id {
            return true;
        }
        let root = self.subagents.root_of(session_id);
        root != session_id && parked == root && !self.session_roots.contains_key(root)
    }

    /// Whether `session_id` runs headless, locked out of the client's file
    /// and terminal methods: its chat (itself, or the chat an orchestrated
    /// child is routed under) is ephemeral. An orchestrated child is
    /// ephemeral itself but works for a chat, like the chat's own agent.
    pub(crate) fn is_headless(&self, session_id: &str) -> bool {
        self.is_ephemeral(&self.chat_session_for(session_id))
    }
}
