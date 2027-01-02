//! What a member is told of a message that names nobody: that it may pass, who
//! else hears it, and when to answer. The same words for every AI.

use troupe_crew_words::quote::{parts, Part};

use super::{one_line, Asked};
use crate::crew::rooms::pass::{SIGN, WORD};
use crate::crew::rooms::store::ReadBy;
use crate::crew::{CrewGroup, CrewState};

/// For `member`, who heard a message of `group` with `others`.
#[must_use]
pub fn hears_block(group: &CrewGroup, crew: &CrewState, member: &str, others: &[Asked]) -> String {
    let lead = group.lead.as_deref();
    let about = |other: &Asked| {
        let title = crew.member(&other.member).map(|one| one_line(&one.title));
        let mut about: Vec<String> = title
            .into_iter()
            .filter(|title| !title.is_empty())
            .collect();
        if lead == Some(other.member.as_str()) {
            about.push("leads".to_string());
        }
        let name = one_line(&other.name);
        if about.is_empty() {
            name
        } else {
            format!("{name} ({})", about.join(", "))
        }
    };
    let (answered, reading): (Vec<&Asked>, Vec<&Asked>) =
        others.iter().partition(|other| other.answer.is_some());
    let list = |who: Vec<&Asked>| who.into_iter().map(about).collect::<Vec<_>>().join(", ");

    let mut lines = vec![
        "The message below names nobody. Everyone in the group hears it at the same moment, and \
         each of you decides alone whether to answer."
            .to_string(),
    ];
    if !reading.is_empty() {
        lines.push(format!("Who else reads it now: {}.", list(reading)));
    }
    if !answered.is_empty() {
        lines.push(format!(
            "Who answered already: {}. Answer only what is missing or wrong there. When nothing \
             is, pass.",
            list(answered)
        ));
    }
    lines.push(
        "Answer when the message fits your role, when it goes on with something you said or \
         asked, when it wants something from each of you, or when you know something that the \
         others cannot know. Then answer only your own part, and do not say who else should \
         answer."
            .to_string(),
    );
    lines.push(format!(
        "Otherwise pass: your whole reply is {WORD} and nothing else. Decide this first, and use \
         no tool to find it out. Nobody sees that you passed, so do not write that you have \
         nothing to add or that nothing is missing."
    ));
    lines.push(format!(
        "{} When nothing comes after it, you pass, and the emoji is there. It never takes the \
         place of an answer that is yours to give.",
        reacts()
    ));
    lines.push(if lead == Some(member) {
        "You lead the group, but you do not have to answer each time: pass when the role of a \
         teammate who reads it fits better. A greeting, a thank-you or an \"ok\" needs one \
         answer, and that one is yours, in words or as a reaction alone. When you only react and \
         nobody else writes, that ends it, and nobody is asked again. So never only react to a \
         question, or to work that nobody takes."
            .to_string()
    } else {
        "A greeting or a short thank-you needs one answer, and who leads the group gives it: \
         pass, or only react."
            .to_string()
    });
    lines.join("\n")
}

/// How a member reacts to the message it is told of.
fn reacts() -> String {
    format!(
        "You can react to the message below, as a person in a group chat would: begin your reply \
         with {SIGN}, with one emoji of your choice that fits what the message says. The user \
         sees the emoji on the message at once. Most messages need none. It fits a thank-you, \
         good news, or something that you take care of. When you need tools or time first, write \
         the sign on its own before you begin to work, then do the work, then answer: so the \
         user sees that you took it up."
    )
}

/// For a member that was asked by name, or answers alone.
#[must_use]
pub fn may_react() -> String {
    format!("{} You still have to answer in words.", reacts())
}

/// Whether the user asks something in `message`, as far as a question mark tells
/// that. One inside an address is none, and neither is one in what they quote.
#[must_use]
pub fn asks(message: &str) -> bool {
    parts(message).into_iter().any(|part| match part {
        Part::Typed(words) => words
            .match_indices(['?', '\u{FF1F}', '\u{61F}'])
            .any(|(at, mark)| mark != "?" || !is_in_address(&words[..at], &words[at + 1..])),
        Part::Quoted(_) => false,
    })
}

/// Whether the `?` between `before` and `after` belongs to an address, such as
/// `https://shop.id/list?new` or `shop.id/list?page=2`.
fn is_in_address(before: &str, after: &str) -> bool {
    let in_name = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '%');
    let value = after.trim_start_matches(in_name);
    let word = before.rsplit(char::is_whitespace).next();
    value.len() < after.len()
        && (value.starts_with('=') || word.is_some_and(|word| word.contains("://")))
}

/// For the member that has to answer because nobody else did, of those the message
/// was `read_by`.
#[must_use]
pub fn nobody_answered(leads: bool, read_by: ReadBy) -> String {
    let what = match read_by {
        ReadBy::Everyone => "Everyone in the group could answer the message below, and nobody did.",
        ReadBy::Some => {
            "The message below was for everyone in the group. Who had time for it read it and did \
             not answer. The others were busy or paused and have not read it."
        }
        ReadBy::Nobody => {
            "The message below was for everyone in the group, and nobody has read it yet, because \
             all of you were busy or paused."
        }
    };
    let why = if leads {
        "You lead the group, so you answer it now."
    } else {
        "So you answer it now."
    };
    format!(
        "{what} {why} You cannot pass this time. When it fits nobody's role here, say so in one \
         sentence, and say what you can do."
    )
}

#[cfg(test)]
#[path = "hearing_tests.rs"]
mod tests;
