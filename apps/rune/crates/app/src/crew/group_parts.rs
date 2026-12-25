//! What the new group form and About this group share: a settings row, who answers, and what
//! members do before they act.

use model::crew::CrewMemberView;
use model::crew_asks::{AsksView, Level, Reach};
use model::crew_groups::{CrewGroupView, MAX_HOPS, MIN_HOPS};
use rune::{El, col, row, text};
use theme::Tokens;
use ui::type_::sans;

use super::approval_settings_view::choice_option;
use super::groups::Draft;
use crate::State;

pub(super) const ANSWERS: &str = "Who answers";
pub(super) const ANSWERS_NOTE: &str = "When you don't @mention anyone";
pub(super) const ACTS: &str = "Before anyone acts";
const ONLY_MENTIONED: &str = "Only who I @mention";

/// Who can answer a message that mentions nobody: each member, then nobody.
pub(super) struct Answerers {
    pub ids: Vec<Option<String>>,
    pub labels: Vec<String>,
    pub picked: Option<usize>,
}

impl Answerers {
    pub fn of(s: &State, members: &[String], lead: Option<&String>) -> Self {
        let named = members.iter().filter_map(|id| s.crew.members.iter().find(|m| m.id == *id));
        let (mut ids, mut labels): (Vec<_>, Vec<_>) =
            named.map(|m| (Some(m.id.clone()), format!("{} decides", m.name))).unzip();
        ids.push(None);
        labels.push(ONLY_MENTIONED.to_owned());
        let picked = ids.iter().position(|id| id.as_ref() == lead);
        Self { ids, labels, picked }
    }

    /// The picker's words.
    pub fn value(&self) -> &str {
        self.picked.map_or(ONLY_MENTIONED, |n| self.labels[n].as_str())
    }

    pub fn options(&self) -> Vec<&str> {
        self.labels.iter().map(String::as_str).collect()
    }
}

/// "Up to 1" to "Up to 10".
pub(super) fn hop_labels() -> Vec<String> {
    (MIN_HOPS..=MAX_HOPS).map(|n| format!("Up to {n}")).collect()
}

/// One row of a settings card. A `wide` control goes under its words on a phone.
pub(super) fn setting(t: &Tokens, key: &str, title: &str, note: &str, control: El, wide: bool, phone: bool) -> El {
    let c = &t.colors;
    let (size, line) = if phone { (15.0, 20.0) } else { (12.0, 16.0) };
    let mut words = col()
        .key("words")
        .min_w(0.0)
        .child(text(title.to_owned()).font(sans(size, 500.0, line)).color(c.foreground).wrap());
    if !note.is_empty() {
        words = words.child(text(note.to_owned()).font(sans(size, 400.0, line)).color(c.muted_foreground).wrap());
    }
    let out = if phone && wide {
        col().gap(8.0).py(12.0).child(words.w_full()).child(control)
    } else {
        row().gap(12.0).py(8.0).items_center().child(words.grow(1.0)).child(control)
    };
    out.key(key.to_owned()).w_full().min_h(52.0).px(14.0)
}

/// "Ask me first" or "Just do it".
pub(super) fn before_acting(
    t: &Tokens,
    key: &str,
    just_do_it: bool,
    locked: bool,
    phone: bool,
    pick: impl Fn(&mut State, bool) + Clone + 'static,
) -> El {
    let mut choice = row()
        .key(key.to_owned())
        .role("radiogroup")
        .label(ACTS)
        .h(if phone { 44.0 } else { 28.0 })
        .padding(2.0)
        .gap(2.0)
        .items_center()
        .radius(8.0)
        .fill(t.colors.muted);
    for (value, name, part) in [(false, "Ask me first", "ask"), (true, "Just do it", "allow")] {
        let option = choice_option(t, phone, name, value == just_do_it).key(format!("{key}-{part}"));
        let option = if phone { option.grow(1.0).center() } else { option };
        choice = choice.child(if locked {
            option.disabled(true)
        } else {
            let pick = pick.clone();
            option.focusable(true).on_press(move |s: &mut State| pick(s, value))
        });
    }
    if locked { choice.opacity(0.5) } else { choice }
}

/// A line under "Before anyone acts".
pub(super) struct Note {
    pub key: String,
    pub words: String,
    about: About,
}

impl Note {
    /// Its key and words where only the members count: the new group form and the panel beside the
    /// conversation.
    fn short(self) -> Option<(String, String)> {
        match self.about {
            About::Blocked => Some((self.key, self.words)),
            About::Unsure(short) => Some((self.key, short)),
            About::Limits => None,
        }
    }
}

enum About {
    /// The setting does not do for somebody what it says.
    Blocked,
    /// Nobody knows whether it does. The words are the short ones.
    Unsure(String),
    /// What it never does.
    Limits,
}

/// What "Ask me first" does and does not do in this group.
pub(super) fn asks_notes(s: &State, group: &CrewGroupView) -> Vec<Note> {
    if group.just_do_it() {
        return Vec::new();
    }
    notes(s, &s.group_people(group), |asks, m| asks.in_group(&group.id, &m.id))
}

/// The lines about members, in few words.
pub(super) fn short_notes(s: &State, group: &CrewGroupView) -> Vec<(String, String)> {
    asks_notes(s, group).into_iter().filter_map(Note::short).collect()
}

/// [`short_notes`] for the picked members of a group that is not made yet.
pub(super) fn new_group_notes(s: &State, draft: &Draft) -> Vec<(String, String)> {
    if draft.just_do_it {
        return Vec::new();
    }
    let people: Vec<&CrewMemberView> = s.crew.members.iter().filter(|m| draft.picked.contains(&m.id)).collect();
    notes(s, &people, |asks, m| asks.in_new_group(m)).into_iter().filter_map(Note::short).collect()
}

/// The host says what every member's agent does. One that does not say it makes nobody ask, so
/// there the setting must not read as a promise.
fn notes<'a>(
    s: &'a State,
    people: &[&'a CrewMemberView],
    reach: impl Fn(&'a AsksView, &'a CrewMemberView) -> Option<&'a Reach>,
) -> Vec<Note> {
    let note = |key: String, words: String, about: About| Note { key, words, about };
    let Some(asks) = s.crew.asks.as_ref().filter(|asks| asks.holds_groups()) else {
        let never = people.iter().filter(|m| model::crew_groups::never_asks(m)).map(|m| {
            let name = &m.name;
            let words = format!("{name}'s agent is set to work without asking, so this can't stop {name}.");
            note(format!("crew-group-never-asks-{}", m.id), words, About::Blocked)
        });
        let older = "This Troupe server doesn't make the members of a group ask. Update it to be asked first.";
        return never.chain([note("crew-group-asks-older".to_owned(), older.to_owned(), About::Blocked)]).collect();
    };
    let mut notes = Vec::new();
    let mut unsure = Vec::new();
    for &m in people {
        let name = &m.name;
        match reach(asks, m) {
            Some(reach) if reach.level == Level::Never => {
                let words = format!(
                    "{name} can't work here: {name}'s agent has no way to ask you first. Give {name} another agent, or \
                     pick Just do it."
                );
                notes.push(note(format!("crew-group-never-asks-{}", m.id), words, About::Blocked));
            }
            Some(reach) if reach.read_only => {
                let words = format!("{name} only answers here. While it has to ask first, {name}'s agent changes nothing.");
                notes.push(note(format!("crew-group-only-answers-{}", m.id), words, About::Blocked));
            }
            Some(reach) if reach.level == Level::First => {}
            _ => unsure.push(name.as_str()),
        }
    }
    if !unsure.is_empty() {
        let who = model::crew_room_words::name_list(&unsure);
        let ask = if unsure.len() == 1 { "asks" } else { "ask" };
        let words = format!("Troupe can't be sure that {who} {ask} before everything.");
        let short = if unsure.len() > 2 { format!("{} members", unsure.len()) } else { who };
        notes.push(note("crew-group-asks-unsure".to_owned(), words, About::Unsure(format!("{short} may not always ask."))));
    }
    let limits = "It doesn't hold back a sub-agent with a mode of its own, or an agent that has no modes.";
    notes.push(note("crew-group-asks-limits".to_owned(), limits.to_owned(), About::Limits));
    notes
}
