//! How often Troupe looks for something new, and between which hours: the same question for an app
//! and for a page.

use model::crew_routine_event::{ActiveHours, active_hours, every_ms};
use model::crew_routine_when::parse_time;
use rune::TextEdit;
use serde_json::{Map, Value, json};

pub(crate) struct Rhythm {
    pub every_ms: u64,
    /// Only between two times of the day.
    pub between: bool,
    pub from: TextEdit,
    pub to: TextEdit,
    /// The stored zone. None for hours nobody has saved, which are this device's.
    pub zone: Option<String>,
    /// How often it is until somebody says.
    usual: u64,
}

impl Rhythm {
    pub fn new(usual: u64) -> Self {
        Self { every_ms: usual, between: false, from: TextEdit::new("08:00"), to: TextEdit::new("20:00"), zone: None, usual }
    }

    /// Take the host's.
    pub fn load(&mut self, when: &Value) {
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

    /// Take the host's newer one, `now` in place of `old`, except for what was changed here. Whether
    /// both changed the same.
    pub fn rebase(&mut self, old: &Value, when: &Value, zone: &str) -> bool {
        let mut both = false;
        let (was, now) = (every_ms(old).unwrap_or(self.usual), every_ms(when).unwrap_or(self.usual));
        if self.every_ms == was {
            self.every_ms = now;
        } else if now != was && now != self.every_ms {
            both = true;
        }
        let (was, now, mine) = (active_hours(old), active_hours(when), self.hours(zone));
        if mine.as_ref() == Ok(&was) {
            self.show_hours(now);
        } else if now != was && mine != Ok(now) {
            both = true;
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

    /// Put it with `hours` into `out`, which began as `kept`. What was not changed stays as it came;
    /// `whole` writes how often in any case.
    pub fn write(&self, out: &mut Map<String, Value>, kept: &Value, hours: Option<ActiveHours>, whole: bool) {
        if whole || every_ms(kept).unwrap_or(self.usual) != self.every_ms {
            out.insert("every_ms".to_owned(), json!(self.every_ms));
        }
        if hours != active_hours(kept) {
            match hours {
                Some(h) => {
                    let hours = json!({"from": h.from, "to": h.to, "timezone": h.timezone});
                    out.insert("active_hours".to_owned(), hours)
                }
                None => out.shift_remove("active_hours"),
            };
        }
    }

    /// Nobody changed anything on a new one.
    pub fn is_new(&self) -> bool {
        !self.between && self.every_ms == self.usual
    }
}
