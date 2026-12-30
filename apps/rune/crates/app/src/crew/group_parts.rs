//! What the new group form and About this group share: a settings row, who answers, how far work
//! goes before the user is asked, and what teammates do before they act.

use model::crew::CrewMemberView;
use model::crew_asks::{AsksView, Level, Reach};
use model::crew_groups::{CrewGroupView, MAX_HOPS, MIN_HOPS};
use model::crew_room_words::name_list;
use rune::{El, Span, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::approval_settings_view::choice_option;
use super::groups::Draft;
use super::member_view::older_words;
use crate::State;

pub(super) const ANSWERS: &str = "Who answers";
pub(super) const ANSWERS_NOTE: &str = "When you don't @mention anyone";
pub(super) const ACTS: &str = "Before anyone acts";
pub(super) const ACTS_NOTE: &str = "For this group only. A teammate set to Ask me first still asks.";
const ONLY_MENTIONED: &str = "Only who I @mention";

pub(super) const HOPS: &str = "Ask me after they pass work on";
pub(super) const HOPS_NOTE: &str = "Then it waits until you say go on.";

pub(super) const TOLD: &str = "Teammates may bring this up in their own chat";
pub(super) const TOLD_NOTE: &str =
    "Troupe tells them there what they did here. Off, it tells them neither that nor what they learned here. On again, earlier work counts too.";

/// The arrow back to the group's talk. On a phone it is the arrow of the talk's own bar.
pub(super) fn back_to(t: &Tokens, group: &CrewGroupView, phone: bool) -> El {
    let words = format!("Back to {}", group.name);
    if phone {
        return ui::mobile::icon_button(t, &i::CHEVRON_LEFT, &words).shrink_by(0.0);
    }
    Button::icon_only(&i::CHEVRON_LEFT, words, ButtonSize::IconXs).variant(ButtonVariant::Ghost).build(t).min_w(28.0).min_h(28.0)
}

/// Who can answer a message that mentions nobody: each teammate, then nobody.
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

/// The answers to [`HOPS`]: "1 time" to "10 times".
pub(super) fn hop_labels() -> Vec<String> {
    (MIN_HOPS..=MAX_HOPS).map(|n| if n == 1 { "1 time".to_owned() } else { format!("{n} times") }).collect()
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

/// The picker of a `wide` [`setting`]: under its words it is as wide as what it says.
pub(super) fn under_words(picker: El, phone: bool) -> El {
    if phone { row().w_full().child(picker) } else { picker }
}

/// "Ask me first" or "Without asking".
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
    for (value, name, part) in [(false, "Ask me first", "ask"), (true, "Without asking", "allow")] {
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

/// What "Without asking" lets happen, as a teammate's Brain tab warns of it. It speaks of those who
/// are set to it as well, because the others still ask.
pub(super) fn at_once(s: &State, t: &Tokens, key: &str, phone: bool) -> El {
    const FIRST: &str = "Teammates set to Without asking start at once and don't ask you first.";
    row()
        .key(key.to_owned())
        .w_full()
        .px(14.0)
        .py(12.0)
        .gap(12.0)
        .items_start()
        .child(icon(&i::ALERT_TRIANGLE, 14.0).color(t.colors.warning).mt(2.0).a11y_hidden())
        .child(warned(s, t, FIRST, phone))
}

/// `first` in amber, and in quiet words after it what always asks all the same.
pub(super) fn warned(s: &State, t: &Tokens, first: &str, phone: bool) -> El {
    text(format!("{first} {}", super::approval_settings::always_asks_words(s)))
        .font(if phone { sans(15.0, 400.0, 22.0) } else { sans(12.0, 400.0, 18.0) })
        .color(t.colors.muted_foreground)
        .spans(vec![Span::new(0, first.len()).color(t.colors.warning)])
        .wrap()
        .grow(1.0)
        .min_w(0.0)
}

/// What a line under "Before anyone acts" is about.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum About {
    /// Their AI cannot ask, so the host sends them nothing here.
    Cannot,
    /// Their AI answers and changes nothing while it has to ask.
    OnlyAnswers,
    /// Nobody can say that their AI always asks.
    Unsure,
    /// The computer's Troupe is too old to make a group ask.
    Older,
}

/// The overlay keys of [`Note::pick_ai`], one for each line with names in it.
pub(super) const PICK_AI: [&str; 3] = ["crew-group-cannot-ask-ai", "crew-group-only-answers-ai", "crew-group-unsure-ai"];

/// A line under "Before anyone acts", and the teammates it names.
pub(super) struct Note {
    about: About,
    pub words: String,
    /// Id and name.
    pub who: Vec<(String, String)>,
}

impl Note {
    pub fn key(&self) -> &'static str {
        match self.about {
            About::Cannot => "crew-group-cannot-ask",
            About::OnlyAnswers => "crew-group-only-answers",
            About::Unsure => "crew-group-unsure",
            About::Older => "crew-group-asks-older",
        }
    }

    /// An update of the computer is what helps.
    pub fn is_older(&self) -> bool {
        self.about == About::Older
    }

    /// The overlay of the names "Pick another AI" offers. None where a new AI changes nothing.
    pub fn pick_ai(&self) -> Option<&'static str> {
        match self.about {
            About::Cannot => Some(PICK_AI[0]),
            About::OnlyAnswers => Some(PICK_AI[1]),
            About::Unsure => Some(PICK_AI[2]),
            About::Older => None,
        }
    }
}

/// For whom "Ask me first" does not do in this group what it says.
pub(super) fn asks_notes(s: &State, group: &CrewGroupView) -> Vec<Note> {
    if group.just_do_it() {
        return Vec::new();
    }
    notes(s, &s.group_people(group), |asks, m| asks.in_group(&group.id, &m.id))
}

/// [`asks_notes`] for the picked teammates of a group that is not made yet.
pub(super) fn new_group_notes(s: &State, draft: &Draft) -> Vec<Note> {
    if draft.just_do_it {
        return Vec::new();
    }
    let people: Vec<&CrewMemberView> = s.crew.members.iter().filter(|m| draft.picked.contains(&m.id)).collect();
    notes(s, &people, |asks, m| asks.in_new_group(m))
}

/// One line for each thing that does not hold, however many teammates it is about. The host says
/// what every teammate's AI does. One that does not say it makes nobody ask, so there the setting
/// must not read as a promise.
fn notes<'a>(
    s: &'a State,
    people: &[&'a CrewMemberView],
    reach: impl Fn(&'a AsksView, &'a CrewMemberView) -> Option<&'a Reach>,
) -> Vec<Note> {
    let Some(asks) = s.crew.asks.as_ref().filter(|asks| asks.holds_groups()) else {
        let words = format!("Teammates in a group might not ask you first. {}", older_words(s, "change that"));
        return vec![Note { about: About::Older, words, who: Vec::new() }];
    };
    let of = |m: &'a CrewMemberView| match reach(asks, m) {
        Some(reach) if reach.level == Level::Never => Some(About::Cannot),
        Some(reach) if reach.read_only => Some(About::OnlyAnswers),
        Some(reach) if reach.level == Level::First => None,
        _ => Some(About::Unsure),
    };
    [About::Cannot, About::OnlyAnswers, About::Unsure]
        .into_iter()
        .filter_map(|about| {
            let who: Vec<&CrewMemberView> = people.iter().copied().filter(|m| of(*m) == Some(about)).collect();
            let first = who.first()?;
            let one = who.len() == 1;
            let names: Vec<&str> = who.iter().map(|m| m.name.as_str()).collect();
            let names = if who.len() > 3 { format!("{} teammates", who.len()) } else { name_list(&names) };
            let ai = if one { format!("{}'s AI", first.name) } else { "their AI".to_owned() };
            let words = match about {
                About::Cannot => format!("{names} can't work here: {ai} can't ask you first."),
                About::OnlyAnswers => {
                    format!("{names} only {} here: {ai} changes nothing while it has to ask.", if one { "answers" } else { "answer" })
                }
                _ => format!("{names} {} with an AI that may act without asking.", if one { "works" } else { "work" }),
            };
            Some(Note { about, words, who: who.iter().map(|m| (m.id.clone(), m.name.clone())).collect() })
        })
        .collect()
}

/// The row that shows and hides the long truth under a setting.
pub(super) fn fold(t: &Tokens, key: &str, label: &str, open: bool, phone: bool) -> El {
    let c = &t.colors;
    let (size, line) = if phone { (15.0, 20.0) } else { (12.0, 16.0) };
    let glyph = if open { &i::CHEVRON_DOWN } else { &i::CHEVRON_RIGHT };
    row()
        .key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .expanded(open)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .min_h(if phone { 44.0 } else { 28.0 })
        .pr(8.0)
        .gap(6.0)
        .items_center()
        .radius(6.0)
        .hover(c.row_hover)
        .child(icon(glyph, 14.0).color(c.muted_foreground).a11y_hidden())
        .child(text(label.to_owned()).font(sans(size, 400.0, line)).color(c.secondary_foreground))
}
