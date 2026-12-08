//! File paths in terminal output (`buildTerminalPathLinks`, `openFilePathFromTerminal`):
//! the pointer underlines one like a web link, and Cmd/Ctrl+click opens it in an editor tab.
//! A path resolves only under the terminal's folder or its project's root, then the host
//! checks it (`GET /fs/info`, `GET /fs/read` when the info route is refused) before the tab
//! opens. A failure shows React's toast.

use model::file_links::{self, Probe, Step};
use rune::{Drag, Mods, Phase};
use troupe_term::links::{Link, link_at};
use troupe_term::search::Match;
use troupe_term::text::{Logical, Point, logical_bounds};
use troupe_term::{Line, Term};

use crate::State;
use crate::host::Fetch;

/// React's toast when an open fails before the host answers.
pub(crate) const OPEN_FAILED: &str = "Failed to open file from terminal output.";

/// The file path under cell `at`, if one covers it, as a link whose `url` is the path's text.
/// A web link at the same cells wins, as React's provider lists URLs first.
pub(crate) fn path_at(lines: &std::collections::VecDeque<Line>, at: Point) -> Option<Link> {
    if at.line >= lines.len() || link_at(lines, at).is_some() {
        return None;
    }
    let (first, last) = logical_bounds(lines, at.line);
    let logical = Logical::read(lines, first, last);
    ui::markdown::find_paths(&logical.text)
        .into_iter()
        .find_map(|r| {
            let found = Match {
                start: logical.cell_at(r.start),
                end: logical.cell_at(r.end),
            };
            (found.start <= at && at < found.end).then(|| Link {
                at: found,
                url: logical.text[r].to_owned(),
            })
        })
}

/// The link under cell `at` that the pointer underlines: a web link, else a file path.
pub(crate) fn hover_at(lines: &std::collections::VecDeque<Line>, at: Point) -> Option<Link> {
    link_at(lines, at).or_else(|| path_at(lines, at))
}

/// Whether a click opens a file path: React's `handleFilePathActivate` wants Cmd or Ctrl.
pub(crate) fn opens(mods: Mods) -> bool {
    mods.cmd || mods.ctrl
}

impl State {
    /// After [`State::terminal_drag`]: a Cmd/Ctrl+click that selected nothing on a file path
    /// opens it. True when it asked for one.
    pub(crate) fn terminal_path_click(&mut self, id: &str, d: &Drag, mods: Mods) -> bool {
        if d.phase != Phase::Up
            || d.clicks > 1
            || d.cancelled()
            || !opens(mods)
            || self.terminal_wants_mouse(id)
        {
            return false;
        }
        let m = self.terms.metrics();
        let Some(view) = self.terms.views.get(id) else {
            return false;
        };
        if view.selection.is_some() {
            return false;
        }
        let path = {
            let Ok(term) = view.cells.lock() else {
                return false;
            };
            let top = term.screen_start().saturating_sub(view.scrolled);
            path_at(term.lines(), cell(&term, top, m.cell_w, m.cell_h, d.x, d.y))
        };
        let Some(path) = path else { return false };
        log::info!("[term] file path clicked");
        self.open_terminal_path(id, &path.url);
        true
    }

    /// Opens `raw` from terminal `id`'s output: resolved under the terminal's folder, then its
    /// project's root.
    pub(crate) fn open_terminal_path(&mut self, id: &str, raw: &str) {
        let session = self.terms.sessions.get(id);
        let cwd = session
            .map(|s| s.cwd.clone())
            .filter(|c| !c.trim().is_empty());
        let root = session
            .and_then(|s| {
                self.projects
                    .store
                    .projects
                    .iter()
                    .find(|p| p.id == s.project_id)
            })
            .and_then(|p| p.path.clone())
            .filter(|p| !p.trim().is_empty());
        let paths = match file_links::candidates(raw, cwd.as_deref(), root.as_deref()) {
            Ok(paths) => paths,
            Err(failure) => {
                log::info!("[term] file path not opened: {failure:?}");
                return self.toast_error(&file_links::message(raw, failure), "");
            }
        };
        let (probe, step) = Probe::start(paths);
        let request = self.chat.next_file_link;
        self.chat.next_file_link += 1;
        let url = match step {
            Step::Info(path) => format!("/fs/info?path={}", ui::composer::encode_query(&path)),
            Step::Read(path) => format!("/fs/read?path={}", ui::composer::encode_query(&path)),
            Step::Open(path) => return self.open_file(&path),
            Step::Fail(failure) => return self.toast_error(&file_links::message(raw, failure), ""),
        };
        // The host's answers go on through the chat's file link probe.
        match &mut self.host {
            Some(host) => {
                self.chat
                    .file_links
                    .insert(request, (raw.to_owned(), probe));
                host.fetch(url, Fetch::FileLink(request));
            }
            None => {
                log::warn!("[term] no host to check a file path");
                self.toast_error(OPEN_FAILED, "");
            }
        }
    }
}

/// The cell under `(x, y)` points on a screen whose top row is line `top`.
fn cell(term: &Term, top: usize, cell_w: f32, cell_h: f32, x: f32, y: f32) -> Point {
    let row = (y / cell_h).floor().clamp(0.0, (term.rows() - 1) as f32) as usize;
    let col = (x / cell_w).floor().clamp(0.0, term.cols() as f32) as usize;
    Point::new(top + row, col)
}

#[cfg(test)]
#[path = "term_paths_tests.rs"]
mod tests;
