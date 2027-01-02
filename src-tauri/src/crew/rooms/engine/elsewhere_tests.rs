//! What a member hears in its own chat of its work in others: once, with a
//! turn that works out, and in the record of that turn.

use super::*;
use crate::crew::rooms::store::Works;
use crate::crew::rooms::test_install;
use crate::crew::rooms::works::tests::{by_words, new_work, told};

const BLOCK: &str = "<troupe-elsewhere>";

/// Ana with a chat for the group next to her own one. The queue stands still,
/// so the tests say what runs there.
fn quiet_host(dir: tempfile::TempDir, history: Option<Arc<SessionPersistence>>) -> Host {
    let crew = crew(dir.path(), &["ana"], Some("ana"));
    with_closed_queue(dir, crew, history, Box::new(|_| None))
}

fn quiet() -> Host {
    quiet_host(tempfile::tempdir().unwrap(), None)
}

impl Host {
    /// Ana begins to work on `text` in her chat for the group.
    fn begins_elsewhere(&self, text: &str) -> String {
        self.begins_in(&group_chat_of("ana"), text)
    }

    /// The same in `chat`.
    fn begins_in(&self, chat: &str, text: &str) -> String {
        let store = &self.engine.store;
        let ana = target(&self.crew.state(), "ana").unwrap();
        let entries = store.post(GROUP, text, &[], vec![ana], None, now());
        let id = entries.unwrap()[1].id().to_string();
        store.claim(&id, now()).unwrap().unwrap();
        store.accepted(&id, chat).unwrap().unwrap();
        id
    }

    fn ends_elsewhere(&self, id: &str, end: End) {
        let ended = self
            .engine
            .store
            .finish(id, TurnState::Running, end, now())
            .unwrap();
        assert!(ended.is_some());
    }

    fn did_elsewhere(&self, text: &str) {
        let id = self.begins_elsewhere(text);
        self.ends_elsewhere(&id, End::Done(Some("Yes.".to_string())));
    }

    /// Whether the agent took a turn the user starts in ana's own chat.
    async fn asks_ana(&self) -> bool {
        self.own_turn("ana").await.unwrap()
    }

    fn keeps_to_itself(&self, keeps: bool) {
        let mut group = group(&["ana"], Some("ana"));
        group.keeps_to_itself = keeps;
        self.crew.upsert_group(group).unwrap();
    }
}

#[tokio::test]
async fn a_member_hears_once_what_it_did_in_another_chat_and_the_record_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let history = SessionPersistence::open(dir.path().join("sessions"))
        .await
        .unwrap();
    let registration = SessionRegistration {
        session_id: chat_of("ana"),
        cwd: dir.path().to_path_buf(),
        ..Default::default()
    };
    history.register_session(registration).await.unwrap();
    let host = quiet_host(dir, Some(Arc::clone(&history)));
    let _installed = test_install::install(Arc::clone(&host.engine));
    let ana = host.agent("ana", vec![]);

    assert!(host.asks_ana().await);
    assert_eq!(times(&ana, BLOCK), 0, "nothing happened yet");
    host.did_elsewhere("Is it paid?");
    assert!(host.asks_ana().await);
    let line = "the user asked: \"Is it paid?\" You said: \"Yes.\"";
    assert_eq!(times(&ana, line), 1);
    assert!(host.asks_ana().await);
    assert_eq!(times(&ana, BLOCK), 1);

    history.flush_session(&chat_of("ana")).await.unwrap();
    let records = history.replay_after_async(chat_of("ana"), 0).await;
    let prompts: Vec<Value> = records
        .unwrap()
        .into_iter()
        .filter(|record| record.type_ == "user_prompt")
        .map(|record| record.payload)
        .collect();
    let told: Vec<bool> = prompts
        .iter()
        .map(|prompt| prompt.get("knows").is_some())
        .collect();
    assert_eq!(told, [false, true, false]);
    let knows = &prompts[1]["knows"];
    assert_eq!(knows["places"][0]["groupId"], GROUP);
    assert_eq!(knows["places"][0]["name"], "Launch");
    assert_eq!(knows["places"][0]["count"], 1);
    let text = knows["text"].as_str().unwrap();
    assert_eq!(times(&ana, text), 1, "the text is what the agent read");
    // What the person wrote is shown as written.
    assert!(!prompts[1]["content"].to_string().contains("elsewhere"));
}

/// The agent may run a command without the blocks beside it, so the message after
/// it says what job goes on.
#[tokio::test]
async fn a_command_goes_without_the_job_and_the_next_message_tells_it() {
    const JOB: &str = "You are in the middle of a job";
    let host = quiet();
    let _installed = test_install::install(Arc::clone(&host.engine));
    let ana = host.agent("ana", vec![]);
    let chat = chat_of("ana");
    let job = new_work(told(&chat, "answer", by_words()));
    let added = host
        .engine
        .store
        .change_works(Works::Chat(&chat), 1, |works| {
            works.push(job);
            Ok::<_, rusqlite::Error>(Some(0))
        });
    added.unwrap();

    assert!(host.own_turn_of("ana", "/plugin list").await.unwrap());
    assert_eq!(times(&ana, "/plugin list"), 1);
    assert_eq!(times(&ana, JOB), 0);
    assert!(host.own_turn_of("ana", "How far are you?").await.unwrap());
    assert_eq!(times(&ana, JOB), 1);
}

/// Before the update a group's turns ran in the member's own chat, which holds
/// them already.
#[tokio::test]
async fn work_from_before_the_update_is_not_told_where_it_was_done() {
    let host = quiet();
    let _installed = test_install::install(Arc::clone(&host.engine));
    let ana = host.agent("ana", vec![]);
    let own = chat_of("ana");
    let done = host.begins_in(&own, "Is it paid?");
    host.ends_elsewhere(&done, End::Done(Some("Yes.".to_string())));
    let failed = host.begins_in(&own, "And shipped?");
    host.ends_elsewhere(&failed, End::Failed("turn_failed"));
    assert!(host.asks_ana().await);
    assert_eq!(times(&ana, "Something else"), 1);
    assert_eq!(times(&ana, BLOCK), 0);
}

/// What the group saw, the member has to be able to answer for in its own chat,
/// also when it never got as far as a chat.
#[tokio::test]
async fn a_member_hears_in_its_own_chat_of_every_turn_in_a_group() {
    let host = host(&["ana"], Some("ana"));
    let _installed = test_install::install(Arc::clone(&host.engine));
    let fails = FakeTurn::Fail("no".to_string());
    let ana = host.agent("ana", vec![FakeTurn::Stop(StopReason::EndTurn), fails]);
    let done = host.send("Is it paid?", &[]).remove(0);
    assert_eq!(host.ended(&done.id).await.state, TurnState::Done);
    let failed = host.send("And shipped?", &[]).remove(0);
    assert_eq!(host.ended(&failed.id).await.state, TurnState::Failed);
    let store = &host.engine.store;
    let target = target(&host.crew.state(), "ana").unwrap();
    let entries = store.post(GROUP, "And packed?", &[], vec![target], None, now());
    let id = entries.unwrap()[1].id().to_string();
    store.claim(&id, now()).unwrap().unwrap();
    host.ends_elsewhere(&id, End::Failed("agent_did_not_start"));
    assert_eq!(host.turn(&id).chat_id, None);

    assert_eq!(times(&ana, BLOCK), 0, "a group's chat is not told");
    assert!(host.asks_ana().await);
    assert_eq!(times(&ana, BLOCK), 1);
    assert_eq!(times(&ana, "the user asked: \"Is it paid?\""), 1);
    for lost in ["And shipped?", "And packed?"] {
        let told = format!("your work on \"{lost}\" did not finish");
        assert_eq!(times(&ana, &told), 1, "{lost}");
    }
}

#[tokio::test]
async fn work_that_goes_on_is_named_each_time_and_its_end_once() {
    let host = quiet();
    let _installed = test_install::install(Arc::clone(&host.engine));
    let ana = host.agent("ana", vec![]);
    let id = host.begins_elsewhere("Is it paid?");
    let runs = "- Launch, now: you are working on \"Is it paid?\".";
    assert!(host.asks_ana().await);
    assert!(host.asks_ana().await);
    assert_eq!(times(&ana, runs), 2);

    host.ends_elsewhere(&id, End::Done(Some("Yes.".to_string())));
    assert!(host.asks_ana().await);
    assert!(host.asks_ana().await);
    assert_eq!(times(&ana, runs), 2);
    assert_eq!(times(&ana, "You said: \"Yes.\""), 1);
    assert_eq!(times(&ana, BLOCK), 3);

    let id = host.begins_elsewhere("Call them");
    host.ends_elsewhere(&id, End::Failed("turn_failed"));
    assert!(host.asks_ana().await);
    assert!(host.asks_ana().await);
    assert_eq!(times(&ana, "your work on \"Call them\" did not finish"), 2);
}

/// A person stops the turn, perhaps before the agent kept the prompt.
#[tokio::test]
async fn a_stopped_turn_leaves_the_news_for_the_next() {
    let host = quiet();
    let _installed = test_install::install(Arc::clone(&host.engine));
    let ana = host.agent("ana", vec![FakeTurn::Stop(StopReason::Cancelled)]);
    host.did_elsewhere("Is it paid?");
    for times_told in [1, 2, 2] {
        assert!(host.asks_ana().await);
        assert_eq!(times(&ana, BLOCK), times_told);
    }
}

/// The host cuts the turn off and goes on with it on another account.
#[tokio::test]
async fn an_answer_that_goes_on_after_a_limit_is_not_told_the_news_twice() {
    let host = quiet();
    let _installed = test_install::install(Arc::clone(&host.engine));
    let ana = host.agent("ana", vec![FakeTurn::Stop(StopReason::Cancelled)]);
    host.did_elsewhere("Is it paid?");
    assert!(host.asks_ana().await);
    let blocks = vec![ContentBlock::Text(TextContent::new("Go on"))];
    let request = PromptTurnRequest {
        agent_id: agent_of("ana"),
        session_id: SessionId(chat_of("ana")),
        content: blocks.clone(),
        record_content: blocks,
        turn_id: Some("claude-limit-1".to_string()),
        origin: TurnOrigin::Host,
    };
    let went_on = run_prompt_turn(&host.acp, &host.relay, request).await;
    assert!(went_on.is_ok());
    assert_eq!(times(&ana, "Go on"), 1);
    assert_eq!(times(&ana, BLOCK), 1);
    // The answer is whole now, and with it what it was told.
    assert!(host.asks_ana().await);
    assert_eq!(times(&ana, BLOCK), 1);
}

/// The agent may not have what it was told: it did not take the turn, or the
/// turn failed.
#[tokio::test]
async fn a_turn_that_did_not_work_out_leaves_the_news_for_the_next() {
    for lost in [
        FakeTurn::Refuse,
        FakeTurn::SpawnFail,
        FakeTurn::Fail("no".to_string()),
    ] {
        let host = quiet();
        let _installed = test_install::install(Arc::clone(&host.engine));
        let ana = host.agent("ana", vec![lost]);
        host.did_elsewhere("Is it paid?");
        assert!(!host.asks_ana().await);
        let lost = times(&ana, BLOCK);
        assert!(host.asks_ana().await);
        assert_eq!(times(&ana, BLOCK), lost + 1);
        assert!(host.asks_ana().await);
        assert_eq!(times(&ana, BLOCK), lost + 1);
    }
}

/// An agent may take a command alone, without what the host adds to it.
#[tokio::test]
async fn a_command_leaves_the_news_for_the_next() {
    let host = quiet();
    let _installed = test_install::install(Arc::clone(&host.engine));
    let ana = host.agent("ana", vec![]);
    host.did_elsewhere("Is it paid?");
    assert!(host.own_turn_of("ana", "/usage").await.unwrap());
    assert_eq!(times(&ana, BLOCK), 0);
    assert!(host.asks_ana().await);
    assert_eq!(times(&ana, BLOCK), 1);
}

#[tokio::test]
async fn two_turns_at_the_same_moment_are_not_both_told() {
    let host = quiet();
    let _installed = test_install::install(Arc::clone(&host.engine));
    let ana = host.agent("ana", vec![]);
    host.did_elsewhere("Is it paid?");
    let (one, two) = (host.own_turn("ana"), host.own_turn("ana"));
    let (one, two) = tokio::join!(one, two);
    assert!(one.unwrap() || two.unwrap());
    assert!(host.asks_ana().await);
    assert_eq!(times(&ana, BLOCK), 1);
}

/// The switch counts when the chat is told, not when the work was done.
#[tokio::test]
async fn a_group_that_keeps_to_itself_is_not_told_about_while_it_does() {
    let host = quiet();
    let _installed = test_install::install(Arc::clone(&host.engine));
    let ana = host.agent("ana", vec![]);
    host.keeps_to_itself(true);
    host.did_elsewhere("Between us");
    host.begins_elsewhere("Also between us");
    assert!(host.asks_ana().await);
    assert_eq!(times(&ana, BLOCK), 0);

    // That turn passed the finished work over. What still runs is told now.
    host.keeps_to_itself(false);
    assert!(host.asks_ana().await);
    assert_eq!(times(&ana, "\"Between us\""), 0);
    assert_eq!(times(&ana, "you are working on \"Also between us\""), 1);

    // No turn in between, so nothing was passed over.
    host.keeps_to_itself(true);
    host.did_elsewhere("Is it paid?");
    host.keeps_to_itself(false);
    assert!(host.asks_ana().await);
    assert_eq!(times(&ana, "the user asked: \"Is it paid?\""), 1);
}
