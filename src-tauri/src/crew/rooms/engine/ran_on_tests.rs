//! A turn says which AI gives its answer.

use super::*;

#[tokio::test]
async fn an_answer_keeps_the_ai_that_gave_it() {
    let host = host(&["ana", "ben"], Some("ana"));
    let (work, release, runs) = hold();
    host.agent("ana", vec![work]);
    host.agent("ben", vec![FakeTurn::Stop(StopReason::EndTurn)]);
    host.acp
        .set_test_agent_kind(&agent_of("ana"), "acp-registry:one");

    let turn = host.send("Go", &["ana"]).remove(0);
    assert_eq!(turn.ran_on, None, "nobody knows it before the chat has it");
    runs.await.unwrap();
    let taken = |turn: &Turn| turn.chat_turn_id.is_some();
    let on = host.until(&turn.id, taken).await.ran_on.unwrap();
    assert_eq!(
        (on.agent_id.as_str(), on.model),
        ("acp-registry:one", None),
        "from its start"
    );

    // Another one for the answers after this.
    host.acp
        .set_test_agent_kind(&agent_of("ana"), "acp-registry:two");
    release.send(()).unwrap();
    let ended = host.ended(&turn.id).await;
    assert_eq!(ended.ran_on.unwrap().agent_id, "acp-registry:one");

    let unknown = host.send("Go", &["ben"]).remove(0);
    assert_eq!(host.ended(&unknown.id).await.ran_on, None);
}
