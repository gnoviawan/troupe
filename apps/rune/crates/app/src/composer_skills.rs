//! Skills called with `$` instead of `/` (#4221): the setting, the `$` menu, and the skills a
//! draft names in full without the menu. An experiment of this client, off until the reader
//! turns it on; while off a `$` is plain text and the skills are under `/`.

use rune::{El, Key, KeyEvent, Tx};
use serde_json::{Value, json};
use theme::Tokens;
use ui::composer::field::{self, Trigger, TriggerKind};
use ui::composer::menu::{self, Item, Row, Section, Skill};
use ui::composer::typed_skill;
use ui::settings::{card, described, switch_row};

use crate::State;
use crate::composer::Host;

/// The app setting; absent means off.
pub(crate) const SETTING: &str = "skillsByDollar";

impl State {
    pub(crate) fn skills_by_dollar(&self) -> bool {
        self.settings.bool(SETTING)
    }

    /// The trigger at the draft's caret.
    pub(crate) fn caret_trigger(&self, host: &Host) -> Option<Trigger> {
        field::trigger(&self.draft(host)?.edit, self.skills_by_dollar())
    }

    /// The skills and commands the `/` or `$` menu lists.
    pub(crate) fn skill_and_command_sections(&self, kind: TriggerKind, commands: &[Value], skills: &[Skill], query: &str) -> Vec<Section> {
        match kind {
            TriggerKind::Skill => menu::skill_sections(commands, skills, query),
            _ if self.skills_by_dollar() => menu::command_sections(commands, skills, query),
            _ => menu::slash_sections(commands, skills, query),
        }
    }

    /// What the `/` or `$` menu says with nothing to list.
    pub(crate) fn nothing_listed(&self, host: &Host, trigger: &Trigger) -> &'static str {
        let blank = trigger.query.is_empty();
        match trigger.kind {
            TriggerKind::Skill if self.skills_loading(host) => menu::SKILLS_LOADING,
            TriggerKind::Skill if blank => menu::SKILLS_NONE,
            TriggerKind::Skill => menu::SKILLS_EMPTY,
            _ if !self.skills_by_dollar() => menu::SLASH_EMPTY,
            _ if blank && matches!(host, Host::Launcher(_)) => menu::COMMANDS_LATER,
            _ => menu::COMMANDS_EMPTY,
        }
    }

    fn skills_loading(&self, host: &Host) -> bool {
        self.session.composer.skills_loading.contains(&self.skills_root(host))
    }

    /// A space after a skill's whole name picks it, as a press on its row does.
    pub(crate) fn skill_space_key(&mut self, host: &Host, items: &[Item], key: &KeyEvent, tx: &mut Tx) -> bool {
        if key.key != Key::Text(" ".into()) || key.mods.shift || key.mods.cmd || key.mods.ctrl || key.mods.alt {
            return false;
        }
        let Some(trigger) = self.caret_trigger(host).filter(|t| t.kind == TriggerKind::Skill) else { return false };
        let named = |same: &dyn Fn(&str) -> bool| items.iter().find(|item| matches!(&item.row, Row::Skill(skill) if same(&skill.name)));
        let query = trigger.query.to_lowercase();
        let Some(item) = named(&|name| name == trigger.query).or_else(|| named(&|name| name.to_lowercase() == query)).cloned() else { return false };
        self.composer_pick(host, &item, tx);
        true
    }

    /// Before a send: each `$name` the draft still holds as text becomes that skill's pill.
    /// False while the skills list is on its way: the draft stays and a toast says so. A name
    /// no installed skill has goes as it was typed.
    pub(crate) fn typed_skills_ready(&mut self, host: &Host) -> bool {
        if !self.skills_by_dollar() || !self.draft(host).is_some_and(|d| typed_skill::has_words(&d.edit)) {
            return true;
        }
        if self.skills_loading(host) {
            self.skills_still_loading();
            return false;
        }
        let skills = self.skill_paths(host);
        let found = typed_skill::resolve(&mut self.draft_mut(host).edit, &skills);
        if found > 0 {
            log::info!("[composer] {found} typed skills resolved in {}", host.log_key());
            self.composer_draft_edited(host);
        }
        true
    }
}

/// Settings → Experimental's Composer group.
pub(crate) fn settings_group(s: &State, t: &'static Tokens) -> El {
    let on = s.skills_by_dollar();
    let row = switch_row(
        t,
        "skills-by-dollar",
        "Call skills with $",
        "Type $ to pick a skill, or its full name to call it. The / menu then lists commands only. While this is off, skills are in the / menu.",
        on,
        move |e| e.on_press(move |s: &mut State| s.set_setting(SETTING, json!(!on))),
    );
    described(t, "experimental-composer", "Composer", "Applies to the Rune client on every device.", vec![], vec![card(t, "experimental-composer-card", vec![row])])
}

#[cfg(test)]
#[path = "composer_skills_tests.rs"]
mod tests;
