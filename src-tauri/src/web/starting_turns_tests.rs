use super::*;

fn turns() -> Arc<StartingTurns> {
    Arc::default()
}

fn agent() -> AgentId {
    AgentId("agent".to_string())
}

#[test]
fn a_turn_counts_for_the_agent_it_is_made_ready_for() {
    let turns = turns();
    let another = AgentId("another".to_string());
    let turn = turns.begin(&agent(), "chat", None);
    assert!(turns.any_on(&agent(), "chat"));
    assert!(!turns.any_on(&agent(), "other") && !turns.any_on(&another, "chat"));
    turn.hand_over();
    assert!(turns.any_on(&agent(), "chat"), "the driver may not have it");
    drop(turn);
    assert!(!turns.any_on(&agent(), "chat"));
}

#[test]
fn a_stop_ends_the_named_turn_or_all_of_its_chat_and_nothing_else() {
    let turns = turns();
    let first = turns.begin(&agent(), "chat", Some("one"));
    let second = turns.begin(&agent(), "chat", None);
    let other = turns.begin(&agent(), "other", Some("one"));
    assert!(!turns.stop("chat", Some("two")));
    assert!(turns.stop("chat", Some("one")));
    assert!(first.is_stopped() && !second.is_stopped() && !other.is_stopped());
    assert!(turns.stop("chat", None));
    assert!(second.is_stopped() && !other.is_stopped());

    drop((first, second));
    // What the agent has is the driver's to stop, and a later turn starts
    // clean.
    assert!(!turns.stop("chat", None));
    assert!(!turns.begin(&agent(), "chat", Some("one")).is_stopped());
}

#[test]
fn a_stopped_turn_is_remembered_for_a_while() {
    let turns = turns();
    let stop = |chat: &str, turn: Option<&str>| {
        let error = turns.begin(&agent(), chat, turn).end_stopped();
        assert!(matches!(error, PromptTurnError::Stopped));
    };
    stop("chat", Some("one"));
    stop("chat", None);
    assert!(turns.was_stopped("chat", "one"));
    assert!(!turns.was_stopped("chat", "two") && !turns.was_stopped("other", "one"));
    for later in 0..STOPPED_LIMIT {
        stop("other", Some(&later.to_string()));
    }
    assert!(!turns.was_stopped("chat", "one"));
}

#[tokio::test]
async fn a_second_request_hears_how_the_first_try_ended() {
    let turns = turns();
    let first = turns.begin(&agent(), "chat", Some("one"));
    assert!(turns.find("chat", "two").is_none());
    let resend = turns.find("chat", "one").expect("it is under way");
    assert!(first.refuse(&PromptTurnError::Stopped));
    assert!(matches!(
        resend.refusal().await,
        Some(PromptTurnError::Stopped)
    ));

    let sent = turns.begin(&agent(), "chat", Some("one"));
    let resend = turns.find("chat", "one").expect("it is under way");
    sent.hand_over();
    assert!(resend.refusal().await.is_none());
    assert!(turns.stop("chat", None) && sent.is_stopped());
    drop(sent);
    assert!(turns.find("chat", "one").is_none());

    let alone = turns.begin(&agent(), "chat", Some("one"));
    assert!(!alone.refuse(&PromptTurnError::Stopped));
}
