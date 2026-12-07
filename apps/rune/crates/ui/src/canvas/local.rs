//! Calls this window makes to a project's own canvas editor (`useCanvasStore.callCanvas`): the
//! composer's `@` menu reads the page and the selection, and a send reads the mentioned
//! layers. Each call carries the caller's tag; its reply comes back from
//! [`Canvases::take_local_answers`].

use super::Canvases;
use super::bridge::{Called, Code, Reply};
use super::session::{Phase, Waiter};

impl Canvases {
    /// Whether `project_id`'s canvas is mounted and ready for calls.
    pub fn is_ready(&self, project_id: &str) -> bool {
        self.sessions.get(project_id).is_some_and(|s| matches!(s.phase, Phase::Ready { .. }) && s.bridge.as_ref().is_some_and(|b| b.ready()))
    }

    /// Calls `method` with `params` (JSON text) on `project_id`'s editor. A call the editor will
    /// answer returns None and its reply arrives later under `tag`; one that cannot run (no
    /// ready canvas, an unknown method) is answered at once.
    pub fn local_call(&mut self, project_id: &str, method: &str, params: &str, tag: u64) -> Option<Reply> {
        if !self.is_ready(project_id) {
            return Some(Reply::failure(Code::Closed, "the canvas is not open"));
        }
        let session = self.sessions.get_mut(project_id).expect("ready above");
        let called = session.bridge.as_mut().expect("ready above").call(method, params, None);
        match called {
            Called::Now(reply) => Some(reply),
            Called::Waiting(ticket) => {
                session.waiting.insert(ticket, Waiter::Local { tag });
                self.flush(project_id);
                None
            }
        }
    }

    /// Replies to [`Canvases::local_call`]s since the last take: (project, tag, reply).
    pub fn take_local_answers(&mut self) -> Vec<(String, u64, Reply)> {
        std::mem::take(&mut self.local_answers)
    }
}
