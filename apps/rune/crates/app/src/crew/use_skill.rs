//! What "+" of a message box has besides files: "Use a skill" (a teammate's box in Crew and in Code,
//! and a group's), "Ask a teammate", "New topic" (`new_topic`) and "Add an app…". The first two write
//! words that the person can change. None of them sends anything.

use std::cell::Cell;

use model::crew::{CrewMemberView, member_string_list};
use model::crew_skills::ask_for;
use rune::{El, TextEdit, Tx, text};
use theme::Tokens;
use theme::icons as i;
use troupe_protocol::ws::CrewSkill;
use ui::composer::skills::{self as menu, AddHooks, People, Person, SkillRow, Skills};
use ui::crew_face::Motion;
use ui::overlay::menu::panel_label;

use super::about::when_line;
use super::about_tab::AboutTab;
use super::member_view::avatar;
use crate::State;
use crate::composer::Host;
use crate::composer_sheet::{ADD_PEOPLE, ADD_SHEET, ADD_SKILLS, group, sheet_row, well};

fn row(member: &str, skill: &CrewSkill, whose: Option<&str>) -> SkillRow {
    SkillRow { id: format!("{member}/{}", skill.id), name: skill.name.clone(), when: when_line(&skill.when), whose: whose.map(str::to_owned) }
}

/// Puts the words after what is there, on a line of their own. Those that are there already stay as
/// they are. In a group they are only there when they stand after the name of who is asked, because
/// a copy of a skill has the same name.
fn put(edit: &mut TextEdit, asks: Option<(&str, &str)>, words: &str) {
    let is_there = match asks {
        Some((id, _)) => edit.pills().any(|(range, pill)| pill == id && edit.text[range.end..].trim_start().starts_with(words)),
        None => edit.text.contains(words),
    };
    edit.undo_group(|edit| {
        let end = edit.text.len();
        edit.set_selection(end, end);
        if is_there {
            return;
        }
        if edit.text.chars().next_back().is_some_and(|last| !last.is_whitespace()) {
            edit.insert("\n");
        }
        if let Some((id, name)) = asks {
            edit.insert_pill(id.to_owned(), name);
            edit.insert(" ");
        }
        edit.insert(&format!("{words} "));
    });
}

/// Puts a name where the caret is, as if it was typed. In a group it is the pill that the @ menu
/// makes, whose `id` says who gets the message.
fn put_name(edit: &mut TextEdit, id: Option<&str>, name: &str) {
    edit.undo_group(|edit| {
        let (_, at) = edit.range();
        edit.set_caret(at);
        if edit.text[..at].chars().next_back().is_some_and(|last| !last.is_whitespace()) {
            edit.insert(" ");
        }
        match id {
            Some(id) => edit.insert_pill(id.to_owned(), name),
            None => edit.insert(&format!("@{name}")),
        }
        let (_, at) = edit.range();
        if edit.text[at..].starts_with(' ') {
            edit.set_caret(at + 1);
        } else {
            edit.insert(" ");
        }
    });
}

impl State {
    /// The skills that the words in `host`'s box can ask for, each with whose it is. None while the
    /// computer has not told, or knows no skills.
    fn usable_in<'a>(&'a self, host: &Host) -> impl Iterator<Item = (&'a CrewMemberView, &'a CrewSkill)> + use<'a> {
        let list = &self.crew_ui.skills.list;
        let (people, group) = match host {
            Host::Launcher(_) | Host::Today => (Vec::new(), None),
            Host::Chat(chat) => (self.crew_chat_member(chat).into_iter().collect(), self.chat_group(chat)),
            Host::Group(id) => {
                let group = self.group_named(id);
                (group.map(|group| self.group_people(group)).unwrap_or_default(), group)
            }
        };
        let group = group.map(|group| group.id.as_str());
        people.into_iter().flat_map(move |m| list.usable(&m.id, group).map(move |skill| (m, skill)))
    }

    fn skill_rows(&self, host: &Host) -> Vec<SkillRow> {
        let is_group = matches!(host, Host::Group(_));
        self.usable_in(host).map(|(m, skill)| row(&m.id, skill, is_group.then_some(m.name.as_str()))).collect()
    }

    /// Who the words in `host`'s box can ask. Outside a group the computer lets a teammate hand
    /// work only to those that are switched on in About → Abilities.
    fn askable(&self, host: &Host) -> Vec<&CrewMemberView> {
        match host {
            Host::Launcher(_) | Host::Today => Vec::new(),
            Host::Group(id) => self.group_named(id).map(|group| self.group_people(group)).unwrap_or_default(),
            Host::Chat(chat) => {
                let Some(asks) = self.crew_chat_member(chat) else { return Vec::new() };
                if let Some(group) = self.chat_group(chat) {
                    return self.group_people(group).into_iter().filter(|m| m.id != asks.id).collect();
                }
                let may = member_string_list(asks, "canAsk");
                self.crew.members.iter().filter(|m| m.id != asks.id && may.contains(&m.id)).collect()
            }
        }
    }

    /// The teammate that an app can be added to from `host`'s box.
    fn gets_apps(&self, host: &Host) -> Option<&CrewMemberView> {
        let Host::Chat(chat) = host else { return None };
        let m = self.crew_chat_member(chat).filter(|_| !self.crew.read_only)?;
        self.crew.members.iter().find(|one| one.id == m.id)
    }

    /// What the Add menu of `host`'s box has besides files.
    pub(crate) fn box_skills(&self, host: &Host) -> Skills {
        let is_open = self.draft(host).is_some_and(|draft| draft.skills_open);
        let (open, asks) = (is_open && !self.crew_ui.talk.asks, is_open && self.crew_ui.talk.asks);
        let usable = self.usable_in(host).next().is_some();
        let who = self.askable(host);
        let person = |m: &CrewMemberView| {
            let face = Cell::new(Some(avatar(self, m, 20.0, Motion::Still)));
            Person { id: m.id.clone(), name: m.name.clone(), job: m.job.clone(), face }
        };
        let people = People { any: !who.is_empty(), rows: if asks { who.into_iter().map(person).collect() } else { vec![] }, open: asks };
        let adds_app = self.gets_apps(host).is_some();
        let rows = if open { self.skill_rows(host) } else { vec![] };
        let topic = self.takes_new_topic(host);
        let any = usable || people.any || adds_app || topic;
        Skills { any, usable, rows, open, people, adds_app, topic: topic && !self.topic_next(host) }
    }

    /// The words of the Add menu that are not about files. Whether `what` was one.
    pub(crate) fn composer_skill(&mut self, host: &Host, what: &str, tx: &mut Tx) -> bool {
        let takes = !self.composer_locked(host);
        let asks = matches!(what, menu::ASK | menu::ASK_HOVER);
        let opens = takes && (asks || matches!(what, menu::OPEN | menu::HOVER));
        self.draft_mut(host).skills_open = opens;
        if opens {
            self.crew_ui.talk.asks = asks;
            match what {
                menu::OPEN => tx.focus(menu::first_row(&host.key(), &self.box_skills(host).rows), true),
                menu::ASK => tx.focus(menu::first_person(&host.key()), true),
                _ => {}
            }
            return true;
        }
        let (skill, person) = (what.strip_prefix(menu::PICK), what.strip_prefix(menu::ASK_PICK));
        if !takes || (skill.is_none() && person.is_none() && !matches!(what, menu::ADD_APP | menu::TOPIC)) {
            return what == menu::CLOSE;
        }
        let draft = self.draft_mut(host);
        (draft.add_open, draft.tools_open) = (false, false);
        if let Some(id) = skill {
            self.use_skill(host, id, tx);
        } else if let Some(id) = person {
            self.ask_teammate(host, id, tx);
        } else if what == menu::TOPIC {
            self.ask_new_topic(host, tx);
        } else if let Some(id) = self.gets_apps(host).map(|m| m.id.clone()) {
            self.open_about_here(&id);
            self.select_about_tab(AboutTab::Abilities);
        }
        true
    }

    fn use_skill(&mut self, host: &Host, id: &str, tx: &mut Tx) {
        let Some((member, skill)) = id.split_once('/') else { return };
        let Some(skill) = self.crew_ui.skills.list.skill(member, skill).map(|skill| skill.name.clone()) else { return };
        if let Host::Group(group) = host {
            let name = self.crew_name(member);
            put(self.group_draft(group), Some((member, name.as_str())), &ask_for(&skill, true));
        } else {
            put(&mut self.draft_mut(host).edit, None, &ask_for(&skill, false));
        }
        self.box_written(host, tx);
    }

    fn ask_teammate(&mut self, host: &Host, id: &str, tx: &mut Tx) {
        let Some(name) = self.askable(host).into_iter().find(|m| m.id == id).map(|m| m.name.clone()) else { return };
        if let Host::Group(group) = host {
            put_name(self.group_draft(group), Some(id), &name);
        } else {
            put_name(&mut self.draft_mut(host).edit, None, &name);
        }
        self.box_written(host, tx);
    }

    /// After a pick wrote into `host`'s box: these are the user's own words, as typed ones are, and
    /// they may start a stopped chat's resume.
    fn box_written(&mut self, host: &Host, tx: &mut Tx) {
        if let Host::Group(group) = host {
            self.group_draft_changed(group);
        } else {
            self.draft_started(host, false);
            self.composer_changed(host);
        }
        tx.focus(self.field_of(host), true);
    }

    /// The menu of a group's "+".
    pub(super) fn group_add_menu(&self, t: &'static Tokens, group: &str, skills: &Skills, trigger: El, layer: &mut Vec<El>) -> El {
        let host = Host::Group(group.to_owned());
        let (shown, at, group) = (host.clone(), host.clone(), group.to_owned());
        let hooks = AddHooks {
            open: std::rc::Rc::new(move |s: &mut State, open| {
                let open = open && !s.composer_locked(&shown);
                let draft = s.draft_mut(&shown);
                (draft.add_open, draft.skills_open) = (open, false);
            }),
            add: std::rc::Rc::new(move |s: &mut State, what: &str, tx: &mut Tx| {
                if !s.composer_skill(&at, what, tx) {
                    s.draft_mut(&at).add_open = false;
                    s.add_group_files(&group, false, tx);
                }
            }),
        };
        let open = self.draft(&host).is_some_and(|draft| draft.add_open);
        menu::add_menu(t, &host.key(), open, skills, &hooks, trigger, layer)
    }
}

/// The phone's row for the skills, which opens [`sheet_view`].
pub(crate) fn sheet_entry(s: &State, t: &Tokens, host: &Host) -> Option<El> {
    s.usable_in(host).next()?;
    let out = sheet_row(t, "add-skills", well(t, &i::SPARKLES), menu::LABEL, "Writes it into your message", true);
    Some(out.on_press(|s: &mut State| s.overlays.open(ADD_SKILLS)))
}

/// The phone's row for a new topic.
pub(crate) fn topic_entry(s: &State, t: &Tokens, host: &Host) -> Option<El> {
    if !s.takes_new_topic(host) || s.topic_next(host) {
        return None;
    }
    let out = sheet_row(t, "add-topic", well(t, &i::MESSAGE_SQUARE_PLUS), menu::TOPIC_LABEL, "Begins with your next message", false);
    Some(out.on_press(sheet_pick(menu::TOPIC.to_owned())))
}

/// The phone's rows under the files in a teammate's sheet and in a group's, in the groups that the
/// menu has.
pub(crate) fn sheet_entries(s: &State, t: &Tokens, host: &Host) -> Vec<El> {
    let ask = (!s.askable(host).is_empty()).then(|| {
        let out = sheet_row(t, "add-people", well(t, &i::USERS), menu::ASK_LABEL, "Writes the name into your message", true);
        out.on_press(|s: &mut State| s.overlays.open(ADD_PEOPLE))
    });
    let app = s.gets_apps(host).map(|m| {
        let where_to = format!("Opens Abilities of {}", m.name);
        sheet_row(t, "add-app", well(t, &i::PLUG), menu::APP_LABEL, &where_to, false).on_press(sheet_pick(menu::ADD_APP.to_owned()))
    });
    let writes: Vec<El> = sheet_entry(s, t, host).into_iter().chain(ask).collect();
    [writes, topic_entry(s, t, host).into_iter().chain(app).collect()].into_iter().filter(|rows| !rows.is_empty()).map(|rows| group(t, rows)).collect()
}

/// A press in the phone's sheet: it closes, and `what` happens as from the menu.
fn sheet_pick(what: String) -> impl Fn(&mut State, &mut Tx) {
    move |s: &mut State, tx: &mut Tx| {
        s.close(ADD_SHEET);
        if let Some(host) = s.session.composer.sheet_host.clone() {
            s.composer_skill(&host, &what, tx);
        }
    }
}

/// What a list in the phone's sheet says when the last of it went while it was open.
fn none_left(t: &Tokens, words: &'static str) -> Vec<El> {
    vec![text(words).font(super::apps_view::words(true, 400.0)).color(t.colors.muted_foreground).wrap().role("status")]
}

/// Who can be asked, in the phone's sheet.
pub(crate) fn people_view(s: &State, t: &Tokens, host: &Host) -> Vec<El> {
    let who = s.askable(host);
    if who.is_empty() {
        return none_left(t, "There is nobody to ask any more.");
    }
    let row = |m: &CrewMemberView| {
        let face = avatar(s, m, 24.0, Motion::Still);
        sheet_row(t, &format!("add-person-{}", m.id), face, &m.name, &m.job, false).on_press(sheet_pick(format!("{}{}", menu::ASK_PICK, m.id)))
    };
    vec![group(t, who.into_iter().map(row).collect())]
}

/// The skills in the phone's Add sheet, under the name of whose they are where there are several.
pub(crate) fn sheet_view(s: &State, t: &Tokens, host: &Host) -> Vec<El> {
    let rows = s.skill_rows(host);
    if rows.is_empty() {
        return none_left(t, "There are no skills to use any more.");
    }
    let mut out = Vec::new();
    for theirs in rows.chunk_by(|a, b| a.whose == b.whose) {
        out.extend(theirs[0].whose.clone().map(|name| panel_label(t, name, true)));
        let pick = |skill: &SkillRow| {
            let what = format!("{}{}", menu::PICK, skill.id);
            sheet_row(t, &format!("add-skill-{}", skill.id.replace('/', "-")), well(t, &i::SPARKLES), &skill.name, &skill.when, false).on_press(sheet_pick(what))
        };
        out.push(group(t, theirs.iter().map(pick).collect()));
    }
    out
}
