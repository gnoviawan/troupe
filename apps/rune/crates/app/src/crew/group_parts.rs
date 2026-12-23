//! What the new group form and About this group share: a settings row, who answers, and what
//! members do before they act.

use model::crew_groups::{CrewGroupView, MAX_HOPS, MIN_HOPS};
use rune::{El, col, row, text};
use theme::Tokens;
use ui::type_::sans;

use super::approval_settings_view::choice_option;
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

/// "<Name>'s agent is set to work without asking, so this can't stop <name>.", for each member
/// of a group that asks first whose agent never does.
pub(super) fn never_asks_words(s: &State, group: &CrewGroupView) -> Vec<(String, String)> {
    if group.just_do_it() {
        return Vec::new();
    }
    s.crew
        .members
        .iter()
        .filter(|m| group.members.contains(&m.id) && model::crew_groups::never_asks(m))
        .map(|m| {
            let name = &m.name;
            (m.id.clone(), format!("{name}'s agent is set to work without asking, so this can't stop {name}."))
        })
        .collect()
}
