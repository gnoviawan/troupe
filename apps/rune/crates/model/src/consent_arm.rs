//! `useConsentArmed` (`components/browser/consent-intent.ts`): a consent card's answer
//! buttons take presses only [`ARM_DELAY`] after the card appeared, per request, so a press
//! aimed at something that just moved under the pointer cannot approve the request. A card
//! that leaves the screen and comes back waits again, as a remounted card does.

use std::collections::BTreeMap;

/// `CONSENT_ARM_DELAY_MS`: the host's 750 ms answer floor (`CONSENT_ANSWER_FLOOR_MS`) plus 50,
/// in seconds, so a deliberate first press never bounces off the floor.
pub const ARM_DELAY: f64 = 0.8;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Shown {
    at: f64,
    armed: bool,
}

/// When each consent card on screen first showed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Arming {
    shown: BTreeMap<String, Shown>,
}

impl Arming {
    /// Keeps exactly the requests whose cards are `shown`, noting `now` for a new one. Returns
    /// whether a card armed since the last call (its buttons need drawing again) and the time
    /// the next waiting card arms.
    pub fn track<I: IntoIterator<Item = String>>(&mut self, shown: I, now: f64) -> (bool, Option<f64>) {
        let mut kept = BTreeMap::new();
        for id in shown {
            let entry = self.shown.get(&id).copied().unwrap_or(Shown { at: now, armed: false });
            kept.insert(id, entry);
        }
        self.shown = kept;
        let mut armed_now = false;
        let mut next: Option<f64> = None;
        for entry in self.shown.values_mut() {
            if entry.armed {
                continue;
            }
            let due = entry.at + ARM_DELAY;
            if now >= due {
                entry.armed = true;
                armed_now = true;
            } else {
                next = Some(next.map_or(due, |n| n.min(due)));
            }
        }
        (armed_now, next)
    }

    /// Whether a card keyed `request_id` is being tracked (it showed at the last call).
    #[must_use]
    pub fn tracked(&self, request_id: &str) -> bool {
        self.shown.contains_key(request_id)
    }

    /// Whether `request_id`'s card takes answers at `now`: false for a card not seen yet.
    #[must_use]
    pub fn armed(&self, request_id: &str, now: f64) -> bool {
        self.shown.get(request_id).is_some_and(|s| now >= s.at + ARM_DELAY)
    }
}

#[cfg(test)]
#[path = "consent_arm_tests.rs"]
mod tests;
