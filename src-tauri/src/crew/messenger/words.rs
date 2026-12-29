//! What the crew says in the messenger by itself.

use super::Command;

/// Stands in the talk before anything is written there.
pub(super) const ABOUT: &str = "Your Troupe crew. It answers while your computer is on. \
     Only the person who connected it can write here.";

/// The menu beside the field.
pub(super) const MENU: &[(Command, &str)] = &[
    (Command::Stop, "Stop what your crew does for you here"),
    (Command::Crew, "Who is on your crew"),
];

/// The last message, when the person ended the connection in Troupe.
pub(super) const FAREWELL: &str = "This is not connected any more.";

/// So many names are told.
const MAX_NAMES: usize = 6;

/// The first message, to the one who said hello.
pub(super) fn greeting(person: &str, crew: &[String]) -> String {
    let hi = match person.split_whitespace().next() {
        Some(first) => format!("Hi {first}"),
        None => "Hi".to_string(),
    };
    let Some(someone) = crew.first() else {
        return format!("{hi}, this is your crew. Nobody is on it yet. Hire somebody in Troupe.");
    };
    format!(
        "{hi}, this is your crew: {}. Begin with a name, like this: {someone}, what came in today?",
        names(crew)
    )
}

/// "Mia, Leo and Bima", or the first ones "and 4 more".
fn names(crew: &[String]) -> String {
    let (shown, last) = match crew {
        [] => return String::new(),
        [only] => return only.clone(),
        [shown @ .., last] if crew.len() <= MAX_NAMES => (shown, last.clone()),
        _ => (
            &crew[..MAX_NAMES],
            format!("{} more", crew.len() - MAX_NAMES),
        ),
    };
    format!("{} and {last}", shown.join(", "))
}

#[cfg(test)]
#[path = "words_tests.rs"]
mod tests;
