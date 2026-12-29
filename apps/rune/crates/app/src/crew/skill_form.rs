//! What stands in the sheet of a skill: the words as they are typed, what they were, and what the
//! host said of them since. Drawing it is `skill_sheet`, and its requests are `skill_calls`.

use model::crew_skills::{MAX_LINE, MAX_LOOK_OUT, MAX_NAME, MAX_STEPS, MAX_WHEN};
use rune::TextEdit;
use troupe_protocol::ws::{CrewSkillDetail, CrewSkillFields, CrewSkillLine, CrewSkillLineBy, CrewSkillOffer, CrewSkillText};

use super::initiative_settings::Request;
use super::skill_stranger::Strangers;

/// What the sheet is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Of {
    New,
    /// By the skill's id.
    Skill(String),
    /// By the suggestion's id.
    Offer(String),
}

/// What the sheet was opened from. It is on screen for as long as that is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Over {
    /// About → Abilities.
    #[default]
    Abilities,
    /// An answer in this chat, or in a group that has it.
    Chat(String),
    Today,
}

/// How far the read of the whole skill is. The list has no steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Read {
    Wanted,
    Asked,
    Failed,
    Done,
}

/// The lists of lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Steps,
    LookOut,
}

impl Part {
    pub fn most(self) -> usize {
        match self {
            Part::Steps => MAX_STEPS,
            Part::LookOut => MAX_LOOK_OUT,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Name,
    When,
    Line(Part, usize),
}

impl Field {
    pub fn key(self) -> String {
        match self {
            Field::Name => "crew-skill-name".to_owned(),
            Field::When => "crew-skill-when".to_owned(),
            Field::Line(Part::Steps, n) => format!("crew-skill-step-{n}"),
            Field::Line(Part::LookOut, n) => format!("crew-skill-look-{n}"),
        }
    }

    fn most(self) -> usize {
        match self {
            Field::Name => MAX_NAME,
            Field::When => MAX_WHEN,
            Field::Line(..) => MAX_LINE,
        }
    }
}

/// What the words in a sheet were typed over, when it went away meanwhile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Was {
    /// The skill was deleted.
    Skill,
    /// The suggestion is not open any more.
    Offer,
}

/// What the sheet asked the host for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Doing {
    Save,
    /// Keep a suggestion.
    Keep,
    /// "No thanks".
    Refuse,
    /// Which words count after the file was changed outside: the file's, or ours.
    Take(bool),
    /// Use it outside its group too, and whether it is switched on for that.
    Everywhere(bool),
}

/// Why something did not happen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Fault {
    pub words: String,
    /// The skill it is about, which can be opened.
    pub open: Option<String>,
}

impl Fault {
    pub fn new(words: impl Into<String>) -> Fault {
        Fault { words: words.into(), open: None }
    }
}

pub(crate) struct SkillSheet {
    /// Tells this sheet from another one in an answer.
    pub id: u64,
    pub member: String,
    pub of: Of,
    pub over: Over,
    /// Closed with words in it that could not be saved then. It is not on screen until it is asked for.
    pub aside: bool,
    pub read: Read,
    /// The skill as the host told it, and what a save goes over.
    pub detail: Option<CrewSkillDetail>,
    pub name: TextEdit,
    pub when: TextEdit,
    pub steps: Vec<TextEdit>,
    pub look_out: Vec<TextEdit>,
    /// What the fields held when they were filled.
    opened: CrewSkillFields,
    /// The lines that the teammate wrote. Every other one is the person's.
    theirs: Vec<String>,
    /// What of a suggestion has an address that the person never wrote. It stays with the words.
    pub strangers: Strangers,
    /// Somebody changed the skill while something was typed here.
    pub newer: Option<CrewSkillDetail>,
    /// What was asked for and has no yes yet.
    pub(super) sent: Option<(Doing, Request)>,
    pub doing: Option<Doing>,
    pub fault: Option<Fault>,
    /// Shows the earlier versions in place of the fields.
    pub versions: bool,
    /// What it was about until that went. What is typed stays.
    pub was: Option<Was>,
    /// The group that keeps to itself which the words come from, as a sentence says it. A save cannot
    /// keep them there once their suggestion or their skill went.
    pub kept_to: Option<String>,
}

fn odd(letter: char) -> bool {
    letter.is_control() || matches!(letter, '\u{2028}' | '\u{2029}')
}

/// One line, as the host takes it.
fn one_line(text: &str) -> String {
    if text.trim().contains(odd) {
        text.replace(odd, " ").split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        text.trim().to_owned()
    }
}

/// A pasted line without the number or the dot it had in its list.
fn bare(line: &str) -> &str {
    let line = line.trim();
    let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let numbered = (1..=2).contains(&digits).then(|| line[digits..].strip_prefix(". ").or_else(|| line[digits..].strip_prefix(") "))).flatten();
    numbered.or_else(|| ["- ", "* ", "\u{2022} "].iter().find_map(|mark| line.strip_prefix(mark))).unwrap_or(line).trim()
}

fn lines(edits: &[TextEdit]) -> Vec<String> {
    edits.iter().map(|edit| one_line(&edit.text)).filter(|line| !line.is_empty()).collect()
}

/// The lines in fields, with an empty one after them while there is room.
fn rows(lines: &[CrewSkillLine], part: Part) -> Vec<TextEdit> {
    let mut rows: Vec<TextEdit> = lines.iter().map(|line| TextEdit::new(&line.text)).collect();
    room(&mut rows, part);
    rows
}

fn room(rows: &mut Vec<TextEdit>, part: Part) {
    if rows.len() < part.most() && rows.last().is_none_or(|last| !last.text.trim().is_empty()) {
        rows.push(TextEdit::default());
    }
}

impl SkillSheet {
    pub fn new(id: u64, member: &str, of: Of) -> SkillSheet {
        let nothing = CrewSkillFields { name: String::new(), when: String::new(), steps: vec![], look_out: vec![] };
        SkillSheet {
            id,
            member: member.to_owned(),
            read: if matches!(of, Of::Skill(_)) { Read::Wanted } else { Read::Done },
            of,
            over: Over::default(),
            aside: false,
            detail: None,
            name: TextEdit::default(),
            when: TextEdit::default(),
            steps: rows(&[], Part::Steps),
            look_out: rows(&[], Part::LookOut),
            opened: nothing,
            theirs: Vec::new(),
            strangers: Strangers::default(),
            newer: None,
            sent: None,
            doing: None,
            fault: None,
            versions: false,
            was: None,
            kept_to: None,
        }
    }

    /// The sheet of a suggestion, whose words can be changed before they are kept.
    pub fn offered(id: u64, member: &str, offer: &CrewSkillOffer) -> SkillSheet {
        let mut sheet = SkillSheet::new(id, member, Of::Offer(offer.id.clone()));
        sheet.put(&offer.text);
        sheet.strangers = Strangers::of(offer);
        sheet
    }

    /// These words in the fields.
    pub fn fill(&mut self, text: &CrewSkillText) {
        self.name.replace_text(text.name.as_str());
        self.when.replace_text(text.when.as_str());
        self.steps = rows(&text.steps, Part::Steps);
        self.look_out = rows(&text.look_out, Part::LookOut);
    }

    /// These words in the fields, with nothing typed over them.
    fn put(&mut self, text: &CrewSkillText) {
        self.fill(text);
        self.over(text);
        self.opened = self.fields();
    }

    /// What is typed counts as typed over `text`.
    fn over(&mut self, text: &CrewSkillText) {
        let all = text.steps.iter().chain(&text.look_out);
        self.theirs = all.filter(|line| line.by == CrewSkillLineBy::Member).map(|line| line.text.clone()).collect();
        self.opened = CrewSkillFields {
            name: text.name.clone(),
            when: text.when.clone(),
            steps: text.steps.iter().map(|line| line.text.clone()).collect(),
            look_out: text.look_out.iter().map(|line| line.text.clone()).collect(),
        };
    }

    /// The same for words that were typed over something else before. A line that the teammate wrote there
    /// does not become the person's because it is not in `text`.
    fn moved_over(&mut self, text: &CrewSkillText) {
        let before = std::mem::take(&mut self.theirs);
        self.over(text);
        let all = text.steps.iter().chain(&text.look_out);
        self.theirs.extend(before.into_iter().filter(|line| all.clone().all(|now| now.text != *line)));
    }

    /// The host told the skill. What a person typed stays, and is asked about when the words under it
    /// are others now.
    pub fn heard(&mut self, detail: CrewSkillDetail) {
        self.read = Read::Done;
        let known = self.detail.as_ref().map(|known| known.skill.rev);
        if known.is_none() && self.was == Some(Was::Offer) {
            self.moved_over(&detail.text);
            // It has these words already.
            if self.filled() {
                self.detail = Some(detail);
            } else {
                self.show(detail);
            }
            return;
        }
        if known == Some(detail.skill.rev) {
            self.detail = Some(detail);
            return;
        }
        let typed = known.is_some() && self.filled();
        let mut there = SkillSheet::new(0, "", Of::New);
        there.put(&detail.text);
        if typed && there.fields() != self.fields() {
            self.newer = Some(detail);
            return;
        }
        self.show(detail);
    }

    /// The answer about the file was for words that it no longer has, so nothing happened. What it says
    /// now takes their place, and the question stands again.
    pub fn file_moved(&mut self, now: Option<CrewSkillDetail>, why: Fault) {
        self.sent = None;
        let again = now.as_ref().is_none_or(|now| now.skill.file_changed);
        match now {
            Some(now) => self.heard(now),
            None => self.read = Read::Wanted,
        }
        if self.newer.is_none() {
            self.fault = Some(if again { Fault::new("The file was changed again. Look at what it says now.") } else { why });
        }
    }

    /// What was typed over is not there any more. The words stay, as a new skill.
    pub fn went(&mut self, was: Was) {
        self.opened = SkillSheet::new(0, "", Of::New).opened;
        (self.of, self.was, self.versions) = (Of::New, Some(was), false);
        (self.detail, self.newer, self.sent, self.fault) = (None, None, None, None);
        self.read = Read::Done;
    }

    /// The change that a teammate suggested is not open any more. The words stay, over the skill as it is
    /// now, which has to be read first.
    pub fn over_skill(&mut self, skill: String) {
        (self.of, self.was, self.read) = (Of::Skill(skill), Some(Was::Offer), Read::Wanted);
        (self.sent, self.fault) = (None, None);
    }

    /// The host's words take the place of what is in the fields.
    pub fn show(&mut self, detail: CrewSkillDetail) {
        self.put(&detail.text);
        self.strangers = Strangers::default();
        (self.was, self.kept_to) = (None, None);
        self.detail = Some(detail);
        self.newer = None;
        self.sent = None;
        self.fault = None;
    }

    /// What is typed stays, over the host's newer words.
    pub fn keep_mine(&mut self) {
        if let Some(newer) = self.newer.take() {
            self.moved_over(&newer.text);
            self.detail = Some(newer);
            self.fault = None;
        }
    }

    /// What a save sends.
    pub fn fields(&self) -> CrewSkillFields {
        CrewSkillFields {
            name: one_line(&self.name.text),
            when: one_line(&self.when.text),
            steps: lines(&self.steps),
            look_out: lines(&self.look_out),
        }
    }

    /// The same, each line with whose it is, to be read.
    pub fn typed_words(&self) -> CrewSkillText {
        let whose = |part: Part| -> Vec<CrewSkillLine> {
            let lines = lines(self.part(part)).into_iter();
            let by = |text: &String| if self.theirs.contains(text) { CrewSkillLineBy::Member } else { CrewSkillLineBy::User };
            lines.map(|text| CrewSkillLine { by: by(&text), text }).collect()
        };
        let CrewSkillFields { name, when, .. } = self.fields();
        CrewSkillText { name, when, steps: whose(Part::Steps), look_out: whose(Part::LookOut) }
    }

    /// Something was typed that the host does not have.
    pub fn filled(&self) -> bool {
        self.fields() != self.opened
    }

    /// The skill under the words is not read, so nobody knows what a save would go over.
    pub fn unread(&self) -> bool {
        matches!(self.of, Of::Skill(_)) && self.detail.is_none()
    }

    /// A request is on the wire. One whose link closed is not.
    pub fn busy(&self) -> bool {
        self.doing.is_some()
    }

    pub fn part(&self, part: Part) -> &[TextEdit] {
        match part {
            Part::Steps => &self.steps,
            Part::LookOut => &self.look_out,
        }
    }

    fn part_mut(&mut self, part: Part) -> &mut Vec<TextEdit> {
        match part {
            Part::Steps => &mut self.steps,
            Part::LookOut => &mut self.look_out,
        }
    }

    pub fn edit(&mut self, field: Field) -> Option<&mut TextEdit> {
        match field {
            Field::Name => Some(&mut self.name),
            Field::When => Some(&mut self.when),
            Field::Line(part, n) => self.part_mut(part).get_mut(n),
        }
    }

    /// Whether the line is the person's. On a new skill they all are, so there none says it.
    pub fn mine(&self, line: &TextEdit) -> bool {
        let line = one_line(&line.text);
        self.of != Of::New && !line.is_empty() && !self.theirs.contains(&line)
    }

    /// Something was typed into `field`. A list that was pasted becomes a row for each of its lines.
    /// The row that has the end of it, when that is another one.
    pub fn typed(&mut self, field: Field) -> Option<Field> {
        self.fault = None;
        let Field::Line(part, n) = field else { return None };
        let rows = self.part_mut(part);
        let pasted = rows.get(n).map(|row| row.text.clone()).filter(|text| text.contains(['\n', '\r']));
        let mut last = n;
        if let Some(pasted) = pasted {
            let found: Vec<&str> = pasted.lines().map(bare).filter(|line| !line.is_empty()).collect();
            if let Some(row) = rows.get_mut(n) {
                row.replace_text(found.first().copied().unwrap_or_default());
            }
            for (more, line) in found.iter().enumerate().skip(1) {
                last = n + more;
                rows.insert(last, TextEdit::new(*line));
            }
        }
        room(rows, part);
        (last != n).then_some(Field::Line(part, last))
    }

    /// Enter: on to the next field, with a new row in a list when the next one is taken.
    pub fn next(&mut self, field: Field) -> Option<Field> {
        let Field::Line(part, n) = field else {
            return Some(if field == Field::Name { Field::When } else { Field::Line(Part::Steps, 0) });
        };
        let rows = self.part_mut(part);
        if rows.get(n).is_none_or(|row| row.text.trim().is_empty()) {
            return None;
        }
        let free = rows.get(n + 1).is_some_and(|next| next.text.trim().is_empty());
        if !free && rows.len() < part.most() {
            rows.insert(n + 1, TextEdit::default());
        }
        (n + 1 < rows.len()).then_some(Field::Line(part, n + 1))
    }

    pub fn remove(&mut self, part: Part, n: usize) {
        self.fault = None;
        let rows = self.part_mut(part);
        if n < rows.len() {
            rows.remove(n);
        }
        room(rows, part);
    }

    /// What stands in `field`.
    pub fn shown(&self, field: Field) -> Option<&TextEdit> {
        match field {
            Field::Name => Some(&self.name),
            Field::When => Some(&self.when),
            Field::Line(part, n) => self.part(part).get(n),
        }
    }

    /// What is wrong with the length of `field`.
    pub fn too_long(&self, field: Field) -> Option<String> {
        match one_line(&self.shown(field)?.text).chars().count().saturating_sub(field.most()) {
            0 => None,
            1 => Some("This is 1 letter too long.".to_owned()),
            over => Some(format!("This is {over} letters too long.")),
        }
    }

    /// What is wrong with the number of lines of `part`.
    pub fn too_many(&self, part: Part) -> Option<String> {
        let (count, most) = (lines(self.part(part)).len(), part.most());
        (count > most).then(|| format!("There is room for {most} lines, and here are {count}. Take some out, or put two in one."))
    }

    /// The first field that keeps the words from being saved, and why.
    pub fn missing(&self, name: &str) -> Option<(Field, String)> {
        let fields = self.fields();
        if fields.name.is_empty() {
            return Some((Field::Name, "Give the skill a name.".to_owned()));
        }
        if fields.when.is_empty() {
            return Some((Field::When, format!("Say when {name} uses it.")));
        }
        if fields.steps.is_empty() {
            return Some((Field::Line(Part::Steps, 0), "Write at least one step.".to_owned()));
        }
        let list = |part: Part| (0..self.part(part).len()).map(move |n| Field::Line(part, n));
        let mut all = [Field::Name, Field::When].into_iter().chain(list(Part::Steps)).chain(list(Part::LookOut));
        let long = all.find(|field| self.too_long(*field).is_some());
        // What is wrong stands at the field already.
        if let Some(field) = long {
            return Some((field, "One line is too long. Make it shorter first.".to_owned()));
        }
        let many = [Part::Steps, Part::LookOut].into_iter().find(|part| self.too_many(*part).is_some())?;
        Some((Field::Line(many, 0), "There are too many lines. Take some out first.".to_owned()))
    }
}

#[cfg(test)]
#[path = "skill_form_tests.rs"]
mod tests;
