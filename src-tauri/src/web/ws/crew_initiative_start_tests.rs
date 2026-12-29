#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What can come between a start and the member's agent: the chat is put in
//! an asking mode first, a person stops it, and an edited message waits.

use std::time::Duration;

use agent_client_protocol::schema::v1::{SessionMode, SessionModeId};

use super::tests::{host_on, Host};
use super::*;
use crate::acp::events::{fan_out, ModeUpdateEvent, EVENT_MODE_UPDATE};
use crate::acp::orchestrator::SubagentApprovals;
use crate::acp::session_persistence::{SessionPersistence, SessionRegistration};
use crate::automation::initiative::{KeptIdea, StartOutcome};
use crate::crew::asking::{CannotAsk, CannotAskWhy};
use crate::crew::follow_up::queue_edit;
use crate::crew::initiative::find_turn;
use crate::crew::requests::{ApprovalRequest, RequestState};

fn agent_of(member: &str) -> AgentId {
    AgentId(format!("{member}-agent"))
}

fn chat_of(member: &str) -> String {
    format!("{member}-chat")
}

fn ideas_of(member: &str) -> String {
    format!("{member}-ideas")
}

/// A member with an idea, whose saved personal chat and saved chat for its own
/// ideas are in `mode` and offer `modes`.
async fn asking(
    dir: &std::path::Path,
    member: &str,
    mode: &str,
    modes: &[&str],
) -> (Host, String, Arc<SessionPersistence>) {
    let history = SessionPersistence::open(dir.join("sessions"))
        .await
        .unwrap();
    let chats = [chat_of(member), ideas_of(member)];
    for chat in &chats {
        let chat = SessionRegistration {
            session_id: chat.clone(),
            runtime_agent_id: Some(agent_of(member).0),
            cwd: dir.to_path_buf(),
            ..Default::default()
        };
        history.register_session(chat).await.unwrap();
    }
    let relay = Arc::new(WsRelaySink::with_persistence(64, history.clone()));
    let acp = Arc::new(AcpManager::with_persistence(
        vec![relay.clone()],
        history.clone(),
    ));
    let host = host_on(member, &acp, &relay);
    let idea = host.idea(member).await;
    host.home_chat(member, &chat_of(member));
    assert_eq!(host.ideas_chat(member), ideas_of(member));
    for chat in &chats {
        let event = ModeUpdateEvent {
            agent_id: agent_of(member),
            session_id: SessionId(chat.clone()),
            current_mode_id: SessionModeId::new(mode),
            available_modes: modes
                .iter()
                .map(|id| SessionMode::new(id.to_string(), id.to_string()))
                .collect(),
        };
        fan_out(acp.sinks(), Some(chat), EVENT_MODE_UPDATE, &event);
    }
    (host, idea, history)
}

#[tokio::test]
async fn an_idea_stopped_before_it_was_sent_starts_again() {
    let dir = tempfile::tempdir().unwrap();
    let modes = ["default", "bypassPermissions"];
    let (host, idea, history) = asking(dir.path(), "in-stop", "bypassPermissions", &modes).await;
    let acp = &host.env.acp;
    let (mut asked, prompts) =
        acp.install_agent_that_never_switches(agent_of("in-stop"), &chat_of("in-stop"));

    let start = json!({ "ideaId": idea, "text": "Answer Sam in Dutch" });
    let (reply, ()) = tokio::join!(
        host.send("crew_idea_start", Some("in-stop-1"), start),
        async {
            let mode = tokio::time::timeout(Duration::from_secs(5), asked.recv()).await;
            assert_eq!(
                mode.expect("the host sets the mode").as_deref(),
                Some("default")
            );
            assert!(acp.starting_turns().stop(&chat_of("in-stop"), None));
        }
    );
    let error = reply.err.unwrap();
    assert_eq!(error.code, "TURN_STOPPED_BEFORE_SENT");
    assert_eq!(error.message, "This was stopped before it was sent.");
    assert_eq!(*prompts.lock(), 0);
    let shown = &host.view("in-stop").await["ideas"][0];
    assert_eq!(shown["state"], "new");
    assert_eq!(shown["text"], "Answer Sam in Dutch");

    // This time nothing holds the turn back.
    let mut member = host.crew.state().member("in-stop").unwrap().clone();
    member.approvals = SubagentApprovals::AllowAll;
    host.crew.upsert_member(member, None).unwrap();
    let prompts = acp.install_approval_test_agent(agent_of("in-stop"), &chat_of("in-stop"));
    let again = json!({ "ideaId": idea });
    let reply = host.send("crew_idea_start", Some("in-stop-2"), again).await;
    assert!(reply.ok, "{reply:?}");
    assert_eq!(host.state(&idea), IdeaState::Started);
    let sent = prompts.lock().clone();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].to_string().contains("Answer Sam in Dutch"));

    let find = |turn: String| find_turn(Some(history.clone()), Some(chat_of("in-stop")), turn);
    assert_eq!(find(format!("idea-{idea}")).await, StartOutcome::NotSent);
    assert_eq!(
        find(format!("idea-{idea}-1")).await,
        StartOutcome::Found(chat_of("in-stop"))
    );
}

#[tokio::test]
async fn a_start_finds_a_turn_that_was_cut_short() {
    let dir = tempfile::tempdir().unwrap();
    let (host, idea, _history) = asking(dir.path(), "in-cut", "default", &["default"]).await;
    let (acp, relay) = (&host.env.acp, &host.env.relay);
    let prompts = acp.install_approval_test_agent(agent_of("in-cut"), &chat_of("in-cut"));
    // The turn was recorded and has no end, and the next host could not read
    // the chat.
    relay.record_user_prompt(
        &chat_of("in-cut"),
        json!({
            "agentId": agent_of("in-cut"),
            "sessionId": chat_of("in-cut"),
            "turnId": format!("idea-{idea}"),
            "content": [{ "type": "text", "text": "Idea · Answer Sam" }],
        }),
    );
    relay.flush_prompt_record(&chat_of("in-cut")).await.unwrap();
    host.service.claim_idea(&idea, None).unwrap();
    host.service
        .end_start(&idea, StartOutcome::Unknown)
        .unwrap();
    assert_eq!(host.state(&idea), IdeaState::New);

    let start = json!({ "ideaId": idea, "text": "Answer Sam in French" });
    let reply = host.send("crew_idea_start", Some("in-cut-1"), start).await;
    assert_eq!(reply.payload.unwrap()["chatId"], chat_of("in-cut"));
    assert!(prompts.lock().is_empty(), "the turn is not sent again");
    let shown = &host.view("in-cut").await["ideas"][0];
    assert_eq!(shown["state"], "started");
    assert_eq!(shown["text"], "Draft an answer to Sam", "what ran");
}

#[tokio::test]
async fn a_person_reads_why_a_member_cannot_ask_first() {
    let dir = tempfile::tempdir().unwrap();
    let modes = ["bypassPermissions"];
    let (host, idea, _history) = asking(dir.path(), "in-cannot", "bypassPermissions", &modes).await;
    let acp = &host.env.acp;
    let prompts = acp.install_approval_test_agent(agent_of("in-cannot"), &chat_of("in-cannot"));
    let why = CannotAsk {
        member: "Member in-cannot".to_string(),
        asks_for: None,
        member_asks: true,
        why: CannotAskWhy::NoAskingMode,
    };
    let sentence = json!({ "memberId": "in-cannot", "text": "Every morning sum up my inbox" });
    for (request, payload) in [
        ("crew_idea_start", json!({ "ideaId": idea })),
        ("crew_routine_ask", sentence),
    ] {
        let refused = host.send(request, Some(request), payload).await;
        let error = refused.err.unwrap();
        assert_eq!(error.code, "CREW_CANNOT_ASK_FIRST", "{request}");
        assert_eq!(error.message, why.to_string(), "{request}");
    }
    assert!(prompts.lock().is_empty());
    assert_eq!(host.state(&idea), IdeaState::New);
}

#[tokio::test]
async fn an_idea_waits_for_the_edited_message_of_its_chat() {
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    let host = host_on("in-edit", &acp, &relay);
    let idea = host.idea("in-edit").await;
    let chat = chat_of("in-edit");
    host.home_chat("in-edit", &chat);
    let requests = &host.crew.requests;
    let asked = ApprovalRequest {
        request_id: "in-edit-request".to_string(),
        agent_id: "in-edit-gone".to_string(),
        session_id: chat.clone(),
        turn_id: None,
        member_id: Some("in-edit".to_string()),
        created_at: host.crew.state().member("in-edit").unwrap().created_at,
        tool_call_id: "call".to_string(),
        kind: Some("other".to_string()),
        title: "Send mail".to_string(),
        tool_name: None,
        mcp_server: None,
        options: vec![json!({ "kind": "reject_once", "optionId": "no" })],
        preview: String::new(),
        draft: None,
        always_asks: None,
        rule_id: None,
        beyond_offer: false,
        found: Default::default(),
        unseen: None,
        state: RequestState::Pending,
        answer: None,
        resolved_at: None,
    };
    requests.insert(asked).unwrap();
    let edit = "Hello Mia, the invoice is attached.";
    requests
        .answer("in-edit-request", Some("no".to_string()), None, Some(edit))
        .unwrap();
    queue_edit(&acp, &relay, &host.crew, &chat);
    // The first try finds no agent; the next one comes 250 ms later.
    tokio::time::sleep(Duration::from_millis(50)).await;
    let prompts = acp.install_approval_test_agent(agent_of("in-edit"), &chat);

    let start = json!({ "ideaId": idea });
    let started = host.send("crew_idea_start", Some("in-edit-1"), start).await;
    assert!(started.ok, "{started:?}");
    let sent = prompts.lock().clone();
    assert_eq!(sent.len(), 2);
    assert!(sent[0].to_string().contains(edit), "{sent:?}");
    assert!(sent[1].to_string().contains("Idea · Answer Sam"));
}

/// Sending it could run it twice.
#[tokio::test]
async fn an_idea_is_not_sent_while_nobody_can_read_whether_it_ran() {
    let dir = tempfile::tempdir().unwrap();
    let (host, idea, history) = asking(dir.path(), "in-unread", "default", &["default"]).await;
    let chat = chat_of("in-unread");
    let prompts = host
        .env
        .acp
        .install_approval_test_agent(agent_of("in-unread"), &chat);
    host.service.claim_idea(&idea, None).unwrap();
    host.service
        .end_start(&idea, StartOutcome::Unknown)
        .unwrap();
    let key = history.metadata(&chat).unwrap().storage_key;
    let log = history.root().join(key).join("tool-calls.jsonl");
    let away = log.with_extension("away");
    std::fs::rename(&log, &away).unwrap();

    let start = json!({ "ideaId": idea, "text": "Answer Sam in French" });
    let refused = host
        .send("crew_idea_start", Some("in-unread-1"), start)
        .await;
    assert_eq!(refused.err.unwrap().code, "CREW_CHAT_FAILED");
    assert!(prompts.lock().is_empty());
    let waits = host.service.engine().store().idea(&idea).unwrap().unwrap();
    assert_eq!(waits.state, IdeaState::New);
    let maybe_sent = Some(("Draft an answer to Sam".to_string(), false));
    assert_eq!(waits.body.maybe_sent, maybe_sent);

    // The chat can be read again, and holds no such turn.
    std::fs::rename(&away, &log).unwrap();
    let start = json!({ "ideaId": idea });
    let started = host
        .send("crew_idea_start", Some("in-unread-2"), start)
        .await;
    assert!(started.ok, "{started:?}");
    assert_eq!(prompts.lock().len(), 1);
}

impl Host {
    /// Lets `member` act by one rule, and gives it `idea` to start.
    async fn acts_on(&self, member: &str, idea: &str) {
        let rule = self.rule(member, "Edit");
        self.set_level(member, "act").await;
        let named = KeptIdea {
            id: idea.to_string(),
            rules: vec![rule],
        };
        self.acts(member, vec![named]).await;
    }

    fn refusals(&self, member: &str) -> u32 {
        let hire = hired(&self.crew, &MemberId::parse(member).unwrap()).unwrap();
        let stored = self.service.engine().store().initiative(&hire);
        stored.unwrap().act_refusals
    }
}

#[tokio::test]
async fn an_idea_a_member_starts_runs_in_a_turn_that_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let (host, idea, history) = asking(dir.path(), "in-act", "default", &["default"]).await;
    let acp = &host.env.acp;
    let prompts = acp.install_approval_test_agent(agent_of("in-act"), &ideas_of("in-act"));
    host.acts_on("in-act", &idea).await;
    assert_eq!(host.state(&idea), IdeaState::Started);
    assert_eq!(prompts.lock().len(), 1);
    let chat = Some(ideas_of("in-act"));
    assert_eq!(
        find_turn(Some(history), chat, format!("idea-{idea}-self")).await,
        StartOutcome::Found(ideas_of("in-act"))
    );
}

#[tokio::test]
async fn a_member_that_is_stopped_or_cannot_ask_leaves_its_idea_to_the_person() {
    let dir = tempfile::tempdir().unwrap();
    let modes = ["default", "bypassPermissions"];
    let member = "in-act-stop";
    let (host, idea, _history) = asking(dir.path(), member, "bypassPermissions", &modes).await;
    let acp = &host.env.acp;
    let (mut asked, prompts) =
        acp.install_agent_that_never_switches(agent_of(member), &ideas_of(member));
    tokio::join!(host.acts_on(member, &idea), async {
        let mode = tokio::time::timeout(Duration::from_secs(5), asked.recv()).await;
        assert!(mode.expect("the host sets the mode").is_some());
        assert!(acp.starting_turns().stop(&ideas_of(member), None));
    });
    assert_eq!((host.state(&idea), *prompts.lock()), (IdeaState::New, 0));
    let shown = &host.view(member).await["ideas"][0];
    assert!(shown.get("byMember").is_none());
    assert_eq!(host.refusals(member), 1, "a stop is a no");

    let dir = tempfile::tempdir().unwrap();
    let (member, modes) = ("in-act-cannot", ["bypassPermissions"]);
    let (host, idea, _history) = asking(dir.path(), member, "bypassPermissions", &modes).await;
    let acp = &host.env.acp;
    let prompts = acp.install_approval_test_agent(agent_of(member), &ideas_of(member));
    host.acts_on(member, &idea).await;
    assert!(prompts.lock().is_empty());
    assert_eq!(host.state(&idea), IdeaState::New);
    assert_eq!(host.refusals(member), 0);
}

/// Opening the chat can take long, and a person may change their mind then.
#[tokio::test]
async fn a_member_that_may_not_act_any_more_leaves_the_idea_it_claimed() {
    let dir = tempfile::tempdir().unwrap();
    let member = "in-act-late";
    let (host, idea, _history) = asking(dir.path(), member, "default", &["default"]).await;
    let acp = &host.env.acp;
    let prompts = acp.install_approval_test_agent(agent_of(member), &ideas_of(member));
    host.set_level(member, "act").await;
    let claimed = host.service.claim_act(&idea).unwrap().unwrap();
    host.set_level(member, "suggest").await;
    let idea_host = IdeaHost {
        acp: Arc::clone(acp),
        relay: Arc::clone(&host.env.relay),
        crew: Arc::clone(&host.crew),
        service: Arc::clone(&host.service),
        busy_wait: Duration::ZERO,
    };
    let sent = crate::crew::initiative::send_idea(
        &idea_host,
        claimed,
        crate::web::prompt_turn::TurnOrigin::Host,
    )
    .await;
    let why = StartError::Unavailable("not_wanted_any_more");
    assert_eq!(sent.err(), Some(why));
    assert!(prompts.lock().is_empty());
    assert_eq!(host.state(&idea), IdeaState::New);
}

/// Setting the mode, or opening the chat again, comes after the first check.
#[tokio::test]
async fn a_change_while_the_chat_gets_ready_takes_the_start_back() {
    let modes = ["default", "bypassPermissions"];
    for (member, change) in [
        ("in-act-same", "none"),
        ("in-act-lowered", "suggest"),
        ("in-act-paused", "pause"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (host, idea, _history) = asking(dir.path(), member, "bypassPermissions", &modes).await;
        let (service, crew) = (Arc::clone(&host.service), Arc::clone(&host.crew));
        let on_switch = move || {
            if change == "pause" {
                let mut stored = crew.state().member(member).unwrap().clone();
                stored.paused = true;
                crew.upsert_member(stored, None).unwrap();
            }
            if change == "suggest" {
                let hire = hired(&crew, &MemberId::parse(member).unwrap()).unwrap();
                let stored = service.engine().store().initiative(&hire).unwrap();
                let lower = SettingsChange {
                    level: Some(Level::Suggest),
                    ..SettingsChange::default()
                };
                let saved = service.set_initiative(&hire, stored.revision, lower);
                saved.unwrap();
            }
            Ok(Vec::new())
        };
        let acp = &host.env.acp;
        let (agent, chat) = (agent_of(member), ideas_of(member));
        let prompts = acp.install_agent_that_tells_of_switches(agent, &chat, on_switch);
        host.acts_on(member, &idea).await;
        let (sent, state) = match change {
            "none" => (1, IdeaState::Started),
            _ => (0, IdeaState::New),
        };
        assert_eq!(prompts.lock().len(), sent, "{member}");
        assert_eq!(host.state(&idea), state, "{member}");
        assert_eq!(host.refusals(member), 0, "{member}: nobody said no to it");
    }
}

/// The host stopped between the claim and the end of the member's own start.
#[tokio::test]
async fn a_person_finds_the_turn_a_member_began_or_starts_one_of_their_own() {
    // Before the update such a turn ran in the personal chat.
    for (member, ran_in) in [
        ("in-act-ran", Some(ideas_of("in-act-ran"))),
        ("in-act-ran-once", Some(chat_of("in-act-ran-once"))),
        ("in-act-lost", None),
    ] {
        let ran = ran_in.is_some();
        let dir = tempfile::tempdir().unwrap();
        let (host, idea, history) = asking(dir.path(), member, "default", &["default"]).await;
        let (acp, relay) = (&host.env.acp, &host.env.relay);
        let prompts = acp.install_approval_test_agent(agent_of(member), &chat_of(member));
        host.set_level(member, "act").await;
        assert!(host.service.claim_act(&idea).unwrap().is_some());
        let own_turn = format!("idea-{idea}-self");
        if let Some(chat) = &ran_in {
            relay.record_user_prompt(
                chat,
                json!({
                    "agentId": agent_of(member),
                    "sessionId": chat,
                    "turnId": own_turn,
                    "content": [{ "type": "text", "text": "Idea · Answer Sam" }],
                }),
            );
            relay.flush_prompt_record(chat).await.unwrap();
        }
        host.service
            .end_start(&idea, StartOutcome::Unknown)
            .unwrap();

        let start = json!({ "ideaId": idea });
        let reply = host.send("crew_idea_start", Some(member), start).await;
        assert!(reply.ok, "{reply:?}");
        // A new turn goes where the person can answer.
        let chat = ran_in.clone().unwrap_or_else(|| chat_of(member));
        assert_eq!(reply.payload.unwrap()["chatId"], chat, "{member}");
        assert_eq!(prompts.lock().len(), usize::from(!ran), "{member}");
        let shown = &host.view(member).await["ideas"][0];
        assert_eq!(shown["state"], "started");
        assert_eq!(shown["byMember"] == true, ran, "{member}");
        let chats = [chat_of(member), ideas_of(member)];
        let theirs = find_turn(Some(history), chats, format!("idea-{idea}"));
        assert_eq!(theirs.await == StartOutcome::NotSent, ran, "{member}");
    }
}
