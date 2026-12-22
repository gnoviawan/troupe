//! What the routine dialog holds while a person checks or writes a routine: the picker, the
//! text fields it reads from, and the payload it saves.

use model::crew_routine_when::{self as when, Repeat, When};
use model::crew_routines::{CrewRoutine, MAX_MESSAGE_BYTES, Missed, clip_bytes, name_from};
use rune::TextEdit;
use serde_json::{Value, json};

use super::routines::Then;

/// Where an error is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    When,
    What,
    /// Above the buttons.
    Form,
}

impl Field {
    /// The field a host validation message is about.
    pub fn of_issue(message: &str) -> Field {
        let message = message.to_lowercase();
        let about = |words: &[&str]| words.iter().any(|word| message.contains(word));
        if about(&["schedule", "cron", "timezone", "every_ms", "when", "trigger"]) {
            Field::When
        } else if about(&["message", "name", "template"]) {
            Field::What
        } else {
            Field::Form
        }
    }
}

pub(crate) struct Draft {
    pub member: String,
    /// The routine it edits. None until a new one is first saved.
    pub routine: Option<String>,
    pub revision: i64,
    /// Nobody has approved the stored revision yet.
    pub proposed: bool,
    /// The main button turns the routine on, rather than saving an edit to one that exists.
    pub turns_on: bool,
    /// Opened empty, rather than on a routine the host has.
    pub fresh: bool,
    enabled: bool,
    name: String,
    /// The sentence this device sent the member, to quote.
    pub sentence: Option<String>,
    /// Started by something arriving: the picker does not apply.
    pub event: bool,
    /// The host's words for a schedule the picker cannot say.
    pub when_label: String,
    pub when: When,
    pub time: TextEdit,
    pub dates: TextEdit,
    pub every: TextEdit,
    pub message: TextEdit,
    pub missed: Missed,
    /// The When row is unfolded into the picker.
    pub when_open: bool,
    /// It ran once from here.
    pub tried: bool,
    pub saving: Option<Then>,
    pub error: Option<(Field, String)>,
    /// The host has a newer revision; the next list brings it.
    pub conflict: bool,
    /// What the host has, to tell an edit from a look.
    opened: Option<(When, String, Missed)>,
    /// When the dialog opened: a new interval counts from here, so a retry sends the same save.
    since: i64,
}

impl Draft {
    pub fn new(member: &str, now: i64) -> Draft {
        let mut draft = Draft {
            member: member.to_owned(),
            routine: None,
            revision: 0,
            proposed: false,
            turns_on: true,
            fresh: true,
            enabled: false,
            name: String::new(),
            sentence: None,
            event: false,
            when_label: String::new(),
            when: When::default(),
            time: TextEdit::default(),
            dates: TextEdit::default(),
            every: TextEdit::default(),
            message: TextEdit::default(),
            missed: Missed::default(),
            when_open: false,
            tried: false,
            saving: None,
            error: None,
            conflict: false,
            opened: None,
            since: now,
        };
        draft.show(When::default());
        draft
    }

    pub fn of(routine: &CrewRoutine, sentence: Option<String>, now: i64) -> Draft {
        let mut draft = Draft::new(&routine.member_id, now);
        draft.routine = Some(routine.id.clone());
        draft.turns_on = routine.proposed;
        draft.fresh = false;
        draft.sentence = sentence;
        draft.load(routine);
        draft
    }

    /// Take the stored routine as it stands.
    fn load(&mut self, routine: &CrewRoutine) {
        self.revision = routine.revision;
        self.proposed = routine.proposed;
        self.enabled = routine.enabled;
        self.name = routine.name.clone();
        self.event = routine.is_event();
        self.when_label = routine.when_label.clone();
        self.message = TextEdit::new(&routine.message);
        self.missed = routine.missed;
        let when = When::parse(&routine.when);
        self.opened = Some((when.clone(), routine.message.clone(), routine.missed));
        self.show(when);
    }

    fn show(&mut self, mut when: When) {
        // "Once" starts an hour ahead, on a whole hour, until a person picks a moment.
        if when.at == 0 {
            const HOUR: i64 = 3_600_000;
            when.at = (self.since / HOUR + 2) * HOUR;
            if let Some((opened, _, _)) = &mut self.opened {
                opened.at = when.at;
            }
        }
        self.time = TextEdit::new(&format!("{:02}:{:02}", when.hour, when.minute));
        self.dates = TextEdit::new(&when::dates_text(&when.dates));
        self.every = TextEdit::new(&when.every.to_string());
        self.when = when;
    }

    /// The host's routine changed under the dialog. A look follows it; an edit keeps its text,
    /// and after a refused save it takes the newer revision as its base.
    pub fn follow(&mut self, routine: &CrewRoutine) {
        if self.saving.is_some() || routine.revision == self.revision && !self.conflict {
            return;
        }
        if self.untouched() {
            self.load(routine);
        } else if self.conflict {
            self.revision = routine.revision;
            self.proposed = routine.proposed;
        }
        self.conflict = false;
    }

    /// The routine this dialog saved to try it out: what it holds is now what the host has.
    pub fn saved(&mut self, routine: &CrewRoutine) {
        self.routine = Some(routine.id.clone());
        self.saving = None;
        self.tried = true;
        self.load(routine);
    }

    /// The picker with the text fields read into it.
    pub fn picked(&self) -> Result<When, &'static str> {
        let mut out = self.when.clone();
        match out.repeat {
            Repeat::Day | Repeat::Weekdays | Repeat::Week | Repeat::Month => {
                (out.hour, out.minute) =
                    when::parse_time(&self.time.text).ok_or("Enter a time like 08:00.")?;
            }
            Repeat::Every => {
                out.every = self
                    .every
                    .text
                    .trim()
                    .parse::<u32>()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or("Enter a number above 0.")?;
            }
            Repeat::Once | Repeat::Custom => {}
        }
        if out.repeat == Repeat::Month {
            out.dates = when::parse_dates(&self.dates.text).ok_or("Enter at least one date, like 1, 15.")?;
        }
        Ok(out)
    }

    /// Nothing differs from what the host has.
    pub fn untouched(&self) -> bool {
        let Some((when, message, missed)) = &self.opened else { return false };
        self.message.text == *message && self.missed == *missed && self.picked().is_ok_and(|picked| picked == *when)
    }

    /// Keep the message within the host's cap.
    pub fn clip(&mut self) {
        let clipped = clip_bytes(&self.message.text, MAX_MESSAGE_BYTES);
        if clipped.len() != self.message.text.len() {
            let clipped = clipped.to_owned();
            self.message.amend_text(clipped);
        }
    }

    /// The `crew_routine_save` payload, or the field to fix first.
    pub fn payload(&self, then: Then, zone: &str, now: i64) -> Result<Value, (Field, String)> {
        let enabled = if self.turns_on { then == Then::Close } else { self.enabled };
        // The host takes a moment that has passed for a routine that stays off.
        let now = if enabled { now } else { i64::MIN };
        let when = self
            .picked()
            .and_then(|picked| picked.compile(zone, now, self.since))
            .map_err(|error| (Field::When, error.to_owned()))?;
        let message = self.message.text.trim();
        if message.is_empty() {
            return Err((Field::What, "Say what to do.".to_owned()));
        }
        let name = if self.name.is_empty() { name_from(message) } else { self.name.clone() };
        let mut out = json!({
            "memberId": self.member,
            "name": name,
            "message": message,
            "when": when,
            "missed": self.missed.wire(),
            "enabled": enabled,
        });
        if let Some(id) = &self.routine {
            out["routineId"] = json!(id);
            out["baseRevision"] = json!(self.revision);
        }
        Ok(out)
    }
}
