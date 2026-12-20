//! Host-backed member lifecycle; all record mutations wait for the host reply/watch.
use crate::{State, sync::Pending};
use model::crew::{CrewPage, MemberChat, member_slug, suggested_id};
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

#[derive(Default)]
pub struct Ui {
    pub editor: Option<Editor>,
    pub place_loaded: bool,
    pub pause_banner_shown: bool,
    pub let_go: Option<String>,
    pub mutation_pending: bool,
}

pub struct Editor {
    pub id: Option<String>,
    pub name: TextEdit,
    pub title: TextEdit,
    pub model: TextEdit,
    pub role: TextEdit,
    pub agent: String,
    pub error: Option<String>,
    pub suggestion: Option<String>,
    pub saving: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Call {
    Open(String, u64),
    Save { id: String, editor: bool },
    LetGo(String),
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
        if let Err(e) = self.crew.apply_watch(value) {
            log::warn!("[crew] invalid host view: {e}");
            self.toast_error("Could not read the crew", "Reconnect to try again.");
            return;
        }
        if self.crew.mode != model::crew::WorkspaceMode::Crew {
            return;
        }
        if let CrewPage::Member { id } = &self.crew.crew_page {
            let id = id.clone();
            if self.crew.loaded && !self.crew.members.iter().any(|m| m.id == id) {
                self.crew.member_chat = MemberChat::Idle;
                self.open_crew_page(CrewPage::Today);
            } else if matches!(self.crew.member_chat, MemberChat::Idle) {
                self.open_crew_member(&id);
            }
        }
    }

    pub fn open_crew_member(&mut self, id: &str) {
        if self.crew.loaded && !self.crew.members.iter().any(|m| m.id == id) {
            self.crew.member_chat = MemberChat::Idle;
            self.open_crew_page(CrewPage::Today);
            return;
        }
        self.open_crew_page(CrewPage::Member { id: id.into() });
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

    pub fn edit_crew_member(&mut self, id: Option<&str>) {
        if self.crew.read_only || !self.crew.loaded || self.crew_ui.mutation_pending {
            return;
        }
        self.read_agents();
        let member = id.and_then(|id| self.crew.members.iter().find(|m| m.id == id));
        if id.is_some_and(|id| self.crew.truncated_roles.iter().any(|x| x == id)) {
            self.toast_error(
                "Role is too long to edit here",
                "The host only sent the start of ROLE.md.",
            );
            return;
        }
        let agent = member
            .and_then(|m| m.rest.get("brain"))
            .and_then(|b| b["agentId"].as_str())
            .unwrap_or_default()
            .to_owned();
        let agent = if agent.is_empty() {
            self.session
                .composer
                .agents
                .first()
                .map(|a| a.id.clone())
                .unwrap_or_default()
        } else {
            agent
        };
        self.crew_ui.editor = Some(Editor {
            id: id.map(str::to_owned),
            name: TextEdit::new(member.map_or("", |m| m.name.as_str())),
            title: TextEdit::new(member.map_or("", |m| m.job.as_str())),
            model: TextEdit::new(member.and_then(|m| m.rest.get("brain")).and_then(|b| b["model"].as_str()).unwrap_or_default()),
            role: TextEdit::new(id.and_then(|id| self.crew.roles.get(id)).map(String::as_str).unwrap_or("You are a helpful teammate.\n\nResponsibilities:\n- Help with the work described in your title.\n- Ask before saving learned memory or taking external actions.")),
            agent, error: None, suggestion: None, saving: false,
        });
        log::info!("[crew] opened member editor");
    }

    pub fn save_crew_member(&mut self, retry: bool) {
        if self.crew.read_only || !self.crew.loaded || self.crew_ui.mutation_pending {
            return;
        }
        let Some(e) = &mut self.crew_ui.editor else {
            return;
        };
        if e.saving {
            return;
        }
        if e.id
            .as_ref()
            .is_some_and(|id| self.crew.truncated_roles.contains(id))
        {
            e.error = Some(
                "Role is too long to edit here. The host only sent the start of ROLE.md.".into(),
            );
            return;
        }
        if e.id
            .as_ref()
            .is_some_and(|id| !self.crew.members.iter().any(|m| &m.id == id))
        {
            e.error = Some("This teammate is no longer on the crew.".into());
            return;
        }
        if e.name.text.trim().is_empty()
            || e.name.text.trim().chars().count() > 80
            || e.title.text.chars().count() > 80
            || e.agent.is_empty()
        {
            e.error = Some(
                "Enter a name and choose an agent. Names and titles can be at most 80 characters."
                    .into(),
            );
            return;
        }
        let id =
            e.id.clone()
                .or_else(|| if retry { e.suggestion.clone() } else { None })
                .unwrap_or_else(|| member_slug(&e.name.text));
        // Never let a new hire silently overwrite an existing member.
        if e.id.is_none() && self.crew.members.iter().any(|m| m.id == id) {
            e.error = Some("That member id already exists. Choose a different name.".into());
            return;
        }
        let mut member =
            e.id.as_ref()
                .and_then(|id| self.crew.members.iter().find(|m| &m.id == id))
                .and_then(|m| serde_json::to_value(m).ok())
                .unwrap_or_else(|| json!({"id": id, "brain": {"agentId": e.agent}}));
        member["name"] = json!(e.name.text.trim());
        member["title"] = json!(e.title.text.trim());
        if member["brain"]["agentId"].as_str() != Some(e.agent.as_str()) {
            member["brain"]["mode"] = Value::Null;
            member["brain"]["configOptions"] = json!({});
        }
        member["brain"]["agentId"] = json!(e.agent);
        member["brain"]["model"] = if e.model.text.trim().is_empty() {
            Value::Null
        } else {
            json!(e.model.text.trim())
        };
        let role = e.role.text.clone();
        e.saving = true;
        e.error = None;
        self.crew_ui.mutation_pending = true;
        log::info!("[crew] saving member and role");
        self.call(
            WsRequestType::CrewMemberUpsert,
            json!({"member": member, "role": role}),
            Pending::Crew(Call::Save { id, editor: true }),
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
            }
            self.crew.settle_member_chat(&id, attempt, result);
            return;
        }
        self.crew_ui.mutation_pending = false;
        match result {
            Ok(value) => {
                if let Some(value) = value {
                    self.crew_watched(value);
                }
                match call {
                    Call::Save { id, editor: true } => {
                        self.crew_ui.editor = None;
                        self.open_crew_member(&id);
                    }
                    Call::LetGo(_) => {
                        self.crew.member_chat = MemberChat::Idle;
                        self.open_crew_page(CrewPage::Today);
                    }
                    _ => {}
                }
                log::info!("[crew] member change saved");
            }
            Err(e) => {
                log::warn!("[crew] member change refused: {}", e.code);
                if let Some(editor) = &mut self.crew_ui.editor {
                    editor.saving = false;
                    editor.suggestion = (e.code == "VALIDATION_ERROR")
                        .then(|| suggested_id(&e.message))
                        .flatten();
                    editor.error = Some(format!("{}: {}", e.code, e.message));
                } else {
                    self.toast_error("Could not update the member", &e.message);
                }
            }
        }
    }
}
