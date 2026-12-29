//! A file link in a chat reply (`TermulFilePathButton` / `openFilePathFromTerminal`): resolved
//! only under the chat's folder or its project's root (`model::file_links`), then checked on
//! the host (`GET /fs/info`, `GET /fs/read` when the info route is refused) before an editor
//! tab opens. A failure shows React's toast. In Crew the file opens in its viewer instead
//! (`crew::viewer`), and so does what is wrong with it.

use client::http::HttpError;
use model::file_links::{self, Answer, Failure, Probe, Step};
use serde_json::Value;

use crate::State;
use crate::host::Fetch;

/// What the host said to the question a [`Probe`] asked. `reading` when that was a `/fs/read`.
pub(crate) fn answer(reading: bool, result: &Result<Value, HttpError>) -> Answer {
    match (reading, result) {
        (false, Ok(info)) => match info.get("type").and_then(Value::as_str) {
            Some("file") => Answer::File,
            _ => Answer::Folder,
        },
        (false, Err(HttpError::Refused { code, .. })) if code == "FORBIDDEN" => Answer::Forbidden,
        (false, Err(_)) => Answer::Missing,
        (true, Ok(_)) => Answer::ReadOk,
        (true, Err(HttpError::Refused { message, .. })) => file_links::read_failure(message),
        (true, Err(e)) => file_links::read_failure(&e.to_string()),
    }
}

impl State {
    /// The folders a link of `session` may resolve under: the chat's folder, then its
    /// project's root (else the chat's folder again). A quick chat, or no chat, has none; the
    /// active project never stands in for a chat's own.
    pub(crate) fn file_link_roots(&self, session: Option<&str>) -> (Option<String>, Option<String>) {
        let Some(id) = session else { return (None, None) };
        // The live session's metadata first (a chat started here may not be listed yet), then
        // the persisted row.
        let live = self.session.chat.acp.sessions.get(id).map(|s| &s.rest);
        let live_str = |key: &str| live.and_then(|r| r.get(key)).and_then(Value::as_str).map(str::to_owned);
        let listed = self.session.chats.get(id);
        if live.is_none() && listed.is_none() {
            return (None, None);
        }
        let kind = live_str("kind").or_else(|| listed.and_then(|c| c.kind.clone()));
        let project_id = live_str("projectId").or_else(|| listed.and_then(|c| c.project_id.clone())).filter(|p| !p.is_empty());
        // A quick chat, or one with no project: no folder to open from.
        if kind.as_deref() == Some("quick") || project_id.is_none() {
            return (None, None);
        }
        let cwd = live_str("cwd").or_else(|| listed.and_then(|c| c.cwd.clone())).filter(|c| !c.trim().is_empty());
        let project = project_id.as_deref().and_then(|id| self.session.projects.store.projects.iter().find(|p| p.id == id));
        let root = project.and_then(|p| p.path.clone()).filter(|p| !p.trim().is_empty()).or_else(|| cwd.clone());
        (cwd, root)
    }

    /// A file link in a reply of `session`: check its candidates on the host, then open the
    /// first that is a file.
    pub fn open_file_link(&mut self, session: Option<&str>, path: &str) {
        self.open_file_link_in(session, None, path);
    }

    /// [`State::open_file_link`], resolved in `workspace` when it is set: a sub-agent that ran
    /// in its own checkout links its own files (`useRecordFilePathContext`).
    pub(crate) fn open_file_link_in(&mut self, session: Option<&str>, workspace: Option<&str>, path: &str) {
        log::info!("[chat] open file link");
        let (cwd, root) = self.link_roots(session, workspace);
        if self.in_crew() {
            return self.view_linked_file(session, path, (cwd.as_deref(), root.as_deref()));
        }
        let paths = match file_links::candidates(path, cwd.as_deref(), root.as_deref()) {
            Ok(paths) => paths,
            Err(failure) => return self.file_link_failed(path, failure),
        };
        let (probe, step) = Probe::start(paths);
        let request = self.session.chat.next_file_link;
        self.session.chat.next_file_link += 1;
        self.session.chat.file_links.insert(request, (path.to_owned(), probe));
        self.file_link_step(request, step);
    }

    /// The folders a link resolves in: a subagent's own checkout when it ran in one, else the
    /// chat's folder and its project's root.
    pub(crate) fn link_roots(&self, session: Option<&str>, workspace: Option<&str>) -> (Option<String>, Option<String>) {
        match workspace {
            Some(dir) => (Some(dir.to_owned()), Some(dir.to_owned())),
            None => self.file_link_roots(session),
        }
    }

    fn file_link_step(&mut self, request: u64, step: Step) {
        let url = match &step {
            Step::Info(path) => format!("/fs/info?path={}", ui::composer::encode_query(path)),
            Step::Read(path) => format!("/fs/read?path={}", ui::composer::encode_query(path)),
            Step::Open(path) => {
                let line = self.session.chat.file_links.remove(&request).and_then(|(raw, _)| file_links::line(&raw));
                let path = path.clone();
                return match line {
                    Some(line) => self.open_file_at(&path, line),
                    None => self.open_file(&path),
                };
            }
            Step::Fail(failure) => {
                let failure = *failure;
                if let Some((raw, _)) = self.session.chat.file_links.remove(&request) {
                    self.file_link_failed(&raw, failure);
                }
                return;
            }
        };
        match &mut self.session.host {
            Some(host) => host.fetch(url, Fetch::FileLink(request)),
            None => {
                self.session.chat.file_links.remove(&request);
                self.toast_error("Failed to open file from chat.", "");
            }
        }
    }

    /// The host's answer for a link's current candidate.
    pub(crate) fn file_link_answered(&mut self, request: u64, result: Result<Value, HttpError>) {
        let Some((_, probe)) = self.session.chat.file_links.get_mut(&request) else { return };
        let step = probe.answer(answer(probe.reading(), &result));
        self.file_link_step(request, step);
    }

    fn file_link_failed(&mut self, raw: &str, failure: Failure) {
        log::info!("[chat] file link not opened: {failure:?}");
        self.toast_error(&file_links::message(raw, failure), "");
    }
}
