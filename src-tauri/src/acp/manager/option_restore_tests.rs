use serde_json::{json, Value};

use super::value_to_set;
use crate::acp::claude_limit::real_loop_tests::{
    actions, has_config_dir_chunk, texts, Host, OpenChat,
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
    let last_options = records[..notice]
        .iter()
        .rfind(|(kind, _)| kind == "config_options_update")
        .map(|(_, payload)| payload["configOptions"][0]["currentValue"].clone());
    assert_eq!(last_options, Some(json!("high")), "set before the notice");
    let new = host.acp.list_agents()[0].clone();
    assert_ne!(new, old);
    assert_eq!(effort_in_use(&host, &new, &chat).await, "effort=high");
    let _ = host.acp.kill(&new).await;
}

#[test]
fn only_an_offered_value_that_does_not_decide_when_the_agent_asks_is_set() {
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
    let approve = |value: bool| option("auto_approve", "", json!(value));
    assert_eq!(set(approve(true), approve(false)), None);
    let fast = |value: bool| option("fast", "", json!(value));
    assert_eq!(set(fast(true), fast(false)), Some(json!(true)));
}
