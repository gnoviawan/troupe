//! `CrewSkill` frames: a crew member opens one of its skills, saves what it
//! learned, or changes one of its notes. The rules are [`crate::crew::skills`]'
//! and [`crate::crew::remembered`]'s. Logs hold ids and codes, never a word of a
//! skill, a note or the user.

use serde_json::Value;

use super::crew::refusal;
use super::HostPlanServer;
use crate::acp::host_mcp::skill_tools::{SkillCall, SkillSaveInput};
use crate::acp::host_mcp::FrameReply;
use crate::crew::remembered::NoteDone;
use crate::crew::skills::{Learned, NotDone, Wish};
use troupe_protocol::ws::CrewSkillFields;

const SAVED: &str = "saved";
const WAITS: &str = "waits for the user's yes at a screen of Troupe; go on without it";

impl HostPlanServer {
    /// `crew_skill_read`, `crew_skill_save` or `crew_note_change` from the chat
    /// `session_id`.
    pub(super) async fn crew_skill(
        &self,
        agent_id: &str,
        session_id: &str,
        call: Option<SkillCall>,
    ) -> FrameReply {
        let Some(call) = call else {
            return FrameReply::err("a crew_skill frame needs the call it carries");
        };
        // As in `look_back`: with more than one chat of the agent at work
        // nobody can say which of them asks, and whose words count.
        let at_work = self.active_turns.routable(agent_id);
        let is_only_one = at_work.len() == 1 && at_work.contains(session_id);
        let session = crate::logging::redact_session_id(session_id);
        let chat = session_id.to_string();
        // It reads and writes files, and this thread serves every chat.
        let answered = tokio::task::spawn_blocking(move || answer(&chat, is_only_one, call)).await;
        match answered {
            Ok(Ok(text)) => FrameReply::ok_with(Value::String(text)),
            Ok(Err(refused)) => {
                let code = refused.code;
                log::info!(
                    "[host-mcp] a crew skill call was refused for session {session}: {code}"
                );
                refusal(code, &refused.message)
            }
            Err(_) => {
                // Not the error: a panic's message can hold what was being saved.
                log::error!("[host-mcp] a crew skill call stopped for session {session}");
                refusal("internal", "the call stopped")
            }
        }
    }
}

fn answer(chat: &str, is_only_one: bool, call: SkillCall) -> Result<String, NotDone> {
    let crew = crate::crew::installed().filter(|crew| crew.member_working_in(chat).is_some());
    let Some(crew) = crew else {
        return Err(NotDone {
            code: "not_a_member_chat",
            message: "Only a teammate has skills and notes, in its own chats.".to_string(),
        });
    };
    if !is_only_one {
        return Err(NotDone {
            code: "no_turn",
            message: "You answer in another chat too, so nobody can say which one asks. Go on \
                      without it."
                .to_string(),
        });
    }
    match call {
        SkillCall::Read(input) => crew.open_own_skill(chat, input.skill.as_deref()),
        SkillCall::Save(input) => {
            let learned = crew.learn_own_skill(chat, &wish(input))?;
            let told = match learned {
                Learned::Saved => SAVED,
                Learned::Waits => WAITS,
            };
            Ok(told.to_string())
        }
        SkillCall::Note(input) => {
            let done = crew.change_own_note(chat, &input.note, input.text.as_deref())?;
            let told = match done {
                NoteDone::Changed => "changed",
                NoteDone::Dropped => "dropped",
            };
            Ok(told.to_string())
        }
    }
}

fn wish(input: SkillSaveInput) -> Wish {
    Wish {
        skill: input.skill,
        base: input.base,
        fields: CrewSkillFields {
            name: input.name,
            when: input.when,
            steps: input.steps,
            look_out: input.look_out,
        },
        because: input.because,
        other_work: input.other_work,
    }
}
