//! The composer's Add menu where the words go to a teammate or a group: a file, a skill to use, who
//! can be asked, a new topic, and an app. A pick reaches the host as an id of its `add` hook, and the host puts
//! words into the draft or opens the page.

use std::cell::Cell;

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

pub const FILE_LABEL: &str = "Attach a file";
pub const ASK_LABEL: &str = "Ask a teammate";
/// The hook's words for the list of who can be asked, as [`OPEN`] and [`HOVER`] are for the skills.
/// [`CLOSE`] closes either. A person is [`ASK_PICK`] and their id.
pub const ASK: &str = "ask";
pub const ASK_HOVER: &str = "ask-hover";
pub const ASK_PICK: &str = "ask:";
pub const APP_LABEL: &str = "Add an app…";
/// The hook's word for the page where a teammate gets an app.
pub const ADD_APP: &str = "add-app";

pub const TOPIC_LABEL: &str = "New topic";
/// The hook's word for beginning a new topic with the next message.
pub const TOPIC: &str = "new-topic";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillRow {
    pub id: String,
    pub name: String,
    pub when: String,
    /// Whose it is, where the words can go to several.
    pub whose: Option<String>,
}

/// Somebody a draft can ask.
pub struct Person {
    pub id: String,
    pub name: String,
    pub job: String,
    /// Taken by the menu that draws it.
    pub face: Cell<Option<El>>,
}

/// Who a draft can ask. Without `any` there is no row for it.
#[derive(Default)]
pub struct People {
    pub any: bool,
    pub rows: Vec<Person>,
    pub open: bool,
}

/// What the Add menu has besides files. The box is drawn with every key, so the rows of a submenu
/// are only made while it is open.
#[derive(Default)]
pub struct Skills {
    /// Whether it has anything besides files.
    pub any: bool,
    /// Whether there is a skill to use. Without one there is no row for it.
    pub usable: bool,
    pub rows: Vec<SkillRow>,
    pub open: bool,
    pub people: People,
    /// Whether the teammate can get an app from here.
    pub adds_app: bool,
    /// Whether the next message can begin a new topic, and is not to begin one already.
    pub topic: bool,
}

/// The first skill's place in the submenu, which takes the focus.
#[must_use]
pub fn first_row(key: &str, rows: &[SkillRow]) -> String {
    let labelled = rows.first().is_some_and(|row| row.whose.is_some());
    format!("{key}-skills-item{}", usize::from(labelled))
}

/// The first person's place in theirs.
#[must_use]
pub fn first_person(key: &str) -> String {
    format!("{key}-people-item0")
}

type OnPick<S> = Box<dyn Fn(&mut S, &mut Tx)>;

/// One word of the hook as a row's press.
fn pick<S: 'static>(add: &OnAdd<S>, id: impl AsRef<str>) -> OnPick<S> {
    let (add, id) = (add.clone(), id.as_ref().to_owned());
    Box::new(move |s: &mut S, tx: &mut Tx| add(s, &id, tx))
}

/// A submenu without its rows.
fn list<S: 'static>(key: String, name: &str, open: bool, add: &OnAdd<S>) -> Menu {
    let add = add.clone();
    Menu::new(key)
        .name(name)
        .width(300.0)
        .max_height(super::connectors::MENU_MAX_H)
        .placement(Placement::RightEnd)
        .open(open)
        .on_close(move |s: &mut S| add(s, CLOSE, &mut Tx::default()))
}

/// The row of the skills and its submenu.
pub(super) fn item<S: 'static>(key: &str, skills: &Skills, add: &OnAdd<S>) -> Option<MenuItem> {
    if !skills.usable {
        return None;
    }
    let mut menu = list(format!("{key}-skills"), "Skills", skills.open, add);
    let mut whose = None;
    for row in &skills.rows {
        if row.whose != whose {
            whose.clone_from(&row.whose);
            menu = row.whose.iter().fold(menu, |menu, name| menu.label(name));
        }
        menu = menu.item(MenuItem::new(row.name.clone()).description(row.when.clone()).on_select_tx(pick(add, format!("{PICK}{}", row.id))));
    }
    let item = MenuItem::new(LABEL).icon(&i::SPARKLES).submenu(menu);
    Some(item.on_select_tx(pick(add, OPEN)).on_hover_open(pick(add, HOVER)))
}

/// The row of who can be asked and its submenu.
fn people_item<S: 'static>(key: &str, people: &People, add: &OnAdd<S>) -> Option<MenuItem> {
    if !people.any {
        return None;
    }
    let mut menu = list(format!("{key}-people"), ASK_LABEL, people.open, add);
    for person in &people.rows {
        let mut item = MenuItem::new(person.name.clone()).on_select_tx(pick(add, format!("{ASK_PICK}{}", person.id)));
        if let Some(face) = person.face.take() {
            item = item.leading(face);
        }
        if !person.job.is_empty() {
            item = item.description(person.job.clone());
        }
        menu = menu.item(item);
    }
    let item = MenuItem::new(ASK_LABEL).icon(&i::USERS).submenu(menu);
    Some(item.on_select_tx(pick(add, ASK)).on_hover_open(pick(add, ASK_HOVER)))
}

/// The row of a new topic.
pub(super) fn topic_item<S: 'static>(skills: &Skills, add: &OnAdd<S>) -> Option<MenuItem> {
    skills.topic.then(|| MenuItem::new(TOPIC_LABEL).icon(&i::MESSAGE_SQUARE_PLUS).on_select_tx(pick(add, TOPIC)))
}

/// The Add menu of a teammate's box and of a group's.
pub fn add_menu<S: 'static>(t: &'static Tokens, key: &str, open: bool, skills: &Skills, hooks: &AddHooks<S>, trigger: El, layer: &mut Vec<El>) -> El {
    let (show, close) = (hooks.open.clone(), hooks.open.clone());
    let mut menu = Menu::new(format!("{key}-add-menu"))
        .name("Add to chat")
        .width(256.0)
        .panel()
        .placement(Placement::TopStart)
        .item(MenuItem::new(FILE_LABEL).icon(&i::PAPERCLIP).on_select_tx(pick(&hooks.add, "attach")));
    for row in item(key, skills, &hooks.add).into_iter().chain(people_item(key, &skills.people, &hooks.add)) {
        menu = menu.item(row);
    }
    if skills.topic || skills.adds_app {
        menu = menu.separator();
    }
    menu = topic_item(skills, &hooks.add).into_iter().fold(menu, Menu::item);
    if skills.adds_app {
        menu = menu.item(MenuItem::new(APP_LABEL).icon(&i::PLUG).on_select_tx(pick(&hooks.add, ADD_APP)));
    }
    menu.open(open).on_close(move |s: &mut S| close(s, false)).build(t, layer, trigger.on_press(move |s: &mut S| show(s, true)))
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
