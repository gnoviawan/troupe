//! Who a routine is for, where a person picks it: the teammates, then the groups, and in a group the
//! one who answers there. Without a computer that has routines for groups no group is offered.

use model::crew::{CrewMemberView, CrewPage};
use model::crew_groups::CrewGroupView;
use model::crew_routines::Whose;
use rune::{El, col, row, text};
use theme::Tokens;
use ui::overlay::{Menu, MenuItem};
use ui::type_::sans;

use super::whose::{self, Owner};
use crate::State;
use crate::crew::form_rows::{self, choices_for, error, picker, under};
use crate::crew::routine_draft::{Draft, Field};

/// Overlay key of the menu of teammates and groups.
pub(crate) const WHO: &str = "crew-routine-who";
/// Overlay key of the menu that picks who answers in the group.
pub(crate) const ANSWERS: &str = "crew-routine-answers";
const WHO_ANSWERS: &str = "Who answers";
/// In the picker while nobody does.
const PICK: &str = "Pick someone";

/// The groups that a routine can be for. An archived one takes no message.
pub(crate) fn groups(s: &State) -> Vec<&CrewGroupView> {
    let offered = s.crew_ui.routines.list.for_groups();
    s.crew.groups.iter().filter(|group| offered && !group.archived && !s.group_people(group).is_empty()).collect()
}

/// Who gets a sentence of the box: the teammate who sets the routine up, and the group it is for.
#[derive(Clone, Copy)]
pub(crate) struct AskTo<'a> {
    pub by: &'a CrewMemberView,
    pub group: Option<&'a CrewGroupView>,
}

impl<'a> AskTo<'a> {
    pub(crate) fn member(by: &'a CrewMemberView) -> Self {
        Self { by, group: None }
    }

    /// The leader sets it up, else the first teammate in it.
    pub(crate) fn group(s: &'a State, group: &'a CrewGroupView) -> Option<Self> {
        let by = s.group_lead(group).or_else(|| s.group_people(group).first().copied())?;
        Some(Self { by, group: Some(group) })
    }

    pub(crate) fn whose(&self) -> Whose {
        self.group.map_or_else(|| Whose::Member(self.by.id.clone()), |group| Whose::Group(group.id.clone()))
    }

    pub(crate) fn owner(&self) -> Owner<'a> {
        self.group.map_or(Owner::Member(self.by), Owner::Group)
    }
}

/// The groups a sentence can be for. It goes to the teammate's own chat, so one that keeps to itself
/// is not among them.
pub(crate) fn groups_to_ask(s: &State) -> Vec<&CrewGroupView> {
    groups(s).into_iter().filter(|group| group.told_elsewhere() != Some(false)).collect()
}

/// The menu under the control keyed `anchor`: every teammate, then `groups`, each with its face.
#[allow(clippy::too_many_arguments)]
pub(crate) fn menu(
    s: &State,
    t: &'static Tokens,
    overlay: &'static str,
    anchor: &str,
    name: &str,
    groups: &[&CrewGroupView],
    picked: &Whose,
    touch: bool,
    layer: &mut Vec<El>,
    pick: impl Fn(&mut State, Whose) + Clone + 'static,
) {
    if !s.overlays.is_open(overlay) {
        return;
    }
    let item = |owner: Owner, whose: Whose| {
        let pick = pick.clone();
        let out = MenuItem::new(owner.name().to_owned()).leading(owner.face(s, 20.0, t.colors.popover)).picked(whose == *picked);
        out.on_select(move |s: &mut State| {
            s.close(overlay);
            pick(s, whose.clone());
        })
    };
    let mut out = Menu::new(overlay).name(name).touch(touch).open(true).max_height(360.0);
    out = out.on_close(move |s: &mut State| s.close(overlay));
    for member in &s.crew.members {
        out = out.item(item(Owner::Member(member), Whose::Member(member.id.clone())));
    }
    if !groups.is_empty() {
        out = out.separator();
    }
    for group in groups {
        out = out.item(item(Owner::Group(group), Whose::Group(group.id.clone())));
    }
    out.overlay(t, layer, anchor);
}

/// Who suggests the proposal of `home` that a form is open on.
pub(crate) fn suggests(s: &State, draft: &Draft, home: &Whose) -> String {
    match home {
        Whose::Member(id) => s.crew_name(id),
        Whose::Group(_) => draft.by.clone().unwrap_or_else(|| "A teammate".to_owned()),
    }
}

/// "for Mia", or how the routine came about. Schedule and Today are everyone's, so there somebody
/// else can be picked until the routine is turned on; a teammate's own tab is about them.
#[allow(clippy::too_many_arguments)]
pub(crate) fn line(
    s: &State,
    t: &'static Tokens,
    draft: &Draft,
    owner: Owner,
    locked: bool,
    touch: bool,
    menus: &mut Vec<El>,
) -> El {
    // Only a routine that answers this person's own sentence is from what they wrote.
    let from = draft.proposal_of().filter(|_| draft.replaces().is_none()).map(|home| {
        let by = suggests(s, draft, home);
        let how = if draft.sentence.is_some() { "set this up from what you wrote" } else { "suggests this routine" };
        // A teammate's own suggestion is for them.
        (format!("{by} {how}"), home.group().is_some())
    });
    let words = |words: String| {
        text(words)
            .font(sans(if touch { 15.0 } else { 12.0 }, 400.0, if touch { 20.0 } else { 16.0 }))
            .color(t.colors.muted_foreground)
            .wrap()
            .shrink()
            .min_w(0.0)
    };
    let out = row().key("crew-routine-for").w_full().gap(6.0).items_center().flex_wrap();
    let groups = groups(s);
    // Code's page stays behind a group's tab.
    let everyones = matches!(s.crew.crew_page, CrewPage::Schedule | CrewPage::Today) && !s.routine_over_its_group();
    if !everyones || !draft.can_move() || s.crew.members.len() + groups.len() < 2 {
        let name = owner.name();
        return out.child(words(match from {
            None => format!("for {name}"),
            Some((from, true)) => format!("{from}, for {name}"),
            Some((from, false)) => from,
        }));
    }
    let key = "crew-routine-who-pick";
    menu(s, t, WHO, key, "Who", &groups, &draft.whose, touch, menus, |s, whose| {
        if let Some(draft) = &mut s.crew_ui.routines.dialog {
            draft.set_whose(whose);
        }
    });
    let pick = picker(t, key, "Who", owner.name(), s.overlays.is_open(WHO), locked, touch, |s| s.overlays.open(WHO));
    out.child(words(from.map_or_else(|| "for".to_owned(), |(from, _)| format!("{from}, for")))).child(pick)
}

/// How tall the title of When is in a new form of a group. Together with the row of who answers it
/// is as tall as a teammate's title with the switch under it, so picking a group moves nothing.
pub(crate) fn when_height(touch: bool) -> f32 {
    if touch { 45.5 } else { 37.5 }
}

/// Whether nobody would answer what the form makes in its group.
pub(crate) fn nobody(s: &State, draft: &Draft) -> bool {
    let group = Owner::of(s, &draft.whose).and_then(Owner::group);
    group.is_some_and(|group| whose::who_answers(s, group, draft.answers.as_ref()).is_none())
}

/// "Who answers", the first row of a group's form: whoever leads it, "Nina, as the lead", or one
/// teammate for this routine.
pub(crate) fn answers_row(
    s: &State,
    t: &'static Tokens,
    draft: &Draft,
    group: &CrewGroupView,
    locked: bool,
    touch: bool,
    menus: &mut Vec<El>,
) -> El {
    let lead = s.group_lead(group);
    let rule = lead.map(|lead| (None, format!("{}, as the lead", lead.name)));
    // The leader stands there once, unless this routine names them.
    let named = |m: &&CrewMemberView| lead.is_none_or(|lead| lead.id != m.id) || draft.answers.as_ref() == Some(&m.id);
    let people = s.group_people(group).into_iter().filter(named).map(|m| (Some(m.id.clone()), m.name.clone()));
    let (ids, names): (Vec<Option<String>>, Vec<String>) = rule.into_iter().chain(people).unzip();
    let picked = ids.iter().position(|id| *id == draft.answers);
    let options: Vec<&str> = names.iter().map(String::as_str).collect();
    let value = picked.map_or(PICK, |n| options[n]);
    let key = "crew-routine-answers-pick";
    choices_for(s, t, ANSWERS, key, WHO_ANSWERS, &options, picked, touch, menus, move |s, n| {
        if let Some(draft) = &mut s.crew_ui.routines.dialog {
            draft.set_answers(ids[n].clone());
        }
    });
    let open = s.overlays.is_open(ANSWERS);
    let pick = picker(t, key, WHO_ANSWERS, value, open, locked, touch, |s| s.overlays.open(ANSWERS));
    let failed = match &draft.error {
        Some((Field::Who, why)) => Some(under(error(t, why, touch).key("crew-routine-answers-error"))),
        _ => None,
    };
    col().key("crew-routine-answers-row").w_full().child(form_rows::line(t, WHO_ANSWERS, touch).child(pick)).children(failed)
}
