//! Host-backed member lifecycle; all record mutations wait for the host reply/watch.
use crate::{
    State,
    sync::{CLOSED, Pending},
};
use model::crew::{CrewPage, MemberChat};
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

pub use super::hire_form::Editor;
use super::hire_form::{MAX_NAME, NO_NAME, namesake};
use super::refusals::lasting;

pub(super) const UNFINISHED: &str = "The change may not have finished";
pub(super) const UNFINISHED_DETAIL: &str = "It will show when the crew reloads.";
pub(crate) const PAUSE_REFUSED: &str = "Could not pause the crew";
pub(crate) const RESUME_REFUSED: &str = "Could not resume the crew";

#[derive(Default)]
pub(crate) struct Feeds {
    /// Schedule lists every routine instead of the week.
    pub all_routines: bool,
    pub filter: model::crew_activity::Filter,
    /// Activity keeps one member's rows.
    pub member: Option<String>,
    pub activity: super::activity_state::Ui,
}

#[derive(Default)]
pub struct Ui {
    pub editor: Option<Editor>,
    pub about: bool,
    pub about_tab: super::about_state::AboutTab,
    /// The member and the tab the strip last scrolled to.
    pub(crate) tab_seen: Option<(String, super::about_state::AboutTab)>,
    pub role: super::about_state::RoleEdit,
    pub memory: super::about_state::MemoryUi,
    /// The notes that were removed a moment ago.
    pub(crate) memory_undo: super::memory_undo::MemoryUndo,
    /// What the members wrote into their notes.
    pub(crate) remembered: super::remembered::RememberedUi,
    /// What the members know how to do.
    pub(crate) skills: super::skills::SkillsUi,
    /// What a person changes about it.
    pub(crate) skill_work: super::skill_calls::SkillWork,
    /// The member change the host took a moment ago, while About says so.
    pub(crate) saved: Option<super::about_saved::Saved>,
    /// What is in the folder of the member whose About page is open.
    pub(crate) folder: super::about_folder::Folder,
    /// Whether Abilities has asked for the MCP registry on this link.
    pub abilities_requested: bool,
    pub pause_all: bool,
    /// Until when the pause dialog would pause the crew.
    pub(crate) pause_for: super::pause::PauseFor,
    /// Settings → Approvals.
    pub approval_settings: super::approval_settings::Ui,
    pub place_loaded: bool,
    pub pause_banner_shown: bool,
    pub let_go: Option<String>,
    /// The filled form that asks whether to throw it away.
    pub(crate) throw_away: Option<&'static super::keep_draft::Form>,
    pub(crate) routines: super::routines::RoutinesUi,
    /// Takes a key press that lands after an app source picker closed.
    pub(crate) source_scratch: rune::TextEdit,
    /// The crew's ideas and how it looks around for them.
    pub(crate) initiative: super::initiative::InitiativeUi,
    /// The rules Today offers, and what was done under the ones there are.
    pub(crate) offers: super::offers::OffersUi,
    pub(crate) done: super::done_alone::DoneUi,
    pub(crate) groups: super::groups::GroupsUi,
    /// The groups' conversations.
    pub(crate) rooms: super::rooms::RoomsUi,
    /// Whether the talks of teammates on screen have the row for their other work.
    pub(crate) apart_rows: std::collections::BTreeMap<String, bool>,
    /// How far the talks on screen were read.
    pub(crate) talk: super::talk_seen::TalkUi,
    /// What the members handed to each other.
    pub(crate) hand_offs: super::handoffs::HandOffsUi,
    /// What Schedule and Activity show of the week.
    pub(crate) feeds: Feeds,
    /// The first message a member's chat gets, and Today's field.
    pub(crate) intro: super::intro::IntroUi,
    pub mutation_pending: bool,
    /// How wide the desktop main pane is this frame, for a page that splits only with room.
    pub(crate) pane_width: std::cell::Cell<f32>,
    /// What the window's own buttons leave of that width for the pane's top bar.
    pub(crate) bar_width: std::cell::Cell<f32>,
    /// The Code rail request that may open a tab after its matched reply.
    pub code_open: Option<(String, u64)>,
    pub collapse_pending: bool,
    /// The Crew page that was opened from Code, while it is on screen.
    pub(crate) from_code: Option<super::code_rail::FromCode>,
    /// What Code remembers of the Crew tabs opened in it.
    pub(crate) code_tabs: super::code_tabs::CodeTabs,
    /// The chat the page on screen waits for.
    pub(crate) wait: super::chat_wait::Wait,
    /// The page of a phone that is the rail on a computer.
    pub(crate) phone_list: Option<super::address::PhoneList>,
    /// The sub-agent profiles a hire can copy.
    pub(crate) profiles: super::code_hire::Profiles,
    /// Taps on the hire preview; each new one plays the loved reaction.
    pub face_taps: u32,
    /// The approval request ledger and what this host supports (B9).
    pub approvals: model::crew_requests::Approvals,
    pub approval: super::approvals::CardUi,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Call {
    Open(String, u64),
    Collapse(bool),
    Settings(super::approval_settings::SettingsCall),
    Save {
        id: String,
        editor: bool,
    },
    /// A first-run hire, by member id. It opens nobody (`first_run`).
    Hire(String),
    /// Pause (true) or resume (false) the whole crew.
    Pause(bool),
    LetGo(String),
    /// A Job-tab ROLE.md save, with the text accepted once the host answers.
    Role { id: String, role: String },
    MemoryRead(String, u64),
    MemoryAdd(String, u64),
    MemoryRemove(String, u64),
    /// A change of the notes that is taken back or put in place again, by its id.
    Remembered(String),
    /// A teammate's skills.
    Skill(super::skill_calls::SkillCall),
    /// The sub-agent profiles, for a hire that copies one.
    Profiles,
    /// A routine request, with a read's call id or a command's fingerprint.
    Routine(super::routines::Act, u64),
    /// The crew's ideas.
    Initiative(super::initiative::IdeaCall),
    /// An answer to a rule offer, by its id.
    Offer(String),
    /// A read of what was done without asking.
    Done(super::done_alone::DoneCall),
    /// How a member looks around.
    Member(super::initiative_settings::MemberCall),
    Approval(super::approvals::ApprovalCall),
    Group(super::groups::GroupCall),
    /// A request about a group's conversation, with a command's fingerprint.
    Room(super::rooms::RoomCall, u64),
    /// A read of hand-offs, with the host's number of changes when it was sent.
    HandOffs(super::handoffs::Of, i64),
    /// A read for picking something to check in an app, with its call id.
    Source(super::app_source::Read, u64),
}

impl State {
    pub(crate) fn crew_pause_tick(&mut self, now: f64, tx: &mut rune::Tx) -> bool {
        let wall = crate::ids::now_ms() as u64;
        let paused = self.crew.paused_at(wall);
        if let Some(until) = self.crew.paused_until.filter(|_| paused) {
            tx.wake_at(now + (until - wall).min(60_000) as f64 / 1000.0);
        }
        let changed = self.crew_ui.pause_banner_shown != paused;
        self.crew_ui.pause_banner_shown = paused;
        changed
    }

    pub(crate) fn crew_watched(&mut self, value: Value) {
        let before = self.crew.members.clone();
        self.crew_rules_learned(&value);
        // B10: a device that may view but not approve.
        if let Some(can) = value.get("canApprove").and_then(Value::as_bool) {
            self.crew_ui.approvals.view_only = !can;
        }
        if let Err(e) = self.crew.apply_watch(value) {
            log::warn!("[crew] invalid host view: {e}");
            self.crew
                .watch_failed(model::crew::UNAVAILABLE);
            self.toast_error("Could not read the crew", "Reconnect to try again.");
            return;
        }
        self.drop_gone_routines(&before);
        self.crew_groups_watched();
        // The link closed on a hire and the crew has them now: it landed.
        let landed = self.crew_ui.editor.as_ref().filter(|e| e.id.is_none() && !e.saving).and_then(|e| e.sent.clone());
        if let Some(id) = landed.filter(|id| self.crew.members.iter().any(|m| m.id == *id)) {
            self.hire_landed(&id);
        }
        self.drop_landed_hire();
        self.drop_gone_roles();
        self.note_landed_roles();
        if let Some(id) = self.about_member_id() {
            self.ensure_about_role(&id);
        }

        // A reconnect requeues an unanswered role save here, not before the watch: sending it
        // needs the fresh member row, and its conflict check needs the fresh host role.
        if self.crew_ui.role.flush_queued_after_watch {
            if self.crew_ui.role.queued.is_empty() {
                self.crew_ui.role.flush_queued_after_watch = false;
            } else if !self.crew_ui.mutation_pending {
                self.crew_ui.role.flush_queued_after_watch = false;
                self.flush_queued_about_role();
            }
        }
        if self.crew.mode != model::crew::WorkspaceMode::Crew {
            return;
        }
        if let CrewPage::Member { id } = &self.crew.crew_page {
            let id = id.clone();
            // A watch is not the user navigating: an open hire page and About stay.
            if self.crew.loaded && !self.crew.members.iter().any(|m| m.id == id) {
                self.crew.member_chat = MemberChat::Idle;
                self.show_crew_page(CrewPage::Today);
            } else if matches!(self.crew.member_chat, MemberChat::Idle) {
                self.request_crew_member_chat(&id);
            }
        }
    }

    pub(crate) fn crew_watch_failed(&mut self, error: &WsError) {
        log::warn!("[crew] crew watch refused: {}", error.code);
        // A Troupe from before Crew does not know this watch.
        let outdated = error.code == "unsupported";
        self.crew.watch_failed(if outdated { model::crew::OUTDATED } else { model::crew::UNAVAILABLE });
    }

    pub fn open_crew_member(&mut self, id: &str) {
        self.member_chat_asked(id);
        self.show_crew_member(id);
    }

    /// [`State::open_crew_member`] for a member whose page comes on screen without a press on
    /// them: the page that was last open, a hire that just landed.
    pub(crate) fn show_crew_member(&mut self, id: &str) {
        if self.crew.loaded && !self.crew.members.iter().any(|m| m.id == id) {
            self.crew.member_chat = MemberChat::Idle;
            self.open_crew_page(CrewPage::Today);
            return;
        }
        self.crew_ui.about = false;
        self.crew_ui.code_open = None;
        self.crew.last_member = Some(id.to_owned());
        self.open_crew_page(CrewPage::Member { id: id.into() });
        self.request_crew_member_chat(id);
    }

    pub(crate) fn request_crew_member_chat(&mut self, id: &str) {
        if matches!(&self.crew.member_chat, MemberChat::Opening { member_id, .. } if member_id == id)
        {
            return;
        }
        let attempt = self.crew.begin_member_chat(id);
        log::info!("[crew] opening member home chat");
        self.call(
            WsRequestType::CrewMemberOpenChat,
            json!({"memberId": id}),
            Pending::Crew(Call::Open(id.into(), attempt)),
        );
    }

    /// The faces on the crew.
    pub(super) fn member_faces(&self) -> Vec<model::crew_face::Face> {
        let avatar = |m: &model::crew::CrewMemberView| {
            model::crew_face::Face::of_member(&m.id, m.rest.get("avatar").and_then(Value::as_str))
        };
        self.crew.members.iter().map(avatar).collect()
    }

    /// The faces of the crew and of the people first run is hiring, for one that is not among them.
    pub(crate) fn faces_in_use(&self) -> Vec<model::crew_face::Face> {
        let mut faces = self.member_faces();
        faces.extend(self.first_run.crew.faces_on_the_way());
        faces
    }

    /// Hire someone, or change the name and face of a teammate. A hire that was filled in goes on.
    pub fn edit_crew_member(&mut self, id: Option<&str>) {
        if id.is_none() && self.go_on_with_hire() {
            return;
        }
        self.open_editor(id, false);
    }

    /// Change what a teammate thinks with.
    pub fn edit_crew_brain(&mut self, id: &str) {
        self.open_editor(Some(id), true);
    }

    fn open_editor(&mut self, id: Option<&str>, brain: bool) {
        if self.crew.read_only || !self.crew.loaded || self.crew_ui.mutation_pending {
            return;
        }
        self.read_agents();
        if id.is_some() {
            self.put_hire_aside();
            self.keep_crew_hire();
        }
        super::editor::close_editor(self);
        if id.is_some() {
            // Closing brings a hire back, and the edit would take its place.
            self.put_hire_aside();
            self.keep_crew_hire();
        }
        let member = id.and_then(|id| self.crew.members.iter().find(|m| m.id == id));
        let agent = member
            .and_then(|m| m.rest.get("brain"))
            .and_then(|b| b["agentId"].as_str())
            .unwrap_or_default()
            .to_owned();
        let agent = if agent.is_empty() {
            self.new_hire_agent_id()
        } else {
            agent
        };
        let model = member
            .and_then(|m| m.rest.get("brain"))
            .and_then(|b| b["model"].as_str())
            .unwrap_or_default();
        // A new hire starts as a random face; an edit starts from the teammate's own.
        let face = match member {
            Some(m) => model::crew_face::Face::of_member(
                &m.id,
                m.rest.get("avatar").and_then(Value::as_str),
            ),
            None => model::crew_face::Face::from_seed(crate::ids::random_u64()).free(&self.faces_in_use()),
        };
        self.crew_ui.face_taps = 0;
        self.crew_ui.editor = Some(Editor {
            id: id.map(str::to_owned),
            name: TextEdit::new(member.map_or("", |m| m.name.as_str())),
            title: TextEdit::new(member.map_or("", |m| m.job.as_str())),
            title_opened: String::new(),
            model: model.to_owned(),
            brain,
            role: TextEdit::new(""),
            role_opened: String::new(),
            agent,
            agent_picked: false,
            face,
            face_picked: false,
            face_opened: face,
            job: None,
            instead: None,
            on_form: false,
            start: super::code_hire::Start::Job,
            profile: None,
            preview: false,
            in_code: false,
            apps: Vec::new(),
            allow: false,
            thinking: None,
            can_ask: Vec::new(),
            sent: None,
            error: None,
            suggestion: None,
            saving: false,
        });
        if id.is_none() {
            self.retry_about_abilities();
        }
        log::info!("[crew] opened member editor");
    }

    pub fn save_crew_member(&mut self, retry: bool) {
        if self.crew.read_only || !self.crew.loaded || self.crew_ui.mutation_pending {
            return;
        }
        let taken = self.faces_in_use();
        let Some(e) = &mut self.crew_ui.editor else {
            return;
        };
        if e.saving {
            return;
        }
        e.clip_role();
        if !retry {
            e.suggestion = None;
        }
        if e.id
            .as_ref()
            .is_some_and(|id| !self.crew.members.iter().any(|m| &m.id == id))
        {
            e.error = Some("This teammate is no longer on the crew.".into());
            return;
        }
        let name = e.name.text.trim().to_owned();
        let taken_name = (!e.brain).then(|| namesake(&self.crew.members, e.id.as_deref(), &name)).flatten();
        let wrong = if name.is_empty() {
            Some(format!("{NO_NAME}."))
        } else if let Some(words) = taken_name {
            Some(words)
        } else if name.chars().count().max(e.title.text.trim().chars().count()) > MAX_NAME {
            Some(format!("A name and a job can have at most {MAX_NAME} letters."))
        } else if e.agent.is_empty() && (e.brain || e.id.is_none()) {
            Some(format!("Pick an AI for {name} first."))
        } else if e.id.is_none() && e.start == super::code_hire::Start::Profile && e.profile.is_none() {
            Some("Pick one to copy, or pick a job.".to_owned())
        } else {
            None
        };
        if wrong.is_some() {
            e.error = wrong;
            return;
        }
        // Never let a new hire silently overwrite an existing member.
        let on_crew = |id: &str| self.crew.members.iter().any(|m| m.id == id);
        let id = e
            .id
            .clone()
            .or_else(|| e.suggestion.clone().filter(|id| !on_crew(id)))
            .unwrap_or_else(|| model::crew_first_run::free_id(&name, on_crew));
        let mut member =
            e.id.as_ref()
                .and_then(|id| self.crew.members.iter().find(|m| &m.id == id))
                .and_then(|m| serde_json::to_value(m).ok())
                .unwrap_or_else(|| json!({"id": id, "brain": {"agentId": e.agent}}));
        // Somebody may have joined with this face since the form chose it.
        if e.id.is_none() && !e.face_picked {
            e.face = e.face.free(&taken);
        }
        if e.id.is_none() || e.face != e.face_opened {
            member["avatar"] = json!(e.face.encode());
        }
        if e.id.is_none() {
            member["mcpServers"] = json!(e.apps);
        }
        // An edit writes only what it shows, over the member as the host has them now.
        if !e.brain {
            member["name"] = json!(name);
            member["title"] = json!(e.title.text.trim());
        }
        if e.brain || e.id.is_none() {
            if member["brain"]["agentId"].as_str() != Some(e.agent.as_str()) {
                member["brain"]["mode"] = Value::Null;
                member["brain"]["configOptions"] = json!({});
            }
            member["brain"]["agentId"] = json!(e.agent);
            member["brain"]["model"] = if e.model.is_empty() { Value::Null } else { json!(e.model) };
        }
        if e.id.is_none() {
            if let Some(profile) = &e.profile {
                profile.fill(&mut member);
            }
            if let Some((option, value)) = &e.thinking {
                member["brain"]["configOptions"][option.as_str()] = json!(value);
            }
            if e.allow {
                member["approvals"] = json!("allowAll");
            }
            // The host refuses a name that has left the crew since.
            e.can_ask.retain(|id| self.crew.members.iter().any(|m| m.id == *id));
            if !e.can_ask.is_empty() {
                member["canAsk"] = json!(e.can_ask);
            }
            e.sent = Some(id.clone());
            if let Some(instead) = &mut e.instead {
                instead.name = e.name.text.trim().to_owned();
            }
        }
        let mut payload = json!({ "member": member });
        if e.id.is_none() {
            // With no word on the work, their job is all there is to go on.
            let role = e.role.text.trim();
            payload["role"] = if role.is_empty() {
                json!(model::crew_first_run::custom_role(&e.title.text))
            } else {
                json!(e.role.text)
            };
        }
        e.saving = true;
        e.error = None;
        self.crew_ui.mutation_pending = true;
        log::info!(
            "[crew] saving member{}",
            if payload.get("role").is_some() { " and role" } else { "" }
        );
        self.call(
            WsRequestType::CrewMemberUpsert,
            payload,
            Pending::Crew(Call::Save { id, editor: true }),
        );
    }

    pub fn set_crew_paused(&mut self, paused: bool) {
        if self.crew.read_only || self.crew_ui.mutation_pending {
            return;
        }
        self.crew_ui.mutation_pending = true;
        self.crew_ui.pause_all = false;
        log::info!("[crew] changing whole crew pause");
        let until = paused.then(|| self.crew_ui.pause_for.until(crate::ids::now_ms() as i64));
        self.call(
            WsRequestType::CrewSetPaused,
            json!({ "pausedUntil": until }),
            Pending::Crew(Call::Pause(paused)),
        );
    }

    pub fn pause_crew_member(&mut self, id: &str) {
        if self.crew.read_only || self.crew_ui.mutation_pending {
            return;
        }
        let Some(m) = self.crew.members.iter().find(|m| m.id == id) else {
            return;
        };
        let mut value = serde_json::to_value(m).unwrap_or(Value::Null);
        value["paused"] = json!(!m.paused);
        self.crew_ui.mutation_pending = true;
        log::info!("[crew] changing member pause");
        self.call(
            WsRequestType::CrewMemberUpsert,
            json!({"member": value}),
            Pending::Crew(Call::Save {
                id: id.into(),
                editor: false,
            }),
        );
    }

    pub fn let_go_crew_member(&mut self) {
        if self.crew.read_only || self.crew_ui.mutation_pending {
            return;
        }
        let Some(id) = self.crew_ui.let_go.take() else {
            return;
        };
        self.crew_ui.mutation_pending = true;
        log::info!("[crew] confirmed let go");
        self.command(
            WsRequestType::CrewMemberLetGo,
            json!({"memberId": id}),
            Pending::Crew(Call::LetGo(id)),
        );
    }

    pub(crate) fn crew_reply(&mut self, call: Call, result: Result<Option<Value>, WsError>) {
        if result.is_ok() {
            self.note_about_saved(&call);
        }
        match &call {
            Call::Routine(act, tag) => {
                self.crew_routine_reply(act.clone(), *tag, result);
                return;
            }
            Call::Initiative(call) => {
                self.crew_initiative_reply(call.clone(), result);
                return;
            }
            Call::Offer(id) => {
                self.crew_offer_reply(id, result);
                return;
            }
            Call::Done(call) => {
                self.crew_done_reply(*call, result);
                return;
            }
            Call::Member(call) => {
                self.crew_member_initiative_reply(call.clone(), result);
                return;
            }
            Call::Settings(settings) => {
                self.crew_settings_reply(settings.clone(), result);
                return;
            }
            Call::Hire(id) => {
                self.crew_hire_reply(id, result);
                return;
            }
            Call::MemoryRead(id, call) => {
                self.settle_lost_notes(id, &result);
                self.crew_memory_reply(id.clone(), super::about_state::MemoryPending::Read, *call, result);
                return;
            }
            Call::MemoryAdd(id, call) => {
                if self.memory_note_returned(*call, &result) {
                    return;
                }
                self.crew_memory_reply(id.clone(), super::about_state::MemoryPending::Add, *call, result);
                return;
            }
            Call::MemoryRemove(id, call) => {
                self.memory_note_left(*call, &result);
                self.crew_memory_reply(id.clone(), super::about_state::MemoryPending::Remove, *call, result);
                return;
            }
            Call::Remembered(id) => {
                self.crew_remembered_reply(id, result);
                return;
            }
            Call::Skill(call) => {
                self.crew_skill_reply(call.clone(), result);
                return;
            }
            Call::Approval(approval) => {
                self.crew_approval_reply(approval.clone(), result);
                return;
            }
            Call::Group(group) => {
                self.crew_group_reply(group.clone(), result);
                return;
            }
            Call::Room(room, print) => {
                self.crew_room_reply(room.clone(), *print, result);
                return;
            }
            Call::HandOffs(of, rev) => {
                self.hand_offs_read(of.clone(), *rev, result);
                return;
            }
            Call::Profiles => {
                self.hire_profiles_reply(result);
                return;
            }
            Call::Source(read, call) => {
                self.crew_source_reply(*read, *call, result);
                return;
            }
            _ => {}
        }
        if let Call::Role { id, role } = call {
            self.crew_ui.mutation_pending = false;
            if self.crew_ui.role.sending.as_ref().is_some_and(|(member, _)| member == &id) {
                self.crew_ui.role.sending = None;
            }
            match result {
                Ok(value) => {
                    self.about_role_saved(&id, &role);
                    if let Some(value) = value {
                        self.crew_watched(value);
                    }
                    log::info!("[crew.about] ROLE.md saved");
                }
                Err(e) if e.code == CLOSED => {
                    log::warn!("[crew.about] ROLE.md save unanswered: the link closed");
                    self.toasts.push(
                        self.now,
                        ui::overlay::ToastKind::Warning,
                        UNFINISHED,
                        Some(UNFINISHED_DETAIL),
                    );
                }
                Err(e) => {
                    log::warn!("[crew.about] ROLE.md save refused: {}", e.code);
                    self.about_role_refused(&id, &role);
                    let title = format!("{} was not saved", self.job_of(&id));
                    self.toast_error(&title, &e.message);
                }
            }
            self.flush_queued_about_role();
            return;
        }
        if let Call::Collapse(previous) = call {
            self.crew_ui.collapse_pending = false;
            if let Err(e) = result {
                self.crew.code_rail_collapsed = previous;
                log::warn!("[crew] Code section preference save refused: {}", e.code);
                self.toast_error(
                    "Could not save Crew section",
                    "Try collapsing or expanding it again.",
                );
            } else {
                log::info!("[crew] Code section preference saved");
            }
            return;
        }
        if let Call::Open(id, attempt) = call {
            let result = result
                .map_err(|e| format!("{}: {}", e.code, e.message))
                .and_then(|v| {
                    v.and_then(|v| {
                        (v["memberId"].as_str() == Some(&id))
                            .then(|| v["chatId"].as_str().map(str::to_owned))
                            .flatten()
                    })
                    .ok_or_else(|| "The host did not return this member's chat.".into())
                });
            if result.is_err() {
                log::warn!("[crew] home chat failed to open");
                // In Code nothing but the rail says so, and a phone's rail is closed after a hire.
                let greeting = self.crew_ui.intro.pending.as_ref().is_some_and(|p| p.member == id);
                if greeting && self.crew.mode == model::crew::WorkspaceMode::Code {
                    self.toast_error("Could not open their first chat", "Open them from the Crew section to try again.");
                }
            }
            self.crew.settle_member_chat(&id, attempt, result);
            if self.crew_ui.code_open.as_ref() == Some(&(id.clone(), attempt)) {
                self.crew_ui.code_open = None;
                if self.crew.mode == model::crew::WorkspaceMode::Code
                    && self.crew.members.iter().any(|m| m.id == id)
                    && let MemberChat::Open { member_id, chat_id } = &self.crew.member_chat
                    && member_id == &id
                {
                    let chat_id = chat_id.clone();
                    self.show_home_chat_in_code(&chat_id);
                }
            }
            // A chat the host stopped while its page was off screen has lost its messages here.
            if let Some(chat) = self.crew_chat_session().filter(|chat| !self.session.chat.acp.messages.contains_key(chat)) {
                self.open_stopped_chat(&chat);
            }
            return;
        }
        self.crew_ui.mutation_pending = false;
        // Only a form save reports into the form; everything else is a toast. A hire whose page
        // was closed while it saved has no form to report into, and one behind another tab says it
        // in both places.
        let mut form = matches!(call, Call::Save { editor: true, .. });
        if form && result.as_ref().is_err_and(|e| self.hire_under_offered_id(e)) {
            return;
        }
        let mut hired = None;
        let behind = form && result.is_err() && self.left_code_hire();
        if behind && !self.hire_tab_open() {
            hired = self.crew_ui.editor.as_ref().map(|e| e.name.text.trim().to_owned());
            super::editor::close_editor(self);
            form = false;
        }
        match result {
            Ok(value) => {
                if let Some(value) = value {
                    self.crew_watched(value);
                }
                match call {
                    Call::Save { id, editor: true } => {
                        if self.crew_ui.editor.as_ref().is_some_and(|e| e.id.is_none()) {
                            self.hire_landed(&id);
                            self.flush_queued_about_role();
                            return;
                        }
                        // Brain's Change opens this editor over About. A save returns to the
                        // member, but not out of the tab the user was editing from.
                        let was_about = self.crew_ui.about
                            && matches!(
                                &self.crew.crew_page,
                                CrewPage::Member { id: open } if open == &id
                            );
                        super::editor::close_editor(self);
                        // Code's About is a tab, and it is still there.
                        if self.in_crew() {
                            self.show_crew_member(&id);
                        }
                        if was_about
                            && matches!(&self.crew.crew_page, CrewPage::Member { id: open } if open == &id)
                        {
                            self.crew_ui.about = true;
                        }
                    }
                    Call::LetGo(_) => {
                        self.crew.member_chat = MemberChat::Idle;
                        // In Code their tabs close, and the user stays where they are.
                        if self.crew.mode == model::crew::WorkspaceMode::Crew {
                            self.open_crew_page(CrewPage::Today);
                        }
                    }
                    _ => {}
                }
                log::info!("[crew] member change saved");
            }
            // The link closed before the host answered: the change may have landed.
            Err(e) if e.code == CLOSED => {
                log::warn!("[crew] member change unanswered: the link closed");
                if let Some(editor) = self.crew_ui.editor.as_mut().filter(|_| form) {
                    editor.link_lost();
                } else {
                    self.toasts.push(
                        self.now,
                        ui::overlay::ToastKind::Warning,
                        UNFINISHED,
                        Some(UNFINISHED_DETAIL),
                    );
                }
            }
            Err(e) => {
                log::warn!("[crew] member change refused: {}: {}", e.code, e.message);
                let Some(editor) = self.crew_ui.editor.as_mut().filter(|_| form) else {
                    self.crew_change_refused(&call, hired, &e);
                    self.flush_queued_about_role();
                    return;
                };
                editor.saving = false;
                editor.sent = None;
                let name = editor.name.text.trim().to_owned();
                editor.error = Some(editor.refusal(&e));
                if behind {
                    let next = lasting(&e, "hire", &name).unwrap_or_else(|| "Open Hire someone to try again.".to_owned());
                    self.toast_error(&format!("{name} couldn't be hired"), &next);
                }
            }
        }
        self.flush_queued_about_role();
    }

    /// A change that no form is open for was refused: a toast names who it was about. `hired` is
    /// the name on a hire whose page was left.
    fn crew_change_refused(&mut self, call: &Call, hired: Option<String>, refused: &WsError) {
        let name = |id: &str| {
            let member = self.crew.members.iter().find(|m| m.id == id);
            member.map_or_else(|| "Your teammate".to_owned(), |m| m.name.clone())
        };
        let next = match (call, &hired) {
            (Call::Save { .. }, Some(name)) => lasting(refused, "hire", name),
            (Call::Save { id, .. }, None) => lasting(refused, "change", &name(id)),
            _ => None,
        };
        let title = match call {
            Call::Pause(true) => PAUSE_REFUSED.to_owned(),
            Call::Pause(false) => RESUME_REFUSED.to_owned(),
            Call::Save { id, .. } => match hired {
                Some(name) => format!("{name} couldn't be hired"),
                None => format!("{} wasn't changed", name(id)),
            },
            Call::LetGo(id) => format!("{} wasn't let go", name(id)),
            _ => "That didn't work".to_owned(),
        };
        self.toast_error(&title, next.as_deref().unwrap_or("Try again."));
    }
}
