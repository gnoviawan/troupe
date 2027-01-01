//! "Who answers" and who leads, as the new group form, the settings of a group and the panel beside
//! its conversation have them.

use model::crew_groups::Answers;
use model::crew_hearing::{choice, choice_note, leads_note};
use rune::El;
use theme::Tokens;

use super::super::form_rows::{choices_for, picker};
use crate::State;

pub(in crate::crew) const ANSWERS: &str = "Who answers";
pub(in crate::crew) const ANSWERS_NOTE: &str = "When you don't @mention anyone";
pub(in crate::crew) const LEAD: &str = "Lead";

/// Where a picker stands: the overlay of its menu, and its own key.
#[derive(Clone, Copy)]
pub(in crate::crew) struct At {
    pub menu: &'static str,
    pub key: &'static str,
    pub locked: bool,
    pub phone: bool,
}

/// Who can answer a message that mentions nobody, and who can lead.
pub(in crate::crew) struct Answerers {
    who: Answers,
    offered: Vec<Answers>,
    /// Id and name.
    people: Vec<(String, String)>,
    lead: Option<usize>,
}

impl Answerers {
    /// `who` holds now, and `lead` leads. On a computer with an older Troupe nobody but the lead
    /// answers by themselves, so "Everyone" is not offered there.
    pub fn of(s: &State, members: &[String], who: Answers, lead: Option<&String>) -> Self {
        let named = members.iter().filter_map(|id| s.crew.members.iter().find(|m| m.id == *id));
        let people: Vec<(String, String)> = named.map(|m| (m.id.clone(), m.name.clone())).collect();
        let lead = people.iter().position(|(id, _)| Some(id) == lead);
        let all = s.group_answers_offered().then_some(Answers::Everyone);
        Self { who, offered: all.into_iter().chain([Answers::Lead, Answers::Named]).collect(), people, lead }
    }

    fn lead_name(&self) -> Option<&str> {
        self.lead.map(|at| self.people[at].1.as_str())
    }

    /// The choices, in which the first of the group would lead where nobody does.
    fn labels(&self) -> Vec<String> {
        let lead = self.lead_name().or(self.people.first().map(|(_, name)| name.as_str()));
        self.offered.iter().map(|answers| choice(*answers, lead)).collect()
    }

    /// What the choice that holds does.
    pub fn note(&self) -> String {
        choice_note(self.who, self.lead_name())
    }

    pub fn lead_note(&self) -> &'static str {
        leads_note(self.who)
    }

    pub fn pick(&self, s: &State, t: &'static Tokens, at: At, layer: &mut Vec<El>, pick: impl Fn(&mut State, Answers) + Clone + 'static) -> El {
        let labels = self.labels();
        let options: Vec<&str> = labels.iter().map(String::as_str).collect();
        let picked = self.offered.iter().position(|answers| *answers == self.who);
        let offered = self.offered.clone();
        choices_for(s, t, at.menu, at.key, ANSWERS, &options, picked, at.phone, layer, move |s, n| pick(s, offered[n]));
        let value = picked.map_or("", |n| options[n]);
        picker(t, at.key, ANSWERS, value, s.overlays.is_open(at.menu), at.locked, at.phone, move |s| s.overlays.open(at.menu))
    }

    /// None where a message has to mention somebody: nobody leads there.
    pub fn pick_lead(&self, s: &State, t: &'static Tokens, at: At, layer: &mut Vec<El>, pick: impl Fn(&mut State, String) + Clone + 'static) -> Option<El> {
        if self.who == Answers::Named {
            return None;
        }
        let options: Vec<&str> = self.people.iter().map(|(_, name)| name.as_str()).collect();
        let ids: Vec<String> = self.people.iter().map(|(id, _)| id.clone()).collect();
        choices_for(s, t, at.menu, at.key, LEAD, &options, self.lead, at.phone, layer, move |s, n| pick(s, ids[n].clone()));
        let value = self.lead_name().unwrap_or("Whoever you pick first");
        let locked = at.locked || options.is_empty();
        Some(picker(t, at.key, LEAD, value, s.overlays.is_open(at.menu), locked, at.phone, move |s| s.overlays.open(at.menu)))
    }
}

#[cfg(test)]
#[path = "group_answers_tests.rs"]
mod tests;
