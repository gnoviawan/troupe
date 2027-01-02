//! The composers the app mounts: one draft per chat tab and one per project's launcher, each a
//! rich field with pills (`ui::composer`). This module keeps the drafts and the data the menus
//! list (the agent's skills from `/skills`, the chat's commands from the model, the project's
//! chats), turns menu picks into pills, and sends a chat's draft through `model::acp`.

use model::log_ids::redact_session_id;
use std::collections::BTreeMap;
use std::rc::Rc;

use model::acp::Event;
use model::acp::prompt::SendOptions;
use rune::{ClipboardContent, Key, KeyEvent, TextEdit, Tx};
use serde_json::Value;
use troupe_protocol::ws::WsRequestType;
use ui::composer::field::{self, Trigger, TriggerKind};
use ui::composer::menu::{self, ChatRef, Item, Listing, NoteRef, Panel, Row, Skill};

use ui::composer::view::{Hooks, MenuView, QueueAct, QueueRow};
use ui::composer::{Attachment, Pill, Send};

use crate::composer_mention_contexts::MentionContexts;
use crate::composer_mentions::{MentionRecents, MentionSearch};

use crate::State;
use crate::sync::Pending;

/// Which composer a draft belongs to.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Host {
    /// A chat tab's composer, by session.
    Chat(String),
    /// The launcher's composer, by project.
    Launcher(String),
}

impl Host {
    pub fn key(&self) -> String {
        match self {
            Host::Chat(id) => format!("composer-chat-{id}"),
            Host::Launcher(id) => format!("composer-launcher-{id}"),
        }
    }

    /// [`Host::key`] for the log, which never holds a whole id.
    pub fn log_key(&self) -> String {
        match self {
            Host::Chat(id) => format!("composer-chat-{}", redact_session_id(id)),
            Host::Launcher(id) => format!("composer-launcher-{}", redact_session_id(id)),
        }
    }
}

/// The chat dock's horizontal gutters (20 points each, at or above React's 400-point pane
/// breakpoint). React measures the pane (`useComposerToolbarMode` on the composer root, gutters
/// included); Rune's composer is laid out inside the gutters, so its width is the pane's minus
/// these. Below the breakpoint React's `CHAT_GUTTER_X` tightens to `px-3` (12 points each).
const CHAT_DOCK_GUTTERS: f32 = 40.0;
const CHAT_DOCK_GUTTERS_NARROW: f32 = 24.0;

/// The chat dock's horizontal gutters for a pane: React's `CHAT_GUTTER_X`, which is 12 points
/// below its 400-point breakpoint and 20 at or above it.
pub(crate) fn chat_gutter(narrow: bool) -> f32 {
    if narrow {
        CHAT_DOCK_GUTTERS_NARROW / 2.0
    } else {
        CHAT_DOCK_GUTTERS / 2.0
    }
}

/// The width whose narrow side React's breakpoint reads: the pane for a chat (the composer's
/// width plus the gutters its frame laid it out with), the card for the launcher (React measures
/// `composerCardRef` there).
fn composer_outer(host: &Host, width: f32, narrow: bool) -> f32 {
    match host {
        Host::Chat(_) => width + if narrow { CHAT_DOCK_GUTTERS_NARROW } else { CHAT_DOCK_GUTTERS },
        Host::Launcher(_) => width,
    }
}

/// One composer's draft and its menu state.
pub struct Draft {
    pub edit: TextEdit,
    pub attachments: Vec<Attachment>,
    /// The image chip whose hover card shows.
    pub attachment_hover: Option<usize>,
    /// A file drag is over the composer.
    pub drop_active: bool,
    pub highlight: usize,
    pub panel: Panel,
    /// The panels under `panel`, oldest first (React's panel stack minus its top): a drill
    /// pushes the open panel here, Backspace or ArrowLeft pops it back.
    pub(crate) panel_stack: Vec<Panel>,
    /// The trigger start Escape closed the menu at; it stays closed until the trigger moves.
    dismissed: Option<usize>,
    pub add_open: bool,
    pub tools_open: bool,
    /// The foot row's Connectors menu is open.
    pub connectors_open: bool,
    pub agent_open: bool,
    /// The mode menu and the context card are open.
    pub mode_open: bool,
    pub usage_open: bool,
    /// The queue panel was folded or unfolded from where it starts (open on desktop).
    pub queue_toggled: bool,
    /// The agent a busy chat's menu holds until Wait or Cancel turn and switch.
    pub switch_confirm: Option<String>,
    /// The agent and model selector's panel (`useSelectorPanelState`) and its search field.
    pub selector: model::selector::PanelUiState,
    /// The open selector flyout focus has been inside (`selector_flyout_focus_tick`).
    pub(crate) flyout_focused: Option<String>,
    pub selector_search: TextEdit,
    /// The in-picker sign-in's API key, gateway URL and gateway key fields.
    pub selector_api_key: TextEdit,
    pub selector_gateway_url: TextEdit,
    pub selector_gateway_key: TextEdit,
    /// The Factory API key form (`FactoryApiKeyForm`) is open, and a save is in flight.
    pub factory_key_open: bool,
    pub factory_key_saving: bool,
    pub factory_key: TextEdit,
    /// The debounced project file-name search a mention query runs.
    pub(crate) mention_search: MentionSearch,
    /// The ArrowUp and ArrowDown prompt recall running in this draft.
    pub(crate) history: crate::composer_keys::Browse,
    /// How many ArrowUp or ArrowDown presses the history hook took. Tests read it. The live
    /// key path does not return the hook's bool.
    #[cfg(test)]
    pub(crate) history_hits: u32,
    /// The queue panel's last reorder words ("Moved to place 2 of 3").
    pub(crate) queue_announcement: String,
}

impl Draft {
    /// Back to the mention root with an empty panel stack (`setPanels(ROOT_STACK)`).
    pub(crate) fn reset_panels(&mut self) {
        self.panel = Panel::Root;
        self.panel_stack.clear();
    }
}

impl Default for Draft {
    fn default() -> Self {
        Draft {
            edit: TextEdit::new("").rich(),
            attachments: Vec::new(),
            attachment_hover: None,
            drop_active: false,
            highlight: 0,
            panel: Panel::Root,
            panel_stack: Vec::new(),
            dismissed: None,
            add_open: false,
            tools_open: false,
            connectors_open: false,
            agent_open: false,
            mode_open: false,
            usage_open: false,
            queue_toggled: false,
            switch_confirm: None,
            selector: model::selector::PanelUiState::default(),
            flyout_focused: None,
            selector_search: crate::composer_selector::fresh_search(),
            selector_api_key: crate::composer_selector::fresh_search(),
            selector_gateway_url: crate::composer_selector::fresh_search(),
            selector_gateway_key: crate::composer_selector::fresh_search(),
            factory_key_open: false,
            factory_key_saving: false,
            factory_key: crate::composer_selector::fresh_search(),
            mention_search: MentionSearch::default(),
            history: crate::composer_keys::Browse::default(),
            #[cfg(test)]
            history_hits: 0,
            queue_announcement: String::new(),
        }
    }
}

/// Where a chat the launcher started runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launched {
    pub project_id: String,
    pub cwd: String,
}

/// An agent config from `acp/agents` (`StoredAgentConfig`).
#[derive(Clone, Debug, PartialEq)]
pub struct AgentConfig {
    pub id: String,
    pub name: String,
    pub raw: Value,
}

#[derive(Default)]
pub struct ComposerUi {
    pub drafts: BTreeMap<Host, Draft>,
    /// The skills `/skills` listed, per project folder.
    pub skills: BTreeMap<String, Vec<Skill>>,
    /// The folders whose `/skills` read is out.
    pub skills_loading: std::collections::BTreeSet<String>,
    /// The folders a send with a typed `$name` asked for again, after their read failed.
    pub(crate) skills_asked_again: std::collections::BTreeSet<String>,
    /// The folders the mention menu's Explorer read, by absolute path.
    pub listings: BTreeMap<String, Listing>,
    /// Mention recents by the raw `(project, cwd)` partition React stores under.
    pub(crate) mention_recents: BTreeMap<String, MentionRecents>,
    /// Transcript reads a Send of `@conversation` pills waits on, by composer.
    pub(crate) mention_reads: BTreeMap<Host, crate::composer_mention_contexts::MentionRead>,
    pub(crate) mention_read_seq: u64,
    /// The latest explicit Send's number, by composer. A canvas or transcript read records
    /// the Send it serves; one left from an older Send neither resumes nor sends.
    pub(crate) send_numbers: BTreeMap<Host, u64>,
    /// What each launcher's latest explicit Send was pressed with (its agent and checkout):
    /// a Send resuming by itself goes only if they still hold.
    pub(crate) send_targets: BTreeMap<Host, Option<String>>,
    /// The `@` menu's canvas listing and the canvas layers a Send waits on.
    pub(crate) canvas: crate::composer_canvas::CanvasMentions,
    /// The running launch's mentioned-chat contexts, for its image relink.
    pub(crate) launch_chats: Option<ui::composer::ChatContexts>,
    pub agents: Vec<AgentConfig>,
    /// The `acp/agents` read came back (even empty): the selector shows, with its setup list.
    pub agents_read: bool,
    /// The launcher's agent (`agents/last-selected`), by config id.
    pub picked: Option<String>,
    /// The `agents/last-selected` read came back, so a launch starts the saved agent.
    pub picked_read: bool,
    /// The model refused the send this step (`ActionRejected`): the draft goes back.
    pub(crate) rejected: bool,
    /// What chats sent into an agent switch that still runs. It stays in the composer, read-only,
    /// until the new chat exists; if none comes, nothing was lost.
    pub(crate) switch_sends: BTreeMap<String, (String, Vec<Attachment>)>,
    /// Per session, the agent namespace its history names.
    pub namespaces: BTreeMap<String, String>,
    /// The project and folder of each chat the launcher started, until the chat list names it.
    pub launched: BTreeMap<String, Launched>,
    /// Empty chats started again elsewhere: the old session to its replacement, so a late
    /// file read or pick for the old composer lands in the new one.
    pub replaced: BTreeMap<String, String>,
    /// Options the empty chat was showing when it started again (`optionsToPending`). The
    /// new session applies them; the agent's saved record is not what was on screen.
    pub(crate) restart_shown: BTreeMap<String, Value>,
    /// A new chat's first prompt held until the launcher's picks are applied, by request.
    pub(crate) launch_holds: BTreeMap<u64, crate::launch::LaunchHold>,
    /// The last request id a launch hold took.
    pub(crate) launch_hold_seq: u64,
    /// A Send's claim of the warm session: `Some(None)` while the model answers it.
    pub(crate) launch_claim: Option<Option<String>>,
    /// What a composer with no draft yet draws.
    pub empty: Draft,
    /// The agent's predicted next prompt, by chat (`composer_suggestion`). Live only.
    pub(crate) suggestions: BTreeMap<String, model::prompt_suggestion::Held>,
    /// The chats whose composer the last view build drew offering its suggestion.
    pub(crate) suggestion_drawn: std::cell::RefCell<std::collections::BTreeSet<String>>,
    /// The chats whose composer has shown its suggestion since it arrived. Unlike
    /// `suggestion_drawn`, a recalled history prompt hiding it does not clear this: leaving
    /// the chat drops a suggestion the user saw (`suggestion_left_tick`).
    pub(crate) suggestion_seen: std::cell::RefCell<std::collections::BTreeSet<String>>,
    /// The chat the last launch hands keyboard focus to (`composer_launch_focus`).
    pub(crate) launch_focus: crate::composer_launch_focus::LaunchFocus,
    /// The agent reads went out on this link.
    pub agents_asked: bool,
    /// Chats the launcher started, by session, with their project: their dock takes the
    /// launcher's card in the morph.
    pub morphed: BTreeMap<String, String>,
    /// The launcher's chat being started.
    pub launching: Option<crate::launch::Launch>,
    /// The number of the newest launch: a cancelled launch's late replies are dropped.
    pub launch_seq: u64,
    /// The composer the phone's Add to chat and model sheets write into.
    pub sheet_host: Option<Host>,
    /// The phone model sheet's routes and provider search.
    pub(crate) model_sheet: crate::model_sheet::ModelSheetUi,
    /// The agent and model selector's favorites, saved model lists and agent catalog.
    pub selector: crate::composer_selector::SelectorUi,
    /// The account chips: the open menu, the picks in flight, the chat restarts.
    pub account_chips: crate::composer_accounts::AccountChipsUi,
    /// Staged pictures, the image viewer and the web's file arrivals.
    pub attach: crate::composer_attach::AttachUi,
    /// The usage-limit docks: dismissed warnings, picks, switches and scheduled continues.
    pub limits: crate::limits::LimitsUi,
    /// The context card's Compact requests, by chat (`useCompactRequest` of the ring).
    pub(crate) compacts: BTreeMap<String, model::compact::CompactRequest>,
    /// Each composer's pane width (its laid-out width plus the gutters in effect) from the last
    /// frame, for React's narrow layout.
    pub(crate) widths: BTreeMap<Host, f32>,
    /// The drafts saved in this device's store (`composer_drafts`).
    pub(crate) saved: crate::composer_drafts::SavedDrafts,
    pub(crate) opencode: crate::composer_opencode::CommandCache,
}

pub const NO_DRAFT: &str = "";

impl State {
    pub fn draft(&self, host: &Host) -> Option<&Draft> {
        self.session.composer.drafts.get(host)
    }

    pub fn draft_mut(&mut self, host: &Host) -> &mut Draft {
        self.session.composer.drafts.entry(host.clone()).or_default()
    }

    /// A composer's width after layout; true when it crossed React's narrow breakpoint (the
    /// view rebuilds), false when only a wide or narrow width moved within its side. The pane
    /// it is judged on adds the gutters the frame laid out with: the last frame's narrow side.
    pub(crate) fn composer_measured(&mut self, host: &Host, width: f32) -> bool {
        let was = self.composer_narrow(host);
        let pane = composer_outer(host, width, was);
        self.session.composer.widths.insert(host.clone(), pane);
        was != (pane > 0.0 && pane < ui::composer::view::NARROW_PX)
    }

    /// The composer's last measured pane width is below React's narrow breakpoint.
    pub(crate) fn composer_narrow(&self, host: &Host) -> bool {
        self.session.composer.widths.get(host).copied().is_some_and(|w| w > 0.0 && w < ui::composer::view::NARROW_PX)
    }

    /// The folder the composer's mentions read: a chat's own working folder
    /// (`session.cwd`, a worktree's for a worktree chat), the launcher's project folder.
    pub(crate) fn root_of(&self, host: &Host) -> Option<String> {
        if let Host::Chat(id) = host {
            let cwd = self
                .session.chats
                .get(id)
                .and_then(|c| c.cwd.clone())
                .or_else(|| self.session.composer.launched.get(id).map(|l| l.cwd.clone()))
                .filter(|cwd| !cwd.is_empty());
            if cwd.is_some() {
                return cwd;
            }
        }
        let project = self.project_of(host)?;
        self.session.projects
            .store
            .projects
            .iter()
            .find(|p| p.id == project)
            .and_then(|p| p.path.clone())
    }

    /// The folder the composer's skills come from; empty for the global ones only. A chat reads
    /// its project's main folder: `.agents` is not carried into worktrees.
    pub(crate) fn skills_root(&self, host: &Host) -> String {
        match host {
            Host::Chat(session) => self.skills_index_root(session),
            Host::Launcher(_) => self.root_of(host).unwrap_or_default(),
        }
    }

    /// The slash commands of the session the next message goes to: an armed switch's prepared
    /// one (`promptSessionId`), none before that is there.
    fn slash_commands(&self, session: &str) -> Vec<Value> {
        let acp = &self.session.chat.acp;
        let session = match self.armed_config(session) {
            Some(_) => acp.switch_target_session(session).map(|target| target.id.as_str()),
            None => Some(session),
        };
        session.and_then(|id| acp.commands.get(id)).cloned().unwrap_or_default()
    }

    /// The commands a composer offers; a launcher's agent has not started.
    pub(crate) fn host_commands(&self, host: &Host) -> Vec<Value> {
        match host {
            Host::Chat(id) => self.slash_commands(id),
            Host::Launcher(_) => self.launcher_commands(host),
        }
    }

    pub(crate) fn project_of(&self, host: &Host) -> Option<String> {
        match host {
            Host::Launcher(id) => Some(id.clone()),
            Host::Chat(id) => self
                .session.chats
                .get(id)
                .and_then(|c| c.project_id.clone())
                .or_else(|| self.session.composer.launched.get(id).map(|l| l.project_id.clone())),
        }
    }

    /// The working copy under a composer: a chat's label or the launcher's strip, with its
    /// project's branch when the project has read one.
    pub fn foot(&self, host: &Host) -> ui::composer::view::Foot {
        let branch = self.project_of(host).and_then(|id| {
            self.session.projects
                .store
                .projects
                .iter()
                .find(|p| p.id == id)
                .and_then(|p| p.client.git_branch.clone())
                .filter(|b| !b.is_empty())
        });
        match host {
            // An empty chat's start screen holds the launcher's strip (`ChatStartContextRow`).
            Host::Chat(id) if crate::chat_start::on_start_screen(self, id) => {
                match self.start_workspace(id, branch.as_deref()) {
                    Some(workspace) => ui::composer::view::Foot::Launcher {
                        branch,
                        workspace: Some(workspace),
                    },
                    None => ui::composer::view::Foot::Chat { worktree: None, branch },
                }
            }
            Host::Chat(id) => match self.chat_worktree(id) {
                Some((worktree, branch)) => ui::composer::view::Foot::Chat { worktree: Some(worktree), branch },
                None => ui::composer::view::Foot::Chat { worktree: None, branch },
            },
            Host::Launcher(id) if id == crate::new_chat::QUICK => ui::composer::view::Foot::Quick,
            Host::Launcher(id) => {
                let workspace = self.launch_workspace(id, branch.as_deref());
                ui::composer::view::Foot::Launcher { branch, workspace }
            }
        }
    }

    /// `ComposerWorktreeLabel`: a worktree chat's folder name and branch, the listed worktree's
    /// (fresh after a checkout) before the one recorded at launch; never the project's.
    fn chat_worktree(&self, id: &str) -> Option<(String, Option<String>)> {
        let text = |key: &str| self.session.chat.acp.sessions.get(id).and_then(|s| s.rest.get(key)?.as_str().map(str::to_owned));
        let chat = self.session.chats.get(id);
        let path = text("worktreePath").or_else(|| chat?.worktree_path.clone()).filter(|p| !p.is_empty())?;
        let recorded = text("worktreeBranch").or_else(|| chat?.worktree_branch.clone());
        let key = model::workspace::normalize_path(&path);
        let listed = self.project_of(&Host::Chat(id.to_owned())).and_then(|project| {
            let project = self.session.projects.store.projects.iter().find(|p| p.id == project)?;
            let worktrees = project.client.worktrees.as_deref()?;
            worktrees.iter().find(|w| model::workspace::normalize_path(&w.path) == key).map(|w| w.branch.clone())
        });
        let branch = listed.filter(|b| !b.is_empty()).or(recorded).filter(|b| !b.is_empty());
        Some((model::phone_shell::folder_name(&path).to_owned(), branch))
    }

    /// The trigger at the draft's caret, unless Escape closed it there.
    pub(crate) fn open_trigger(&self, host: &Host) -> Option<Trigger> {
        let draft = self.draft(host)?;
        let trigger = field::trigger(&draft.edit, self.skills_by_dollar())?;
        (draft.dismissed != Some(trigger.range.start)).then_some(trigger)
    }

    fn sections(&self, host: &Host, trigger: &Trigger) -> Vec<menu::Section> {
        match trigger.kind {
            TriggerKind::Slash | TriggerKind::Skill => {
                let commands = self.host_commands(host);
                let root = self.skills_root(host);
                let skills = self.session.composer.skills.get(&root).cloned().unwrap_or_default();
                let mut sections = self
                    .opencode_sections(host, trigger.kind, &skills, &trigger.query)
                    .unwrap_or_else(|| self.skill_and_command_sections(trigger.kind, &commands, &skills, &trigger.query));
                if trigger.kind == TriggerKind::Slash {
                    sections.extend(self.slash_option_sections(host, &trigger.query));
                    menu::rank_sections(&mut sections);
                }
                sections
            }
            TriggerKind::Mention => {
                let panel = self
                    .draft(host)
                    .map(|d| d.panel.clone())
                    .unwrap_or_default();
                let root = self
                    .root_of(host)
                    .filter(|r| !r.is_empty())
                    .map(|r| menu::normalize_root(&r));
                let skip = match host {
                    Host::Chat(id) => id.as_str(),
                    Host::Launcher(_) => NO_DRAFT,
                };
                let chats: Vec<ChatRef> = self
                    .project_of(host)
                    .map(|p| {
                        // `projectConversations`: a switched conversation is offered once, and
                        // not at all from a composer open on any of its sessions.
                        let now = crate::ids::now_ms().max(0.0) as u64;
                        self.fold_switched(self.session.chats.of_project(&p).collect())
                            .iter()
                            .filter(|c| !c.shows(skip) && !model::acp::launch_failed::is_launch_placeholder(&c.session_id))
                            .map(|c| ChatRef {
                                title: c.label().to_owned(),
                                session_id: c.session_id.clone(),
                                agent: self.mention_agent_name(&c.session_id),
                                age: model::remote_cache::format_relative_time_ms(c.last_activity_at.max(0.0) as u64, now),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let listing = match &panel {
                    Panel::Explorer(dir) => self.session.composer.listings.get(dir),
                    _ => None,
                };
                let notes = match host {
                    Host::Chat(id) => self
                        .notes_of(id)
                        .iter()
                        .map(|n| NoteRef {
                            id: n.id.clone(),
                            title: model::notes::note_title(n),
                            kind: model::notes::note_kind_label(n).to_owned(),
                        })
                        .collect(),
                    Host::Launcher(_) => Vec::new(),
                };
                let searching = self
                    .draft(host)
                    .map(|d| d.mention_search.matches.as_slice())
                    .unwrap_or(&[]);
                let recents = self.mention_recents(host);
                let canvas = self.canvas_menu(host);
                menu::mention_sections(
                    &panel,
                    root.as_deref(),
                    &chats,
                    &notes,
                    &trigger.query,
                    listing,
                    searching,
                    recents,
                    canvas,
                )
            }
        }
    }

    /// The menu a composer shows now, if any.
    pub fn menu_view(&self, host: &Host) -> Option<MenuView> {
        let trigger = self.open_trigger(host)?;
        let draft = self.draft(host)?;
        let sections = self.sections(host, &trigger);
        let root = menu::normalize_root(&self.root_of(host).unwrap_or_default());
        let file_searching = trigger.kind == TriggerKind::Mention
            && matches!(draft.panel, Panel::Root | Panel::Explorer(_))
            && !trigger.query.trim().is_empty();
        let mention_empty = if draft.mention_search.pending {
            menu::MENTION_SEARCHING
        } else {
            menu::MENTION_EMPTY
        };
        let (title, crumb, empty) = match (trigger.kind, &draft.panel) {
            (TriggerKind::Slash | TriggerKind::Skill, _) => (None, String::new(), self.nothing_listed(host, &trigger)),
            (TriggerKind::Mention, Panel::Conversations) => (
                Some("Conversations".to_owned()),
                String::new(),
                "No chats match. Try another title.",
            ),
            (TriggerKind::Mention, Panel::Notes) => (
                Some("Notes".to_owned()),
                String::new(),
                "No notes match. Try another title.",
            ),
            (TriggerKind::Mention, Panel::Canvas) => {
                let empty = if trigger.query.trim().is_empty() {
                    menu::CANVAS_EMPTY
                } else {
                    menu::CANVAS_NO_MATCH
                };
                (Some("Canvas".to_owned()), String::new(), empty)
            }
            (TriggerKind::Mention, Panel::Explorer(dir)) => {
                let empty = if file_searching {
                    mention_empty
                } else {
                    "Nothing matches. Try another name."
                };
                (
                    Some("Explorer".to_owned()),
                    menu::relative_dir(&root, dir),
                    empty,
                )
            }
            (TriggerKind::Mention, Panel::Root) => {
                let empty = if file_searching {
                    mention_empty
                } else {
                    "Nothing matches. Try another name."
                };
                (None, String::new(), empty)
            }
        };
        let count = menu::flat(&sections).len();
        Some(MenuView {
            sections,
            highlight: draft.highlight.min(count.saturating_sub(1)),
            title,
            crumb,
            empty,
        })
    }

    /// The field changed: reset the highlight, and leave a drilled panel when the trigger goes.
    pub(crate) fn composer_changed(&mut self, host: &Host) {
        self.composer_draft_edited(host);
        self.session.composer.attach.last_host = Some(host.clone());
        self.end_stale_history(host);
        self.suggestion_edited(host);
        let trigger = self.caret_trigger(host);
        let draft = self.draft_mut(host);
        draft.highlight = 0;
        if trigger
            .as_ref()
            .is_none_or(|t| t.kind != TriggerKind::Mention)
        {
            draft.reset_panels();
        }
        if draft
            .dismissed
            .is_some_and(|at| trigger.as_ref().is_none_or(|t| t.range.start != at))
        {
            draft.dismissed = None;
        }
        // A pasted `$name` opens no menu, and its send needs the list too.
        let names_skills = |d: &Draft| d.edit.text.contains('$');
        if trigger
            .as_ref()
            .is_some_and(|t| matches!(t.kind, TriggerKind::Slash | TriggerKind::Skill))
            || (self.skills_by_dollar() && self.draft(host).is_some_and(names_skills))
        {
            self.fetch_skills(host);
        }
        if trigger
            .as_ref()
            .is_some_and(|t| t.kind == TriggerKind::Mention)
        {
            self.ensure_mention_recents(host, true);
        }
        self.sync_mention_search(host);
    }

    /// Asks the host for the project's skills once per folder (`skillsApi.listSkills`).
    fn fetch_skills(&mut self, host: &Host) {
        self.fetch_skills_for(self.skills_root(host));
    }

    /// `skillsApi.listSkills(root)`, once per folder; an empty root lists the global ones.
    pub(crate) fn fetch_skills_for(&mut self, root: String) {
        if self.session.composer.skills.contains_key(&root) {
            return;
        }
        self.session.composer.skills.insert(root.clone(), Vec::new());
        self.session.composer.skills_loading.insert(root.clone());
        let path = if root.is_empty() {
            "/skills".to_owned()
        } else {
            format!("/skills?projectRoot={}", ui::composer::encode_query(&root))
        };
        log::info!("[composer] listing skills for {root:?}");
        if let Some(host) = &mut self.session.host {
            host.fetch(path, crate::host::Fetch::Skills(root));
        }
    }

    pub(crate) fn skills_listed(
        &mut self,
        root: String,
        result: Result<Value, client::http::HttpError>,
    ) {
        self.session.composer.skills_loading.remove(&root);
        match result.map(serde_json::from_value::<Vec<Skill>>) {
            Ok(Ok(list)) => {
                log::info!("[composer] {} skills for {root:?}", list.len());
                self.session.composer.skills_asked_again.remove(&root);
                self.session.composer.skills.insert(root, list);
            }
            Ok(Err(e)) => {
                // Forget it, so a later Send or `/` asks again instead of trusting an empty list.
                log::warn!("[composer] unreadable skills list: {e}");
                self.session.composer.skills.remove(&root);
            }
            Err(e) => {
                log::warn!("[composer] listing skills failed: {e}");
                self.session.composer.skills.remove(&root);
            }
        }
    }

    /// The menu's keys: move, pick, back out and close. With no menu open, Tab takes the
    /// agent's suggestion, Escape dismisses it, and Escape stops a running turn.
    pub(crate) fn composer_key(&mut self, host: &Host, key: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(view) = self.menu_view(host) else {
            return self.composer_suggestion_key(host, key, tx) || self.opencode_cycle_key(host, key, tx) || self.composer_stop_key(host, key);
        };
        let items: Vec<Item> = menu::flat(&view.sections).into_iter().cloned().collect();
        let plain = !key.mods.shift && !key.mods.cmd && !key.mods.ctrl && !key.mods.alt;
        if self.skill_space_key(host, &items, key, tx) {
            return true;
        }
        let trigger = self.caret_trigger(host);
        let query_empty = trigger
            .as_ref()
            .is_some_and(|t| t.query.is_empty());
        let can_back = self.draft(host).is_some_and(|d| d.panel != Panel::Root);
        let draft = self.draft_mut(host);
        match key.key {
            Key::Down | Key::Up if !items.is_empty() => {
                let step = if key.key == Key::Down {
                    1
                } else {
                    items.len() - 1
                };
                draft.highlight = (view.highlight + step) % items.len();
                tx.scroll_into_view(format!("{}-row-{}", host.key(), draft.highlight));
            }
            Key::Enter | Key::Tab if !key.mods.shift => match items.get(view.highlight) {
                Some(item) => self.composer_pick(host, item, tx),
                None => return false,
            },
            // `reset`: Escape closes the picker from any panel, leaves the `@tok` text and
            // starts the next open at the root.
            Key::Escape => {
                draft.reset_panels();
                draft.dismissed = trigger.map(|t| t.range.start);
            }
            Key::Left | Key::Backspace if plain && query_empty && can_back => self.panel_back(host),
            Key::Right if plain => match items.get(view.highlight) {
                Some(item)
                    if matches!(
                        item.row,
                        Row::Conversations | Row::Notes | Row::Explorer | Row::Canvas | Row::Dir(_)
                    ) =>
                {
                    self.composer_pick(host, item, tx)
                }
                _ => return false,
            },
            _ => return false,
        }
        true
    }

    pub(crate) fn composer_pick(&mut self, host: &Host, item: &Item, tx: &mut Tx) {
        let Some(trigger) = self.caret_trigger(host) else {
            return;
        };
        let recent_entry = match &item.row {
            Row::File(entry) | Row::UseFolder(entry) => Some(entry.clone()),
            _ => None,
        };
        if let Some(entry) = recent_entry {
            self.push_mention_recent(host, &entry);
        }
        let pill = match &item.row {
            Row::Skill(skill) => Pill::Skill {
                name: skill.name.clone(),
                path: skill.path.clone(),
            },
            Row::Command { name, .. } => {
                let doc = field::doc_of(&self.draft_mut(host).edit);
                if doc.pills().any(|p| matches!(p, Pill::Command { .. })) {
                    log::warn!("[composer] Rejected a second slash command in one composer draft");
                    self.toast_error("This message already has a command.", "");
                    return;
                }
                Pill::Command { name: name.clone() }
            }
            Row::Chat(chat) => Pill::Conversation {
                title: chat.title.clone(),
                session_id: chat.session_id.clone(),
            },
            Row::File(entry) | Row::UseFolder(entry) => Pill::File {
                display: entry.display(),
                abs_path: entry.abs_path.clone(),
            },
            Row::Note(note) => Pill::Note {
                title: note.title.clone(),
                note_id: note.id.clone(),
            },
            Row::CanvasLayer(pick) => {
                log::info!(
                    "[composer] mention picked canvas {} ({} id(s))",
                    if pick.selection { "selection" } else { "layer" },
                    pick.ids.len()
                );
                Pill::Canvas {
                    label: pick.label.clone(),
                    ids: pick.ids.clone(),
                }
            }
            Row::Canvas => return self.drill(host, Panel::Canvas, tx),
            Row::Conversations => return self.drill(host, Panel::Conversations, tx),
            Row::Notes => return self.drill(host, Panel::Notes, tx),
            Row::Explorer => {
                // A project at `/` normalizes to `""`, which `listing_path` reads as `/`.
                let Some(raw) = self.root_of(host).filter(|r| !r.is_empty()) else {
                    return;
                };
                return self.drill(host, Panel::Explorer(menu::normalize_root(&raw)), tx);
            }
            Row::Dir(entry) => return self.drill(host, Panel::Explorer(entry.folder()), tx),
            Row::Config { .. } | Row::Mode { .. } => {
                return self.slash_option_pick(host, trigger.range, &item.row, tx);
            }
        };
        log::info!("[composer] pill {:?} into {}", pill_kind(&pill), host.log_key());
        let moved = self.put_opencode_command(host, &trigger.range, &pill);
        let draft = self.draft_mut(host);
        if !moved {
            field::put_pill(&mut draft.edit, trigger.range, &pill);
        }
        // A pick edits a recalled prompt: the browse ends, so an undo cannot bring it back.
        draft.history = Default::default();
        draft.reset_panels();
        draft.highlight = 0;
        tx.focus(format!("{}-field", host.key()), true);
    }

    /// Opens a mention panel with the query cleared (`push` and `clearQuery`), reading an
    /// Explorer folder each time it shows.
    fn drill(&mut self, host: &Host, panel: Panel, tx: &mut Tx) {
        if let Panel::Explorer(dir) = &panel {
            self.read_listing(host, dir.clone());
        }
        if crate::composer_canvas::is_canvas(&panel) {
            self.read_canvas_listing(host);
        }
        let draft = self.draft_mut(host);
        if let Some(t) = field::trigger(&draft.edit, false).filter(|t| !t.query.is_empty()) {
            draft.edit.set_selection(t.range.start + 1, t.range.end);
            draft.edit.insert("");
        }
        let from = std::mem::replace(&mut draft.panel, panel);
        draft.panel_stack.push(from);
        draft.highlight = 0;
        tx.focus(format!("{}-field", host.key()), false);
    }

    /// `back`: pops to the panel the user drilled from; the root stays put.
    fn panel_back(&mut self, host: &Host) {
        let draft = self.draft_mut(host);
        draft.panel = draft.panel_stack.pop().unwrap_or_default();
        draft.highlight = 0;
        if let Panel::Explorer(dir) = draft.panel.clone() {
            self.read_listing(host, dir);
        }
    }

    /// `filesystemApi.readDirectory` for an Explorer folder; a ready listing is kept.
    fn read_listing(&mut self, host: &Host, dir: String) {
        if matches!(self.session.composer.listings.get(&dir), Some(Listing::Ready(_))) {
            return;
        }
        let root = menu::normalize_root(&self.root_of(host).unwrap_or_default());
        self.session.composer.listings.insert(dir.clone(), Listing::Loading);
        let path = format!(
            "/fs/ls?path={}",
            ui::composer::encode_query(&menu::listing_path(&dir))
        );
        if let Some(link) = &mut self.session.host {
            link.fetch(path, crate::host::Fetch::Listing { dir, root });
        }
    }

    pub(crate) fn listing_read(
        &mut self,
        dir: String,
        root: &str,
        result: Result<Value, client::http::HttpError>,
    ) {
        let listing = match result {
            Ok(value) => match menu::listing_entries(&value, &dir, root) {
                Some(entries) => Listing::Ready(entries),
                None => {
                    log::warn!("[composer] mention folder listing unreadable: dir={dir}");
                    Listing::Error
                }
            },
            Err(e) => {
                log::warn!("[composer] mention folder listing failed: dir={dir} {e}");
                Listing::Error
            }
        };
        self.session.composer.listings.insert(dir, listing);
    }

    /// An add-menu row: put a trigger at the caret, a tool pill, or (later) the file picker.
    pub(crate) fn composer_add(&mut self, host: &Host, what: &str, tx: &mut Tx) {
        if what == ui::composer::view::TOOLS_CLOSE {
            self.draft_mut(host).tools_open = false;
            return;
        }
        if self.composer_locked(host) {
            let draft = self.draft_mut(host);
            draft.add_open = false;
            draft.tools_open = false;
            return;
        }
        let draft = self.draft_mut(host);
        if what == ui::composer::view::TOOLS_HOVER {
            draft.tools_open = true;
            return;
        }
        if what == "tools" {
            draft.tools_open = true;
            // The submenu's first tool (entry 0 is its label), as Radix moves focus into it.
            tx.focus(format!("{}-tools-item1", host.key()), true);
            return;
        }
        draft.add_open = false;
        draft.tools_open = false;
        match what {
            "@" | "/" | "$" => {
                let (a, _) = draft.edit.range();
                let before = draft.edit.text[..a].chars().next_back();
                let lead = if before.is_some_and(|c| !ui::composer::is_js_space(c)) {
                    " "
                } else {
                    ""
                };
                draft.edit.insert(&format!("{lead}{what}"));
            }
            "attach" => {
                self.composer_pick_files(host, crate::composer_attach::PickKind::Files, tx, true);
                return;
            }
            id => {
                let (a, b) = draft.edit.range();
                field::put_pill(&mut draft.edit, a..b, &Pill::Tool { id: id.to_owned() });
            }
        }
        // The user's own insert, as a keystroke is: it may start a stopped chat's resume.
        self.draft_started(host, false);
        self.composer_changed(host);
        tx.focus(format!("{}-field", host.key()), true);
    }

    /// The agent's skills list for `host` as (name, path): what a send or a Retry frames its
    /// skill pills with.
    pub(crate) fn skill_paths(&self, host: &Host) -> Vec<(String, String)> {
        let root = self.skills_root(host);
        let paths = self.session.composer
            .skills
            .get(&root)
            .into_iter()
            .flatten()
            .map(|s| (s.name.clone(), s.path.clone()))
            .collect();
        self.with_opencode_skills(host, paths)
    }

    /// A chat draft's send as `ChatInputBar.submit` builds it: pruned note pills, skills,
    /// mentioned chats' `chats`, the attachments, and each live note's body block.
    pub(crate) fn compose_chat_send(
        &self,
        session: &str,
        chats: Option<&ui::composer::ChatContexts>,
    ) -> Result<Option<Send>, String> {
        let host = Host::Chat(session.to_owned());
        let Some(draft) = self.draft(&host) else {
            return Ok(None);
        };
        let mut doc = field::doc_of(&draft.edit);
        self.opencode_doc(&host, &mut doc);
        let notes = self.notes_of(session).to_vec();
        // `pruneNoteTokens`: a pill whose note was deleted never reaches the wire or bubble.
        doc.parts.retain(|part| match part {
            ui::composer::doc::Part::Pill(Pill::Note { note_id, .. }) => {
                notes.iter().any(|note| note.id == *note_id)
            }
            _ => true,
        });
        let note_blocks = ui::composer::send::resolve_note_contexts(&doc.display_text(), &notes);
        let skills = self.skill_paths(&host);
        let attachments = self.attachments_for_send(&host, &draft.attachments)?;
        let Some(send) = ui::composer::compose(&doc, &skills, chats, &attachments)
            .map_err(|e| e.to_string())?
        else {
            return Ok(None);
        };
        Ok(Some(if note_blocks.is_empty() {
            send
        } else {
            // `resolveNoteContexts`: the inline `(note: … [troupe-note:id])` stays in the wire
            // text, while each live note's current body rides in its own text block.
            match send {
                Send::Blocks { mut wire, display } => {
                    // An attachment send without other pills keeps no display; the bubble
                    // must still show the pill, not the wire label and envelope.
                    let display = display.or_else(|| {
                        let display_text = doc.display_text();
                        let lead = (!display_text.trim().is_empty())
                            .then(|| serde_json::json!({ "type": "text", "text": display_text }));
                        Some(
                            lead.into_iter()
                                .chain(wire.iter().filter(|b| b["type"] != "text").cloned())
                                .collect(),
                        )
                    });
                    wire.extend(note_blocks.clone());
                    Send::Blocks { wire, display }
                }
                Send::Text { text } => {
                    let mut wire = Vec::new();
                    if !text.trim().is_empty() {
                        wire.push(serde_json::json!({ "type": "text", "text": text }));
                    }
                    wire.extend(note_blocks.clone());
                    let display_text = doc.display_text();
                    let display = (!display_text.trim().is_empty())
                        .then(|| vec![serde_json::json!({ "type": "text", "text": display_text })]);
                    Send::Blocks { wire, display }
                }
            }
        }))
    }

    /// Send a chat's draft through the model (`ChatInputBar.submit`).
    pub fn composer_send(&mut self, host: &Host) {
        if self.opencode_send_command(host) {
            return;
        }
        self.note_explicit_send(host);
        let Host::Chat(session) = host else {
            self.launch_from(host);
            return;
        };
        if self.session.composer.switch_sends.contains_key(session) {
            log::info!("[composer] send to {session} ignored: its last message is still on the way to another agent", session = redact_session_id(&session));
            return;
        }
        if !self.session.chat.loaded.contains(session) {
            log::warn!("[composer] send to {session} before its transcript loaded; kept the draft", session = redact_session_id(&session));
            return;
        }
        if !self.typed_skills_ready(host) {
            return;
        }
        let token_text = self
            .draft(host)
            .map(|draft| field::doc_of(&draft.edit).display_text())
            .unwrap_or_default();
        // A send into a stopped chat resumes it first (`handleSend`); the prompt queues behind
        // the reopen.
        if self
            .draft(host)
            .is_some_and(|d| !d.edit.text.trim().is_empty() || !d.attachments.is_empty())
        {
            self.start_auto_resume(session);
        }
        if !self.notes_ready_for(session, &token_text) || !self.skills_ready_for(host, &token_text)
        {
            return;
        }
        // The canvas first: its reads keep their result, while taking the mentioned chats'
        // contexts uses them up, so they must not be taken for a send that still waits.
        if self.canvas_waiting(host, &token_text) {
            return;
        }
        let chats = match self.mention_contexts(host, &token_text) {
            MentionContexts::Ready(chats) => chats,
            MentionContexts::Waiting => return,
        };
        let Some(chats) = self.with_canvas_contexts(host, &token_text, chats) else {
            return;
        };
        let send = match self.compose_chat_send(session, chats.as_ref()) {
            Ok(Some(send)) => send,
            Ok(None) => return,
            Err(e) => {
                self.toast_error(&e, "");
                return;
            }
        };
        // An empty chat's first send applies its working-copy pick (`sendFromChatStart`).
        let send = match self.send_from_chat_start(session, send) {
            crate::chat_start_pick::StartSend::Normal(send) => send,
            crate::chat_start_pick::StartSend::Restarted
            | crate::chat_start_pick::StartSend::Blocked => return,
        };
        log::info!("[composer] send to {session}: {}", send_kind(&send), session = redact_session_id(&session));
        let event = match send {
            Send::Text { text } => Event::SendPrompt(session.clone(), text),
            Send::Blocks { wire, display } => Event::SendPromptBlocks(
                session.clone(),
                wire,
                Some(SendOptions {
                    display_blocks: display,
                    ..Default::default()
                }),
            ),
        };
        let draft = self.draft_mut(host);
        let kept = (draft.edit.clone(), std::mem::take(&mut draft.attachments));
        draft.edit.clear();
        draft.reset_panels();
        self.session.composer.rejected = false;
        let steers = self.enter_steer_before(session);
        self.acp_step(event);
        self.enter_steer_after(session, steers);
        if std::mem::take(&mut self.session.composer.rejected) {
            let draft = self.draft_mut(host);
            (draft.edit, draft.attachments) = kept;
        } else {
            // A sent recalled prompt ends its browse.
            self.draft_mut(host).history = Default::default();
            // The agent reads them during the turn: they go when the session closes.
            self.register_sent_temps(session, &kept.1);
            // Sent again, so nothing that came back is left to keep.
            if let Some(saved) = self.session.composer.saved.by_host.get_mut(host) {
                saved.returned = false;
            }
            if self.session.chat.acp.switch_in_flight(session) {
                self.session.composer.switch_sends.insert(session.clone(), (kept.0.text.clone(), kept.1.clone()));
                let draft = self.draft_mut(host);
                (draft.edit, draft.attachments) = kept;
            }
        }
    }

    /// An agent switch that a chat sent its message into is over: with a new chat the message
    /// leaves the old one's composer, without one it is there to send again.
    pub(crate) fn settle_switch_sends(&mut self) {
        let mut ends = self.session.chat.acp.take_switch_ends();
        let over: Vec<String> =
            self.session.composer.switch_sends.keys().filter(|chat| !self.session.chat.acp.switch_in_flight(chat)).cloned().collect();
        for session in over {
            if let Some(to) = ends.remove(&session).flatten() {
                self.switch_send_arrived(&session, &to);
            } else if let Some((_, sent)) = self.session.composer.switch_sends.remove(&session) {
                log::info!("[composer] an agent switch failed; {session} keeps its message", session = redact_session_id(&session));
                self.unregister_sent_temps(&session, &sent);
                if let Some(saved) = self.session.composer.saved.by_host.get_mut(&Host::Chat(session)) {
                    saved.returned = true;
                }
            }
        }
    }

    /// The message `session` sent into an agent switch is in the new chat `to`: it leaves this one.
    pub(crate) fn switch_send_arrived(&mut self, session: &str, to: &str) {
        let Some((text, sent)) = self.session.composer.switch_sends.remove(session) else { return };
        let host = Host::Chat(session.to_owned());
        // Nothing should have changed it; if something did, that was not sent.
        if self.draft(&host).is_some_and(|draft| draft.edit.text == text && draft.attachments == sent) {
            let draft = self.draft_mut(&host);
            draft.edit.clear();
            draft.attachments.clear();
            self.composer_changed(&host);
        }
        // Without a tab to move, nothing else has handed the files over.
        self.move_session_temps(session, to);
        // A chat that closed or was deleted before the host confirmed the message has had its
        // clean-up, and its agent reads nothing more.
        let (acp, chats) = (&self.session.chat.acp, &self.session.chats);
        let over = acp.sessions.get(to).map_or(chats.get(to).is_none(), |s| s.status == model::acp::types::SessionStatus::Closed);
        if over {
            log::info!("[composer] the new chat is closed already; its message's files go");
            // Its queue outlives a close, with the files that link it.
            let queued = self.session.chat.acp.queued_file_uris(to);
            self.delete_session_temps(to, false, &queued);
        }
        if !self.session.composer.saved.mounted.contains(&host) {
            self.composer_unmount_seeded(&host);
        }
    }

    /// The prompt command an `Effect::DispatchPrompt` asked for.
    pub(crate) fn dispatch_prompt(
        &mut self,
        agent_id: String,
        session_id: String,
        turn_id: String,
        blocks: Vec<Value>,
        display: Option<Vec<Value>>,
    ) {
        let mut payload = serde_json::json!({
            "agentId": agent_id, "sessionId": session_id, "content": blocks, "turnId": turn_id,
        });
        if let Some(display) = display {
            payload["displayContent"] = Value::Array(display);
        }
        // Ledgered under its turn id, so a dropped socket resends it and the host answers with
        // a receipt instead of running the turn twice.
        self.command(
            WsRequestType::SendPrompt,
            payload,
            Pending::Prompt {
                session_id,
                turn_id,
            },
        );
    }

    /// The hooks a composer's agent and model selector runs (the desktop panel and the
    /// phone sheet).
    pub(crate) fn selector_hooks(host: &Host) -> ui::composer::selector::SelectorHooks<State> {
        let (act_host, search_host) = (host.clone(), host.clone());
        let field = |f: fn(&mut crate::composer::Draft) -> &mut TextEdit, host: Host| {
            Rc::new(edit_access(move |s: &mut State| f(s.draft_mut(&host))))
                as Rc<dyn for<'a> Fn(&'a mut State) -> &'a mut TextEdit>
        };
        ui::composer::selector::SelectorHooks {
            act: Rc::new(move |s: &mut State, act, tx: &mut Tx| s.selector_act(&act_host, act, tx)),
            search_edit: field(|d| &mut d.selector_search, search_host),
            api_key_edit: field(|d| &mut d.selector_api_key, host.clone()),
            gateway_url_edit: field(|d| &mut d.selector_gateway_url, host.clone()),
            gateway_key_edit: field(|d| &mut d.selector_gateway_key, host.clone()),
            factory_key_edit: field(|d| &mut d.factory_key, host.clone()),
        }
    }

    /// The hooks one composer's view runs.
    pub fn composer_hooks(host: &Host) -> Hooks<State> {
        let h = |f: fn(&mut State, &Host, &mut Tx)| {
            let host = host.clone();
            Rc::new(move |s: &mut State, tx: &mut Tx| f(s, &host, tx))
                as Rc<dyn Fn(&mut State, &mut Tx)>
        };
        let (agent_host, pick_agent_host, sheet_host, queue_host) =
            (host.clone(), host.clone(), host.clone(), host.clone());
        let (control_host, switch_host) = (host.clone(), host.clone());
        let selector = Self::selector_hooks(host);
        let (edit_host, key_host, paste_host, pick_host, hover_host, menu_host, add_host, rm_host) = (
            host.clone(),
            host.clone(),
            host.clone(),
            host.clone(),
            host.clone(),
            host.clone(),
            host.clone(),
            host.clone(),
        );
        Hooks {
            edit: Rc::new(move |s: &mut State| &mut s.draft_mut(&edit_host).edit),
            send: h(|s, host, _| s.composer_send(host)),
            cancel: h(|s, host, _| {
                if let Host::Chat(id) = host {
                    s.acp_step(Event::CancelPrompt(id.clone()));
                }
            }),
            // A user edit (never a seeded draft) may start a stopped chat's resume.
            changed: h(|s, host, _| {
                s.draft_started(host, false);
                s.composer_changed(host);
            }),
            key: Rc::new(move |s: &mut State, k: &KeyEvent, tx: &mut Tx| {
                s.composer_key(&key_host, k, tx)
            }),
            history: {
                let host = host.clone();
                Rc::new(move |s: &mut State, k: &KeyEvent, tx: &mut Tx| {
                    s.composer_history_key(&host, k, tx)
                })
            },
            measured: {
                let host = host.clone();
                Rc::new(move |s: &mut State, w: f32, tx: &mut Tx| {
                    // Only crossing React's narrow breakpoint changes the layout; a resize
                    // within one side is live-only, as the field's own width is.
                    if !s.composer_measured(&host, w) {
                        tx.live_only();
                    }
                })
            },
            paste: Rc::new(move |s: &mut State, c: &ClipboardContent, _: &mut Tx| {
                s.draft_started(&paste_host, true);
                s.composer_paste(&paste_host, c)
            }),
            pick: Rc::new(move |s: &mut State, item: &Item, tx: &mut Tx| {
                s.composer_pick(&pick_host, item, tx)
            }),
            hover: Rc::new(move |s: &mut State, n: usize| s.draft_mut(&hover_host).highlight = n),
            back: h(|s, host, tx| {
                s.panel_back(host);
                tx.focus(format!("{}-field", host.key()), false);
            }),
            add_menu: Rc::new(move |s: &mut State, open: bool| {
                let open = open && !s.composer_locked(&menu_host);
                let draft = s.draft_mut(&menu_host);
                draft.add_open = open;
                draft.tools_open &= open;
            }),
            add: Rc::new(move |s: &mut State, what: &str, tx: &mut Tx| {
                s.composer_add(&add_host, what, tx)
            }),
            add_sheet: Rc::new(move |s: &mut State, _: &mut Tx| s.open_add_sheet(&sheet_host)),
            agent: Rc::new(move |s: &mut State, open: bool| {
                s.composer_agent_menu(&agent_host, open)
            }),
            control: Rc::new(move |s: &mut State, act| s.composer_control(&control_host, act)),
            workspace: {
                let host = host.clone();
                Rc::new(move |s: &mut State, act| s.launch_workspace_act(&host, act))
            },
            connectors: {
                let host = host.clone();
                Rc::new(move |s: &mut State, act| s.composer_connectors_act(&host, act))
            },
            queue: Rc::new(move |s: &mut State, act: QueueAct, tx: &mut Tx| {
                s.composer_queue(&queue_host, act, tx)
            }),
            pick_agent: Rc::new(move |s: &mut State, id: &str, tx: &mut Tx| {
                s.composer_pick_agent(&pick_agent_host, id, tx)
            }),
            switch: Rc::new(move |s: &mut State, act, tx: &mut Tx| {
                s.composer_switch(&switch_host, act, tx)
            }),
            selector,
            attachment: Rc::new(move |s: &mut State, act| s.composer_attachment(&rm_host, act)),
        }
    }

    /// The chat's queued prompts as the panel's rows (`previewQueuedPrompt`, `editableText`).
    pub fn queue_rows(&self, host: &Host) -> Vec<QueueRow> {
        let Host::Chat(id) = host else {
            return Vec::new();
        };
        let Some(queue) = self.session.chat.acp.prompt_queues.get(id) else {
            return Vec::new();
        };
        queue
            .iter()
            .filter_map(|item| {
                let id = item.get("id")?.as_str()?.to_owned();
                let (text, editable) = queued_text(item);
                let summary = Some(ui::composer::wire::queue_preview(&text))
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "(queued message)".to_owned());
                Some(QueueRow {
                    id,
                    summary,
                    editable,
                })
            })
            .collect()
    }

    /// A press in the queue panel: Steer, Remove and Clear go to the model; Edit takes a
    /// text-only prompt back under the draft (`editQueued`).
    pub(crate) fn composer_queue(&mut self, host: &Host, act: QueueAct, tx: &mut Tx) {
        let Host::Chat(session) = host else { return };
        let session = session.clone();
        match act {
            QueueAct::Toggle => {
                let draft = self.draft_mut(host);
                draft.queue_toggled = !draft.queue_toggled;
            }
            QueueAct::Clear => self.acp_step(Event::ClearQueuedPrompts(session)),
            QueueAct::Steer(id) => {
                // As a send does: a stopped or crashed chat gets a new agent first, and the
                // item waits at the head of the queue for the open to dispatch it.
                self.start_auto_resume(&session);
                self.acp_step(Event::SendQueuedPromptNow(session, Value::String(id)))
            }
            QueueAct::Remove(id) => {
                self.acp_step(Event::RemoveQueuedPrompt(session, Value::String(id)))
            }
            QueueAct::Move(id, to) => self.move_queued(&session, id, to),
            QueueAct::Edit(_) if self.composer_locked(host) => {
                log::info!("[composer] a queued prompt stays: the composer holds one that is on its way");
            }
            QueueAct::Edit(id) => {
                let Some((text, true)) = self
                    .session.chat
                    .acp
                    .prompt_queues
                    .get(&session)
                    .and_then(|q| {
                        q.iter()
                            .find(|item| item.get("id").and_then(Value::as_str) == Some(&id))
                    })
                    .map(queued_text)
                else {
                    return;
                };
                let draft = self.draft_mut(host);
                let current = field::doc_of(&draft.edit).display_text();
                let next = if ui::composer::js_trim(&current).is_empty() {
                    text
                } else {
                    format!(
                        "{}\n{text}",
                        current.trim_end_matches(ui::composer::is_js_space)
                    )
                };
                draft.edit = field::edit_of(&ui::composer::parse_display(&next));
                draft.history = Default::default();
                let end = draft.edit.text.len();
                draft.edit.set_caret(end);
                self.acp_step(Event::RemoveQueuedPrompt(session, Value::String(id)));
                tx.focus(format!("{}-field", host.key()), true);
            }
        }
    }
}

/// A queued prompt's typed text (its display blocks, else its blocks), and whether it is
/// text only, so Edit can take it back.
fn queued_text(item: &Value) -> (String, bool) {
    let blocks = item
        .get("displayBlocks")
        .and_then(Value::as_array)
        .or_else(|| item.get("blocks").and_then(Value::as_array));
    let blocks = blocks.map(Vec::as_slice).unwrap_or_default();
    let text = blocks
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|b| b.get("text").and_then(Value::as_str))
        .collect();
    let editable = !blocks.is_empty()
        && blocks
            .iter()
            .all(|b| b.get("type").and_then(Value::as_str) == Some("text"));
    (text, editable)
}

fn pill_kind(pill: &Pill) -> &'static str {
    match pill {
        Pill::Skill { .. } => "skill",
        Pill::Command { .. } => "command",
        Pill::File { .. } => "file",
        Pill::Context { .. } => "context",
        Pill::Conversation { .. } => "conversation",
        Pill::Tool { .. } => "tool",
        Pill::Note { .. } => "note",
        Pill::Canvas { .. } => "canvas",
    }
}

fn send_kind(send: &Send) -> String {
    match send {
        Send::Text { text } => format!("text, {} bytes", text.len()),
        Send::Blocks { wire, display } => {
            format!(
                "{} blocks, display {}",
                wire.len(),
                display.as_ref().map_or(0, Vec::len)
            )
        }
    }
}

#[cfg(test)]
#[path = "composer_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "composer_review_tests.rs"]
mod review_tests;

/// Pins a closure to the higher-ranked signature a text field's edit access needs.
pub(crate) fn edit_access<F: for<'a> Fn(&'a mut State) -> &'a mut TextEdit>(f: F) -> F {
    f
}
