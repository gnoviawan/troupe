//! Who hears a message to a group that names nobody, and the words for it: in the settings, under the
//! message box, for those who still decide whether to answer, and for who read it and said nothing.

use troupe_crew_words::pass;

use crate::crew_groups::{Answers, CrewGroupView};
use crate::crew_room_words::name_list;
use crate::crew_rooms::{Reaction, Turn, TurnState, WaitsFor};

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

/// One turn for each member of `turns`: who still reads the message before hears the next one too, and
/// is one reader all the same.
#[must_use]
pub fn readers<'a>(turns: &[&'a Turn]) -> Vec<&'a Turn> {
    let mut readers: Vec<&Turn> = Vec::new();
    for turn in turns {
        if readers.iter().all(|one| one.member_id != turn.member_id) {
            readers.push(turn);
        }
    }
    readers
}

/// "are reading", of those who still decide whether to answer, with one turn for each: what follows
/// their names.
#[must_use]
pub fn reading_words(turns: &[&Turn]) -> &'static str {
    match (turns.iter().all(|turn| has_no_place(turn)), turns.len() == 1) {
        (true, true) => "reads it when another job is done",
        (true, false) => "read it when another job is done",
        (false, true) => "is reading",
        (false, false) => "are reading",
    }
}

/// What everybody at it in a group does, in one line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AtWorkWords {
    /// "Raka and Bima are working, Nina is reading, 2 waiting".
    pub full: String,
    /// The same where that has no room: "2 working, 1 reading, 2 waiting".
    pub counts: String,
    /// And where that has none either: "3 at work, 2 waiting".
    pub brief: String,
    /// With everybody's name, for who cannot see the faces.
    pub named: String,
}

/// The line for who works, who reads and who waits, each of them with one turn or more.
#[must_use]
pub fn at_work_words(works: &[&Turn], reads: &[&Turn], waits: &[&Turn]) -> AtWorkWords {
    let [works, reads, waits] = [works, reads, waits].map(readers);
    let named = |turns: &[&Turn], does: &str| {
        let names: Vec<&str> = turns.iter().map(|turn| turn.member_name.as_str()).collect();
        (!turns.is_empty()).then(|| format!("{} {does}", name_list(&names)))
    };
    let count = |count: usize, does: &str| (count > 0).then(|| format!("{count} {does}"));
    let are = |turns: &[&Turn], does: &str| format!("{} {does}", if turns.len() == 1 { "is" } else { "are" });
    let (working, reading) = (named(&works, &are(&works, "working")), named(&reads, reading_words(&reads)));
    let (now, later): (Vec<&Turn>, Vec<&Turn>) = reads.iter().copied().partition(|turn| !has_no_place(turn));
    let join = |parts: [Option<String>; 3]| parts.into_iter().flatten().collect::<Vec<_>>().join(", ");
    AtWorkWords {
        named: join([working.clone(), reading.clone(), named(&waits, &are(&waits, "waiting"))]),
        full: join([working, reading, count(waits.len(), "waiting")]),
        brief: join([count(works.len() + now.len(), "at work"), count(later.len() + waits.len(), "waiting"), None]),
        counts: join([count(works.len(), "working"), count(now.len(), "reading"), count(later.len() + waits.len(), "waiting")]),
    }
}

/// Every job of the computer is taken, so it does not read yet either.
fn has_no_place(turn: &Turn) -> bool {
    turn.state == TurnState::Queued && turn.waits_for == Some(WaitsFor::Host)
}

/// "Mia and Bima reacted 👍".
#[must_use]
pub fn reacted_words(reaction: &Reaction<'_>) -> String {
    format!("{} reacted {}", name_list(&reaction.names), reaction.emoji)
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

/// An answer in a teammate's own chat as a person reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub words: String,
    /// What stands in place of an answer that is only the signs for it: they read the message and had
    /// nothing to say.
    pub passed: Option<String>,
    /// The same for a reaction alone that came before the work, so that there is more to come.
    pub reacted: Option<String>,
}

/// `text` without the signs that its teammate passes or reacts. While more comes (`open`) nothing
/// stands there that is a part of a sign, or can still become it.
#[must_use]
pub fn said(text: &str, open: bool) -> Said {
    if open {
        let mut words = pass::so_far(text).text;
        if words.len() < text.len() {
            words.truncate(words.trim_end().len());
        }
        return Said { words, passed: None, reacted: None };
    }
    let reply = pass::read(text);
    let is_alone = reply.is_pass && reply.text.is_none();
    let reacted = reply.reaction.filter(|_| is_alone).map(|emoji| format!("Reacted {emoji}"));
    let passed = is_alone.then(|| format!("{} and had nothing to add", reacted.as_deref().unwrap_or("Read it")));
    Said { passed, reacted, words: reply.text.unwrap_or_default() }
}

#[cfg(test)]
#[path = "crew_hearing_tests.rs"]
mod tests;
