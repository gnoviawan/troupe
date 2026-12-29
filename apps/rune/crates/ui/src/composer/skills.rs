//! "Use a skill" in the composer's Add menu: what the teammate the words go to knows how to do. A
//! pick reaches the host as an id of its `add` hook, and the host puts words into the draft.

use rune::{El, Tx};
use theme::Tokens;
use theme::icons as i;

use super::view::{Hooks, OnAdd, OnFlag};
use crate::overlay::{Menu, MenuItem, Placement};

pub const LABEL: &str = "Use a skill";
/// The add hook's word for opening the submenu with focus in it, for the pointer resting on its row,
/// and for closing it. A skill is [`PICK`] and its id.
pub const OPEN: &str = "skills";
pub const HOVER: &str = "skills-hover";
pub const CLOSE: &str = "skills-close";
pub const PICK: &str = "skill:";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillRow {
    pub id: String,
    pub name: String,
    pub when: String,
    /// Whose it is, where the words can go to several.
    pub whose: Option<String>,
}

/// The skills a draft can ask for. Without `any` there is no row for them. The box is drawn with
/// every key, so the rows are only made while the submenu is open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Skills {
    pub any: bool,
    pub rows: Vec<SkillRow>,
    pub open: bool,
}

/// The first skill's place in the submenu, which takes the focus.
#[must_use]
pub fn first_row(key: &str, rows: &[SkillRow]) -> String {
    let labelled = rows.first().is_some_and(|row| row.whose.is_some());
    format!("{key}-skills-item{}", usize::from(labelled))
}

/// The row and its submenu.
pub(super) fn item<S: 'static>(key: &str, skills: &Skills, add: &OnAdd<S>) -> Option<MenuItem> {
    if !skills.any {
        return None;
    }
    let pick = |id: String| {
        let add = add.clone();
        move |s: &mut S, tx: &mut Tx| add(s, &id, tx)
    };
    let mut menu = Menu::new(format!("{key}-skills"))
        .name("Skills")
        .width(300.0)
        .max_height(super::connectors::MENU_MAX_H)
        .placement(Placement::RightEnd)
        .open(skills.open)
        .on_close({
            let add = add.clone();
            move |s: &mut S| add(s, CLOSE, &mut Tx::default())
        });
    let mut whose = None;
    for row in &skills.rows {
        if row.whose != whose {
            whose.clone_from(&row.whose);
            menu = row.whose.iter().fold(menu, |menu, name| menu.label(name));
        }
        menu = menu.item(MenuItem::new(row.name.clone()).description(row.when.clone()).on_select_tx(pick(format!("{PICK}{}", row.id))));
    }
    let item = MenuItem::new(LABEL).icon(&i::SPARKLES).submenu(menu);
    Some(item.on_select_tx(pick(OPEN.to_owned())).on_hover_open(pick(HOVER.to_owned())))
}

/// The Add menu of a teammate's box and of a group's: files, and a skill.
pub fn add_menu<S: 'static>(t: &'static Tokens, key: &str, open: bool, skills: &Skills, hooks: &AddHooks<S>, trigger: El, layer: &mut Vec<El>) -> El {
    let (show, close, attach) = (hooks.open.clone(), hooks.open.clone(), hooks.add.clone());
    let menu = Menu::new(format!("{key}-add-menu"))
        .name("Add to chat")
        .width(256.0)
        .panel()
        .placement(Placement::TopStart)
        .item(MenuItem::new("Add files or photos").icon(&i::PAPERCLIP).on_select_tx(move |s: &mut S, tx: &mut Tx| attach(s, "attach", tx)));
    item(key, skills, &hooks.add)
        .into_iter()
        .fold(menu, Menu::item)
        .open(open)
        .on_close(move |s: &mut S| close(s, false))
        .build(t, layer, trigger.on_press(move |s: &mut S| show(s, true)))
}

/// What the Add menu does: opens or closes, and one of its rows by its word.
pub struct AddHooks<S> {
    pub open: OnFlag<S>,
    pub add: OnAdd<S>,
}

impl<S> From<&Hooks<S>> for AddHooks<S> {
    fn from(hooks: &Hooks<S>) -> Self {
        AddHooks { open: hooks.add_menu.clone(), add: hooks.add.clone() }
    }
}
