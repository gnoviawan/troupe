//! OpenCode's commands and skills in the composer (`model::composer::opencode`), and the
//! setting that makes Enter steer.

use std::cell::OnceCell;
use std::ops::Range;
use std::sync::Arc;

use model::acp::Event;
use model::composer::opencode::{self as oc, Cache, Menus};
use model::log_ids::redact_session_id;
use rune::El;
use serde_json::{Value, json};
use ui::composer::field::{self, TriggerKind};
use ui::composer::menu::{self, Section, Skill};
use ui::composer::{Pill, doc::Doc};
use ui::settings::switch_row;

use crate::State;
use crate::composer::Host;
use crate::push_storage::KeyValueStore;

const STORE_KEY: &str = "troupe.opencode.commands";

/// The command lists kept on this device for the new-chat composer.
#[derive(Default)]
pub(crate) struct CommandCache {
    store: Option<Arc<dyn KeyValueStore>>,
    lists: OnceCell<Cache>,
}

impl CommandCache {
    #[cfg(test)]
    pub(crate) fn with_store(store: Arc<dyn KeyValueStore>) -> Self {
        Self { store: Some(store), lists: OnceCell::new() }
    }

    fn store(&self) -> Arc<dyn KeyValueStore> {
        self.store.clone().unwrap_or_else(crate::push_storage::default_store)
    }
}

fn installed(skills: &[Skill]) -> Vec<(String, String, String)> {
    skills.iter().map(|s| (s.name.clone(), s.description.clone(), s.path.clone())).collect()
}

impl State {
    fn command_cache_key(&self) -> String {
        crate::push_storage::host_key(STORE_KEY, Some(&self.host_switcher.active_host_id))
    }

    fn command_cache(&self) -> &Cache {
        let cache = &self.session.composer.opencode;
        cache.lists.get_or_init(|| Cache::parse(cache.store().get_item(&self.command_cache_key()).as_deref()))
    }

    /// Keep the commands an OpenCode chat lists for the next new chat.
    pub(crate) fn keep_opencode_commands(&mut self, session: &str) {
        let acp = &self.session.chat.acp;
        if !acp.is_opencode(session) {
            return;
        }
        let Some(config) = self.chat_config_id(session) else { return };
        let cwd = self.selector_cwd(&Host::Chat(session.to_owned()));
        let list = acp.commands.get(session).cloned().unwrap_or_default();
        let key = self.command_cache_key();
        self.command_cache();
        let cache = &mut self.session.composer.opencode;
        let store = cache.store();
        let Some(lists) = cache.lists.get_mut() else { return };
        if lists.keep(&config, &cwd, &list) {
            log::info!("[acp-opencode] kept {} commands for new chats", list.len());
            if let Err(e) = store.set_item(&key, &lists.stored()) {
                log::warn!("[acp-opencode] could not save the command list: {e}");
            }
        }
    }

    /// The commands of the OpenCode chat `host` sends to. `None` when that is no OpenCode chat.
    fn opencode_list(&self, host: &Host) -> Option<Vec<Value>> {
        let acp = &self.session.chat.acp;
        let live = |id: &str| acp.commands.get(id).filter(|l| !l.is_empty()).cloned();
        let cached = |config: &str| self.command_cache().get(config, &self.selector_cwd(host));
        match host {
            Host::Chat(id) => {
                let (target, config) = match self.armed_config(id) {
                    Some(config) => (acp.switch_target_session(id).map(|s| s.id.clone()), Some(config)),
                    None => (Some(id.clone()), self.chat_config_id(id)),
                };
                let known = target.as_deref().and_then(|t| acp.sessions.get(t)).is_some_and(|s| acp.agents.contains_key(&s.agent_id));
                match target {
                    Some(target) if acp.is_opencode(&target) => Some(live(&target).or_else(|| cached(config.as_deref()?)).unwrap_or_default()),
                    _ if known => None,
                    _ => cached(&config?),
                }
            }
            Host::Launcher(_) => {
                let config = self.shown_agent_id(host)?;
                let cwd = self.selector_cwd(host);
                let warm = acp.prepared_sessions.get(&model::acp::State::prepare_key(&config, &cwd));
                match warm {
                    Some(warm) if !acp.is_opencode(warm) => None,
                    Some(warm) => Some(live(warm).or_else(|| cached(&config)).unwrap_or_default()),
                    None => cached(&config),
                }
            }
            Host::Group(_) | Host::Today => None,
        }
    }

    /// The commands a new chat's composer offers.
    pub(crate) fn launcher_commands(&self, host: &Host) -> Vec<Value> {
        self.opencode_list(host).unwrap_or_default()
    }

    fn opencode_menus(&self, host: &Host, skills: &[Skill]) -> Option<Menus> {
        let list = self.opencode_list(host).filter(|l| !l.is_empty())?;
        Some(oc::menus(&list, &installed(skills)))
    }

    /// The `/` or `$` menu's skills and commands for an OpenCode chat.
    pub(crate) fn opencode_sections(&self, host: &Host, kind: TriggerKind, skills: &[Skill], query: &str) -> Option<Vec<Section>> {
        let menus = self.opencode_menus(host, skills)?;
        let offered: Vec<Skill> = menus
            .skills
            .into_iter()
            .map(|s| match s.installed.and_then(|at| skills.get(at)) {
                Some(skill) => skill.clone(),
                None => Skill { name: s.name, description: s.description, scope: "global".into(), path: s.path },
            })
            .collect();
        if kind == TriggerKind::Skill {
            return Some(menu::skill_sections(&[], &offered, query));
        }
        // Built apart, so a skill never hides a command of the same name.
        let mut sections = menu::slash_sections(&[], &offered, query);
        sections.extend(menu::slash_sections(&menus.commands, &[], query));
        if self.skills_by_dollar() {
            sections.reverse();
        }
        Some(sections)
    }

    /// `paths` and the skills only OpenCode knows.
    pub(crate) fn with_opencode_skills(&self, host: &Host, mut paths: Vec<(String, String)>) -> Vec<(String, String)> {
        let Some(list) = self.opencode_list(host) else { return paths };
        let skills: Vec<(String, String, String)> = paths.iter().map(|(n, p)| (n.clone(), String::new(), p.clone())).collect();
        let more = oc::menus(&list, &skills).skills.into_iter().filter(|s| s.installed.is_none());
        paths.extend(more.map(|s| (s.name, s.path)));
        paths
    }

    /// Put a picked command at the start of an OpenCode draft. False leaves the pick to the
    /// caller.
    pub(crate) fn put_opencode_command(&mut self, host: &Host, range: &Range<usize>, pill: &Pill) -> bool {
        if !matches!(pill, Pill::Command { .. }) || self.opencode_list(host).is_none() {
            return false;
        }
        let edit = &mut self.draft_mut(host).edit;
        if edit.text[..range.start].trim().is_empty() {
            return false;
        }
        let mut probe = edit.clone();
        field::put_pill(&mut probe, range.clone(), pill);
        let mut doc = field::doc_of(&probe);
        oc::command_first(&mut doc);
        log::info!("[acp-opencode] moved a command to the start of {}", host.log_key());
        field::set_doc(edit, &doc);
        true
    }

    /// A draft whose command stands after other text, as it is sent.
    pub(crate) fn opencode_doc(&self, host: &Host, doc: &mut Doc) {
        if doc.pills().any(|p| matches!(p, Pill::Command { .. })) && self.opencode_list(host).is_some() {
            oc::command_first(doc);
        }
    }

    /// Before a send: the ids in the queue, when Enter is to steer what the send queues.
    pub(crate) fn enter_steer_before(&self, session: &str) -> Option<Vec<Value>> {
        if !self.settings.bool(oc::ENTER_STEERS) {
            return None;
        }
        let acp = &self.session.chat.acp;
        let busy = acp.sessions.get(session).is_some_and(|s| s.turn_busy());
        (busy && acp.session_can_steer(session) && self.armed_config(session).is_none()).then(|| self.queue_ids(session))
    }

    fn queue_ids(&self, session: &str) -> Vec<Value> {
        let queue = self.session.chat.acp.prompt_queues.get(session);
        queue.into_iter().flatten().filter_map(|item| item.get("id").cloned()).collect()
    }

    /// After a send: steer the message it queued into the running turn. Behind earlier queued
    /// messages it keeps its place, and an OpenCode command waits for its own turn.
    pub(crate) fn enter_steer_after(&mut self, session: &str, before: Option<Vec<Value>>) {
        let Some(before) = before else { return };
        let acp = &self.session.chat.acp;
        let Some(item) = acp.prompt_queues.get(session).and_then(|q| q.iter().find(|i| i.get("id").is_some_and(|id| !before.contains(id)))) else {
            return;
        };
        let chat = redact_session_id(session);
        if !before.is_empty() {
            log::info!("[composer] Enter queued behind earlier messages in {chat}");
            return;
        }
        let text = item["blocks"].as_array().into_iter().flatten().find_map(|b| b["text"].as_str()).unwrap_or_default();
        let list = acp.commands.get(session).map_or(&[][..], Vec::as_slice);
        if acp.is_opencode(session) && oc::runs_command(list, text) {
            log::info!("[acp-opencode] Enter queued a command in {chat}");
            return;
        }
        if !acp.sessions.get(session).is_some_and(|s| s.turn_busy()) {
            return;
        }
        let id = item["id"].clone();
        log::info!("[composer] Enter steers into {chat}");
        self.acp_step(Event::SendQueuedPromptNow(session.to_owned(), id));
    }
}

/// The row in Settings → Preferences → Composer.
pub(crate) fn enter_steers_row(s: &State, t: &'static theme::Tokens) -> El {
    let on = s.settings.bool(oc::ENTER_STEERS);
    switch_row(
        t,
        "enter-steers",
        "Steer with Enter",
        "Send a message into the running reply when the agent supports it. When this is off, the message waits in the queue.",
        on,
        move |e| e.on_press(move |s: &mut State| s.set_setting(oc::ENTER_STEERS, json!(!on))),
    )
}

#[cfg(test)]
#[path = "composer_opencode_tests.rs"]
mod tests;
