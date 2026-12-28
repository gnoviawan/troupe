//! The very first thing a member does in the chat it has for its teammates and
//! in the one for its own ideas. The member itself is allowed everything, so
//! only what the host knows of the chat and of the turn makes it ask.

use super::*;
use crate::crew::place::Place;
use crate::crew::rooms::store::Ask;

/// Hands the member work.
const ASKER: &str = "loop-rooms-asker";

impl Room {
    /// What the asker, set to `approvals`, hands the member outside a group:
    /// the name of the new turn in its chat.
    fn handed_over(&self, approvals: SubagentApprovals) -> String {
        let crew = crate::crew::installed_for_test();
        let mut asker = crate::crew::test_member(ASKER);
        asker.approvals = approvals;
        crew.upsert_member(asker, None).expect("the asker");
        let state = crew.state();
        let target = |id: &str| {
            let member = state.member(id).expect("member");
            Target {
                member_id: id.to_string(),
                name: member.name.clone(),
                hire: i64::try_from(member.created_at).expect("hire"),
            }
        };
        let store = self.engine.store();
        let asking = uuid::Uuid::new_v4().to_string();
        let own = store.open_own_turn(target(ASKER), "asker-chat", &asking, 3, 1);
        let ask = Ask {
            target: target(MEMBER),
            title: "Check",
            message: "Please",
            chat_turn: &asking,
            barred: None,
        };
        let handed = store.hand_off(&own.expect("its own turn"), ask, 3, 1);
        chat_turn_id(&handed.expect("stored").turn.expect("a turn").id)
    }

    /// Has the member work in a new chat for `place`. Answers the one before.
    async fn moves_to(&mut self, place: &Place, name: &str) -> SessionId {
        let home = self.member.dir.path().join(name);
        std::fs::create_dir(&home).expect("folder");
        let created = self.member.acp.new_session_with_context(
            &self.member.agent,
            home.to_string_lossy().into_owned(),
            vec![],
            SessionCreationContext::default(),
        );
        let chat = created.await.expect("a chat").session_id;
        let crew = crate::crew::installed_for_test();
        crew.chat_in_place(MEMBER, place, &chat.0);
        crew.chat_offers(&chat.0, "claude-acp", "default");
        std::mem::replace(&mut self.member.chat, chat)
    }
}

pub(super) async fn first_tool_calls_outside_a_group(room: &mut Room) {
    let host = TurnOrigin::Host;
    let own = room.moves_to(&Place::Teammates, "loop-for-teammates").await;
    let strict = room.handed_over(SubagentApprovals::Ask);
    assert_eq!(room.acts(&strict, host).await, asks(&strict));
    let wake = room.acts("subagent-wake-outside", host).await;
    assert_eq!(wake, asks(&strict));
    let open = room.handed_over(SubagentApprovals::AllowAll);
    assert_eq!(room.acts(&open, host).await, acts_alone(&open));

    room.moves_to(&Place::Initiative, "loop-for-ideas").await;
    let idea = "idea-loop-4-self";
    assert_eq!(room.acts(idea, host).await, asks(idea));
    // The place says it, whatever the turn does.
    let idea = "idea-loop-5";
    assert_eq!(room.acts(idea, host).await, asks(idea));
    room.member.chat = own;
}
