//! Requests that end a waiting `authenticate_agent` reach the agent over the
//! same connection, although requests for one agent otherwise queue.

use super::*;
use crate::acp::manager::auth_cancel::tests::MockCodex;

fn command(conn: &Conn, id: &str, type_: &str, payload: Value) {
    conn.peer.send_json(
        &json!({"id": id, "type": type_, "payload": payload, "command_id": format!("cmd-{id}")}),
    );
}

async fn reply(conn: &mut Conn, id: &str) -> Value {
    tokio::time::timeout(Duration::from_secs(10), conn.peer.wait_reply(id))
        .await
        .unwrap_or_else(|_| panic!("`{id}` waited behind the sign-in"))
}

/// A connection whose `authenticate_agent` waits on the agent.
async fn signing_in() -> Option<(MockCodex, Host, Conn, String)> {
    let mock = MockCodex::new()?;
    let host = Host::new(|_, _| {});
    let agent = mock.spawn(&host.state.acp).await.0;
    let mut conn = host.connect();
    conn.authenticate().await;
    command(
        &conn,
        "sign-in",
        "authenticate_agent",
        json!({"agentId": agent, "methodId": "chat-gpt"}),
    );
    mock.wait_for("authenticate").await;
    Some((mock, host, conn, agent))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_pasted_redirect_reaches_the_sign_in_that_waits_for_it() {
    let Some((mock, host, mut conn, agent)) = signing_in().await else {
        return;
    };
    command(
        &conn,
        "redirect",
        "acp_deliver_auth_redirect",
        json!({"agentId": agent, "url": mock.callback()}),
    );
    let delivered = reply(&mut conn, "redirect").await;
    assert_eq!(delivered["payload"], json!({"status": 200}), "{delivered}");
    let signed_in = reply(&mut conn, "sign-in").await;
    assert_eq!(signed_in["ok"], true, "{signed_in}");
    host.state.acp.kill(&AgentId(agent)).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cancel_ends_the_waiting_sign_in() {
    let Some((_mock, host, mut conn, agent)) = signing_in().await else {
        return;
    };
    let target = json!({"agentId": agent});
    conn.send_request("cancel", "cancel_agent_auth", target.clone());
    let cancelled = reply(&mut conn, "cancel").await;
    assert_eq!(
        cancelled["payload"],
        json!({"cancelled": true}),
        "{cancelled}"
    );
    let ended = reply(&mut conn, "sign-in").await;
    assert_eq!(ended["err"]["code"], "AUTHENTICATE_CANCELLED", "{ended}");

    let again = conn.request("again", "cancel_agent_auth", target).await;
    assert_eq!(again["payload"], json!({"cancelled": false}), "{again}");
    let bad = conn.request("bad", "cancel_agent_auth", json!({})).await;
    assert_eq!(bad["err"]["code"], "VALIDATION_ERROR", "{bad}");
    host.state.acp.kill(&AgentId(agent)).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stopping_the_agent_ends_its_waiting_sign_in() {
    let Some((_mock, _host, mut conn, agent)) = signing_in().await else {
        return;
    };
    conn.send_request("kill", "kill_agent", json!({"agentId": agent}));
    let killed = reply(&mut conn, "kill").await;
    assert_eq!(killed["ok"], true, "{killed}");
    let ended = reply(&mut conn, "sign-in").await;
    assert_eq!(ended["err"]["code"], "AUTHENTICATE_CANCELLED", "{ended}");
}
