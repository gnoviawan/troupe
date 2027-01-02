//! Messages that stand somewhere else as well, each run of them as one line: in a crew member's
//! own chat, what was said in a group, and the rounds of a job that its card folds away.

use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use model::acp::types::ChatMessage;
use rune::El;
use theme::Tokens;

use super::timeline::{Row, RowKind};

/// The runs of one chat, and how each is drawn.
pub struct Folds<S> {
    /// For each run the ids of its messages on the person's side, oldest first. A run has those
    /// and all that comes until the next message on that side.
    pub runs: Rc<Vec<Vec<String>>>,
    /// Messages on the person's side that the host wrote and that something else on the page says as
    /// well. They draw nothing, and the answer after them still begins with who speaks.
    pub quiet: Rc<BTreeSet<String>>,
    /// The line of the run that begins with a message id. It is told whether the run is what the
    /// turn that goes on now belongs to, and whether this is the phone shell.
    pub line: Rc<dyn Fn(&S, &'static Tokens, &str, bool, bool) -> El>,
}

impl<S> Clone for Folds<S> {
    fn clone(&self) -> Self {
        Folds { runs: self.runs.clone(), quiet: self.quiet.clone(), line: self.line.clone() }
    }
}

/// `rows` with one row in the place of each run. An agent switch inside a run stays a row.
pub(super) fn fold(rows: Vec<Row>, messages: &[ChatMessage], runs: &[Vec<String>]) -> Vec<Row> {
    let begins: HashMap<&str, bool> = runs.iter().flat_map(|run| run.iter().enumerate().map(|(n, id)| (id.as_str(), n == 0))).collect();
    if begins.is_empty() {
        return rows;
    }
    let mut out: Vec<Row> = Vec::with_capacity(rows.len());
    // Where the line of the run being read is.
    let mut run: Option<usize> = None;
    for row in rows {
        match &row.kind {
            RowKind::User(index) => {
                let part = messages.get(*index).and_then(|m| begins.get(m.id.as_str()).copied());
                match part {
                    Some(true) => {
                        run = Some(out.len());
                        out.push(Row { key: row.key, kind: RowKind::Fold { index: *index, active: false } });
                        continue;
                    }
                    Some(false) if run.is_some() => continue,
                    _ => run = None,
                }
            }
            RowKind::Activity(activity) => {
                if let Some(at) = run {
                    if let RowKind::Fold { active, .. } = &mut out[at].kind {
                        *active |= activity.active;
                    }
                    continue;
                }
            }
            RowKind::Reply { .. } | RowKind::Trace(_) if run.is_some() => continue,
            RowKind::Reply { .. } | RowKind::Trace(_) | RowKind::Fold { .. } | RowKind::Switch(_) | RowKind::Worktree => {}
        }
        out.push(row);
    }
    out
}

#[cfg(test)]
#[path = "folds_tests.rs"]
mod tests;
