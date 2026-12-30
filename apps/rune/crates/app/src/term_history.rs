//! What a terminal printed, kept across a restart of the host: its text is saved with the
//! project's terminal layout, and a tab that comes back with a fresh shell shows it above the
//! new prompt (React's `extractScrollback` and `restoreScrollback`).

use std::collections::BTreeMap;

use model::persistence::terminal_layout::{Printed, saved_output};
use troupe_term::Term;
use troupe_term::selection::Selection;

use crate::State;

/// The text `term` shows, one entry per line however wide the pane is. None for an empty one,
/// and while a full-screen program covers it: that program's screen is no history.
pub fn text_of(term: &Term) -> Option<Vec<String>> {
    if term.alt_screen() {
        return None;
    }
    let text = Selection::all(term.lines()).text(term.lines());
    let text = text.trim_end();
    (!text.is_empty()).then(|| text.split('\n').map(|line| line.trim_end().to_owned()).collect())
}

/// Writes `lines` into a new terminal, its cursor below them. Only text: a stored line can't
/// change a mode of the terminal the fresh shell gets.
pub fn fill(term: &mut Term, lines: &[String]) {
    for line in lines {
        let text: String = line.chars().filter(|c| !c.is_control()).collect();
        term.advance(text.as_bytes());
        term.advance(b"\r\n");
    }
}

/// The lines of a saved output. A program's raw output is run through a terminal first.
fn lines_of(printed: Printed) -> Vec<String> {
    match printed {
        Printed::Lines(lines) => lines,
        Printed::Raw(raw) => {
            let mut term = Term::with_scrollback(200, 50, model::persistence::terminal_layout::MAX_LINES);
            term.advance(raw.as_bytes());
            text_of(&term).unwrap_or_default()
        }
    }
}

impl State {
    /// What restored tab `id` of `project` printed before, for the shell that takes its place.
    pub(crate) fn saved_terminal_text(&self, project: &str, id: &str) -> Vec<String> {
        let saved = self.session.terms.layouts.get(project).and_then(|l| saved_output(l, id));
        saved.map(lines_of).unwrap_or_default()
    }

    /// The text of every terminal this client has open, by id.
    pub(crate) fn terminal_texts(&self) -> BTreeMap<String, Vec<String>> {
        let views = self.session.terms.views.iter();
        views.filter_map(|(id, view)| Some((id.clone(), text_of(&*view.cells.lock().ok()?)?))).collect()
    }
}

#[cfg(test)]
#[path = "term_history_tests.rs"]
mod tests;
