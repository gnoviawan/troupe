//! "Use a skill" in a message box: a teammate's, in Crew and in Code, and a group's. It writes the
//! words that ask for the skill, which the person can change, and sends nothing.

use model::crew::CrewMemberView;
use model::crew_skills::ask_for;
use rune::{El, TextEdit, Tx, text};
use theme::Tokens;
use theme::icons as i;
use troupe_protocol::ws::CrewSkill;
use ui::composer::skills::{self as menu, AddHooks, SkillRow, Skills};
use ui::overlay::menu::panel_label;

use super::about::when_line;
use crate::State;
use crate::composer::Host;
use crate::composer_sheet::{ADD_SHEET, ADD_SKILLS, group, sheet_row, well};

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

    /// What the Add menu of `host`'s box has about skills.
    pub(crate) fn box_skills(&self, host: &Host) -> Skills {
        let open = self.draft(host).is_some_and(|draft| draft.skills_open);
        let rows = if open { self.skill_rows(host) } else { vec![] };
        Skills { any: self.usable_in(host).next().is_some(), rows, open }
    }

    /// The words of the Add menu that are about skills. Whether `what` was one.
    pub(crate) fn composer_skill(&mut self, host: &Host, what: &str, tx: &mut Tx) -> bool {
        let takes = !self.composer_locked(host);
        let opens = takes && matches!(what, menu::OPEN | menu::HOVER);
        self.draft_mut(host).skills_open = opens;
        if opens {
            if what == menu::OPEN {
                tx.focus(menu::first_row(&host.key(), &self.box_skills(host).rows), true);
            }
            return true;
        }
        let Some(id) = what.strip_prefix(menu::PICK).filter(|_| takes) else { return what == menu::CLOSE };
        let draft = self.draft_mut(host);
        (draft.add_open, draft.tools_open) = (false, false);
        self.use_skill(host, id, tx);
        true
    }

    fn use_skill(&mut self, host: &Host, id: &str, tx: &mut Tx) {
        let Some((member, skill)) = id.split_once('/') else { return };
        let Some(skill) = self.crew_ui.skills.list.skill(member, skill).map(|skill| skill.name.clone()) else { return };
        let field = if let Host::Group(group) = host {
            let name = self.crew_name(member);
            put(self.group_draft(group), Some((member, name.as_str())), &ask_for(&skill, true));
            self.group_draft_changed(group);
            self.group_field(group)
        } else {
            put(&mut self.draft_mut(host).edit, None, &ask_for(&skill, false));
            // The user's own words, as typed ones are: they may start a stopped chat's resume.
            self.draft_started(host, false);
            self.composer_changed(host);
            format!("{}-field", host.key())
        };
        tx.focus(field, true);
    }

    /// The menu of a group's "+", where somebody in it has a skill.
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

/// The phone's row for it, which opens [`sheet_view`].
pub(crate) fn sheet_entry(s: &State, t: &Tokens, host: &Host) -> Option<El> {
    s.usable_in(host).next()?;
    let out = sheet_row(t, "add-skills", well(t, &i::SPARKLES), menu::LABEL, "Writes it into your message", true);
    Some(out.on_press(|s: &mut State| s.overlays.open(ADD_SKILLS)))
}

/// The skills in the phone's Add sheet, under the name of whose they are where there are several.
pub(crate) fn sheet_view(s: &State, t: &Tokens, host: &Host) -> Vec<El> {
    let rows = s.skill_rows(host);
    if rows.is_empty() {
        // The last one was switched off or deleted while this was open.
        let gone = text("There are no skills to use any more.").font(super::apps_view::words(true, 400.0));
        return vec![gone.color(t.colors.muted_foreground).wrap().role("status")];
    }
    let mut out = Vec::new();
    for theirs in rows.chunk_by(|a, b| a.whose == b.whose) {
        out.extend(theirs[0].whose.clone().map(|name| panel_label(t, name, true)));
        let pick = |skill: &SkillRow| {
            let what = format!("{}{}", menu::PICK, skill.id);
            sheet_row(t, &format!("add-skill-{}", skill.id.replace('/', "-")), well(t, &i::SPARKLES), &skill.name, &skill.when, false).on_press(
                move |s: &mut State, tx: &mut Tx| {
                    s.close(ADD_SHEET);
                    if let Some(host) = s.session.composer.sheet_host.clone() {
                        s.composer_skill(&host, &what, tx);
                    }
                },
            )
        };
        out.push(group(t, theirs.iter().map(pick).collect()));
    }
    out
}
