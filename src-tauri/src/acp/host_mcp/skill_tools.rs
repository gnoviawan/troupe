//! Inputs and descriptions of the tools for what a member knows: its skills
//! with `crew_skill_read` and `crew_skill_save`, and its notes with
//! `crew_note_change`. Only a chat that runs in a crew member's home gets them: all others
//! would carry the text of tools they may not use.

use rmcp::schemars;
use serde::{Deserialize, Serialize};

pub const READ_DESCRIPTION: &str = "Open one of your skills by its name in your list, before you \
do the work it is for. Returns when it is used, its steps and what to look out for. Without a \
name it lists your skills.";

/// What the agent reads when `crew_skill_read` outlives its wait.
pub const READ_LATE: &str = "The Troupe host did not answer in time. Try again once, or go on \
without the skill and say so.";

pub const SAVE_DESCRIPTION: &str = "Write down how the user wants a kind of work done, as a \
skill you follow next time, or change one of yours. Use it when the user tells you how from now \
on or corrects you, or to suggest a way of working you have now used more than once. Put the \
user's own words of this message in because; without them the user is asked first. Being asked \
to do the work is no reason to write down how. Write what holds every time, in the user's \
language: no names of one customer, no dates, no passwords. To change a skill, read it first and \
send all of its steps again. At most one call per message. Lines marked [user] stay as they \
are. A refused call says why; do not repeat it.";

/// What the agent reads when `crew_skill_save` outlives its wait.
pub const SAVE_LATE: &str = "The Troupe host did not answer in time. The skill may have been \
saved: do not call it again.";

pub const NOTE_DESCRIPTION: &str =
    "Change one of your notes in MEMORY.md, or drop it. Use it when \
a note is no longer true, or when a new one would say the same: change the old one and do not add \
a second one. To add a new note, append a line to MEMORY.md as you were told. A note that the user \
wrote changes only when the user writes something new about it in the message you answer. The user \
sees the change under your answer and can take it back. A refused call says why; do not repeat it.";

/// What the agent reads when `crew_note_change` outlives its wait.
pub const NOTE_LATE: &str = "The Troupe host did not answer in time. The note may have been \
changed or dropped. Giving it the same words again does no harm. Do not drop it again.";

/// Which of the tools a frame serves, and with what.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillCall {
    Read(SkillReadInput),
    Save(SkillSaveInput),
    Note(NoteChangeInput),
}

/// Input of `crew_note_change`.
#[derive(Debug, Clone, Deserialize, Serialize, schemars::JsonSchema)]
pub struct NoteChangeInput {
    /// The id of the note, which stands behind crew-note: in its line. For a line without an id,
    /// the whole line.
    pub note: String,
    /// What the note says from now on: one line of at most 500 characters, without the id. Leave
    /// it out to drop the note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// Input of `crew_skill_read`.
#[derive(Debug, Clone, Default, Deserialize, Serialize, schemars::JsonSchema)]
pub struct SkillReadInput {
    /// Its name, as your list has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill: Option<String>,
}

/// Input of `crew_skill_save`.
#[derive(Debug, Clone, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillSaveInput {
    /// The name of your skill to change. Leave it out for a new one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill: Option<String>,
    /// The base that crew_skill_read gave you. Only with skill.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<u64>,
    /// What the work is called, as the user would say it, at most 60 characters.
    pub name: String,
    /// When it is used, one line of at most 120 characters.
    pub when: String,
    /// All steps in order, 1 to 12, each one line of at most 240 characters.
    pub steps: Vec<String>,
    /// What goes wrong easily, at most 6 lines.
    #[serde(default)]
    pub look_out: Vec<String>,
    /// The user's own words that asked for this or corrected you, copied exactly from the message
    /// you are answering.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub because: Option<String>,
    /// Set this only after a refusal named a skill that is like this one, and this is different
    /// work.
    #[serde(default)]
    pub other_work: bool,
}
