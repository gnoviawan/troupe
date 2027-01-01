//! What a member is told of a message that names nobody: that it may pass, who
//! else hears it, and when to answer. The same words for every AI.

use super::{one_line, Asked};
use crate::crew::rooms::pass::WORD;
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
    lines.push(if lead == Some(member) {
        "You lead the group, but you do not have to answer each time: pass when the role of a \
         teammate who reads it fits better. A greeting or a short thank-you needs one answer, \
         and that one is yours."
            .to_string()
    } else {
        "A greeting or a short thank-you needs one answer, and who leads the group gives it: \
         pass."
            .to_string()
    });
    lines.join("\n")
}

/// For the member that has to answer because nobody else did.
#[must_use]
pub fn nobody_answered(leads: bool) -> String {
    let why = if leads {
        "You lead the group, so you answer it now."
    } else {
        "So you answer it now."
    };
    format!(
        "Everyone in the group could answer the message below, and nobody did. {why} You cannot \
         pass this time. When it fits nobody's role here, say so in one sentence, and say what \
         you can do."
    )
}

#[cfg(test)]
#[path = "hearing_tests.rs"]
mod tests;
