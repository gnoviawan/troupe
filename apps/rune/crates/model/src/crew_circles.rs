//! A turn that the host stopped, because its teammate did the same step again and again and got the
//! same answer each time. Every place that tells of it takes the words from here.

use serde_json::{Value, json};
use troupe_crew_words::notices::{self, Says};
/// What "Go on" sends, as the person's own message.
pub use troupe_crew_words::sent_by_app::ANOTHER_WAY;

/// What the host calls it, beside an error, in a group's turn and at a run.
pub const WENT_IN_CIRCLES: &str = "went_in_circles";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Circles {
    /// How often the step gave the same answer. None where the host does not say.
    times: Option<u32>,
}

impl Circles {
    /// The reason of an ended turn or run, and the number beside it. None for every other reason.
    #[must_use]
    pub fn named(reason: Option<&str>, times: Option<u32>) -> Option<Self> {
        (reason == Some(WENT_IN_CIRCLES)).then(|| Self { times: times.filter(|times| *times > 1) })
    }

    /// The error of a chat's turn, as the host sends it and as [`Self::data`] keeps it.
    #[must_use]
    pub fn of(error: &Value) -> Option<Self> {
        let times = error.get("times").and_then(Value::as_u64);
        Self::named(error.get("providerCode").and_then(Value::as_str), times.and_then(|times| times.try_into().ok()))
    }

    /// What the chat keeps of it beside the error.
    pub(crate) fn data(self) -> Value {
        json!({"providerCode": WENT_IN_CIRCLES, "times": self.times})
    }

    /// "The same step gave the same answer 5 times." A line never ends between the number and "times".
    #[must_use]
    pub fn same_step(self) -> String {
        let often = self.times.map_or_else(|| "again and again".to_owned(), |times| format!("{times}\u{a0}times"));
        format!("The same step gave the same answer {often}.")
    }

    /// "Mia stopped. The same step gave the same answer 5 times."
    #[must_use]
    pub fn stopped(self, name: &str) -> String {
        format!("{name} stopped. {}", self.same_step())
    }

    /// What a notice says of it. A push of the host says the same.
    #[must_use]
    pub fn notice(self, name: &str) -> Says {
        self.times.map_or_else(
            || Says::new(self.stopped(name), notices::failed(name).hidden),
            |times| notices::in_circles(name, times),
        )
    }
}

#[cfg(test)]
#[path = "crew_circles_tests.rs"]
mod tests;
