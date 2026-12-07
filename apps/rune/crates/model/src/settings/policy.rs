//! One host-owned policy scope kept in step with the host: the load and reload of
//! `use-browser-policy.ts` / `use-comu-policy.ts`, and the reload-and-retry edit of
//! `editAppBrowserPolicy` / `editAppComuPolicy` (`browser-policy-api.ts`, `comu-policy-api.ts`).
//!
//! The host owns validation and storage. A policy is kept as the JSON the host sent; the pages
//! read it through their typed structs. Edits run one at a time in the order they were made,
//! each over the revision the client knows when it is sent, so two quick edits never race on
//! one revision. A stale revision (`revision_conflict`) reloads and retries, at most
//! [`MAX_CONFLICT_RETRIES`] times, as React does. Each edit names the control that made it
//! (its slot), so a failure shows beside that control and its busy flag covers only it.

use std::collections::VecDeque;

use serde_json::Value;

/// `MAX_CONFLICT_RETRIES`.
pub const MAX_CONFLICT_RETRIES: u8 = 4;

/// A failed reply: the transport code and the host's `error` string (`<reason>: <message>`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub code: String,
    pub error: String,
}

impl Failure {
    #[must_use]
    pub fn new(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self { code: code.into(), error: error.into() }
    }

    fn is_conflict(&self) -> bool {
        self.error.starts_with("revision_conflict: ")
    }

    /// The failure of an edit whose revision kept going stale.
    #[must_use]
    pub fn kept_conflicting(code: &str) -> Self {
        Self::new(code, "revision_conflict: the policy kept changing; reload and retry")
    }

    /// The `<reason>` head when it is one of `known`.
    #[must_use]
    pub fn reason<'a>(&'a self, known: &[&str]) -> Option<&'a str> {
        let (head, _) = self.error.split_once(": ")?;
        known.contains(&head).then_some(head)
    }

    /// The text after a known `<reason>: ` head, else the whole error.
    #[must_use]
    pub fn message<'a>(&'a self, known: &[&str]) -> &'a str {
        match self.error.split_once(": ") {
            Some((head, tail)) if known.contains(&head) => tail,
            _ => &self.error,
        }
    }
}

/// `PolicyResource`: `loading` until the first read answers.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Resource {
    #[default]
    Loading,
    Ready(Value),
    Error(Failure),
}

/// What the scope asks the host for.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// Read the policy. `generation` names the read; `for_edit` reads only the revision the
    /// edit in flight needs.
    Read { generation: u64, for_edit: bool },
    /// Apply `op` over `revision`.
    Apply { revision: u64, op: Value },
}

/// An edit that finished: which control made it, its op, and its failure if any.
#[derive(Clone, Debug, PartialEq)]
pub struct Settled {
    pub slot: &'static str,
    pub op: Value,
    pub failure: Option<Failure>,
}

#[derive(Clone, Debug, PartialEq)]
struct Edit {
    slot: &'static str,
    op: Value,
    /// Stale revisions seen so far.
    conflicts: u8,
}

/// One scope (the app rules, or one project's rules).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scope {
    pub resource: Resource,
    generation: u64,
    queue: VecDeque<Edit>,
    /// The edit whose read or apply is out.
    active: Option<Edit>,
    /// The last failure per slot; a success clears its slot.
    errors: Vec<(&'static str, String)>,
    /// Whether the scope was opened at all (a hint for a scope nobody shows is dropped).
    opened: bool,
}

fn revision(policy: &Value) -> Option<u64> {
    policy.get("revision").and_then(Value::as_u64)
}

impl Scope {
    /// The page opened (React's mount): show loading and read.
    pub fn open(&mut self) -> Request {
        self.opened = true;
        self.resource = Resource::Loading;
        self.errors.clear();
        self.reload()
    }

    /// Whether `policy` is at least as new as the one shown (revisions only grow), so a slow
    /// reply never replaces a newer policy.
    fn not_older(&self, policy: &Value) -> bool {
        match (self.policy().and_then(revision), revision(policy)) {
            (Some(shown), Some(reply)) => reply >= shown,
            _ => true,
        }
    }

    #[must_use]
    pub fn opened(&self) -> bool {
        self.opened
    }

    /// A change hint, a resync, or a return to the tab: read again, keeping what shows.
    pub fn reload(&mut self) -> Request {
        self.generation += 1;
        Request::Read { generation: self.generation, for_edit: false }
    }

    #[must_use]
    pub fn policy(&self) -> Option<&Value> {
        match &self.resource {
            Resource::Ready(policy) => Some(policy),
            _ => None,
        }
    }

    /// Whether an edit from `slot` is queued or out.
    #[must_use]
    pub fn busy(&self, slot: &str) -> bool {
        self.active.as_ref().is_some_and(|e| e.slot == slot) || self.queue.iter().any(|e| e.slot == slot)
    }

    /// The last failure of `slot`, as the page describes it.
    #[must_use]
    pub fn error(&self, slot: &str) -> Option<&str> {
        self.errors.iter().find(|(s, _)| *s == slot).map(|(_, e)| e.as_str())
    }

    fn set_error(&mut self, slot: &'static str, error: Option<String>) {
        self.errors.retain(|(s, _)| *s != slot);
        if let Some(error) = error {
            self.errors.push((slot, error));
        }
    }

    /// Queue `op` from `slot`; returns the request to send when nothing else is out.
    pub fn edit(&mut self, slot: &'static str, op: Value) -> Option<Request> {
        self.queue.push_back(Edit { slot, op, conflicts: 0 });
        self.pump()
    }

    fn pump(&mut self) -> Option<Request> {
        if self.active.is_some() {
            return None;
        }
        let edit = self.queue.pop_front()?;
        let op = edit.op.clone();
        self.active = Some(edit);
        Some(match self.policy().and_then(revision) {
            Some(revision) => Request::Apply { revision, op },
            None => Request::Read { generation: self.generation, for_edit: true },
        })
    }

    /// A read answered. A plain read older than the newest one is dropped.
    pub fn read_replied(
        &mut self,
        generation: u64,
        for_edit: bool,
        result: Result<Value, Failure>,
        describe: impl Fn(&Failure) -> String,
    ) -> (Option<Request>, Option<Settled>) {
        if !for_edit {
            if generation == self.generation {
                match result {
                    Ok(policy) if self.not_older(&policy) => self.resource = Resource::Ready(policy),
                    Ok(_) => {}
                    Err(failure) => self.resource = Resource::Error(failure),
                }
            }
            return (None, None);
        }
        let Some(edit) = self.active.as_ref() else { return (None, None) };
        match result {
            Ok(policy) => match revision(&policy) {
                Some(revision) => (Some(Request::Apply { revision, op: edit.op.clone() }), None),
                None => self.finish(Err(Failure::new("BAD_REPLY", "The host sent rules without a revision.")), describe),
            },
            // `editAppBrowserPolicy` returns the failed read as the edit's failure.
            Err(failure) => self.finish(Err(failure), describe),
        }
    }

    /// The apply answered.
    pub fn apply_replied(&mut self, result: Result<Value, Failure>, describe: impl Fn(&Failure) -> String) -> (Option<Request>, Option<Settled>) {
        let Some(edit) = self.active.as_mut() else { return (None, None) };
        if let Err(failure) = &result
            && failure.is_conflict()
        {
            if edit.conflicts < MAX_CONFLICT_RETRIES {
                edit.conflicts += 1;
                return (Some(Request::Read { generation: self.generation, for_edit: true }), None);
            }
            let code = failure.code.clone();
            return self.finish(Err(Failure::kept_conflicting(&code)), describe);
        }
        self.finish(result, describe)
    }

    fn finish(&mut self, result: Result<Value, Failure>, describe: impl Fn(&Failure) -> String) -> (Option<Request>, Option<Settled>) {
        let Some(edit) = self.active.take() else { return (None, None) };
        let failure = match result {
            Ok(policy) => {
                // A newer policy a hint already loaded stays; a read still out is checked by
                // its revision when it lands.
                if self.not_older(&policy) {
                    self.resource = Resource::Ready(policy);
                }
                self.set_error(edit.slot, None);
                None
            }
            Err(failure) => {
                self.set_error(edit.slot, Some(describe(&failure)));
                Some(failure)
            }
        };
        let settled = Settled { slot: edit.slot, op: edit.op, failure };
        (self.pump(), Some(settled))
    }

    /// The generation of the newest plain read.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation
    }
}

#[cfg(test)]
#[path = "policy_tests.rs"]
mod tests;
