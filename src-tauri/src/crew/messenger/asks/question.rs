//! A teammate asks something. Its answers are buttons, and in the teammate's own
//! chat the next message of the person can be one.

use std::collections::HashMap;

use parking_lot::Mutex;
use serde_json::Value;

use super::request::{hides_something, one_kind_of_line_end};
use super::{Ask, Asks, Wait};
use crate::crew::messenger::store::{self, PressFor};
use crate::crew::messenger::{link::plain, words, Out};
use crate::crew::secrets::{contains_secret, names_secret};
use crate::web::answer_outside::policy_refusal;

/// More answers than these are read in Troupe.
const MOST_ANSWERS: usize = 8;
/// What stands on a button, in characters.
const LONGEST_ANSWER: usize = 60;

/// The questions that wait, for as long as this host runs.
#[derive(Default)]
pub(in crate::crew::messenger) struct Questions(Mutex<HashMap<String, Known>>);

struct Known {
    since: i64,
    /// Its answer from here is on its way. For whom the messages wait meanwhile
    /// that would go to the one who asked, as [`To::key`](super::To::key).
    answered: Option<String>,
}

impl Questions {
    /// Since when it is known that `id` waits.
    pub(super) fn since(&self, id: &str, now: i64) -> i64 {
        let mut known = self.0.lock();
        let new = || Known {
            since: now,
            answered: None,
        };
        known.entry(id.to_string()).or_insert_with(new).since
    }

    /// Forgets those that do not wait any more.
    pub(super) fn keep(&self, waits: impl Fn(&str) -> bool) {
        let mut known = self.0.lock();
        known.retain(|id, one| one.answered.is_some() || waits(id));
    }

    pub(super) fn is_answered(&self, id: &str) -> bool {
        let known = self.0.lock();
        known.get(id).is_some_and(|one| one.answered.is_some())
    }

    /// Whether what `key` was asked is being answered right now.
    pub(in crate::crew::messenger) fn is_answering(&self, key: &str) -> bool {
        let known = self.0.lock();
        known
            .values()
            .any(|one| one.answered.as_deref() == Some(key))
    }

    /// `false` when an answer is on its way already.
    pub(super) fn answer(&self, id: &str, key: &str, now: i64) -> bool {
        let mut known = self.0.lock();
        let new = || Known {
            since: now,
            answered: None,
        };
        let one = known.entry(id.to_string()).or_insert_with(new);
        let is_first = one.answered.is_none();
        one.answered.get_or_insert_with(|| key.to_string());
        is_first
    }

    pub(super) fn arrived(&self, id: &str) {
        self.0.lock().remove(id);
    }
}

/// A question as the screens get it.
pub(super) struct Asked {
    pub(super) agent: String,
    question: String,
    pub(super) choices: Vec<Choice>,
    /// The person may write something else.
    takes_words: bool,
    takes_several: bool,
}

pub(super) struct Choice {
    pub(super) value: String,
    pub(super) label: String,
    about: Option<String>,
}

impl Asked {
    pub(super) fn of(payload: &Value) -> Self {
        let text = |value: &Value| value.as_str().unwrap_or_default().trim().to_string();
        let options = payload["options"].as_array().into_iter().flatten();
        let choice = |option: &Value| Choice {
            value: option["value"].as_str().unwrap_or_default().to_string(),
            label: text(&option["label"]),
            about: Some(text(&option["description"])).filter(|about| !about.is_empty()),
        };
        Self {
            agent: text(&payload["agentId"]),
            question: text(&payload["question"]),
            choices: options.map(choice).collect(),
            takes_words: payload["allowFreeText"] == true,
            takes_several: payload["multiSelect"] == true,
        }
    }

    /// Whether each answer can be a button that says all of it.
    fn has_buttons(&self) -> bool {
        let fits = |choice: &Choice| {
            let length = choice.label.chars().count();
            let is_like_it = |other: &&Choice| {
                other.label.to_lowercase() == choice.label.to_lowercase()
                    || other.value == choice.value
            };
            (1..=LONGEST_ANSWER).contains(&length)
                && !choice.value.is_empty()
                && self.choices.iter().filter(is_like_it).count() == 1
        };
        (1..=MOST_ANSWERS).contains(&self.choices.len()) && self.choices.iter().all(fits)
    }

    /// Whether a person reads in it what the teammate wrote: no sign that shows
    /// nothing or turns others around, and no answer with a line of its own.
    fn reads_as_it_is(&self) -> bool {
        let choices = self.choices.iter();
        let mut lines = choices.flat_map(|one| [Some(&one.label), one.about.as_ref()]);
        let is_plain = |text: &String| !text.contains(['\n', '\r']) && !hides_something(text);
        !hides_something(&one_kind_of_line_end(&self.question))
            && lines.all(|line| line.is_none_or(is_plain))
    }

    fn asks_for_secret(&self) -> bool {
        let choices = self.choices.iter();
        let mut said = choices.flat_map(|one| [Some(&one.label), one.about.as_ref()]);
        names_secret(&self.question)
            || contains_secret(&self.question)
            || said.any(|said| said.is_some_and(|said| contains_secret(said)))
    }
}

impl Asks<'_> {
    pub(super) fn question(&self, wait: &Wait, asked: &Asked) -> Ask {
        if asked.asks_for_secret() {
            return self.only_says(wait, Some(self.who(wait)), words::HOLDS_SECRET);
        }
        let is_open = self.is_answered_here(wait, asked);
        self.as_much_as_fits(|cut| {
            let mut cuts = false;
            let mut parts = vec![cut.cut(&asked.question, &mut cuts)];
            let has_buttons = asked.has_buttons() && is_open;
            let is_told = |choice: &&Choice| !has_buttons || choice.about.is_some();
            let lines = asked.choices.iter().filter(is_told).take(cut.parts);
            let lines = lines.map(|choice| {
                let about = choice.about.as_deref();
                let whole = about.map_or_else(
                    || choice.label.clone(),
                    |about| format!("{}: {about}", choice.label),
                );
                cut.cut(&whole, &mut cuts)
            });
            let lines: Vec<String> = lines.collect();
            cuts |= asked.choices.len() > cut.parts;
            parts.push(lines.join("\n"));
            parts.retain(|part| !part.is_empty());

            let presses = has_buttons && !cuts;
            let press = |choice: &Choice| {
                let does = PressFor::Question {
                    question_id: wait.id.clone(),
                    answer: choice.value.clone(),
                };
                (choice.label.clone(), does)
            };
            let choices = asked.choices.iter().filter(|_| presses);
            let answers: Vec<_> = choices.map(press).collect();
            parts.extend(cuts.then(|| words::NOT_ALL.to_string()));
            let hint = if self.takes_words(wait, asked) && !cuts {
                Some(words::own_words(presses))
            } else {
                (!presses).then_some(words::ANSWER_IN_TROUPE)
            };
            parts.extend(hint.map(str::to_string));
            Ask {
                id: wait.id.clone(),
                asks: store::Asks::Question,
                out: Out {
                    who: Some(words::asks(&self.who(wait)).into()),
                    ..plain(&parts.join("\n\n"))
                },
                answers,
                opens: self.opens(),
                to: Some(self.to(wait).key()),
                turn_id: wait.turn_id.clone(),
            }
        })
    }

    /// Whether the next message of the person can answer `asked`. In a group it
    /// is a message to the group.
    pub(super) fn takes_words(&self, wait: &Wait, asked: &Asked) -> bool {
        self.is_answered_here(wait, asked) && asked.takes_words && wait.place.is_personal()
    }

    /// Whether any answer to `asked` counts from a phone.
    fn is_answered_here(&self, wait: &Wait, asked: &Asked) -> bool {
        let is_allowed = policy_refusal(self.messenger.host.policy).is_none();
        let is_plain = !asked.takes_several && asked.reads_as_it_is();
        is_allowed && is_plain && self.asks_before_it_acts(wait)
    }
}
