use agent_client_protocol::schema::v1::{ContentBlock, TextContent};
use serde_json::{json, Value};

use super::{value_to_set, with_approval_of};
use crate::acp::claude_limit::real_loop_tests::{
    actions, eventually, has_config_dir_chunk, texts, Host, OpenChat,
};
use crate::acp::config::{AgentId, SessionId};
use crate::acp::manager::ConfigOptionValue;

const EFFORT: (&str, &str) = ("MOCK_EFFORT", "medium;low,medium,high");

async fn set_effort(host: &Host, agent: &AgentId, chat: &SessionId, value: &str) {
    let value = ConfigOptionValue::Text(value.to_string());
    host.acp
        .set_config_option(agent, chat.clone(), "effort".to_string(), value)
        .await
        .expect("the agent takes the effort");
}

/// What the agent runs with, asked of the agent itself.
async fn effort_in_use(host: &Host, agent: &AgentId, chat: &SessionId) -> String {
    let count = |records: &[(String, Value)]| {
        let chunks = texts(records, "message_chunk");
        chunks
            .iter()
            .filter(|text| text.starts_with("effort="))
            .count()
    };
    let before = count(&host.log_until(chat, |_| true).await);
    host.prompt(agent, chat, "effort").await;
    let records = host
        .log_until(chat, |records| count(records) > before)
        .await;
    texts(&records, "message_chunk")
        .into_iter()
        .rfind(|text| text.starts_with("effort="))
        .unwrap()
        .to_string()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_reopened_on_a_new_agent_keeps_its_effort() {
    let Some(host) = Host::start(&[("default", 0.0)], "default").await else {
        return;
    };
    let OpenChat {
        agent_id: old,
        session_id: chat,
    } = host.open_chat_with(&[EFFORT]).await;
    set_effort(&host, &old, &chat, "high").await;
    assert_eq!(effort_in_use(&host, &old, &chat).await, "effort=high");
    host.acp.reap_agent(&old).await.unwrap();

    let new = host.spawn_agent(&[EFFORT]).await;
    let outcome = host
        .acp
        .resume_session(&new, chat.clone(), host.cwd(), Vec::new(), None)
        .await
        .expect("the chat reopens");
    let options = json!(outcome.config_options);
    assert_eq!(options[0]["currentValue"], "high", "the client is told so");
    assert_eq!(effort_in_use(&host, &new, &chat).await, "effort=high");
    let _ = host.acp.kill(&new).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reopen_reports_the_effort_the_agent_kept_when_it_refuses_the_saved_one() {
    let Some(host) = Host::start(&[("default", 0.0)], "default").await else {
        return;
    };
    let OpenChat {
        agent_id: old,
        session_id: chat,
    } = host.open_chat_with(&[EFFORT]).await;
    set_effort(&host, &old, &chat, "high").await;
    host.log_until(&chat, |records| {
        records
            .iter()
            .any(|(kind, _)| kind == "config_options_update")
    })
    .await;
    host.acp.reap_agent(&old).await.unwrap();

    let new = host.spawn_agent(&[EFFORT, ("MOCK_EFFORT_FAIL", "1")]).await;
    let outcome = host
        .acp
        .resume_session(&new, chat.clone(), host.cwd(), Vec::new(), None)
        .await
        .expect("the chat reopens all the same");
    assert_eq!(json!(outcome.config_options)[0]["currentValue"], "medium");
    let _ = host.acp.kill(&new).await;
}

/// The host continues the chat itself: no client could restore it in time.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_the_host_moves_to_another_account_continues_at_its_effort() {
    let usage = [("default", 90.0), ("Work", 100.0), ("Spare", 10.0)];
    let Some(host) = Host::start(&usage, "Work").await else {
        return;
    };
    let OpenChat {
        agent_id: old,
        session_id: chat,
    } = host.open_chat_with(&[EFFORT]).await;
    set_effort(&host, &old, &chat, "high").await;
    host.prompt_and_leave(&old, &chat, "limit:4102444800");

    let records = host.log_until(&chat, has_config_dir_chunk).await;
    assert_eq!(actions(&records)[0]["action"], "switched");
    let notice = records
        .iter()
        .rposition(|(kind, _)| kind == "user_prompt")
        .unwrap();
    let new = host.acp.list_agents()[0].clone();
    assert_ne!(new, old);
    let last_options = records[..notice]
        .iter()
        .rfind(|(kind, payload)| {
            kind == "config_options_update" && payload["agentId"] == json!(new.0)
        })
        .map(|(_, payload)| payload["configOptions"][0]["currentValue"].clone());
    assert_eq!(last_options, Some(json!("high")), "set before the notice");
    assert_eq!(effort_in_use(&host, &new, &chat).await, "effort=high");
    let _ = host.acp.kill(&new).await;
}

/// A prompt right after the agent opened the chat, while it still takes the
/// saved effort, must not run before that.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_prompt_during_the_restore_waits_for_it() {
    let Some(host) = Host::start(&[("default", 0.0)], "default").await else {
        return;
    };
    let OpenChat {
        agent_id: old,
        session_id: chat,
    } = host.open_chat_with(&[EFFORT]).await;
    set_effort(&host, &old, &chat, "high").await;
    host.acp.reap_agent(&old).await.unwrap();
    let new = host
        .spawn_agent(&[EFFORT, ("MOCK_EFFORT_DELAY", "2")])
        .await;

    let (acp, agent, session, cwd) = (host.acp.clone(), new.clone(), chat.clone(), host.cwd());
    let reopen = tokio::spawn(async move {
        acp.resume_session(&agent, session, cwd, Vec::new(), None)
            .await
    });
    eventually("the agent has the chat", || async {
        (host.acp.owns_session(&new, chat.clone()).await == Ok(true)).then_some(())
    })
    .await;
    let started = eventually("the prompt is accepted", || async {
        let text = TextContent::new("ok");
        let content = vec![ContentBlock::Text(text)];
        let prompt = host
            .acp
            .start_prompt(&new, chat.clone(), content, None, None);
        match prompt.await {
            Ok(started) => Some(started),
            Err(error) => {
                assert!(error.contains("ACP_TURN_IN_PROGRESS"), "{error}");
                None
            }
        }
    })
    .await;
    let records = host.log_until(&chat, |_| true).await;
    let restored = records.iter().any(|(kind, payload)| {
        kind == "config_options_update"
            && payload["agentId"] == json!(new.0)
            && payload["configOptions"][0]["currentValue"] == "high"
    });
    assert!(restored, "accepted only once the effort is back");
    host.acp.wait_prompt(started).await.unwrap();
    reopen.await.unwrap().unwrap();
    let _ = host.acp.kill(&new).await;
}

#[test]
fn only_an_offered_value_that_does_not_loosen_when_the_agent_asks_is_set() {
    let option = |id: &str, category: &str, value: Value| {
        json!({"id": id, "category": category, "currentValue": value, "options": [
            {"value": "a"}, {"name": "More", "options": [{"value": "b"}]},
        ]})
    };
    let set = |saved: Value, now: Value| value_to_set(&saved, &json!([now])).map(|(_, v)| v);
    let effort = |value: &str| option("effort", "thought_level", json!(value));

    assert_eq!(set(effort("b"), effort("a")), Some(json!("b")));
    assert_eq!(set(effort("a"), effort("a")), None);
    assert_eq!(set(effort("gone"), effort("a")), None);
    assert_eq!(set(effort("b"), option("other", "", json!("a"))), None);
    let mode = |value: &str| option("mode", "mode", json!(value));
    assert_eq!(set(mode("b"), mode("a")), None);
    for id in ["mode", "Mode"] {
        let bare = |value: &str| option(id, "", json!(value));
        assert_eq!(set(bare("b"), bare("a")), None, "{id} with no category");
    }
    let approve = |value: bool| option("auto_approve", "", json!(value));
    assert_eq!(set(approve(true), approve(false)), None);
    assert_eq!(set(approve(false), approve(true)), Some(json!(false)));
    let policy = |value: &str, now: &str| {
        let offered = json!([{"value": value}, {"value": now}]);
        let option = |value: &str| json!({"id": "approval_policy", "currentValue": value, "options": offered});
        set(option(value), option(now)).is_some()
    };
    assert!(policy("untrusted", "never") && policy("on-failure", "never"));
    assert!(policy("untrusted", "new-one"), "nothing asks more");
    assert!(!policy("never", "untrusted") && !policy("new-one", "never"));
    assert!(!policy("on-failure", "new-one"), "which may ask more");
    let fast = |value: bool| option("fast", "", json!(value));
    assert_eq!(set(fast(true), fast(false)), Some(json!(true)));
}

/// Only a difference there is news. The rest stays as recorded, also the mode,
/// which the agent starts anew in one of its own.
#[test]
fn a_reopened_agent_is_recorded_with_its_own_approval_options() {
    let options = |mode: &str, effort: &str, approve: Option<bool>| {
        let mut options = vec![
            json!({"id": "mode", "category": "mode", "currentValue": mode}),
            json!({"id": "effort", "currentValue": effort}),
        ];
        options.extend(approve.map(|on| json!({"id": "auto_approve", "currentValue": on})));
        json!(options)
    };
    let recorded = |approve| Some(options("plan", "high", approve));
    let reported = |approve| options("act", "low", approve);
    let kept = |approve| Some(options("plan", "high", Some(approve)));
    assert_eq!(with_approval_of(&reported(None), recorded(None)), None);
    assert_eq!(
        with_approval_of(&reported(Some(true)), recorded(Some(true))),
        None
    );
    for was in [Some(false), None] {
        assert_eq!(
            with_approval_of(&reported(Some(true)), recorded(was)),
            kept(true)
        );
    }
    assert_eq!(
        with_approval_of(&reported(Some(false)), recorded(Some(true))),
        kept(false)
    );
    let all = reported(Some(true));
    assert_eq!(with_approval_of(&all, None), Some(all.clone()));
    assert_eq!(with_approval_of(&reported(None), None), None);
}
