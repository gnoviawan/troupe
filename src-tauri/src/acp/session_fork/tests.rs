use agent_client_protocol::v1::schema::{ContentBlock, TextContent};
use serde_json::{json, Value};

use super::*;
use crate::acp::claude_agent::LaunchChat;
use crate::acp::claude_limit::real_loop_tests::{texts, Host, PROJECT};
use crate::acp::manager::{ConfigOptionValue, SessionCreationContext};
use crate::acp::session_persistence::{PersistedSessionStatus, SessionRegistration};
use crate::acp::{AgentId, SignInCheck, SpawnScope};
use crate::web::prompt_turn::{run_prompt_turn, PromptTurnRequest, TurnOrigin};

/// A Claude adapter that keeps its transcripts on disk. `MOCK_FORK` picks
/// what it offers or how a fork fails. A prompt `hang` never ends.
const MOCK: &str = r##"
import json, os, sys, uuid

here = os.path.dirname(__file__)
mode = os.environ.get("MOCK_FORK", "")
models = {}
cursors = False

def send(obj):
    sys.stdout.write(json.dumps(dict(obj, jsonrpc="2.0")) + "\n")
    sys.stdout.flush()

def ok(result):
    send({"id": rid, "result": result})

def fail(code):
    send({"id": rid, "error": {"code": code, "message": "mock failure"}})

def chunk(sid, kind, mid, text):
    update(sid, {"sessionUpdate": kind, "messageId": mid, "content": {"type": "text", "text": text}})

def update(sid, body):
    send({"method": "session/update", "params": {"sessionId": sid, "update": body}})

def path(sid):
    return os.path.join(here, sid + ".json")

def load(sid):
    with open(path(sid)) as f:
        return json.load(f)

def save(sid, turns):
    with open(path(sid), "w") as f:
        json.dump(turns, f)

def controls(sid):
    return {"configOptions": [{"id": "model", "name": "Model", "category": "model", "type": "select",
        "currentValue": models.get(sid, "sonnet"),
        "options": [{"value": v, "name": v} for v in ("sonnet", "opus")]}]}

for line in sys.stdin:
    msg = json.loads(line)
    method, rid, params = msg.get("method"), msg.get("id"), msg.get("params") or {}
    sid = params.get("sessionId")
    with open(os.path.join(here, "requests"), "a") as f:
        f.write(json.dumps({"method": method, "params": params, "msg": msg,
                            "dir": os.environ.get("CLAUDE_CONFIG_DIR")}) + "\n")
    if method == "initialize":
        cursors = "cursors" in params.get("clientCapabilities", {}).get("session", {})
        caps = {"close": {}, "resume": {}, "delete": {}}
        if mode != "none":
            caps["fork"] = {}
        result = {"protocolVersion": 1, "authMethods": [],
                  "agentInfo": {"name": "@agentclientprotocol/claude-agent-acp", "version": "1"},
                  "agentCapabilities": {"loadSession": True, "sessionCapabilities": caps}}
        if mode != "whole":
            result["_meta"] = {"sessionRead": {"supported": True}}
        ok(result)
    elif method == "session/new":
        sid = str(uuid.uuid4())
        save(sid, [])
        ok(dict(controls(sid), sessionId=sid))
    elif method == "session/resume":
        ok(controls(sid))
    elif method == "session/set_config_option":
        models[sid] = params["value"]
        ok(controls(sid))
    elif method == "session/prompt":
        text = params["prompt"][0]["text"]
        if text == "hang":
            continue
        turns = load(sid)
        reply = "msg_" + uuid.uuid4().hex
        if not text.startswith("/"):
            turns.append({"id": str(uuid.uuid4()), "text": text, "reply": reply})
            save(sid, turns)
        chunk(sid, "agent_message_chunk", reply, "re: " + text)
        ok({"stopReason": "end_turn"})
    elif method == "_session/read":
        for n, turn in enumerate(load(sid)):
            chunk(sid, "user_message_chunk", turn["id"], turn["text"])
            if n and cursors:
                update(sid, {"sessionUpdate": "cursor_update", "cursorId": "before:" + turn["id"],
                    "capabilities": {"fork": {}},
                    "anchor": {"type": "user_message", "messageId": turn["id"], "position": "before"}})
            chunk(sid, "agent_message_chunk", turn["reply"], "re: " + turn["text"])
        ok({})
    elif method == "session/fork":
        if mode == "gone":
            fail(-32002)
        elif mode == "dies":
            sys.exit(1)
        else:
            send({"id": "ask", "method": "fs/read_text_file", "params": {}})
            turns = load(sid)
            cursor = params.get("cursorId")
            if cursor:
                turns = turns[:["before:" + t["id"] for t in turns].index(cursor)]
            fork = str(uuid.uuid4())
            save(fork, [dict(t, id=str(uuid.uuid4())) for t in turns])
            ok({"sessionId": fork})
    elif method == "session/delete":
        os.remove(path(sid))
        ok({})
    elif method and rid is not None:
        ok({})
"##;

pub(crate) async fn host() -> Option<Host> {
    let host = Host::start(&[("default", 0.0), ("Work", 0.0)], "default").await?;
    std::fs::write(
        std::path::Path::new(&host.cwd()).join("mock_agent.py"),
        MOCK,
    )
    .unwrap();
    Some(host)
}

/// What the shared spawn path saves; this fixture has no automation service.
fn remember_agent(host: &Host) {
    use crate::automation::agents::{AgentRegistry, FILE_NAME};
    AgentRegistry::open(host.state().join(FILE_NAME)).record(&host.mock_agent_config(&[]));
}

/// What the mock adapters were sent, in order.
pub(crate) fn requests(host: &Host, method: &str) -> Vec<Value> {
    let file = std::path::Path::new(&host.cwd()).join("requests");
    std::fs::read_to_string(file)
        .unwrap_or_default()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|request| request["method"].as_str().unwrap_or_default() == method)
        .collect()
}

fn transcript(host: &Host, chat: &str) -> Option<Vec<String>> {
    let file = std::path::Path::new(&host.cwd()).join(format!("{chat}.json"));
    let turns: Vec<Value> = serde_json::from_slice(&std::fs::read(file).ok()?).unwrap();
    Some(
        turns
            .iter()
            .map(|t| t["text"].as_str().unwrap().to_string())
            .collect(),
    )
}

async fn say(host: &Host, agent: &AgentId, chat: &SessionId, text: &str) {
    let blocks = vec![ContentBlock::Text(TextContent::new(text))];
    let request = PromptTurnRequest {
        agent_id: agent.clone(),
        session_id: chat.clone(),
        content: blocks.clone(),
        record_content: blocks,
        turn_id: Some(text.to_string()),
        origin: TurnOrigin::User,
    };
    run_prompt_turn(&host.acp, &host.relay, request)
        .await
        .unwrap();
}

pub(crate) async fn chat(host: &Host, mode: &str, said: &[&str]) -> (AgentId, SessionId) {
    let chat = host.open_chat_with(&[("MOCK_FORK", mode)]).await;
    for text in said {
        say(host, &chat.agent_id, &chat.session_id, text).await;
    }
    (chat.agent_id, chat.session_id)
}

fn request(chat: &SessionId, before: Option<&str>) -> ForkRequest {
    ForkRequest {
        session_id: chat.0.clone(),
        before_message_id: before.map(|text| format!("turn:{text}")),
        command_id: None,
    }
}

async fn fork(
    host: &Host,
    chat: &SessionId,
    before: Option<&str>,
) -> Result<SessionMetadata, ForkError> {
    fork_session(&host.acp, &host.persistence, request(chat, before), || {
        Ok(())
    })
    .await
}

async fn said(host: &Host, chat: &str) -> Vec<String> {
    let log = host.log_until(&SessionId(chat.into()), |_| true).await;
    texts(&log, "user_prompt")
        .into_iter()
        .map(str::to_owned)
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_fork_before_a_message_keeps_what_came_before_and_goes_on() {
    let Some(host) = host().await else { return };
    let (agent, source) = chat(&host, "", &["one", "/usage", "two", "three"]).await;
    let opus = ConfigOptionValue::from_json(&json!("opus")).unwrap();
    host.acp
        .set_config_option(&agent, source.clone(), "model".into(), opus)
        .await
        .unwrap();

    let mut asked = request(&source, Some("three"));
    asked.command_id = Some("cmd-1".into());
    let made = fork_session(&host.acp, &host.persistence, asked, || Ok(()))
        .await
        .unwrap();
    let id = SessionId(made.session_id.clone());
    assert_eq!(made.status, PersistedSessionStatus::Closed);
    assert_eq!(made.project_id.as_deref(), Some(PROJECT));
    assert_eq!(made.command_id.as_deref(), Some("cmd-1"));
    assert_eq!(made.model_id.as_deref(), Some("opus"));
    assert_eq!(said(&host, &id.0).await, ["one", "/usage", "two"]);
    assert_eq!(transcript(&host, &id.0).unwrap(), ["one", "two"]);
    assert_eq!(
        said(&host, &source.0).await.len(),
        4,
        "the source is untouched"
    );
    let sent = &requests(&host, "session/fork")[0]["params"];
    assert_eq!(
        sent["_meta"]["claudeCode"]["options"]["settings"]["disableAllHooks"],
        true
    );
    assert_eq!(
        requests(&host, "session/close")[0]["params"]["sessionId"],
        id.0.as_str()
    );
    assert_eq!(requests(&host, "")[0]["msg"]["error"]["code"], -32601);

    // A fork of the fork finds its messages by the same ids.
    let again = fork(&host, &id, Some("two")).await.unwrap();
    assert_eq!(transcript(&host, &again.session_id).unwrap(), ["one"]);
    assert_eq!(said(&host, &again.session_id).await, ["one", "/usage"]);

    let opened = host
        .acp
        .resume_session(&agent, id.clone(), host.cwd(), vec![], Some(vec![]))
        .await
        .unwrap();
    assert_eq!(json!(opened.config_options)[0]["currentValue"], "opus");
    say(&host, &agent, &id, "other").await;
    let log = host
        .log_until(&id, |log| {
            texts(log, "message_chunk").contains(&"re: other")
        })
        .await;
    assert_eq!(
        texts(&log, "user_prompt"),
        ["one", "/usage", "two", "other"]
    );
    host.acp.kill_all().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_whole_fork_waits_for_the_reply_and_works_on_a_stopped_chat() {
    let Some(host) = host().await else { return };
    let (agent, source) = chat(&host, "", &["one", "two"]).await;
    host.prompt_and_leave(&agent, &source, "hang");
    host.log_until(&source, |log| texts(log, "user_prompt").contains(&"hang"))
        .await;
    assert_eq!(
        fork(&host, &source, None).await.unwrap_err(),
        ForkError::Busy(BUSY)
    );
    let early = fork(&host, &source, Some("two")).await.unwrap();
    assert_eq!(said(&host, &early.session_id).await, ["one"]);
    host.acp.kill(&agent).await.unwrap();
    remember_agent(&host);

    let whole = fork(&host, &source, None).await.unwrap();
    assert_eq!(said(&host, &whole.session_id).await, ["one", "two", "hang"]);
    let log = host.log_until(&SessionId(whole.session_id), |_| true).await;
    assert_eq!(log.last().unwrap().0, "prompt_complete");
    assert!(requests(&host, "session/fork")[1]["params"]
        .get("cursorId")
        .is_none());
    assert_eq!(
        requests(&host, "_session/read").len(),
        1,
        "a whole fork needs no cursors"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_from_before_a_restart_forks_with_the_known_agent() {
    let Some(host) = host().await else { return };
    let (agent, source) = chat(&host, "", &["one"]).await;
    host.acp
        .close_session(&agent, source.clone())
        .await
        .unwrap();
    host.acp.kill(&agent).await.unwrap();
    assert_eq!(
        fork(&host, &source, None).await.unwrap_err(),
        ForkError::Refused("Open this chat once, then fork it.")
    );
    remember_agent(&host);
    let made = fork(&host, &source, None).await.unwrap();
    assert_eq!(said(&host, &made.session_id).await, ["one"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_fork_runs_on_the_account_of_its_source() {
    let Some(host) = host().await else { return };
    let work = host.accounts["Work"].clone();
    let scope = SpawnScope {
        project_id: Some(PROJECT.into()),
        chat: LaunchChat::New {
            account_id: work.clone(),
        },
    };
    let spawned = host
        .acp
        .spawn_with_command_id(host.mock_agent_config(&[]), None, scope)
        .await
        .unwrap();
    let caps = json!(spawned.capabilities);
    assert_eq!(
        caps["_meta"]["troupe/fork"],
        json!({ "supported": true, "atMessage": true })
    );
    let context = SessionCreationContext {
        project_id: Some(PROJECT.into()),
        ..Default::default()
    };
    let source = host
        .acp
        .new_session_with_context(&spawned.agent_id, host.cwd(), vec![], context)
        .await
        .unwrap()
        .session_id;
    let claude = host.acp.claude_agent();
    claude
        .set_chat_account(PROJECT, &source.0, Some(&work), None, SignInCheck::Skip)
        .await
        .unwrap();
    say(&host, &spawned.agent_id, &source, "one").await;

    let made = fork(&host, &source, None).await.unwrap();
    let profiles = claude.profile_list().await.unwrap();
    assert_eq!(
        profiles.account_for(Some(PROJECT), Some(&made.session_id)),
        work
    );
    let dir = requests(&host, "session/fork")[0]["dir"].clone();
    assert!(dir.is_string());
    assert_eq!(dir, requests(&host, "session/new")[0]["dir"]);
    host.acp.kill_all().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_cannot_be_forked_is_refused_and_leaves_nothing() {
    let Some(host) = host().await else { return };
    let refused = |result: Result<SessionMetadata, ForkError>| match result {
        Err(ForkError::Refused(why)) => why,
        other => panic!("{other:?}"),
    };
    let (_, source) = chat(&host, "", &["one", "/usage", "two"]).await;
    assert_eq!(refused(fork(&host, &source, Some("one")).await), FIRST);
    assert!(refused(fork(&host, &source, Some("/usage")).await).contains("did not keep"));
    assert!(matches!(
        fork(&host, &source, Some("nope")).await,
        Err(ForkError::NotFound(_))
    ));
    assert!(matches!(
        fork(&host, &SessionId("nope".into()), None).await,
        Err(ForkError::NotFound(_))
    ));
    let slot = Slot::claim(&source.0).unwrap();
    assert!(matches!(
        fork(&host, &source, None).await,
        Err(ForkError::Busy(_))
    ));
    drop(slot);

    let unwanted = fork_session(&host.acp, &host.persistence, request(&source, None), || {
        Err(ForkError::Busy("left"))
    })
    .await;
    assert_eq!(unwanted.unwrap_err(), ForkError::Busy("left"));
    let dropped = requests(&host, "session/delete")[0]["params"]["sessionId"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(transcript(&host, &dropped), None);

    let (_, old) = chat(&host, "none", &["one"]).await;
    assert_eq!(refused(fork(&host, &old, None).await), NO_FORK);
    let (_, whole) = chat(&host, "whole", &["one", "two"]).await;
    assert_eq!(refused(fork(&host, &whole, Some("two")).await), NO_CURSOR);
    let (_, gone) = chat(&host, "gone", &["one"]).await;
    assert!(refused(fork(&host, &gone, None).await).contains("no longer has"));
    let (_, dies) = chat(&host, "dies", &["one"]).await;
    assert!(matches!(
        fork(&host, &dies, None).await,
        Err(ForkError::Failed(_))
    ));
    assert_eq!(host.persistence.list_sessions().len(), 5);

    for (id, project) in [("bare", None), ("empty", Some(PROJECT.to_string()))] {
        let registration = SessionRegistration {
            session_id: id.into(),
            project_id: project,
            cwd: host.cwd().into(),
            ..Default::default()
        };
        host.persistence
            .register_session(registration)
            .await
            .unwrap();
        refused(fork(&host, &SessionId(id.into()), None).await);
    }
    let mut found = host.persistence.metadata(&source.0).unwrap();
    found.discovered = true;
    assert!(check_source(&found).is_err());
    found.discovered = false;
    found.kind = SessionKind::Quick;
    assert!(check_source(&found).is_err(), "a crew chat");
    found.quick_chat_id = Some("q".into());
    assert!(check_source(&found).is_ok());
    found.cwd = format!("{}/missing", host.cwd());
    assert!(check_source(&found).is_err());
    host.acp.kill_all().await;
}

/// Each agent has its own way to fork, and a fork would be a chat of nobody in
/// which the member's rules do not count.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_chat_of_a_crew_member_is_forked_on_any_agent() {
    const NO: &str = "A crew member's chat cannot be forked.";
    let refused = |result: Result<SessionMetadata, ForkError>| match result {
        Err(ForkError::Refused(reason)) => reason,
        other => panic!("not refused: {:?}", other.err()),
    };
    let Some(host) = host().await else { return };
    let crew = crate::crew::installed_for_test();
    for agent in ["codex-acp", "opencode", "antigravity-acp", "pi-acp"] {
        let own = format!("fork-own-{agent}");
        let group = format!("fork-group-{agent}");
        let plain = format!("fork-plain-{agent}");
        for id in [&own, &group, &plain] {
            let registration = SessionRegistration {
                session_id: id.clone(),
                stable_agent_namespace: Some(format!("config:acp-registry:{agent}")),
                project_id: Some(PROJECT.to_string()),
                cwd: host.cwd().into(),
                ..Default::default()
            };
            host.persistence
                .register_session(registration)
                .await
                .unwrap();
        }
        let mut member = crate::crew::test_member(&own);
        member.brain.agent_id = agent.into();
        member.approvals = crate::acp::orchestrator::SubagentApprovals::AllowAll;
        let view = crew.upsert_member(member, None).unwrap();
        let hire = view.state.member(&own).unwrap().created_at;
        let member = crate::crew::MemberId::parse(&own).unwrap();
        crew.set_member_chat(&member, hire, Some(&own)).unwrap();
        crate::crew::place::test_place_chat(&format!("fork-raka-{agent}"), &group);

        for before in [None, Some("two")] {
            for chat in [&own, &group] {
                let answer = fork(&host, &SessionId(chat.clone()), before).await;
                assert_eq!(refused(answer), NO, "{chat}");
            }
            let answer = fork(&host, &SessionId(plain.clone()), before).await;
            assert_ne!(refused(answer), NO, "{plain}");
        }
    }
    assert!(requests(&host, "initialize").is_empty());
    host.acp.kill_all().await;
}
