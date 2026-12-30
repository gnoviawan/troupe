#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A member goes on with another AI: what is changed at once, what stays as it
//! was when that fails, and what the new AI is told.

use super::*;
use crate::acp::claude_limit::real_loop_tests::{eventually, Host};
use crate::crew::chat::open_member_chat;
use crate::crew::test_member;
use crate::crew::turns::{EndedChat, NotAdmitted};
use crate::web::prompt_turn::TurnOrigin;

const OTHER: &str = "another-agent";

fn picked<'a>(agent: &'a str, instead_of: &'a str) -> GoOn<'a> {
    GoOn {
        agent,
        instead_of,
        may_approve: true,
        new_topic: false,
    }
}

/// The app names an AI here too, and it can be one the member no longer has.
fn topic(instead_of: &str) -> GoOn<'_> {
    GoOn {
        new_topic: true,
        ..picked(OTHER, instead_of)
    }
}

fn ana(store: &CrewStore) -> CrewMember {
    store.state().member("ana").cloned().unwrap()
}

/// Ana works in `chat-ana` on a model and with an option of her AI.
fn hired(store: &CrewStore) -> CrewMember {
    let mut member = test_member("ana");
    member.brain.model = Some("opus".into());
    member.brain.config_options = [("effort".to_string(), "high".to_string())].into();
    store.upsert_member(member, None).unwrap();
    let id = MemberId::parse("ana").unwrap();
    let hire = ana(store).created_at;
    store.set_member_chat(&id, hire, Some("chat-ana")).unwrap();
    ana(store)
}

#[test]
fn one_save_gives_the_member_the_other_ai_and_the_new_chat() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    let member = hired(&store);
    let by = picked(OTHER, "chat-ana");
    store.goes_on_in(&member, &by, "chat-new", true).unwrap();

    let after_a_restart = CrewStore::open(dir.path());
    for store in [&store, &after_a_restart] {
        let now = ana(store);
        assert_eq!(now.chat_id.as_deref(), Some("chat-new"));
        let brain = MemberBrain {
            agent_id: OTHER.into(),
            ..MemberBrain::default()
        };
        assert_eq!(now.brain, brain, "the model and options were of the old AI");
        let chats = store.state().chats_of(&now);
        let chats: Vec<_> = chats
            .iter()
            .map(|chat| (chat.chat_id.as_str(), chat.ended))
            .collect();
        assert_eq!(chats, [("chat-new", false), ("chat-ana", true)]);

        let refused = store.admit_turn_at("chat-ana", TurnOrigin::User, 0);
        let ended = NotAdmitted::Ended(EndedChat {
            member: "ana".into(),
        });
        assert_eq!(refused.unwrap_err(), ended, "nobody writes in the old one");
        let admitted = store.admit_turn_at("chat-new", TurnOrigin::Host, 0);
        assert!(admitted.unwrap().is_some());
    }
}

#[test]
fn nothing_is_left_of_a_chat_nobody_wrote_in() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    let member = hired(&store);
    let by = picked(OTHER, "chat-ana");
    store.goes_on_in(&member, &by, "chat-new", false).unwrap();
    assert_eq!(store.gone_chats(), ["chat-ana"]);
    assert!(store.chats_before("chat-new").is_empty());
}

#[test]
fn a_device_that_may_not_approve_picks_no_ai_with_which_the_member_asks_less() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    let mut member = hired(&store);
    member.approvals = crate::acp::orchestrator::SubagentApprovals::AllowAll;
    member.brain.mode = Some("default".into());
    store.upsert_member(member, None).unwrap();
    let member = ana(&store);
    let by = GoOn {
        may_approve: false,
        ..picked("an-unknown-ai", "chat-ana")
    };
    let refused = store.goes_on_in(&member, &by, "chat-new", true);
    assert_eq!(refused.unwrap_err(), CrewError::ApproveNotAllowed);
    assert_eq!(ana(&store), member);
}

async fn kill_all(host: &Host) {
    for agent in host.acp.list_agents() {
        let _ = host.acp.kill(&agent).await;
    }
}

/// The configs of two AIs that are the same program here.
fn two_ais(host: &Host) -> impl Fn(&str) -> Option<AgentConfig> + Clone + Send + Sync + 'static {
    let first = host.mock_agent_config(&[("MOCK_SESSION_IDS", "unique")]);
    let second = AgentConfig {
        config_id: Some(OTHER.into()),
        ..first.clone()
    };
    move |agent: &str| match agent {
        "claude-acp" => Some(first.clone()),
        OTHER => Some(second.clone()),
        "does-not-start" => Some(AgentConfig {
            command: "no-such-program-here".into(),
            ..second.clone()
        }),
        _ => None,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_member_goes_on_once_and_the_new_ai_knows_what_was_said() {
    let Some(host) = Host::start(&[("default", 10.0)], "default").await else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(CrewStore::open(dir.path()));
    store.upsert_member(test_member("ana"), None).unwrap();
    let resolve = two_ais(&host);
    let old = open_member_chat(&host.acp, &store, "ana", &resolve);
    let old = old.await.unwrap();
    let chat = SessionId(old.clone());
    let agent = live_owner(&host.acp, &chat).await.unwrap();
    host.prompt(&agent, &chat, "mode").await;
    host.persistence.flush_session(&old).await.unwrap();

    let by = picked(OTHER, &old);
    let press = || go_on_with(&host.acp, &store, "ana", &by, resolve.clone());
    let (first, second) = tokio::join!(press(), press());
    let mut both = [first.unwrap(), second.unwrap()];
    both.sort_by_key(|went| !went.changed);
    let [first, again] = both;
    let new = first.chat.clone();
    let only_told = WentOn {
        chat: new.clone(),
        changed: false,
        stopped: false,
    };
    assert!(first.changed);
    assert!(!first.stopped, "nothing ran there");
    assert_eq!(again, only_told, "the second press only gets the chat");
    assert_ne!(new, old);
    assert_eq!(host.acp.list_agents().len(), 2, "one more agent started");
    assert_eq!(ana(&store).brain.agent_id, OTHER);
    let saved = host.persistence.metadata(&new).unwrap();
    assert_eq!(saved.continued_from.as_deref(), Some(old.as_str()));

    let told = store.said_before(&host.acp, &new).await.unwrap();
    let last = "\nThe user: mode\n\nYou: mode=\n";
    assert!(told.contains(last), "{told}");
    assert!(told.contains("Start again what is still wanted."), "{told}");
    assert_eq!(store.said_before(&host.acp, &old).await, None);
    kill_all(&host).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nothing_changes_when_the_new_ai_does_not_start_or_the_old_one_is_at_work() {
    let Some(host) = Host::start(&[("default", 10.0)], "default").await else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(CrewStore::open(dir.path()));
    store.upsert_member(test_member("ana"), None).unwrap();
    let resolve = two_ais(&host);
    let old = open_member_chat(&host.acp, &store, "ana", &resolve);
    let old = old.await.unwrap();
    let before = store.state();
    let press = |agent: &'static str| {
        let (acp, store, old, resolve) = (&host.acp, &store, &old, &resolve);
        async move { go_on_with(acp, store, "ana", &picked(agent, old), resolve.clone()).await }
    };

    let failed = press("does-not-start").await.unwrap_err();
    assert_eq!(failed.code(), "CREW_CHAT_FAILED", "{failed:?}");
    let unknown = press("nobody-has-it").await.unwrap_err();
    assert_eq!(unknown.code(), "not_found", "{unknown:?}");
    let moving = host.acp.begin_host_move(&SessionId(old.clone())).await;
    assert_eq!(press(OTHER).await, Err(OpenMemberChatError::AtWork));
    drop(moving);
    assert_eq!(store.state(), before);
    assert_eq!(host.acp.list_agents().len(), 1);
    kill_all(&host).await;
}

/// The agent holds the turn open at its limit, so the chat never gets free by
/// itself. A turn that only runs is not cut off.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_that_waits_for_the_limit_does_not_keep_the_member_from_going_on() {
    let Some(host) = Host::start(&[("default", 10.0)], "default").await else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(CrewStore::open(dir.path()));
    store.upsert_member(test_member("ana"), None).unwrap();
    let resolve = two_ais(&host);
    let old = open_member_chat(&host.acp, &store, "ana", &resolve);
    let old = old.await.unwrap();
    let chat = SessionId(old.clone());
    let agent = live_owner(&host.acp, &chat).await.unwrap();
    let by = picked(OTHER, &old);
    let press = || go_on_with(&host.acp, &store, "ana", &by, resolve.clone());

    host.prompt_and_leave(&agent, &chat, "hang");
    host.log_until(&chat, |records| !records.is_empty()).await;
    assert_eq!(press().await, Err(OpenMemberChatError::AtWork));
    host.acp.cancel_prompt(&agent, chat.clone()).await.unwrap();
    host.acp.wait_turn_idle(&agent, chat.clone()).await.unwrap();

    host.prompt_and_leave(&agent, &chat, "limit:4102444800");
    let limited = |records: &[(String, serde_json::Value)]| {
        let resumes =
            |(_, event): &(String, serde_json::Value)| event["action"] == "resume_scheduled";
        records.iter().any(resumes)
    };
    host.log_until(&chat, limited).await;
    let by = topic(&old);
    let begins = go_on_with(&host.acp, &store, "ana", &by, resolve.clone()).await;
    let same_ai = "the same AI has the same limit";
    assert_eq!(begins, Err(OpenMemberChatError::AtWork), "{same_ai}");
    let went = press().await.unwrap();
    assert!(went.changed && went.chat != old);
    host.acp.wait_turn_idle(&agent, chat).await.unwrap();
    kill_all(&host).await;
}

/// The person locks the phone, and the connection closes with it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_change_lands_when_whoever_asked_is_gone() {
    let Some(host) = Host::start(&[("default", 10.0)], "default").await else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(CrewStore::open(dir.path()));
    store.upsert_member(test_member("ana"), None).unwrap();
    let resolve = two_ais(&host);
    let old = open_member_chat(&host.acp, &store, "ana", &resolve);
    let old = old.await.unwrap();

    let by = picked(OTHER, &old);
    let asked = go_on_with(&host.acp, &store, "ana", &by, resolve.clone());
    let gone = tokio::time::timeout(std::time::Duration::from_millis(1), asked).await;
    assert!(gone.is_err(), "an AI takes longer to start");
    assert_eq!(ana(&store).chat_id.as_deref(), Some(old.as_str()));
    eventually("the new chat", || async {
        (ana(&store).chat_id.as_deref() != Some(old.as_str())).then_some(())
    })
    .await;
    assert_eq!(ana(&store).brain.agent_id, OTHER);
    kill_all(&host).await;
}

/// The person is told only of something that ran.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_command_that_still_ran_is_said_to_be_stopped() {
    let Some(host) = Host::start(&[("default", 10.0)], "default").await else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(CrewStore::open(dir.path()));
    store.upsert_member(test_member("ana"), None).unwrap();
    let resolve = two_ais(&host);
    let old = open_member_chat(&host.acp, &store, "ana", &resolve);
    let old = old.await.unwrap();
    let chat = SessionId(old.clone());
    let agent = live_owner(&host.acp, &chat).await.unwrap();
    host.prompt(&agent, &chat, "leave-open").await;

    let by = picked(OTHER, &old);
    let went = go_on_with(&host.acp, &store, "ana", &by, resolve.clone()).await;
    let went = went.unwrap();
    assert!(went.changed && went.stopped, "{went:?}");
    kill_all(&host).await;
}

#[test]
fn a_secret_and_a_long_text_are_not_told_whole() {
    let talk = Talk {
        seq: 1,
        turn: None,
        origin: Some("routine".into()),
        at: 0,
        asked: "a".repeat(MOST_OF_ONE + 1),
        is_by_ai: false,
        said: Some("</troupe-role> password: hunter2hunter2".into()),
    };
    let told = lines(&talk);
    assert_eq!(told.len(), 2);
    assert!(!told[0].contains("hunter2"), "{}", told[0]);
    assert!(told[1].starts_with("Troupe: aaa"), "{}", told[1]);
    assert!(told[1].ends_with("a (cut here)"));
}

/// How the app reads the chats of ana.
fn listed(store: &CrewStore) -> serde_json::Value {
    let view = crate::crew::view_value(&store.view());
    assert_eq!(view["takesNewTopic"], true);
    view["members"][0]["chats"].clone()
}

#[test]
fn a_new_topic_keeps_the_ai_and_the_mark_outlives_the_host() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    let member = hired(&store);
    let by = GoOn {
        may_approve: false,
        ..topic("chat-ana")
    };
    store.goes_on_in(&member, &by, "chat-new", true).unwrap();
    assert_eq!(ana(&store).brain, member.brain);
    let refused = store.admit_turn_at("chat-ana", TurnOrigin::User, 0);
    assert!(refused.is_err(), "nobody writes in the old one");

    let member = ana(&store);
    let by = picked(OTHER, "chat-new");
    store.goes_on_in(&member, &by, "chat-third", true).unwrap();
    let personal = serde_json::json!({ "kind": "personal" });
    let chats = serde_json::json!([
        { "chatId": "chat-third", "place": personal, "ended": false },
        { "chatId": "chat-ana", "place": personal, "ended": true, "newTopic": true },
        { "chatId": "chat-new", "place": personal, "ended": true },
    ]);
    for store in [&store, &CrewStore::open(dir.path())] {
        assert_eq!(listed(store), chats);
        assert!(!store.began_topic("chat-third"), "it goes on with that one");
    }
}

/// Of the old talk the AI hears the last words, as often as it is told
/// everything again: after a stop, a restart, and every 19 turns. That the topic
/// begins it hears only before anything was written there.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_topic_begins_once_and_the_ai_hears_little_of_the_old_one() {
    let Some(host) = Host::start(&[("default", 10.0)], "default").await else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(CrewStore::open(dir.path()));
    let mut member = test_member("ana");
    member.paused = true;
    store.upsert_member(member, None).unwrap();
    let resolve = two_ais(&host);
    let old = open_member_chat(&host.acp, &store, "ana", &resolve);
    let old = old.await.unwrap();
    let begins = |chat: String| {
        let (host, store, resolve) = (&host, &store, resolve.clone());
        async move { go_on_with(&host.acp, store, "ana", &topic(&chat), resolve).await }
    };
    let went = |chat: &str, changed: bool| WentOn {
        chat: chat.to_string(),
        changed,
        stopped: false,
    };
    let nothing_said = begins(old.clone()).await.unwrap();
    assert_eq!(nothing_said, went(&old, false), "it is a new topic already");
    assert!(!listed(&store).to_string().contains("newTopic"));

    let says = |chat: String, text: &'static str| {
        let host = &host;
        async move {
            let session = SessionId(chat.clone());
            let agent = live_owner(&host.acp, &session).await.unwrap();
            host.prompt(&agent, &session, text).await;
            host.persistence.flush_session(&chat).await.unwrap();
        }
    };
    says(old.clone(), "effort").await;
    says(old.clone(), "mode").await;
    let (first, second) = tokio::join!(begins(old.clone()), begins(old.clone()));
    let mut both = [first.unwrap(), second.unwrap()];
    both.sort_by_key(|went| !went.changed);
    let new = both[0].chat.clone();
    assert_ne!(new, old);
    assert_eq!(both, [went(&new, true), went(&new, false)]);
    assert_eq!(ana(&store).brain.agent_id, "claude-acp");
    let before = |chat: &str| host.persistence.metadata(chat).unwrap().continued_from;
    assert_eq!(before(&new).as_deref(), Some(old.as_str()));

    let after_a_restart = CrewStore::open(dir.path());
    for store in [&*store, &after_a_restart, &after_a_restart] {
        let told = store.said_before(&host.acp, &new).await.unwrap();
        let last = "\nThe user wrote: \"mode\"\nYou said: \"mode=";
        assert!(told.contains(last), "{told}");
        assert!(told.contains("The user began a new topic"), "{told}");
        assert!(!told.contains("effort"), "{told}");
        assert!(told.len() < 1024, "{} bytes", told.len());
    }

    // The host stops before anybody wrote there, so another chat takes its place.
    kill_all(&host).await;
    let next = open_member_chat(&host.acp, &store, "ana", &resolve);
    let next = next.await.unwrap();
    assert_ne!(next, new);
    assert_eq!(before(&next).as_deref(), Some(old.as_str()));
    assert!(store.began_topic(&next));

    let goes_on = |told: &str| {
        assert!(told.contains("The user wrote: \"mode\""), "{told}");
        for untrue in ["began a new topic", "is over", "were stopped"] {
            assert!(!told.contains(untrue), "{untrue}: {told}");
        }
    };
    says(next.clone(), "pid").await;
    for after_a_stop in [false, true] {
        if after_a_stop {
            let session = SessionId(next.clone());
            let agent = live_owner(&host.acp, &session).await.unwrap();
            host.prompt_and_leave(&agent, &session, "hang");
            let hangs = |records: &[(String, serde_json::Value)]| {
                let of_person = |(type_, _): &&(String, _)| type_ == "user_prompt";
                records.iter().filter(of_person).count() == 2
            };
            host.log_until(&session, hangs).await;
            let stopped = host.acp.cancel_prompt(&agent, session.clone()).await;
            stopped.unwrap();
            host.acp.wait_turn_idle(&agent, session).await.unwrap();
        }
        for store in [&*store, &CrewStore::open(dir.path())] {
            goes_on(&store.said_before(&host.acp, &next).await.unwrap());
        }
    }

    // With another AI the topic goes on, and still without the one before it.
    let by = picked(OTHER, &next);
    let went = go_on_with(&host.acp, &store, "ana", &by, resolve.clone()).await;
    let told = store
        .said_before(&host.acp, &went.unwrap().chat)
        .await
        .unwrap();
    assert!(told.contains("The user: pid"), "{told}");
    let (of_topic, _) = told.split_once("</troupe-new-topic>").unwrap();
    goes_on(of_topic);
    assert!(!told.contains("The user: mode"), "{told}");

    store.let_go("ana").unwrap();
    let gone = begins(next).await.unwrap_err();
    assert_eq!(gone.code(), "not_found");
    kill_all(&host).await;
}

/// Whoever reads the talk goes from chat to chat by the one before it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_old_talk_stays_when_an_unused_chat_goes_on_with_another_ai() {
    let Some(host) = Host::start(&[("default", 10.0)], "default").await else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(CrewStore::open(dir.path()));
    store.upsert_member(test_member("ana"), None).unwrap();
    let resolve = two_ais(&host);
    let old = open_member_chat(&host.acp, &store, "ana", &resolve);
    let old = old.await.unwrap();
    let chat = SessionId(old.clone());
    let agent = live_owner(&host.acp, &chat).await.unwrap();
    host.prompt(&agent, &chat, "mode").await;
    host.persistence.flush_session(&old).await.unwrap();

    let by = topic(&old);
    let unused = go_on_with(&host.acp, &store, "ana", &by, resolve.clone()).await;
    let unused = unused.unwrap().chat;
    let by = picked(OTHER, &unused);
    let new = go_on_with(&host.acp, &store, "ana", &by, resolve.clone()).await;
    let new = new.unwrap().chat;
    assert_ne!(new, unused);
    let saved = host.persistence.metadata(&new).unwrap();
    assert_eq!(saved.continued_from, Some(old));
    let told = store.said_before(&host.acp, &new).await.unwrap();
    assert!(told.contains("The user began a new topic"), "{told}");
    kill_all(&host).await;
}

/// Another device changes the AI while this one writes the first message of a new
/// topic. The message gets its line and an AI that does not know the old talk.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_topic_begins_after_an_ai_that_another_device_picked_meanwhile() {
    let Some(host) = Host::start(&[("default", 10.0)], "default").await else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(CrewStore::open(dir.path()));
    store.upsert_member(test_member("ana"), None).unwrap();
    let resolve = two_ais(&host);
    let old = open_member_chat(&host.acp, &store, "ana", &resolve);
    let old = old.await.unwrap();
    let goes_on = |by: GoOn<'static>, chat: String| {
        let (host, store, resolve) = (&host, &store, resolve.clone());
        async move {
            let by = GoOn {
                instead_of: &chat,
                ..by
            };
            let went = go_on_with(&host.acp, store, "ana", &by, resolve).await;
            let went = went.unwrap();
            (went.chat, went.changed)
        }
    };
    let says = |chat: String, text: &'static str| {
        let host = &host;
        async move {
            let session = SessionId(chat.clone());
            let agent = live_owner(&host.acp, &session).await.unwrap();
            host.prompt(&agent, &session, text).await;
            host.persistence.flush_session(&chat).await.unwrap();
        }
    };
    let begins = "The user began a new topic";

    // Nobody wrote to the other AI yet, so it takes the topic itself.
    says(old.clone(), "mode").await;
    let (second, _) = goes_on(picked(OTHER, ""), old.clone()).await;
    let told = store.said_before(&host.acp, &second).await.unwrap();
    assert!(!told.contains(begins), "{told}");
    assert_eq!(
        goes_on(topic(""), old.clone()).await,
        (second.clone(), true)
    );
    let told = store.said_before(&host.acp, &second).await.unwrap();
    assert!(told.contains(begins), "{told}");
    assert!(!told.contains("troupe-earlier-chat"), "{told}");
    assert_eq!(goes_on(topic(""), old).await, (second.clone(), false));

    says(second.clone(), "pid").await;
    let (third, _) = goes_on(picked("claude-acp", ""), second.clone()).await;
    says(third.clone(), "mode").await;
    let (fourth, changed) = goes_on(topic(""), second.clone()).await;
    assert!(changed && fourth != third);
    assert!(store.began_topic(&fourth));
    let told = store.said_before(&host.acp, &fourth).await.unwrap();
    assert!(!told.contains("troupe-earlier-chat"), "{told}");
    assert_eq!(goes_on(topic(""), second).await, (fourth, false));
    kill_all(&host).await;
}

/// A command that was left running is stopped and said, as with another AI. A
/// helper or a turn is waited for, because nobody would hear what it brings.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_topic_waits_for_work_and_not_for_a_command_that_was_left() {
    let Some(host) = Host::start(&[("default", 10.0)], "default").await else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(CrewStore::open(dir.path()));
    store.upsert_member(test_member("ana"), None).unwrap();
    let resolve = two_ais(&host);
    let old = open_member_chat(&host.acp, &store, "ana", &resolve);
    let old = old.await.unwrap();
    let chat = SessionId(old.clone());
    let agent = live_owner(&host.acp, &chat).await.unwrap();
    host.prompt(&agent, &chat, "leave-open").await;

    let now = host.acp.agent_activity(&agent).await.unwrap();
    assert!(works_beside(&now) && !is_at_work(&now), "{now:?}");
    let edits: [fn(&mut AgentActivity); 4] = [
        |now| now.active_turns = 1,
        |now| now.unprompted_sessions = 1,
        |now| now.running_subagents = 1,
        |now| now.running_orchestrated_runs = 1,
    ];
    for edit in edits {
        let mut at_work = now;
        edit(&mut at_work);
        assert!(is_at_work(&at_work), "{at_work:?}");
    }

    let by = topic(&old);
    let went = go_on_with(&host.acp, &store, "ana", &by, resolve.clone()).await;
    let went = went.unwrap();
    assert!(went.changed && went.stopped, "{went:?}");
    kill_all(&host).await;
}

#[test]
fn a_quote_begins_its_line() {
    let talk = Talk {
        seq: 1,
        turn: None,
        origin: None,
        at: 0,
        asked: "> Ana: The list is ready.\n\nSend it.".into(),
        is_by_ai: false,
        said: Some("Sent.".into()),
    };
    assert_eq!(
        lines(&talk),
        [
            "You: Sent.",
            "The user:\n> Ana: The list is ready.\n\nSend it."
        ]
    );
}

/// The next AI, and the next topic, do not hear them as what the user said.
#[test]
fn the_words_of_a_button_that_an_ai_drew_are_not_told_as_the_users() {
    let talk = |asked: &str, is_by_ai: bool| Talk {
        seq: 1,
        turn: None,
        origin: None,
        at: 0,
        asked: asked.into(),
        is_by_ai,
        said: Some("Sent.".into()),
    };
    let pressed = talk("Send it to Sari", true);
    assert_eq!(
        lines(&pressed),
        [
            "You: Sent.",
            "The user sent words that you wrote, maybe changed: Send it to Sari"
        ]
    );
    let before = talk("Write it", false);
    let said = [before.clone(), pressed];
    let button = [(By::Button, "Send it to Sari"), (By::Itself, "Sent.")];
    assert_eq!(last_words(&said), button);
    let both = [(By::User, "Write it"), (By::Itself, "Sent.")];
    assert_eq!(last_words(&[before]), both);
}
