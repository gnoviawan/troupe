//! What a person can change about how a member looks around, one setting at a time as the host
//! takes it (`crew_initiative_set`), and the words for the settings and the looks. The view they
//! are in is `crew_initiative`.

use serde_json::{Value, json};

use crate::crew_initiative::{Hours, Level, LookOutcome, LookRun, MemberInitiative};
use crate::crew_routines::reason_words;

/// The most looks the host keeps for one member.
pub const MAX_LOOKS: usize = 4;
pub const MIN_LOOKS_PER_DAY: u32 = 1;
pub const MAX_LOOKS_PER_DAY: u32 = 48;
/// How full a plan may be, as the picker offers it.
pub const PERCENTS: [u32; 6] = [50, 60, 70, 80, 90, 100];

const MINUTE: i64 = 60_000;
/// How often a member can look, as the picker offers it.
pub const LOOK_EVERY: [i64; 5] = [15 * MINUTE, 30 * MINUTE, 60 * MINUTE, 120 * MINUTE, 240 * MINUTE];

/// The host's names of the days and theirs here, Monday first.
pub const DAYS: [(&str, &str); 7] =
    [("mon", "Mon"), ("tue", "Tue"), ("wed", "Wed"), ("thu", "Thu"), ("fri", "Fri"), ("sat", "Sat"), ("sun", "Sun")];

impl Level {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Level::Quiet => "Quiet",
            Level::Suggest => "Suggest",
            Level::Act => "Act",
            Level::Unknown => "Something newer",
        }
    }

    fn wire(self) -> Option<&'static str> {
        match self {
            Level::Quiet => Some("quiet"),
            Level::Suggest => Some("suggest"),
            Level::Act => Some("act"),
            Level::Unknown => None,
        }
    }
}

/// Which setting something is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Field {
    Level,
    Every,
    Hours,
    StopAt,
    LooksPerDay,
    Model,
}

/// One changed setting. The host keeps the ones that are left out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Setting {
    Level(Level),
    Every(i64),
    Hours(Hours),
    StopAt(u32),
    LooksPerDay(u32),
    /// None is the agent's own default.
    Model(Option<String>),
}

impl Setting {
    #[must_use]
    pub fn field(&self) -> Field {
        match self {
            Setting::Level(_) => Field::Level,
            Setting::Every(_) => Field::Every,
            Setting::Hours(_) => Field::Hours,
            Setting::StopAt(_) => Field::StopAt,
            Setting::LooksPerDay(_) => Field::LooksPerDay,
            Setting::Model(_) => Field::Model,
        }
    }

    /// The payload's field.
    #[must_use]
    pub fn payload(&self) -> (&'static str, Value) {
        match self {
            Setting::Level(level) => ("level", json!(level.wire())),
            Setting::Every(ms) => ("everyMs", json!(ms)),
            Setting::Hours(h) => {
                ("hours", json!({"days": h.days, "from": h.from, "to": h.to, "timezone": h.timezone}))
            }
            Setting::StopAt(percent) => ("stopAtPercent", json!(percent)),
            Setting::LooksPerDay(looks) => ("maxLooksPerDay", json!(looks)),
            Setting::Model(model) => ("model", json!(model)),
        }
    }

    /// Show `member` as it is with this setting.
    pub fn apply(&self, member: &mut MemberInitiative) {
        match self {
            Setting::Level(level) => member.level = *level,
            Setting::Every(ms) => member.every_ms = *ms,
            Setting::Hours(hours) => member.hours = hours.clone(),
            Setting::StopAt(percent) => member.stop_at_percent = *percent,
            Setting::LooksPerDay(looks) => member.max_looks_per_day = *looks,
            Setting::Model(model) => member.model = model.clone(),
        }
    }

    /// Whether the host's `member` has this setting already.
    #[must_use]
    pub fn is_in(&self, member: &MemberInitiative) -> bool {
        let mut with = member.clone();
        self.apply(&mut with);
        with == *member
    }
}

impl Hours {
    #[must_use]
    pub fn has(&self, day: &str) -> bool {
        self.days.iter().any(|on| on == day)
    }

    /// The same hours with `day` turned over, in the week's order. None when no day would be left.
    #[must_use]
    pub fn toggled(&self, day: &str) -> Option<Hours> {
        let on = |name: &str| self.has(name) != (name == day);
        let days: Vec<String> = DAYS.iter().filter(|(name, _)| on(name)).map(|(name, _)| (*name).to_owned()).collect();
        (!days.is_empty()).then(|| Hours { days, ..self.clone() })
    }

    /// "Mon to Sat, 08 to 20".
    #[must_use]
    pub fn words(&self) -> String {
        let whole = |time: &str| time.strip_suffix(":00").map(str::to_owned);
        let times = match (whole(&self.from), whole(&self.to)) {
            (Some(from), Some(to)) => format!("{from} to {to}"),
            _ => format!("{} to {}", self.from, self.to),
        };
        format!("{}, {times}", self.days_words())
    }

    fn days_words(&self) -> String {
        let on: Vec<usize> = (0..DAYS.len()).filter(|n| self.has(DAYS[*n].0)).collect();
        match on.as_slice() {
            [] => "No days".to_owned(),
            all if all.len() == DAYS.len() => "Every day".to_owned(),
            [first, .., last] if on.len() > 2 && last - first + 1 == on.len() => {
                format!("{} to {}", DAYS[*first].1, DAYS[*last].1)
            }
            some => some.iter().map(|n| DAYS[*n].1).collect::<Vec<_>>().join(", "),
        }
    }
}

impl MemberInitiative {
    /// A look of theirs is on.
    #[must_use]
    pub fn looks_somewhere(&self) -> bool {
        self.looks.iter().any(|look| look.enabled)
    }

    /// What a list of the crew says beside their level: "Looks at Mail, 2 ideas this week".
    #[must_use]
    pub fn hint(&self, ideas_this_week: usize) -> String {
        if self.level == Level::Quiet {
            return "Routines only".to_owned();
        }
        let mut apps: Vec<&str> = Vec::new();
        for look in self.looks.iter().filter(|look| look.enabled) {
            let app = look.app().unwrap_or("an app");
            if !apps.contains(&app) {
                apps.push(app);
            }
        }
        let looks = match apps.as_slice() {
            [] => return "Nothing to look at yet".to_owned(),
            [app] => format!("Looks at {app}"),
            [one, other] => format!("Looks at {one} and {other}"),
            more => format!("Looks at {} apps", more.len()),
        };
        match ideas_this_week {
            0 => looks,
            1 => format!("{looks}, 1 idea this week"),
            n => format!("{looks}, {n} ideas this week"),
        }
    }
}

impl LookRun {
    /// How it ended, for a member called `name`.
    #[must_use]
    pub fn words(&self, name: &str) -> String {
        let reason = self.reason.as_deref().unwrap_or("");
        match self.outcome {
            LookOutcome::Ideas => match self.ideas {
                0 => "Had an idea".to_owned(),
                1 => "1 idea".to_owned(),
                n => format!("{n} ideas"),
            },
            LookOutcome::NoIdeas => "Nothing new".to_owned(),
            LookOutcome::Skipped => match reason {
                "paused" => return format!("Stopped: {name} was paused"),
                "outside_hours" => "Stopped, the hours were over",
                "plan_limit" => "Stopped, the plan is almost used up",
                "cancelled" => "Stopped, something was changed here",
                _ => "Stopped before the end",
            }
            .to_owned(),
            LookOutcome::Failed => failed_words(reason, name),
            LookOutcome::Unknown => "Ended".to_owned(),
        }
    }
}

fn failed_words(reason: &str, name: &str) -> String {
    match reason {
        "agent_sign_in_needed" => format!("{name}'s AI needs you to sign in"),
        "model_unavailable" => format!("{name}'s AI doesn't offer the model picked here"),
        "agent_timeout" => "Took too long".to_owned(),
        "agent_used_tool" => format!("{name}'s AI tried to do more than look, so Troupe stopped it"),
        "agent_not_installed" | "agent_did_not_start" | "host_stopped" | "stranded" | "member_gone" => {
            reason_words(reason, name)
        }
        app if app.starts_with("app_") => reason_words(app, name),
        _ => "Couldn't look".to_owned(),
    }
}

#[cfg(test)]
#[path = "crew_initiative_settings_tests.rs"]
mod tests;
