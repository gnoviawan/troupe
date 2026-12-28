//! The "From an app" side of the routine dialog: what is checked, how often and between which
//! hours, and its round trip to the host's `when`.

use model::crew_app_source::{AppSource, plain, readable};
use model::crew_routine_event::{ActiveHours, DEFAULT_CADENCE, active_hours, app_name, every_ms};
use model::crew_routine_when::parse_time;
use rune::TextEdit;
use serde_json::{Map, Value, json};

use super::app_source::{Fault, Host, Picker};
use super::routine_dialog;
use super::routine_draft::UNDER_WHEN;

/// How much of one value the When row shows.
const SHOWN: usize = 120;

/// Where the interval and the hours are on the form.
const HOW_OFTEN: &str = "under “How often to look”";

/// The dialog's picker, for the handlers and answers that look for it.
pub(super) const HOST: Host = Host {
    get: |s| s.crew_ui.routines.dialog.as_mut().map(|draft| &mut draft.event.picker),
    leave: |s| {
        let draft = s.crew_ui.routines.dialog.take();
        routine_dialog::close(s);
        s.park_routine(draft);
    },
    save: |s| {
        if let Some(then) = s.crew_ui.routines.dialog.as_mut().and_then(|draft| draft.waits.take()) {
            s.submit_routine(then);
        }
    },
};

/// What to do first.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Missing {
    Source(Fault),
    Hours(String),
}

pub(crate) struct Event {
    pub picker: Picker,
    pub every_ms: u64,
    /// Only between two times of the day.
    pub between: bool,
    pub from: TextEdit,
    pub to: TextEdit,
    /// The stored zone. None for hours nobody has saved, which are this device's.
    pub zone: Option<String>,
    /// The trigger as the host has it, with whatever this client does not know.
    kept: Value,
}

impl Event {
    pub fn new(member: &str) -> Event {
        Event {
            picker: Picker::new(member),
            every_ms: DEFAULT_CADENCE,
            between: false,
            from: TextEdit::new("08:00"),
            to: TextEdit::new("20:00"),
            zone: None,
            kept: Value::Object(Map::new()),
        }
    }

    /// Take the host's trigger. `label` is its words for it, which name the app.
    pub fn load(&mut self, when: &Value, label: &str) {
        self.kept = when.clone();
        if let Some(source) = AppSource::parse(when) {
            self.picker.load(source, app_name(when, label));
        }
        if let Some(every) = every_ms(when) {
            self.every_ms = every;
        }
        self.show_hours(active_hours(when));
    }

    fn show_hours(&mut self, hours: Option<ActiveHours>) {
        self.between = hours.is_some();
        if let Some(hours) = hours {
            self.from.replace_text(&hours.from);
            self.to.replace_text(&hours.to);
            self.zone = Some(hours.timezone);
        }
    }

    /// Take a newer trigger of the host's, except for the parts changed here. Returns those the
    /// host has changed as well, whose newer version a save will replace, by where they are on the form.
    pub fn rebase(&mut self, when: &Value, label: &str, zone: &str) -> Vec<&'static str> {
        let old = std::mem::replace(&mut self.kept, when.clone());
        let mut both = Vec::new();
        if let Some(source) = AppSource::parse(when) {
            if !self.picker.touched() {
                self.picker.load(source, app_name(when, label));
            } else {
                if AppSource::parse(&old).as_ref() != Some(&source) && !self.picker.shows(&source) {
                    both.push(UNDER_WHEN);
                }
                self.picker.keep(source);
            }
        }
        let (was, now) = (every_ms(&old).unwrap_or(DEFAULT_CADENCE), every_ms(when).unwrap_or(DEFAULT_CADENCE));
        if self.every_ms == was {
            self.every_ms = now;
        } else if now != was && now != self.every_ms {
            both.push(HOW_OFTEN);
        }
        let (was, now, mine) = (active_hours(&old), active_hours(when), self.hours(zone));
        if mine.as_ref() == Ok(&was) {
            self.show_hours(now);
        } else if now != was && mine != Ok(now) && !both.contains(&HOW_OFTEN) {
            both.push(HOW_OFTEN);
        }
        both
    }

    /// The hours on screen, or what is wrong with them. `zone` is this device's.
    pub fn hours(&self, zone: &str) -> Result<Option<ActiveHours>, String> {
        if !self.between {
            return Ok(None);
        }
        let read = |edit: &TextEdit| parse_time(&edit.text).map(|(hour, minute)| format!("{hour:02}:{minute:02}"));
        let (Some(from), Some(to)) = (read(&self.from), read(&self.to)) else {
            return Err("Enter times like 08:00.".to_owned());
        };
        if from == to {
            return Err("Pick two different times.".to_owned());
        }
        Ok(Some(ActiveHours { from, to, timezone: self.zone.clone().unwrap_or_else(|| zone.to_owned()) }))
    }

    /// The host's `when`. What was not changed goes back as it came.
    pub fn when(&self, zone: &str) -> Result<Value, Missing> {
        let hours = self.hours(zone).map_err(Missing::Hours)?;
        // A trigger this client can't read goes back as it came, until a person picks an app.
        let unread = AppSource::parse(&self.kept).is_none() && self.kept.get("kind").is_some();
        let source = match self.picker.source() {
            Ok(source) => Some(source),
            Err(_) if unread && !self.picker.picked() => None,
            Err(fault) => return Err(Missing::Source(fault)),
        };
        let mut out = self.kept.as_object().cloned().unwrap_or_default();
        out.insert("kind".to_owned(), json!("app_items"));
        if let Some(source) = source.filter(|source| AppSource::parse(&self.kept).as_ref() != Some(source)) {
            source.write(&mut out);
        }
        if every_ms(&self.kept).unwrap_or(DEFAULT_CADENCE) != self.every_ms || !unread {
            out.insert("every_ms".to_owned(), json!(self.every_ms));
        }
        if hours != active_hours(&self.kept) {
            match hours {
                Some(h) => {
                    let hours = json!({"from": h.from, "to": h.to, "timezone": h.timezone});
                    out.insert("active_hours".to_owned(), hours)
                }
                None => out.shift_remove("active_hours"),
            };
        }
        Ok(Value::Object(out))
    }

    /// "Something new in Mail", for the When row.
    pub fn short_words(&self) -> String {
        format!("Something new in {}", self.picker.app_name().unwrap_or("an app"))
    }

    /// "Folder: INBOX, Limit: 20.", what the app is asked with.
    pub fn details(&self) -> Option<String> {
        let said = |value: &str| {
            let value = plain(value);
            let cut = value.char_indices().nth(SHOWN).map(|(end, _)| format!("{}…", &value[..end]));
            cut.unwrap_or(value)
        };
        let given = self.picker.arguments();
        let details: Vec<String> =
            given.iter().map(|detail| format!("{}: {}", readable(&detail.name), said(&detail.value))).collect();
        (!details.is_empty()).then(|| format!("{}.", details.join(", ")))
    }

    /// The tool's own name, for a person who is about to approve it: another one may read the
    /// same, and the app's list is not read yet.
    pub fn raw_name(&self) -> Option<String> {
        self.picker.tool.as_deref().map(|tool| format!("The app calls this {}.", plain(tool)))
    }
}

#[cfg(test)]
#[path = "routine_event_tests.rs"]
mod tests;
