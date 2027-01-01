//! The turns of a group and the work members hand on run in a mode that asks.
//! The host looks members up in the installed crew, so these share it, with
//! members of their own.

use agent_client_protocol::schema::v1::{SessionMode, SessionModeId};

use super::*;

const ASKER: &str = "room-asks-ana";
const ASKED: &str = "room-asks-ben";

impl Host {
    /// The agent of `member` says it is in `mode` and offers `modes`, in each
    /// of the member's chats.
    pub(super) fn starts_in(&self, member: &str, mode: &str, modes: &[&str]) {
        for chat in chats_of(member) {
            let offered = modes.iter();
            let event = events::ModeUpdateEvent {
                agent_id: agent_of(member),
                session_id: SessionId(chat.clone()),
                current_mode_id: SessionModeId::new(mode),
                available_modes: offered
                    .map(|id| SessionMode::new(id.to_string(), *id))
                    .collect(),
            };
            let sinks = self.acp.sinks();
            events::fan_out(sinks, Some(&chat), events::EVENT_MODE_UPDATE, &event);
        }
    }

    async fn mode(&self, member: &str) -> Option<String> {
        self.mode_in(&self.works_in(member)).await
    }

    pub(super) async fn mode_in(&self, chat: &str) -> Option<String> {
        let history = self.acp.persistence().unwrap();
        history.flush_session(chat).await.unwrap();
        history.current_mode_id(chat).await
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn group_turns_and_hand_offs_run_in_an_asking_mode_or_not_at_all() {
    let dir = tempfile::tempdir().unwrap();
    let members = [ASKER, ASKED];
    let history = history(dir.path(), &members).await;
    let crew = crate::crew::installed_for_test();
    hire(&crew, &members, Some(ASKER));
    let host = start(dir, crew, Some(history));
    host.let_ask(ASKER, &[ASKED]);
    let (turns, mut asker_ends) = holds(1);
    host.agent(ASKER, turns);
    let (turns, mut asked_ends) = holds(1);
    let asked_prompts = host.agent(ASKED, turns);
    let modes = ["default", "acceptEdits", "bypassPermissions"];
    host.starts_in(ASKER, "bypassPermissions", &modes);
    host.starts_in(ASKED, "bypassPermissions", &modes);

    let turn = host.send("Go", &[]).remove(0);
    host.runs(&turn).await;
    assert_eq!(host.mode(ASKER).await.as_deref(), Some("default"));
    let handed = host.asked(ASKER, ASKED);
    host.runs(&handed).await;
    assert_eq!(host.mode(ASKED).await.as_deref(), Some("default"));
    release(&mut asked_ends);
    host.ended(&handed.id).await;
    release(&mut asker_ends);
    host.quiet().await;

    let before = asked_prompts.lock().len();
    host.starts_in(ASKED, "bypassPermissions", &["bypassPermissions"]);
    let turn = host.send("And now?", &[ASKED]).remove(0);
    let turn = host.ended(&turn.id).await;
    assert_eq!(turn.state, TurnState::Failed);
    assert_eq!(turn.reason.as_deref(), Some("cannot_ask_first"));
    assert_eq!(asked_prompts.lock().len(), before);
}
