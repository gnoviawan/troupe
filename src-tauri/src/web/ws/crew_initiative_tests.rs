#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The initiative requests end to end through the command path. Tests share
//! the installed crew, each with its own member; the automation service is
//! each test's own.

use std::collections::HashSet;
use std::time::Duration;

use agent_client_protocol::schema::v1::{ContentBlock, TextContent};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use super::*;
use crate::acp::manager::FakeTurn;
use crate::acp::session_persistence::{SessionPersistence, SessionRegistration};
use crate::automation::engine::MemberChats;
use crate::automation::initiative::{Draft, StartOutcome};
use crate::automation::mcp::test_support::{registry, server, tool, FakeMcp};
use crate::automation::mcp::ToolSchema;
use crate::automation::store::AutomationStore;
use crate::automation::test_support::{
    look_run, no_history, test_engine_with_apps, test_install, FakeChats, TestEngine,
};
use crate::crew::initiative::{find_turn, INITIATIVE_SCOPE};
use crate::crew::model::Initiative;
use crate::crew::routine_watch::{forward_changes, LOOKUP_RETRY};
use crate::web::capabilities::{ws_requirement, Requirement};
use crate::web::prompt_turn::{
    accept_prompt_turn, complete_prompt_turn, PromptAdmission, PromptTurnRequest, TurnOrigin,
};
use crate::web::ws::protocol_fixture_tests::assert_refusal;
use crate::web::ws::tests::{test_env, test_outbound, test_policy};

#[path = "crew_act_tests.rs"]
mod act_tests;

pub(super) struct Host {
    te: TestEngine,
    pub(super) service: Arc<AutomationService>,
    pub(super) crew: Arc<CrewStore>,
    pub(super) env: HandlerEnv,
    out: crate::web::ws::OutboundReceiver,
    _installed: test_install::Installed,
}

/// A host whose crew has `id`, with one app. Its clock stands at the hire.
fn host(id: &str) -> Host {
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    host_on(id, &acp, &relay)
}

/// [`host`] on agents of the test's own.
pub(super) fn host_on(id: &str, acp: &Arc<AcpManager>, relay: &Arc<WsRelaySink>) -> Host {
    let crew = crate::crew::installed_for_test();
    crew.upsert_member(crate::crew::test_member(id), None)
        .unwrap();
    let app = FakeMcp::new();
    app.lists(
        "Mail",
        Ok(vec![ToolSchema {
            read_only: true,
            ..tool("search_mail", json!({ "type": "object" }), None)
        }]),
    );
    let chats: Arc<dyn MemberChats> = FakeChats::delivering();
    let te = test_engine_with_apps(
        Arc::new(AutomationStore::open_in_memory().unwrap()),
        chats,
        registry(vec![server("srv-mail", "Mail")]),
        app,
    );
    let hired_at = crew.state().member(id).unwrap().created_at;
    te.clock.set(i64::try_from(hired_at).unwrap());
    let service = Arc::new(AutomationService::new(te.engine.clone(), no_history()));
    let registry = Arc::new(ProjectRegistry::new());
    let (tx, out) = test_outbound();
    let subs = Arc::new(Subscriptions::default());
    Host {
        env: test_env(acp, relay, &registry, &tx, &subs),
        _installed: test_install::install(service.clone()),
        te,
        service,
        crew,
        out,
    }
}

impl Host {
    /// Sends `request` as a client does; `command` is its command id.
    pub(super) async fn send(
        &self,
        request: &str,
        command: Option<&str>,
        payload: Value,
    ) -> WsReply {
        let mut wire = json!({ "id": "r", "type": request, "payload": payload });
        if let Some(command) = command {
            wire["command_id"] = json!(command);
        }
        // Boxed so a test of many requests does not hold each one's future.
        Box::pin(super::super::commands::execute_request(
            serde_json::from_value(wire).unwrap(),
            &self.env,
        ))
        .await
    }

    async fn ok(&self, request: &str, command: Option<&str>, payload: Value) -> Value {
        let reply = self.send(request, command, payload).await;
        assert!(reply.ok, "{request}: {reply:?}");
        reply.payload.unwrap()
    }

    /// The code and details of a refusal.
    async fn refused(
        &self,
        request: &str,
        command: Option<&str>,
        payload: Value,
    ) -> (String, Value) {
        let reply = self.send(request, command, payload).await;
        assert!(!reply.ok, "{request} should be refused: {reply:?}");
        let error = reply.err.unwrap();
        (error.code, error.details.unwrap_or(Value::Null))
    }

    async fn code(&self, request: &str, command: Option<&str>, payload: Value) -> String {
        self.refused(request, command, payload).await.0
    }

    /// The view of one member, without the others that share the crew.
    pub(super) async fn view(&self, member: &str) -> Value {
        self.ok("crew_initiative", None, json!({ "memberId": member }))
            .await
    }

    /// An idea of `member`, left by a look of its own.
    pub(super) async fn idea(&self, member: &str) -> String {
        let set = json!({ "memberId": member, "baseRevision": 0, "level": "suggest" });
        let command = format!("{member}-set");
        self.ok("crew_initiative_set", Some(&command), set).await;
        let look = json!({ "memberId": member, "source": source() });
        let command = format!("{member}-look");
        let saved = self.ok("crew_look_save", Some(&command), look).await;
        let id = AutomationId::from(saved["look"]["id"].as_str().unwrap().to_string());
        let look = self.te.store.get(&id).unwrap().unwrap();
        let now = self.te.engine.now_ms();
        let run = look_run(&look, now);
        self.te.store.insert_run(&run).unwrap();
        let draft = Draft {
            title: "Answer Sam".to_string(),
            text: "Draft an answer to Sam".to_string(),
            why: "He asked twice".to_string(),
            topic: "replies".to_string(),
            rules: Vec::new(),
        };
        let hire = hired(&self.crew, &MemberId::parse(member).unwrap()).unwrap();
        let kept = self
            .te
            .store
            .finish_look(&hire, &id, &run.id, vec![draft], now)
            .unwrap();
        assert_eq!(kept.len(), 1);
        self.view(member).await["ideas"][0]["id"]
            .as_str()
            .unwrap()
            .to_string()
    }

    pub(super) fn state(&self, idea: &str) -> IdeaState {
        self.te.store.idea(idea).unwrap().unwrap().state
    }

    /// Makes `chat` the member's home chat.
    pub(super) fn home_chat(&self, member: &str, chat: &str) {
        let hire = self.crew.state().member(member).unwrap().created_at;
        self.crew
            .set_member_chat(&MemberId::parse(member).unwrap(), hire, Some(chat))
            .unwrap();
    }

    /// A member with an idea, in a chat whose agent takes every turn.
    async fn ready(&self, member: &str) -> (String, Arc<parking_lot::Mutex<Vec<Value>>>) {
        let idea = self.idea(member).await;
        let chat = format!("{member}-chat");
        self.home_chat(member, &chat);
        let agent = AgentId(format!("{member}-agent"));
        let prompts = self.env.acp.install_approval_test_agent(agent, &chat);
        (idea, prompts)
    }

    /// Starts a turn in the chat of `member`, as another device would.
    async fn prompt(&self, member: &str, turn_id: &str) -> PromptAdmission {
        let chat = format!("{member}-chat");
        self.prompt_in(member, &chat, turn_id, TurnOrigin::User)
            .await
    }

    async fn prompt_in(
        &self,
        member: &str,
        chat: &str,
        turn_id: &str,
        origin: TurnOrigin,
    ) -> PromptAdmission {
        let content = vec![ContentBlock::Text(TextContent::new("hello"))];
        let request = PromptTurnRequest {
            agent_id: AgentId(format!("{member}-agent")),
            session_id: SessionId(chat.to_string()),
            content: content.clone(),
            record_content: content,
            turn_id: Some(turn_id.to_string()),
            origin,
        };
        match accept_prompt_turn(&self.env.acp, &self.env.relay, request).await {
            Ok(admission) => admission,
            Err(error) => panic!("the turn was refused ({})", error.kind()),
        }
    }

    /// Keeps the chat of `member` busy until the sender fires.
    async fn works(&self, member: &str) -> oneshot::Sender<()> {
        let chat = format!("{member}-chat");
        self.home_chat(member, &chat);
        self.works_in(member, &chat, TurnOrigin::User).await
    }

    /// The same for `chat`, which `member` has already.
    pub(super) async fn works_in(
        &self,
        member: &str,
        chat: &str,
        origin: TurnOrigin,
    ) -> oneshot::Sender<()> {
        let (release, held) = oneshot::channel();
        let (entered, running) = oneshot::channel();
        self.env.acp.install_test_agent_with_turns(
            AgentId(format!("{member}-agent")),
            HashSet::from([chat.to_string()]),
            vec![FakeTurn::Hold {
                release: held,
                entered,
            }],
            false,
        );
        let turn = self.prompt_in(member, chat, "another", origin).await;
        let PromptAdmission::Running(turn) = turn else {
            panic!("a new turn runs");
        };
        let acp = Arc::clone(&self.env.acp);
        tokio::spawn(async move { complete_prompt_turn(&acp, turn).await });
        running.await.unwrap();
        release
    }

    /// A member with an idea whose chat is busy until the sender fires.
    async fn busy(&self, member: &str) -> (String, IdeaHost, oneshot::Sender<()>) {
        let idea = self.idea(member).await;
        let release = self.works(member).await;
        let host = IdeaHost {
            acp: Arc::clone(&self.env.acp),
            relay: Arc::clone(&self.env.relay),
            crew: Arc::clone(&self.crew),
            service: Arc::clone(&self.service),
            busy_wait: Duration::ZERO,
        };
        (idea, host, release)
    }
}

fn source() -> Value {
    json!({ "kind": "app_items", "server_id": "srv-mail", "tool": "search_mail",
            "arguments": [], "items": "{{result.messages}}", "key": "{{item.id}}" })
}

#[tokio::test]
async fn a_member_is_quiet_until_a_person_sets_it() {
    let host = host("in-set");
    let member = host.crew.state().member("in-set").unwrap().clone();
    // What every member stored so far holds, and what nothing reads.
    assert_eq!(member.initiative, Initiative::Suggest);
    let view = host.view("in-set").await;
    let quiet = &view["members"][0];
    assert_eq!(quiet["memberId"], "in-set");
    assert_eq!(
        (&quiet["revision"], &quiet["level"]),
        (&json!(0), &json!("quiet"))
    );
    assert_eq!(quiet["everyMs"], 1_800_000);
    assert_eq!(quiet["hours"]["from"], "08:00");
    assert_eq!(quiet["stopAtPercent"], 80);
    assert_eq!(quiet["maxLooksPerDay"], 12);
    assert_eq!(quiet["maxActsPerDay"], 10);
    assert_eq!(
        (&quiet["looks"], &quiet["looksToday"]),
        (&json!([]), &json!(0))
    );
    for absent in ["model", "holding", "planUnknown", "droppedBack"] {
        assert!(quiet.get(absent).is_none(), "{absent}");
    }
    assert_eq!(view["ideas"], json!([]));

    let set = |revision: u64, more: Value| {
        let mut payload = json!({ "memberId": "in-set", "baseRevision": revision });
        for (name, value) in more.as_object().unwrap() {
            payload[name] = value.clone();
        }
        payload
    };
    let request = "crew_initiative_set";
    let suggest = set(0, json!({ "level": "suggest", "model": "small" }));
    let saved = host.ok(request, Some("in-set-1"), suggest).await;
    let member = &saved["member"];
    assert_eq!(
        (&member["revision"], &member["level"]),
        (&json!(1), &json!("suggest"))
    );
    assert_eq!(member["model"], "small");
    assert_eq!(member["holding"], json!({ "reason": "no_looks" }));

    let stale = set(0, json!({ "level": "quiet" }));
    assert_eq!(
        host.refused(request, Some("in-set-2"), stale).await,
        (
            "REVISION_CONFLICT".to_string(),
            json!({ "currentRevision": 1 })
        )
    );
    for (command, code, more) in [
        ("in-set-4", "VALIDATION_ERROR", json!({ "everyMs": 60_000 })),
        (
            "in-set-5",
            "VALIDATION_ERROR",
            json!({ "maxLooksPerDay": 0 }),
        ),
        ("in-set-6", "VALIDATION_ERROR", json!({ "looksADay": 3 })),
    ] {
        assert_eq!(host.code(request, Some(command), set(1, more)).await, code);
    }
    // `null` is the agent's own model again; what is left out stays.
    let saved = host
        .ok(request, Some("in-set-7"), set(1, json!({ "model": null })))
        .await;
    assert!(saved["member"].get("model").is_none());
    assert_eq!(saved["member"]["level"], "suggest");
    let nobody = json!({ "memberId": "in-nobody", "baseRevision": 0 });
    assert_eq!(
        host.code(request, Some("in-set-8"), nobody).await,
        "not_found"
    );
}

#[tokio::test]
async fn a_look_is_saved_and_deleted_and_is_no_routine() {
    let host = host("in-look");
    let with = |name: &str, value: Value| {
        let mut source = source();
        source[name] = value;
        json!({ "memberId": "in-look", "source": source })
    };
    let request = "crew_look_save";
    for (command, payload) in [
        ("in-look-1", with("every_ms", json!(900_000))),
        ("in-look-2", with("active_hours", Value::Null)),
        ("in-look-3", with("kind", json!("every"))),
        ("in-look-4", with("tool", json!("send_mail"))),
    ] {
        let code = host.code(request, Some(command), payload).await;
        assert_eq!(code, "VALIDATION_ERROR", "{command}");
    }
    let new = json!({ "memberId": "in-look", "source": source() });
    let saved = host.ok(request, Some("in-look-5"), new.clone()).await;
    let again = host.ok(request, Some("in-look-5"), new).await;
    assert_eq!(saved, again, "a resent save makes no second look");
    let look = &saved["look"];
    assert_eq!(look["source"], source());
    assert_eq!(look["label"], "Mail · search_mail");
    assert_eq!(
        (&look["enabled"], &look["failing"]),
        (&json!(true), &json!(false))
    );
    let id = &look["id"];

    let mut edit =
        json!({ "memberId": "in-look", "lookId": id, "enabled": false, "source": source() });
    assert_eq!(
        host.code(request, Some("in-look-6"), edit.clone()).await,
        "VALIDATION_ERROR",
        "an edit needs the revision it read"
    );
    edit["baseRevision"] = json!(1);
    let edited = host.ok(request, Some("in-look-7"), edit).await;
    assert_eq!(edited["look"]["revision"], 2);
    assert_eq!(edited["look"]["enabled"], false);

    let routines = host
        .ok("crew_routines", None, json!({ "memberId": "in-look" }))
        .await;
    assert_eq!(routines["routines"], json!([]));
    let by_routine = json!({ "routineId": id });
    assert_eq!(
        host.code("crew_routine_delete", None, by_routine).await,
        "not_found"
    );
    let view = host.view("in-look").await;
    assert_eq!(view["members"][0]["looks"][0]["id"], *id);

    let old = json!({ "lookId": id, "revision": 1 });
    assert_eq!(
        host.refused("crew_look_delete", None, old).await,
        (
            "REVISION_CONFLICT".to_string(),
            json!({ "currentRevision": 2 })
        )
    );
    for _ in 0..2 {
        let gone = json!({ "lookId": id, "revision": 2 });
        assert_eq!(host.ok("crew_look_delete", None, gone).await, json!({}));
    }
}

#[tokio::test]
async fn an_idea_is_answered_and_its_topic_heard_again() {
    let host = host("in-answer");
    let idea = host.idea("in-answer").await;
    let view = host.view("in-answer").await;
    let shown = &view["ideas"][0];
    assert_eq!(shown["memberId"], "in-answer");
    assert_eq!(shown["title"], "Answer Sam");
    assert_eq!(shown["text"], "Draft an answer to Sam");
    assert_eq!(shown["why"], "He asked twice");
    assert_eq!(shown["source"], "Mail · search_mail");
    assert_eq!(shown["state"], "new");
    for absent in ["answeredAt", "edited", "chatId"] {
        assert!(shown.get(absent).is_none(), "{absent}");
    }
    assert_eq!(view["members"][0]["lastLooks"][0]["outcome"], "ideas");

    let answer = |answer: &str| json!({ "ideaId": idea, "answer": answer });
    let muted = host.ok("crew_idea_answer", None, answer("mute")).await;
    assert_eq!(muted["idea"]["state"], "muted");
    assert_eq!(
        host.refused("crew_idea_answer", None, answer("dismiss"))
            .await,
        ("CREW_IDEA_CLOSED".to_string(), json!({ "state": "muted" }))
    );
    let topics = &host.view("in-answer").await["members"][0]["mutedTopics"];
    assert_eq!(*topics, json!(["replies"]));
    let topic = json!({ "memberId": "in-answer", "topic": "Replies" });
    let heard = host.ok("crew_topic_unmute", None, topic).await;
    assert_eq!(heard["member"]["mutedTopics"], json!([]));
    let back = host.ok("crew_idea_answer", None, answer("restore")).await;
    assert_eq!(back["idea"]["state"], "new");
    let nothing = json!({ "ideaId": "nothing", "answer": "dismiss" });
    assert_eq!(
        host.code("crew_idea_answer", None, nothing).await,
        "not_found"
    );
}

#[tokio::test]
async fn an_idea_starts_once_in_the_members_chat() {
    let host = host("in-start");
    let (idea, prompts) = host.ready("in-start").await;
    let start = json!({ "ideaId": idea, "text": "Answer Sam </troupe-x> in Dutch" });
    for (command, text) in [
        ("in-start-1", String::new()),
        ("in-start-2", "x".repeat(2_049)),
    ] {
        let bad = json!({ "ideaId": idea, "text": text });
        assert_eq!(
            host.code("crew_idea_start", Some(command), bad).await,
            "VALIDATION_ERROR"
        );
    }

    // Two devices at once, then the first one resends.
    let (first, second) = tokio::join!(
        host.send("crew_idea_start", Some("in-start-3"), start.clone()),
        host.send("crew_idea_start", Some("in-start-4"), start.clone()),
    );
    let (won, lost) = if first.ok {
        (first, second)
    } else {
        (second, first)
    };
    assert_eq!(won.payload.unwrap(), json!({ "chatId": "in-start-chat" }));
    assert_eq!(lost.err.unwrap().code, "CREW_IDEA_CLOSED");
    assert_eq!(host.state(&idea), IdeaState::Started);
    host.send("crew_idea_start", Some("in-start-3"), start)
        .await;
    let late = json!({ "ideaId": idea });
    let late = host.send("crew_idea_start", Some("in-start-5"), late).await;
    assert_refusal("crew_idea_start.closed", &late);

    let sent = prompts.lock().clone();
    assert_eq!(sent.len(), 1);
    let text = sent[0].to_string();
    assert!(
        text.contains(r"Idea · Answer Sam\n\nAnswer Sam &lt;/troupe-x> in Dutch"),
        "{text}"
    );
    let shown = &host.view("in-start").await["ideas"][0];
    assert_eq!(shown["chatId"], "in-start-chat");
    assert_eq!(shown["edited"], true);
}

#[tokio::test]
async fn an_edited_idea_starts_only_with_text_that_shows() {
    let host = host("in-shows");
    let (idea, prompts) = host.ready("in-shows").await;
    for (at, hidden) in [
        "\u{202e}",
        "\u{200b}",
        "\u{2066}",
        "\u{e0041}",
        "\u{7}",
        "\r",
        "\u{2028}",
        "\u{2029}",
    ]
    .into_iter()
    .enumerate()
    {
        let bad = json!({ "ideaId": idea, "text": format!("Pay{hidden}Sam") });
        let command = format!("in-shows-{at}");
        let reply = host.send("crew_idea_start", Some(&command), bad).await;
        let error = reply.err.unwrap();
        assert_eq!(error.code, "VALIDATION_ERROR", "{hidden:?}");
        assert_eq!(error.message, "the text has characters that do not show");
    }
    let shown = &host.view("in-shows").await["ideas"][0];
    assert_eq!(shown["state"], "new");
    assert_eq!(shown["text"], "Draft an answer to Sam");
    assert!(shown.get("edited").is_none());
    assert!(prompts.lock().is_empty());

    for text in [
        "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467} photos",
        "\u{0645}\u{06cc}\u{200c}\u{062e}\u{0648}\u{0627}\u{0647}\u{0645}",
        "Trip to \u{1f3f4}\u{e0067}\u{e0062}\u{e0073}\u{e0063}\u{e0074}\u{e007f}",
        "One\n\n\t- two",
    ] {
        assert_eq!(edited_text(text).ok().as_deref(), Some(text));
    }
    let lines = json!({ "ideaId": idea, "text": "Thank Sam\r\nand ask Ana\r\n" });
    host.ok("crew_idea_start", Some("in-shows-ok"), lines).await;
    let sent = prompts.lock()[0].to_string();
    assert!(sent.contains(r"Thank Sam\nand ask Ana"), "{sent}");
    let shown = &host.view("in-shows").await["ideas"][0];
    assert_eq!(shown["text"], "Thank Sam\nand ask Ana");
}

#[tokio::test]
async fn a_start_after_a_crash_finds_the_turn_that_ran_and_shows_what_it_sent() {
    let host = host("in-crash");
    let (idea, prompts) = host.ready("in-crash").await;
    // The agent took the turn, and the host stopped before it stored that.
    let sent = Some("Answer Sam in Dutch".to_string());
    host.service.claim_idea(&idea, sent).unwrap();
    let PromptAdmission::Running(turn) = host.prompt("in-crash", &format!("idea-{idea}")).await
    else {
        panic!("a new turn runs");
    };
    complete_prompt_turn(&host.env.acp, turn).await.unwrap();
    // The next host could not read the chat.
    host.service
        .end_start(&idea, StartOutcome::Unknown)
        .unwrap();
    assert_eq!(host.state(&idea), IdeaState::New);

    let start = json!({ "ideaId": idea, "text": "Answer Sam in French" });
    let started = host.ok("crew_idea_start", Some("in-crash-1"), start).await;
    assert_eq!(started["chatId"], "in-crash-chat");
    assert_eq!(host.state(&idea), IdeaState::Started);
    assert_eq!(prompts.lock().len(), 1, "the turn did not run again");
    let shown = &host.view("in-crash").await["ideas"][0];
    assert_eq!(shown["text"], "Answer Sam in Dutch");
}

#[tokio::test]
async fn a_turn_the_agent_took_is_found_in_the_chat_before_it_ends() {
    let dir = tempfile::tempdir().unwrap();
    let history = SessionPersistence::open(dir.path().join("sessions"))
        .await
        .unwrap();
    history
        .register_session(SessionRegistration {
            session_id: "in-find-chat".to_string(),
            cwd: dir.path().to_path_buf(),
            ..Default::default()
        })
        .await
        .unwrap();
    let relay = Arc::new(WsRelaySink::with_persistence(64, history.clone()));
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    acp.install_approval_test_agent(AgentId("in-find-agent".to_string()), "in-find-chat");
    let content = vec![ContentBlock::Text(TextContent::new("hello"))];
    let request = PromptTurnRequest {
        agent_id: AgentId("in-find-agent".to_string()),
        session_id: SessionId("in-find-chat".to_string()),
        content: content.clone(),
        record_content: content,
        turn_id: Some("idea-1".to_string()),
        origin: TurnOrigin::User,
    };
    let Ok(PromptAdmission::Running(_turn)) = accept_prompt_turn(&acp, &relay, request).await
    else {
        panic!("a new turn runs");
    };

    let find = |chat: Option<&str>, turn: &str| {
        find_turn(
            Some(history.clone()),
            chat.map(str::to_string),
            turn.to_string(),
        )
    };
    assert_eq!(
        find(Some("in-find-chat"), "idea-1").await,
        StartOutcome::Found("in-find-chat".to_string())
    );
    for (chat, turn) in [
        (Some("in-find-chat"), "idea-2"),
        (Some("another"), "idea-1"),
        (None, "idea-1"),
    ] {
        assert_eq!(find(chat, turn).await, StartOutcome::NotSent, "{chat:?}");
    }
}

#[tokio::test]
async fn an_idea_waits_again_when_its_member_stays_busy() {
    let host = host("in-busy");
    let (idea, chat, release) = host.busy("in-busy").await;
    let edited = Some("Answer Sam in Dutch".to_string());
    let refused = start_idea(chat, &idea, edited).await;
    assert!(
        matches!(refused, Err(IdeaStartError::Chat(StartError::Busy))),
        "{refused:?}"
    );
    let shown = &host.view("in-busy").await["ideas"][0];
    assert_eq!(shown["state"], "new");
    assert_eq!(shown["text"], "Answer Sam in Dutch", "the edit is kept");
    release.send(()).unwrap();
}

#[tokio::test]
async fn a_member_let_go_meanwhile_gets_no_idea() {
    let host = host("in-gone");
    let (idea, chat, release) = host.busy("in-gone").await;
    let patient = IdeaHost {
        busy_wait: Duration::from_secs(30),
        ..chat
    };
    let id = idea.clone();
    let start = tokio::spawn(async move { start_idea(patient, &id, None).await });
    while host.state(&idea) != IdeaState::Starting {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // Later than the millisecond the member was hired in.
    tokio::time::sleep(Duration::from_millis(5)).await;
    let reply = super::super::crew::handle_crew_member_let_go(
        "gone".into(),
        &json!({ "memberId": "in-gone" }),
    );
    assert!(reply.ok, "{reply:?}");
    let refused = start.await.unwrap();
    assert!(
        matches!(refused, Err(IdeaStartError::Chat(StartError::MemberGone))),
        "{refused:?}"
    );
    release.send(()).unwrap();
    assert!(host.te.store.idea(&idea).unwrap().is_none());
    assert!(host.te.store.initiative_members().unwrap().is_empty());
    let member = json!({ "memberId": "in-gone" });
    assert_eq!(
        host.code("crew_initiative", None, member).await,
        "not_found"
    );
    let start = json!({ "ideaId": idea });
    assert_eq!(
        host.code("crew_idea_start", Some("in-gone-1"), start).await,
        "not_found"
    );
}

#[tokio::test]
async fn reads_need_view_and_changes_need_write_and_a_command_id() {
    let host = host("in-access");
    assert!(matches!(
        ws_requirement("crew_initiative"),
        Requirement::View
    ));
    let commands = ["crew_initiative_set", "crew_look_save", "crew_idea_start"];
    let idempotent = ["crew_look_delete", "crew_idea_answer", "crew_topic_unmute"];
    for request in commands.into_iter().chain(idempotent) {
        assert!(
            matches!(ws_requirement(request), Requirement::Write),
            "{request}"
        );
    }
    for request in commands {
        assert_eq!(
            host.code(request, None, json!({})).await,
            "invalid_command_id"
        );
    }
}

#[tokio::test]
async fn a_view_only_device_changes_nothing() {
    let mut host = host("in-view");
    let access = ConnectionAccess::granted(test_policy([127, 0, 0, 1], false, true));
    let mut conn = ConnState::authenticated(access);
    let exec = KeyedExecutor::new(CancellationToken::new());
    let on = json!({ "memberId": "in-view", "baseRevision": 0, "level": "suggest" });
    let look = json!({ "memberId": "in-view", "source": source() });
    for (request, payload) in [("crew_initiative_set", on), ("crew_look_save", look)] {
        let frame =
            json!({ "id": "r", "type": request, "command_id": request, "payload": payload })
                .to_string();
        assert!(dispatch_connection_text(&frame, &mut conn, &host.env, &exec).await);
        let Some(Outbound::Reply(refused)) = host.out.recv().await else {
            panic!("no reply to {request}");
        };
        assert_eq!(refused.err.unwrap().code, "forbidden", "{request}");
    }
    assert!(host.te.store.initiative_members().unwrap().is_empty());
    assert_eq!(host.view("in-view").await["members"][0]["level"], "quiet");
}

#[tokio::test]
async fn a_watcher_gets_the_state_and_then_each_change() {
    let mut host = host("in-watch");
    let watch = json!({ "watch": "crew", "scope": INITIATIVE_SCOPE });
    host.ok("watch", None, watch).await;
    let Ok(Outbound::Watch(state)) = host.out.try_recv() else {
        panic!("the state comes first");
    };
    let of_member = |view: &Value| {
        let members = view["members"].as_array().unwrap();
        members
            .iter()
            .find(|member| member["memberId"] == "in-watch")
            .cloned()
            .unwrap()
    };
    let quiet = of_member(state.state_value().unwrap());
    assert_eq!(quiet["level"], "quiet");

    tokio::spawn(forward_changes(
        host.service.subscribe(),
        Arc::downgrade(&host.service),
        host.env.relay.clone(),
    ));
    host.idea("in-watch").await;
    let view = host.delta_with("in-watch", "ideas").await;
    assert_eq!(of_member(&view)["level"], "suggest");
    assert!(!lists(&view, "offers", "in-watch"));

    // Answers in the approval ledger change what is offered.
    let hired_at = host.crew.state().member("in-watch").unwrap().created_at;
    for at in hired_at..hired_at + 5 {
        let answered = json!({
            "requestId": format!("in-watch-{at}"), "agentId": "watch-agent",
            "sessionId": "watch-chat", "memberId": "in-watch", "createdAt": at,
            "toolCallId": "call", "kind": "edit", "title": "Edit notes", "toolName": "Edit",
            "options": [{ "kind": "allow_once", "optionId": "once" }],
            "preview": "", "state": "answered", "resolvedAt": at,
            "answer": { "optionId": "once", "at": at, "edited": false },
        });
        let answered = serde_json::from_value(answered).unwrap();
        host.crew.requests.insert(answered).unwrap();
    }
    host.delta_with("in-watch", "offers").await;
}

/// Whether `view` has something of `member` in its list `of`.
fn lists(view: &Value, of: &str, member: &str) -> bool {
    let all = view[of].as_array().unwrap();
    all.iter().any(|one| one["memberId"] == member)
}

impl Host {
    /// The next delta that has something of `member` in its list `of`. Other
    /// tests change the shared crew, which sends deltas of its own.
    async fn delta_with(&mut self, member: &str, of: &str) -> Value {
        for _ in 0..50 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            while let Ok(event) = self.out.try_recv() {
                let Outbound::Watch(delta) = event else {
                    continue;
                };
                let view = delta.delta_value().unwrap();
                if lists(view, of, member) {
                    return view.clone();
                }
            }
        }
        panic!("no delta had {of} of {member}");
    }
}

/// An empty view would say that nobody is on the crew.
#[tokio::test]
async fn a_watch_waits_until_the_members_can_be_read() {
    let mut host = host("in-unread");
    let store = host.te.store.clone();
    let hide = || store.raw_sql("ALTER TABLE crew_initiative RENAME TO unread;");
    let show = || store.raw_sql("ALTER TABLE unread RENAME TO crew_initiative;");
    let watch = || json!({ "watch": "crew", "scope": INITIATIVE_SCOPE });
    hide();
    let refused = host.code("watch", None, watch()).await;
    assert_eq!(refused, "CREW_INITIATIVE_FAILED");
    assert!(host.out.try_recv().is_err(), "no empty view");
    show();
    host.ok("watch", None, watch()).await;
    assert!(matches!(host.out.try_recv(), Ok(Outbound::Watch(_))));

    tokio::spawn(forward_changes(
        host.service.subscribe(),
        Arc::downgrade(&host.service),
        host.env.relay.clone(),
    ));
    tokio::task::yield_now().await;
    tokio::time::pause();
    hide();
    let mut member = crate::crew::test_member("in-unread");
    member.title = "Editor".to_string();
    host.crew.upsert_member(member, None).unwrap();
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    assert!(host.out.try_recv().is_err(), "nothing was read");
    show();
    tokio::time::sleep(LOOKUP_RETRY * 2).await;
    assert!(matches!(host.out.try_recv(), Ok(Outbound::Watch(_))));
}
