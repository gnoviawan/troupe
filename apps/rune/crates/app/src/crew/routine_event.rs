//! The "From an app" side of the routine dialog: what is checked, how often and between which
//! hours, and its round trip to the host's `when`.

use model::crew_app_source::AppSource;
use model::crew_routine_event::{ActiveHours, DEFAULT_CADENCE, active_hours, app_name, every_ms, within_words};
use model::crew_routine_when::parse_time;
use rune::TextEdit;
use serde_json::{Map, Value, json};

use super::app_source::{Fault, Host, Picker};
use super::routine_dialog;

/// The dialog's picker, for the handlers and answers that look for it.
pub(super) const HOST: Host = Host {
    get: |s| s.crew_ui.routines.dialog.as_mut().map(|draft| &mut draft.event.picker),
    leave: routine_dialog::close,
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
        let hours = active_hours(when);
        self.between = hours.is_some();
        if let Some(hours) = hours {
            self.from = TextEdit::new(&hours.from);
            self.to = TextEdit::new(&hours.to);
            self.zone = Some(hours.timezone);
        }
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
        // A trigger this client can't read goes back as it came, until a person picks an app.
        let unread = AppSource::parse(&self.kept).is_none() && self.kept.get("kind").is_some();
        let source = match self.picker.source() {
            Ok(source) => Some(source),
            Err(_) if unread && !self.picker.picked() => None,
            Err(fault) => return Err(Missing::Source(fault)),
        };
        let hours = self.hours(zone).map_err(Missing::Hours)?;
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

    /// "When Mail has something new (Search mail), Leo starts within 10 minutes, 08:00 to 20:00."
    pub fn sentence(&self, member: &str, zone: &str) -> Option<String> {
        let (app, tool) = (self.picker.app_name()?, self.picker.tool_name()?);
        let within = within_words(self.every_ms);
        let hours = self.hours(zone).ok().flatten().map_or_else(String::new, |h| format!(", {}", h.words(zone)));
        Some(format!("When {app} has something new ({tool}), {member} starts {within}{hours}."))
    }
}

#[cfg(test)]
#[path = "routine_event_tests.rs"]
mod tests;
