//! Work a member begins by itself: it asks first wherever it goes on, and the
//! host can tell whether a person stopped it.

use super::*;
use crate::acp::orchestrator::SubagentApprovals;

/// The turn of an idea Ana started by herself.
const ALONE: &str = "idea-1-self";

#[tokio::test]
async fn only_a_start_by_the_member_itself_counts_as_begun_alone() {
    let host = host(&["ana"], Some("ana"));
    let _installed = test_install::install(Arc::clone(&host.engine));
    assert!(asks_first(ALONE) && began_alone(ALONE));
    assert!(!is_for_a_group(ALONE));
    let why = |turn: &str| turn_asks_for(&chat_of("ana"), Some(turn), TurnOrigin::Host);
    assert_eq!(why(ALONE), Some(AsksFor::Alone));
    // A person started these.
    for asked_for in ["idea-1", "idea-1-2", "own-1"] {
        assert!(
            !asks_first(asked_for) && !began_alone(asked_for),
            "{asked_for}"
        );
        assert_eq!(why(asked_for), None, "{asked_for}");
    }
    // Nobody can tell who began it, so it could be the member.
    assert!(began_alone("subagent-wake-lost"));

    // A group that asks has asked for the work.
    host.set_group_approvals(SubagentApprovals::Ask);
    host.agent("ana", vec![]);
    let in_group = chat_turn_id(&host.send("Go", &[]).remove(0).id);
    assert!(asks_first(&in_group) && !began_alone(&in_group));

    let entry = json!({
        "requestId": "perm-alone", "agentId": "ana-agent", "sessionId": chat_of("ana"),
        "turnId": ALONE, "memberId": "ana", "createdAt": 1, "toolCallId": "call",
        "title": "Send", "options": [], "preview": "", "state": "pending"
    });
    let entry = serde_json::from_value(entry).unwrap();
    host.crew.requests.insert(entry).unwrap();
    assert!(began_alone("crew-edit-perm-alone"));
}

#[tokio::test]
async fn what_was_handed_off_from_such_work_asks_first_too() {
    // Ana asks first herself, so what she hands over does too.
    for (began, ana, asks, alone) in [
        ("own-1", SubagentApprovals::AllowAll, false, false),
        ("own-1", SubagentApprovals::Ask, true, false),
        (ALONE, SubagentApprovals::AllowAll, true, true),
    ] {
        let (host, _ends) = ana_asks_ben();
        host.set_approvals("ana", ana);
        let _installed = test_install::install(Arc::clone(&host.engine));
        host.ana_runs(began).await;
        let handed = host.may_ana_ask_ben().unwrap();
        assert_eq!((handed.group_id.as_ref(), handed.hop), (None, 1));
        let of_ben = chat_turn_id(&handed.id);
        assert_eq!(asks_first(&of_ben), asks, "{began}");
        assert_eq!(began_alone(&of_ben), alone, "{began}");

        // Without its first turn nobody can tell.
        let db = rusqlite::Connection::open(host.dir.path().join(DB_FILE_NAME)).unwrap();
        db.execute("DELETE FROM entry WHERE id = ?1", [&handed.request_id])
            .unwrap();
        assert!(began_alone(&of_ben), "{began}");
    }
}

#[tokio::test]
async fn a_wake_for_such_work_after_other_work_hands_nothing_off() {
    let (host, mut ends) = ana_asks_ben();
    let _installed = test_install::install(Arc::clone(&host.engine));
    host.ana_runs(ALONE).await;
    release(&mut ends);
    host.ana_runs("own-1").await;
    release(&mut ends);
    host.ana_is_free().await;
    // The turn it would be stored below is a person's.
    wakes_for(&chat_of("ana"), "subagent-wake-1", ALONE.to_string());
    host.ana_runs("subagent-wake-1").await;
    assert_eq!(host.may_ana_ask_ben().unwrap_err(), "no_turn");
    release(&mut ends);
    assert!(host.hand_offs().is_empty());

    // One that comes right after it is that work, and stays it.
    host.ana_runs("idea-2-self").await;
    release(&mut ends);
    host.ana_runs("subagent-wake-2").await;
    let handed = host.may_ana_ask_ben().unwrap();
    assert!(began_alone(&chat_turn_id(&handed.id)));
    release(&mut ends);
}

async fn ended(over: impl std::future::Future<Output = Option<bool>>) -> Option<bool> {
    tokio::time::timeout(ROUND, over).await.expect("it ends")
}

#[tokio::test]
async fn an_account_move_is_no_stop() {
    let host = host(&["ana"], Some("ana"));
    let _installed = test_install::install(Arc::clone(&host.engine));
    let (turns, mut ends) = holds(3);
    host.agent("ana", turns);
    let chat = chat_of("ana");

    host.goes_on("ana", ALONE).await;
    let over = own_work_in(&chat, ALONE);
    let moving = host.begin_move("ana").await;
    host.goes_on("ana", "claude-limit-1").await;
    drop(moving);
    // The first turn was cut off, not released.
    ends.pop_front();
    release(&mut ends);
    assert_eq!(ended(over).await, Some(false));

    host.goes_on("ana", "idea-2-self").await;
    let over = own_work_in(&chat, "idea-2-self");
    // The chat is on other work.
    assert_eq!(own_work_in(&chat, ALONE).await, None);
    host.acp
        .cancel_prompt(&agent_of("ana"), SessionId(chat.clone()))
        .await
        .unwrap();
    assert_eq!(ended(over).await, Some(true));
}
