//! The projects a person picked for the whole crew: what the Crew view says of them, what a list is
//! after a change, and the words for what goes on in one.

use serde::{Deserialize, Deserializer};
use serde_json::Value;

/// As many as the host keeps.
pub const MAX_PROJECTS: usize = 12;
/// The host's own sentence for one more.
pub const FULL: &str = "The crew can know 12 projects. Take one away first.";

/// What the Crew view says of them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct CrewProjects {
    /// This computer keeps the list. An older one never says so.
    #[serde(rename = "takesProjects")]
    pub taken: bool,
    /// Their ids, in the order they were picked.
    #[serde(rename = "projects", deserialize_with = "ids")]
    pub picked: Vec<String>,
}

/// What is no id is left out, so that one odd entry does not cost the whole view.
fn ids<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<String>, D::Error> {
    let value = Value::deserialize(from)?;
    Ok(value.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect())
}

/// One change of the list. The host takes the list as a whole, so a change is kept as what it does and
/// is done again on the list as it is when it goes out. Another device may have changed that.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Add(Vec<String>),
    /// `at` is the place it had, for an Undo.
    Take { id: String, at: usize },
    /// Undo of a [`Change::Take`].
    Back { id: String, at: usize },
}

/// `list` after `changes`.
#[must_use]
pub fn after<'a>(list: &[String], changes: impl IntoIterator<Item = &'a Change>) -> Vec<String> {
    let mut out = list.to_vec();
    for change in changes {
        match change {
            Change::Add(ids) => {
                for id in ids {
                    if !out.contains(id) {
                        out.push(id.clone());
                    }
                }
            }
            Change::Take { id, .. } => out.retain(|other| other != id),
            Change::Back { id, at } => {
                if !out.contains(id) {
                    out.insert((*at).min(out.len()), id.clone());
                }
            }
        }
    }
    out
}

/// The chats of one project that work or wait for the person. One that waits is not counted as at work.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GoesOn {
    pub needs_you: usize,
    pub at_work: usize,
}

impl GoesOn {
    /// "1 chat needs you · 2 at work". None when nothing goes on. It says that a chat does, because
    /// beside it Today says of the crew that nobody needs you.
    #[must_use]
    pub fn words(self) -> Option<String> {
        let needs = match self.needs_you {
            0 => None,
            1 => Some("1 chat needs you".to_owned()),
            n => Some(format!("{n} chats need you")),
        };
        let works = match self.at_work {
            0 => None,
            n if needs.is_some() => Some(format!("{n} at work")),
            1 => Some("1 chat at work".to_owned()),
            n => Some(format!("{n} chats at work")),
        };
        let both: Vec<String> = needs.into_iter().chain(works).collect();
        (!both.is_empty()).then(|| both.join(" · "))
    }
}

/// What it means for a project to be on the list. `unasked` are the teammates and groups that may
/// change a file without a question, by name, and `everyone` is whether that is every teammate.
#[must_use]
pub fn what_it_means(unasked: &[&str], everyone: bool) -> String {
    let who = match unasked {
        [] => return "Your crew can read there, and asks you before it changes a file.".to_owned(),
        _ if everyone => return "Your crew can read there, and may change a file there without asking.".to_owned(),
        [one] => (*one).to_owned(),
        [one, two] => format!("{one} and {two}"),
        many => format!("{} of them", many.len()),
    };
    format!("Your crew can read there. {who} may change a file there without asking, the others ask you first.")
}

#[cfg(test)]
#[path = "crew_projects_tests.rs"]
mod tests;
