//! Who hears a message to a group that names nobody, and the words for it: in the settings, under the
//! message box, for those who still decide whether to answer, and for who read it and said nothing.

use crate::crew_groups::{Answers, CrewGroupView};
use crate::crew_room_words::name_list;
use crate::crew_rooms::{Turn, TurnState, WaitsFor};

/// More names than this are a count.
const MOST_NAMES: usize = 3;

/// "Nina, Raka and Mia", or "4 teammates".
#[must_use]
pub fn who(names: &[&str]) -> String {
    if names.len() > MOST_NAMES {
        format!("{} teammates", names.len())
    } else {
        name_list(names)
    }
}

/// Who gets a message that names nobody.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hears<'a> {
    Everyone,
    /// The one who leads, by name.
    Lead(&'a str),
    Nobody,
}

impl<'a> Hears<'a> {
    /// `lead` is the name of who leads the group, when they are in it. One teammate alone has nobody
    /// to hear it with.
    #[must_use]
    pub fn of(group: &CrewGroupView, lead: Option<&'a str>) -> Self {
        match (lead, group.who_answers()) {
            (None, _) | (_, Answers::Named) => Hears::Nobody,
            (Some(_), Answers::Everyone) if group.members.len() > 1 => Hears::Everyone,
            (Some(lead), _) => Hears::Lead(lead),
        }
    }
}

/// A choice under "Who answers".
#[must_use]
pub fn choice(answers: Answers, lead: Option<&str>) -> String {
    match answers {
        Answers::Everyone => "Everyone, by their role".to_owned(),
        Answers::Lead => format!("Only {}", lead.unwrap_or("the lead")),
        Answers::Named => "Only who I mention".to_owned(),
    }
}

/// What that choice does.
#[must_use]
pub fn choice_note(answers: Answers, lead: Option<&str>) -> String {
    let lead = lead.unwrap_or("The lead");
    match answers {
        Answers::Everyone => format!(
            "Each teammate reads it and answers when it's for them. {lead} steps in when nobody does. This uses more of your plan."
        ),
        Answers::Lead => format!("{lead} answers, or picks who does."),
        Answers::Named => "Nobody reads a message that mentions nobody.".to_owned(),
    }
}

/// What leading a group is, beside the one who does.
#[must_use]
pub fn leads_note(answers: Answers) -> &'static str {
    match answers {
        Answers::Everyone => "Steps in if nobody answers",
        Answers::Lead | Answers::Named => "Picks who answers",
    }
}

/// Of those who still decide whether to answer.
#[must_use]
pub fn reading_words(turns: &[&Turn]) -> String {
    let names: Vec<&str> = turns.iter().map(|turn| turn.member_name.as_str()).collect();
    let (who, one) = (who(&names), names.len() == 1);
    let has_no_place =
        |turn: &&Turn| turn.state == TurnState::Queued && turn.waits_for == Some(WaitsFor::Host);
    if turns.iter().all(has_no_place) {
        return format!(
            "{who} {} it when another job is done",
            if one { "reads" } else { "read" }
        );
    }
    format!("{who} {} reading it", if one { "is" } else { "are" })
}

/// Of those who were stopped while they decided.
#[must_use]
pub fn stopped_words(turns: &[&Turn]) -> String {
    let names: Vec<&str> = turns.iter().map(|turn| turn.member_name.as_str()).collect();
    format!(
        "{} {} stopped before the end.",
        who(&names),
        if names.len() == 1 { "was" } else { "were" }
    )
}

/// What a teammate answers, alone, to a message that needs nothing from them.
const PASS: &str = "<pass/>";
/// It in a teammate's own chat.
pub const PASSED: &str = "Read it and had nothing to add";

/// An answer as a person reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Said<'a> {
    pub words: &'a str,
    /// They read the message and had nothing to say.
    pub passed: bool,
}

/// `text` without the sign that its teammate passes, which stands on the first or the last line. While
/// more comes (`open`) a part of the sign is not there either.
#[must_use]
pub fn said(text: &str, open: bool) -> Said<'_> {
    let is_sign = |line: &str| line.chars().filter(|c| !c.is_whitespace()).eq(PASS.chars());
    let all = text.trim();
    let last = all.rfind('\n').map_or(0, |at| at + 1);
    let first = all.find('\n').unwrap_or(all.len());
    if is_sign(&all[last..]) {
        let words = all[..last].trim_end();
        return Said {
            words,
            passed: words.is_empty(),
        };
    }
    if is_sign(&all[..first]) {
        return Said {
            words: all[first..].trim_start(),
            passed: false,
        };
    }
    let begun = &all[last..];
    if open && !begun.is_empty() && PASS.starts_with(begun) {
        return Said {
            words: all[..last].trim_end(),
            passed: false,
        };
    }
    Said {
        words: text,
        passed: false,
    }
}

#[cfg(test)]
#[path = "crew_hearing_tests.rs"]
mod tests;
