#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;

use parking_lot::Mutex;
use tokio_util::sync::CancellationToken;

use super::super::tests::{test_env, test_outbound, test_policy};
use super::*;
use crate::browser_automation::engine::chromium::perimeter::{InternalAddresses, Perimeter};
use crate::web::project_registry::ProjectSummary;

const USER_TAB: &str = "tab-00000000-0000-4000-8000-000000000001";
const AGENT_TAB: &str = "agent-00000000-0000-4000-8000-000000000002";

type HandlerCase<'a> = (
    &'a str,
    &'a HandlerEnv,
    &'a OutboundSender,
    Option<&'a str>,
    Option<&'a str>,
);

struct ClearHost;

impl Drop for ClearHost {
    fn drop(&mut self) {
        crate::browser_automation::clear_browser_host();
    }
}

/// Spy automation host recording `destroy_tab` calls and supplying live agent
/// tab ownership matching `core/tabs.rs:595-605`.
#[derive(Default)]
struct SpyAutomationHost {
    destroyed: Mutex<Vec<String>>,
    agent_owners: Mutex<HashMap<String, (String, String)>>,
    /// Sessions the user stopped, as the automation host's Stop gate holds them.
    stopped: Mutex<std::collections::HashSet<String>>,
}

impl crate::browser_automation::BrowserHost for SpyAutomationHost {
    fn execute<'a>(
        &'a self,
        _session_id: &'a str,
        _agent_id: &'a str,
        _call: crate::browser_automation::BrowserCall,
        _deadline: crate::browser_automation::budgets::Deadline,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<
                    Output = Result<
                        crate::browser_automation::Success,
                        crate::browser_automation::BrowserError,
                    >,
                > + Send
                + 'a,
        >,
    > {
        Box::pin(async { Ok(crate::browser_automation::Success::default()) })
    }

    fn end_session(&self, _session_id: &str) {}

    fn destroy_tab<'a>(&'a self, label: &'a str) -> crate::browser_automation::HostFuture<'a, ()> {
        self.destroyed.lock().push(label.to_string());
        Box::pin(async {})
    }

    fn agent_tab_owner(&self, label: &str) -> Option<(String, String)> {
        self.agent_owners.lock().get(label).cloned()
    }

    fn session_stopped(&self, session_id: &str) -> bool {
        self.stopped.lock().contains(session_id)
    }

    fn tab_console<'a>(
        &'a self,
        _label: &'a str,
        cursor: u64,
        _limit: usize,
    ) -> crate::browser_automation::HostFuture<'a, Result<crate::browser_automation::TabConsolePage, String>> {
        Box::pin(async move {
            Ok(crate::browser_automation::TabConsolePage {
                entries: if cursor == 0 {
                    vec![serde_json::json!({ "seq": 1, "epoch": 1, "level": "log", "text": "ready" })]
                } else {
                    Vec::new()
                },
                cursor: 1,
                more: false,
                dropped: 0,
            })
        })
    }

    fn engine_facts(&self) -> crate::browser_automation::engine::EngineFacts {
        crate::browser_automation::engine::EngineFacts::all_trusted()
    }
}

struct TestRig {
    acp: Arc<AcpManager>,
    relay: Arc<WsRelaySink>,
    registry: Arc<ProjectRegistry>,
    host: Arc<BrowserHost>,
}

impl TestRig {
    async fn new() -> Self {
        let acp = Arc::new(AcpManager::new(vec![]));
        let relay = Arc::new(WsRelaySink::new());
        let registry = Arc::new(ProjectRegistry::new());
        let perimeter = Perimeter::start(InternalAddresses::Deny).await.unwrap();
        let host = BrowserHost::new(
            "unused".into(),
            "unused".into(),
            "unused".into(),
            false,
            perimeter,
            Arc::clone(&relay),
        );
        Self {
            acp,
            relay,
            registry,
            host,
        }
    }

    fn client_env(
        &self,
        sessions: &[&str],
        device_id: Option<&str>,
    ) -> (HandlerEnv, OutboundSender, OutboundReceiver) {
        let (tx, rx) = test_outbound();
        let subscriptions = Arc::new(Subscriptions::default());
        for session in sessions {
            subscriptions.replace(session, &[], ClientId::new());
        }
        let env = test_env(&self.acp, &self.relay, &self.registry, &tx, &subscriptions);
        if let Some(device) = device_id {
            let _ = env.browser_principal.set(
                if device == "device-b" {
                    "host-local"
                } else {
                    "host-token"
                }
                .into(),
            );
            let _ = env.identity.set(ClientIdentity {
                device_id: device.to_string(),
                client_instance_id: format!("inst-{}", uuid::Uuid::new_v4()),
            });
        }
        (env, tx, rx)
    }
}

fn err_code(reply: &WsReply) -> String {
    reply
        .err
        .as_ref()
        .map(|err| err.code.clone())
        .unwrap_or_default()
}

fn input_payload(tab_id: &str) -> Value {
    json!({
        "tabId": tab_id,
        "event": { "kind": "text", "text": "hello" }
    })
}

/// Reconnect recovery: the original connection closes, a fresh connection from
/// the same chat, project and principal cannot watch before attaching, then
/// `browser_tab_attach` re-grants screencast access and every pane control
/// passes authorization.
#[test]
fn reconnect_recovery_regrants_screencast_and_preserves_tab_control() {
    let _host_lock = crate::browser_automation::TEST_HOST_LOCK.lock().unwrap();
    let _clear = ClearHost;
    let spy = Arc::new(SpyAutomationHost::default());
    crate::browser_automation::set_browser_host(spy.clone());

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let rig = TestRig::new().await;
        let (orig_env, orig_tx, _orig_rx) = rig.client_env(&["chat-a"], Some("device-a"));
        rig.host.claim_user_tab(
            USER_TAB,
            TabOwner::new("chat-a", "proj-1", Some("host-token".into())),
        );
        rig.host.mark_test_tab_live(USER_TAB);
        rig.host.grant(USER_TAB, &orig_tx);

        // Original connection can watch while alive.
        assert!(screencast_watch_allowed_with_host(
            "w0",
            USER_TAB,
            &orig_env,
            Arc::clone(&rig.host)
        )
        .is_ok());

        // Original connection drops; a new connection reconnects for the same chat & principal.
        orig_tx.closing().cancel();
        assert!(screencast_watch_allowed_with_host(
            "w1",
            USER_TAB,
            &orig_env,
            Arc::clone(&rig.host)
        )
        .is_err());

        let (reconn_env, _reconn_tx, _reconn_rx) = rig.client_env(&["chat-a"], Some("device-a"));

        // Before attach, the reconnected socket has no screencast grant yet.
        let pre_watch =
            screencast_watch_allowed_with_host("w2", USER_TAB, &reconn_env, Arc::clone(&rig.host))
                .err()
                .unwrap();
        assert_eq!(err_code(&pre_watch), "forbidden");

        // Real `browser_tab_attach` re-grants screencast to the reconnected socket.
        let attach_reply = handle_with_host(
            "a1".into(),
            "browser_tab_attach",
            &json!({ "tabId": USER_TAB }),
            &reconn_env,
            &rig.host,
        )
        .await;
        assert!(
            attach_reply.ok,
            "reconnected owner must attach: {:?}",
            attach_reply.err
        );
        assert!(screencast_watch_allowed_with_host(
            "w3",
            USER_TAB,
            &reconn_env,
            Arc::clone(&rig.host)
        )
        .is_ok());

        // Real navigate, resize and input pass authorization and reach the absent engine (`not_found`, never `forbidden`).
        for (req_type, payload) in [
            (
                "browser_tab_navigate",
                json!({ "tabId": USER_TAB, "url": "https://example.com" }),
            ),
            (
                "browser_tab_resize",
                json!({ "tabId": USER_TAB, "width": 800, "height": 600 }),
            ),
            ("browser_tab_input", input_payload(USER_TAB)),
        ] {
            let reply =
                handle_with_host("op".into(), req_type, &payload, &reconn_env, &rig.host).await;
            assert_eq!(
                err_code(&reply),
                "not_found",
                "reconnected owner must pass authz on {req_type}"
            );
        }

        // Real close succeeds and reaches `destroy_tab`.
        let close_reply = handle_with_host(
            "c1".into(),
            "browser_tab_close",
            &json!({ "tabId": USER_TAB }),
            &reconn_env,
            &rig.host,
        )
        .await;
        assert!(close_reply.ok, "reconnected owner must close the tab");
        assert_eq!(spy.destroyed.lock().as_slice(), [USER_TAB.to_string()]);
    });
}

/// Cross-chat, cross-project and cross-principal callers are refused by the
/// real attach, close, navigate, resize, input and screencast-watch handlers.
/// Removing the ownership check in any handler makes its assertion fail.
#[test]
fn cross_chat_project_and_principal_refused_by_all_real_handlers() {
    let _host_lock = crate::browser_automation::TEST_HOST_LOCK.lock().unwrap();
    let _clear = ClearHost;
    let spy = Arc::new(SpyAutomationHost::default());
    crate::browser_automation::set_browser_host(spy.clone());

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let rig = TestRig::new().await;
        rig.host.claim_user_tab(
            USER_TAB,
            TabOwner::new("chat-a", "proj-1", Some("host-token".into())),
        );
        rig.host.mark_test_tab_live(USER_TAB);

        // 1. Different chat (subscribed only to chat-b, same device).
        let (other_chat_env, other_chat_tx, _rx1) = rig.client_env(&["chat-b"], Some("device-a"));
        // 2. Different principal (subscribed to chat-a, different device).
        let (other_principal_env, other_principal_tx, _rx2) =
            rig.client_env(&["chat-a"], Some("device-b"));
        // 3. Unidentified caller (subscribed to chat-a, no ClientIdentity).
        let (no_principal_env, no_principal_tx, _rx3) = rig.client_env(&["chat-a"], None);
        // 4. Multiplexed socket subscribed to both chats but claiming chat-b or proj-2.
        let (mux_env, mux_tx, _rx4) = rig.client_env(&["chat-a", "chat-b"], Some("device-a"));

        let cases: &[HandlerCase<'_>] = &[
            ("other_chat", &other_chat_env, &other_chat_tx, None, None),
            (
                "other_principal",
                &other_principal_env,
                &other_principal_tx,
                None,
                None,
            ),
            (
                "missing_principal",
                &no_principal_env,
                &no_principal_tx,
                None,
                None,
            ),
            (
                "claimed_other_chat",
                &mux_env,
                &mux_tx,
                Some("chat-b"),
                None,
            ),
            (
                "claimed_other_project",
                &mux_env,
                &mux_tx,
                Some("chat-a"),
                Some("proj-2"),
            ),
        ];

        for (case_name, env, tx, claimed_session, claimed_project) in cases {
            let mut attach_body = json!({ "tabId": USER_TAB });
            let mut close_body = json!({ "tabId": USER_TAB });
            let mut nav_body = json!({ "tabId": USER_TAB, "url": "https://example.com" });
            let mut resize_body = json!({ "tabId": USER_TAB, "width": 800, "height": 600 });
            let mut input_body = input_payload(USER_TAB);
            for body in [
                &mut attach_body,
                &mut close_body,
                &mut nav_body,
                &mut resize_body,
                &mut input_body,
            ] {
                if let Some(session) = claimed_session {
                    body["sessionId"] = json!(session);
                }
                if let Some(project) = claimed_project {
                    body["projectId"] = json!(project);
                }
            }

            for (req_type, payload) in [
                ("browser_tab_attach", attach_body),
                ("browser_tab_close", close_body),
                ("browser_tab_navigate", nav_body),
                ("browser_tab_resize", resize_body),
                ("browser_tab_input", input_body),
            ] {
                let reply = handle_with_host("r".into(), req_type, &payload, env, &rig.host).await;
                assert!(!reply.ok, "{case_name}: {req_type} must be refused");
                assert_eq!(
                    err_code(&reply),
                    "forbidden",
                    "{case_name}: {req_type} must return forbidden"
                );
            }

            assert!(
                !rig.host.may_watch(USER_TAB, tx),
                "{case_name}: refused attach must not grant screencast"
            );
            let watch =
                screencast_watch_allowed_with_host("w", USER_TAB, env, Arc::clone(&rig.host));
            assert!(
                watch.is_err(),
                "{case_name}: screencast watch must be refused"
            );
            assert_eq!(err_code(&watch.err().unwrap()), "forbidden");
        }

        assert!(
            spy.destroyed.lock().is_empty(),
            "refused close requests must never reach destroy_tab"
        );
    });
}

/// Read-only (view-only) connections stay refused on all six pane requests by
/// the `/ws` capability gate and cannot watch the screencast, even when
/// subscribed to the owning chat with the owning principal.
#[tokio::test]
async fn read_only_connection_is_refused_every_pane_request_and_screencast_watch() {
    let rig = TestRig::new().await;
    rig.host.claim_user_tab(
        USER_TAB,
        TabOwner::new("chat-a", "proj-1", Some("host-token".into())),
    );
    rig.host.mark_test_tab_live(USER_TAB);

    let (tx, mut rx) = test_outbound();
    let view_only = ConnectionAccess::granted(test_policy([192, 168, 1, 50], false, false));
    let mut conn = ConnState::authenticated(view_only);
    conn.subscriptions.replace("chat-a", &[], ClientId::new());
    let _ = conn.identity.set(ClientIdentity {
        device_id: "device-a".into(),
        client_instance_id: "readonly-inst".into(),
    });
    let env = HandlerEnv {
        identity: Arc::clone(&conn.identity),
        ..test_env(
            &rig.acp,
            &rig.relay,
            &rig.registry,
            &tx,
            &conn.subscriptions,
        )
    };
    let exec = KeyedExecutor::new(CancellationToken::new());

    for (req_type, payload) in [
        (
            "browser_tab_open",
            json!({ "projectId": "proj-1", "sessionId": "chat-a", "url": "https://example.com" }),
        ),
        ("browser_tab_attach", json!({ "tabId": USER_TAB })),
        ("browser_tab_close", json!({ "tabId": USER_TAB })),
        (
            "browser_tab_navigate",
            json!({ "tabId": USER_TAB, "url": "https://example.com" }),
        ),
        (
            "browser_tab_resize",
            json!({ "tabId": USER_TAB, "width": 800, "height": 600 }),
        ),
        ("browser_tab_input", input_payload(USER_TAB)),
        ("browser_list_local_servers", json!({})),
        ("browser_check_local_port", json!({ "port": 1 })),
    ] {
        let frame = json!({ "id": "ro", "type": req_type, "payload": payload }).to_string();
        assert!(dispatch_connection_text(&frame, &mut conn, &env, &exec).await);
        let Some(Outbound::Reply(reply)) = rx.recv().await else {
            panic!("expected reply for {req_type}");
        };
        assert!(!reply.ok, "view-only connection must be refused {req_type}");
        assert_eq!(err_code(&reply), "forbidden", "{req_type}");
    }

    let watch = screencast_watch_allowed_with_host("w-ro", USER_TAB, &env, Arc::clone(&rig.host));
    assert!(
        watch.is_err(),
        "view-only connection must not watch screencast"
    );
    assert_eq!(err_code(&watch.err().unwrap()), "forbidden");
}

/// Agent tabs resolve their owning chat and project through the core
/// `TabRegistry` contract (`core/tabs.rs:595-605`): same-chat connections may
/// attach and watch, while other chats and unknown tabs are refused.
#[test]
fn agent_tab_ownership_follows_core_tab_registry_rules() {
    let _host_lock = crate::browser_automation::TEST_HOST_LOCK.lock().unwrap();
    let _clear = ClearHost;
    let spy = Arc::new(SpyAutomationHost::default());
    spy.agent_owners
        .lock()
        .insert(AGENT_TAB.to_string(), ("chat-a".into(), "proj-1".into()));
    crate::browser_automation::set_browser_host(spy.clone());

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let rig = TestRig::new().await;
        rig.host.mark_test_tab_live(AGENT_TAB);

        let (owner_env, _owner_tx, _rx1) = rig.client_env(&["chat-a"], Some("device-any"));
        let (other_env, other_tx, _rx2) = rig.client_env(&["chat-b"], Some("device-any"));

        // Another chat is refused on every control handler.
        for (req_type, payload) in [
            ("browser_tab_attach", json!({ "tabId": AGENT_TAB })),
            ("browser_tab_close", json!({ "tabId": AGENT_TAB })),
            (
                "browser_tab_navigate",
                json!({ "tabId": AGENT_TAB, "url": "https://example.com" }),
            ),
            (
                "browser_tab_resize",
                json!({ "tabId": AGENT_TAB, "width": 800, "height": 600 }),
            ),
            ("browser_tab_input", input_payload(AGENT_TAB)),
        ] {
            let reply =
                handle_with_host("r".into(), req_type, &payload, &other_env, &rig.host).await;
            assert_eq!(err_code(&reply), "forbidden", "other chat on {req_type}");
        }
        assert!(!rig.host.may_watch(AGENT_TAB, &other_tx));
        assert!(spy.destroyed.lock().is_empty());

        // The owning chat can attach and watch its agent tab.
        let attach_reply = handle_with_host(
            "a1".into(),
            "browser_tab_attach",
            &json!({ "tabId": AGENT_TAB }),
            &owner_env,
            &rig.host,
        )
        .await;
        assert!(attach_reply.ok, "owning chat must attach to its agent tab");
        assert!(screencast_watch_allowed_with_host(
            "w1",
            AGENT_TAB,
            &owner_env,
            Arc::clone(&rig.host)
        )
        .is_ok());

        // Rune desktop's socket holds the host-local credential, not the
        // host token (#2971): the owning chat attaches there too.
        let (local_env, _local_tx, _rx3) = rig.client_env(&["chat-a"], Some("device-b"));
        assert_eq!(caller_principal(&local_env).as_deref(), Some("host-local"));
        let local_reply = handle_with_host(
            "a3".into(),
            "browser_tab_attach",
            &json!({ "tabId": AGENT_TAB }),
            &local_env,
            &rig.host,
        )
        .await;
        assert!(local_reply.ok, "a host-local owning chat must attach to its agent tab");

        // An unknown/unowned tab id is refused (never falls back to another tab).
        let unknown_reply = handle_with_host(
            "a2".into(),
            "browser_tab_attach",
            &json!({ "tabId": "agent-00000000-0000-4000-8000-000000000099" }),
            &owner_env,
            &rig.host,
        )
        .await;
        assert_eq!(err_code(&unknown_reply), "forbidden");
    });
}

/// `browser_tab_open` requires a known project and an active subscription to
/// the owning chat session.
#[tokio::test]
async fn open_handler_enforces_session_subscription_and_project_binding() {
    let rig = TestRig::new().await;
    let project_dir = tempfile::tempdir().unwrap();
    rig.registry.set(
        vec![ProjectSummary {
            id: "proj-1".into(),
            name: "Project 1".into(),
            color: "blue".into(),
            path: Some(project_dir.path().to_string_lossy().into_owned()),
            is_archived: false,
            is_default: false,
        }],
        None,
    );

    let (unsubscribed_env, _tx, _rx) = rig.client_env(&["chat-other"], Some("device-a"));

    let empty_session = handle_with_host(
        "o1".into(),
        "browser_tab_open",
        &json!({ "projectId": "proj-1", "sessionId": "", "url": "https://example.com" }),
        &unsubscribed_env,
        &rig.host,
    )
    .await;
    assert_eq!(err_code(&empty_session), "unsupported");

    let missing_project = handle_with_host(
        "o2".into(),
        "browser_tab_open",
        &json!({ "projectId": "proj-missing", "sessionId": "chat-a", "url": "https://example.com" }),
        &unsubscribed_env,
        &rig.host,
    )
    .await;
    assert_eq!(err_code(&missing_project), "not_found");

    let unsubscribed = handle_with_host(
        "o3".into(),
        "browser_tab_open",
        &json!({ "projectId": "proj-1", "sessionId": "chat-a", "url": "https://example.com" }),
        &unsubscribed_env,
        &rig.host,
    )
    .await;
    assert_eq!(err_code(&unsubscribed), "forbidden");
}

// Exercise the production authenticate dispatcher rather than injecting identity.
async fn authenticated_browser_env(rig: &TestRig, device: &str, read_only: bool) -> HandlerEnv {
    let (tx, mut rx) = test_outbound();
    let mut conn = ConnState::new(
        ConnectionAccess::new(test_policy([127, 0, 0, 1], false, read_only)),
        Arc::new(Subscriptions::default()),
    );
    let env = HandlerEnv {
        identity: Arc::clone(&conn.identity),
        browser_principal: Arc::clone(&conn.browser_principal),
        web_auth: Some(Arc::new(WebAuth::new(
            crate::web::auth::WebAuthToken::new("test-token").unwrap(),
        ))),
        ..test_env(
            &rig.acp,
            &rig.relay,
            &rig.registry,
            &tx,
            &conn.subscriptions,
        )
    };
    let frame = json!({"id":"auth", "type":"authenticate", "payload": {"protocolVersion":WS_PROTOCOL_VERSION,"deviceId":device,"clientInstanceId":"test-instance","token":"test-token"}}).to_string();
    let exec = KeyedExecutor::new(CancellationToken::new());
    assert!(dispatch_connection_text(&frame, &mut conn, &env, &exec).await);
    match rx.recv().await {
        Some(Outbound::Reply(reply)) => assert!(reply.ok),
        _ => panic!("missing auth reply"),
    }
    env.subscriptions.replace("chat-a", &[], ClientId::new());
    env
}

#[tokio::test]
async fn authenticate_spoofed_device_cannot_cross_auth_class() {
    let rig = TestRig::new().await;
    let env = authenticated_browser_env(&rig, "victim-device", false).await;
    assert_eq!(caller_principal(&env).as_deref(), Some("host-token"));
    rig.host.claim_user_tab(
        USER_TAB,
        TabOwner::new("chat-a", "proj-1", Some("host-local".into())),
    );
    assert!(authorize_tab(&rig.host, USER_TAB, None, None, &env).is_err());
}

#[tokio::test]
async fn authenticate_remote_read_only_cannot_recover_host_tab() {
    let rig = TestRig::new().await;
    let env = authenticated_browser_env(&rig, "victim-device", true).await;
    assert_eq!(caller_principal(&env).as_deref(), Some("remote-read-only"));
    rig.host.claim_user_tab(
        USER_TAB,
        TabOwner::new("chat-a", "proj-1", Some("host-token".into())),
    );
    assert!(authorize_tab(&rig.host, USER_TAB, None, None, &env).is_err());
}

#[tokio::test]
async fn authenticate_same_chat_reconnect_recovers_with_new_device_id() {
    let rig = TestRig::new().await;
    let first = authenticated_browser_env(&rig, "first-device", false).await;
    rig.host.claim_user_tab(
        USER_TAB,
        TabOwner::new("chat-a", "proj-1", caller_principal(&first)),
    );
    let reconnect = authenticated_browser_env(&rig, "new-device", false).await;
    assert!(authorize_tab(&rig.host, USER_TAB, None, None, &reconnect).is_ok());
}

#[tokio::test]
async fn project_only_tab_enforces_principal_project_and_controls() {
    let rig = TestRig::new().await;
    let project_dir = tempfile::tempdir().unwrap();
    let outside_dir = tempfile::tempdir().unwrap();
    let outside_file = outside_dir.path().join("secret.txt");
    std::fs::write(&outside_file, "secret").unwrap();
    rig.registry.set(
        vec![ProjectSummary {
            id: "proj-1".into(),
            name: "Project 1".into(),
            color: "blue".into(),
            path: Some(project_dir.path().to_string_lossy().into_owned()),
            is_archived: false,
            is_default: false,
        }],
        None,
    );
    rig.host.claim_user_tab(
        USER_TAB,
        TabOwner::project_only("proj-1", Some("host-token".into())),
    );
    rig.host.mark_test_tab_live(USER_TAB);

    let (owner_env, _tx1, _rx1) = rig.client_env(&[], Some("device-a"));
    let (other_principal_env, _tx2, _rx2) = rig.client_env(&[], Some("device-b"));

    // Owner with same principal passes authz on all control requests (reaches absent engine -> not_found).
    for (req_type, payload) in [
        ("browser_tab_history", json!({ "tabId": USER_TAB, "action": "back", "projectId": "proj-1" })),
        ("browser_tab_history", json!({ "tabId": USER_TAB, "action": "stop", "projectId": "proj-1" })),
        #[cfg(debug_assertions)]
        ("browser_tab_debug_eval", json!({ "tabId": USER_TAB, "expression": "1", "projectId": "proj-1" })),
        ("browser_tab_zoom", json!({ "tabId": USER_TAB, "factor": 1.25, "projectId": "proj-1" })),
        ("browser_tab_find", json!({ "tabId": USER_TAB, "query": "hello", "projectId": "proj-1" })),
        ("browser_tab_clipboard", json!({ "tabId": USER_TAB, "action": "copy", "projectId": "proj-1" })),
        ("browser_tab_dialog", json!({ "tabId": USER_TAB, "dialogId": 1, "action": "accept", "projectId": "proj-1" })),
        ("browser_tab_screenshot", json!({ "tabId": USER_TAB, "projectId": "proj-1" })),
        ("browser_tab_annotation_inject", json!({ "tabId": USER_TAB, "projectId": "proj-1" })),
        ("browser_tab_annotation_cmd", json!({
            "tabId": USER_TAB, "projectId": "proj-1",
            "command": { "type": "set_active", "active": true }
        })),
        ("browser_tab_annotation_outbox", json!({ "tabId": USER_TAB, "projectId": "proj-1" })),
    ] {
        let reply = handle_with_host("ok".into(), req_type, &payload, &owner_env, &rig.host).await;
        assert_eq!(err_code(&reply), "not_found", "owner passes authz on {req_type}");
        let refused = handle_with_host("no".into(), req_type, &payload, &other_principal_env, &rig.host).await;
        assert_eq!(err_code(&refused), "forbidden", "other principal refused on {req_type}");
    }

    // Cross-project claim on a project-only tab is forbidden.
    let cross_proj = handle_with_host(
        "cp".into(),
        "browser_tab_history",
        &json!({ "tabId": USER_TAB, "action": "reload", "projectId": "proj-2" }),
        &owner_env,
        &rig.host,
    )
    .await;
    assert_eq!(err_code(&cross_proj), "forbidden");

    // Oversized find query and outside-root file chooser are refused.
    let big_find = handle_with_host(
        "bf".into(),
        "browser_tab_find",
        &json!({ "tabId": USER_TAB, "query": "a".repeat(600), "projectId": "proj-1" }),
        &owner_env,
        &rig.host,
    )
    .await;
    assert_eq!(err_code(&big_find), "unsupported");

    let big_command = handle_with_host(
        "bc".into(),
        "browser_tab_annotation_cmd",
        &json!({
            "tabId": USER_TAB,
            "projectId": "proj-1",
            "command": {
                "type": "clear",
                "ids": (0..33).map(|n| format!("id-{n}")).collect::<Vec<_>>()
            }
        }),
        &owner_env,
        &rig.host,
    )
    .await;
    assert_eq!(err_code(&big_command), "unsupported");
    let unknown_outbox_field = handle_with_host(
        "uo".into(),
        "browser_tab_annotation_outbox",
        &json!({ "tabId": USER_TAB, "projectId": "proj-1", "script": "alert(1)" }),
        &owner_env,
        &rig.host,
    )
    .await;
    assert_eq!(err_code(&unknown_outbox_field), "unsupported");

    #[cfg(debug_assertions)]
    {
        let at_cap = "1".repeat(debug::MAX_DEBUG_EXPRESSION);
        let reply = handle_with_host(
            "dc".into(),
            "browser_tab_debug_eval",
            &json!({ "tabId": USER_TAB, "expression": at_cap, "projectId": "proj-1" }),
            &owner_env,
            &rig.host,
        )
        .await;
        assert_eq!(err_code(&reply), "not_found", "a 16 KiB expression passes the size check");
        let big_eval = handle_with_host(
            "be".into(),
            "browser_tab_debug_eval",
            &json!({ "tabId": USER_TAB, "expression": format!("{at_cap}1"), "projectId": "proj-1" }),
            &owner_env,
            &rig.host,
        )
        .await;
        assert_eq!(err_code(&big_eval), "unsupported");
    }

    let escape_upload = handle_with_host(
        "eu".into(),
        "browser_tab_file_chooser",
        &json!({
            "tabId": USER_TAB,
            "projectId": "proj-1",
            "selector": "input[type=file]",
            "files": [outside_file.to_string_lossy()]
        }),
        &owner_env,
        &rig.host,
    )
    .await;
    assert_eq!(err_code(&escape_upload), "forbidden");

    // The pane's context menu names the input by its viewport point instead:
    // a project file passes the path checks (then meets the absent engine),
    // while a request naming both, neither, or a point outside any viewport
    // is refused before any path is touched.
    let inside_file = project_dir.path().join("upload.txt");
    std::fs::write(&inside_file, "ok").unwrap();
    let inside = inside_file.to_string_lossy().into_owned();
    let by_point = json!({
        "tabId": USER_TAB, "projectId": "proj-1", "x": 120.5, "y": 48.0, "files": [inside]
    });
    let reply = handle_with_host("pt".into(), "browser_tab_file_chooser", &by_point, &owner_env, &rig.host).await;
    assert_eq!(err_code(&reply), "not_found", "point-targeted chooser passes authz and paths");
    let refused = handle_with_host("pt2".into(), "browser_tab_file_chooser", &by_point, &other_principal_env, &rig.host).await;
    assert_eq!(err_code(&refused), "forbidden", "other principal refused on point chooser");
    for bad in [
        json!({ "tabId": USER_TAB, "projectId": "proj-1", "selector": "input", "x": 1.0, "y": 1.0, "files": [inside] }),
        json!({ "tabId": USER_TAB, "projectId": "proj-1", "files": [inside] }),
        json!({ "tabId": USER_TAB, "projectId": "proj-1", "x": 1.0, "files": [inside] }),
        json!({ "tabId": USER_TAB, "projectId": "proj-1", "x": -1.0, "y": 4.0, "files": [inside] }),
        json!({ "tabId": USER_TAB, "projectId": "proj-1", "x": 5000.0, "y": 4.0, "files": [inside] }),
    ] {
        let reply = handle_with_host("bad".into(), "browser_tab_file_chooser", &bad, &owner_env, &rig.host).await;
        assert_eq!(err_code(&reply), "unsupported", "malformed chooser target: {bad}");
    }
}

fn register_project(rig: &TestRig, id: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    rig.registry.set(
        vec![ProjectSummary {
            id: id.into(),
            name: "Project".into(),
            color: "blue".into(),
            path: Some(dir.path().to_string_lossy().into_owned()),
            is_archived: false,
            is_default: false,
        }],
        None,
    );
    dir
}

/// A standalone (project-only) tab needs the same scope as a session tab:
/// the project claim and the server-verified auth class. A writer without
/// the claim, with another project's claim, or a tab whose owner had no
/// verified principal is refused on every handler and on the watch.
#[tokio::test]
async fn project_only_tab_requires_project_claim_and_auth_class() {
    let rig = TestRig::new().await;
    let _dir = register_project(&rig, "proj-1");
    const PRINCIPAL_LESS: &str = "tab-00000000-0000-4000-8000-000000000003";
    rig.host.claim_user_tab(
        USER_TAB,
        TabOwner::project_only("proj-1", Some("host-token".into())),
    );
    rig.host
        .claim_user_tab(PRINCIPAL_LESS, TabOwner::project_only("proj-1", None));
    rig.host.mark_test_tab_live(USER_TAB);
    rig.host.mark_test_tab_live(PRINCIPAL_LESS);
    let (env, tx, _rx) = rig.client_env(&[], Some("device-a"));

    for claim in [None, Some("proj-2")] {
        for req_type in [
            "browser_tab_attach",
            "browser_tab_close",
            "browser_tab_navigate",
            "browser_tab_input",
            "browser_tab_history",
            "browser_tab_screenshot",
            "browser_tab_annotation_inject",
            "browser_tab_annotation_cmd",
            "browser_tab_annotation_outbox",
        ] {
            let mut payload = json!({
                "tabId": USER_TAB, "url": "https://example.com", "action": "reload",
                "event": { "kind": "text", "text": "x" }
            });
            if let Some(project) = claim {
                payload["projectId"] = json!(project);
            }
            payload["command"] = json!({ "type": "set_active", "active": true });
            let obj = payload.as_object_mut().unwrap();
            match req_type {
                "browser_tab_navigate" => {
                    obj.remove("action");
                    obj.remove("event");
                    obj.remove("command");
                }
                "browser_tab_input" => {
                    obj.remove("action");
                    obj.remove("url");
                    obj.remove("command");
                }
                "browser_tab_history" => {
                    obj.remove("url");
                    obj.remove("event");
                    obj.remove("command");
                }
                "browser_tab_annotation_cmd" => {
                    obj.remove("action");
                    obj.remove("url");
                    obj.remove("event");
                }
                _ => {
                    obj.remove("action");
                    obj.remove("url");
                    obj.remove("event");
                    obj.remove("command");
                }
            }
            let reply = handle_with_host("r".into(), req_type, &payload, &env, &rig.host).await;
            assert_eq!(err_code(&reply), "forbidden", "{req_type} with claim {claim:?}");
        }
    }

    // With the claim the owner is authorised, but a principal-less owner never is.
    assert!(authorize_tab(&rig.host, USER_TAB, None, Some("proj-1"), &env).is_ok());
    assert!(authorize_tab(&rig.host, PRINCIPAL_LESS, None, Some("proj-1"), &env).is_err());

    // The watch re-checks the owner's project: a granted channel may watch
    // until the project leaves the registry.
    rig.host.grant(USER_TAB, &tx);
    assert!(
        screencast_watch_allowed_with_host("w", USER_TAB, &env, Arc::clone(&rig.host)).is_ok()
    );
    rig.registry.set(vec![], None);
    assert!(
        screencast_watch_allowed_with_host("w", USER_TAB, &env, Arc::clone(&rig.host)).is_err()
    );
    assert!(authorize_tab(&rig.host, USER_TAB, None, Some("proj-1"), &env).is_err());
}

/// React keeps an agent tab read-only (`agentControlled && !agentStopped`)
/// until the user presses Stop. The server refuses every driving request
/// from the owning chat until the automation host's Stop latches the session,
/// while attach, history query, copy and screenshot stay allowed.
#[test]
fn agent_tab_refuses_user_driving_until_the_agent_is_stopped() {
    let _host_lock = crate::browser_automation::TEST_HOST_LOCK.lock().unwrap();
    let _clear = ClearHost;
    let spy = Arc::new(SpyAutomationHost::default());
    spy.agent_owners
        .lock()
        .insert(AGENT_TAB.to_string(), ("chat-a".into(), "proj-1".into()));
    crate::browser_automation::set_browser_host(spy.clone());

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let rig = TestRig::new().await;
        rig.host.mark_test_tab_live(AGENT_TAB);
        // The file chooser resolves the agent's project root once Stop lets it through.
        let _project_dir = register_project(&rig, "proj-1");
        let (env, _tx, _rx) = rig.client_env(&["chat-a"], Some("device-a"));

        let driving = [
            ("browser_tab_navigate", json!({ "tabId": AGENT_TAB, "url": "https://example.com" })),
            ("browser_tab_input", input_payload(AGENT_TAB)),
            ("browser_tab_history", json!({ "tabId": AGENT_TAB, "action": "back" })),
            ("browser_tab_history", json!({ "tabId": AGENT_TAB, "action": "forward" })),
            ("browser_tab_history", json!({ "tabId": AGENT_TAB, "action": "reload" })),
            ("browser_tab_history", json!({ "tabId": AGENT_TAB, "action": "stop" })),
            #[cfg(debug_assertions)]
            ("browser_tab_debug_eval", json!({ "tabId": AGENT_TAB, "expression": "1" })),
            ("browser_tab_zoom", json!({ "tabId": AGENT_TAB, "factor": 1.25 })),
            ("browser_tab_find", json!({ "tabId": AGENT_TAB, "query": "hello" })),
            ("browser_tab_clipboard", json!({ "tabId": AGENT_TAB, "action": "paste", "text": "x" })),
            ("browser_tab_clipboard", json!({ "tabId": AGENT_TAB, "action": "cut" })),
            ("browser_tab_dialog", json!({ "tabId": AGENT_TAB, "dialogId": 1, "action": "accept" })),
            ("browser_tab_file_chooser", json!({ "tabId": AGENT_TAB, "x": 10.0, "y": 10.0, "files": [] })),
        ];
        let reading = [
            ("browser_tab_history", json!({ "tabId": AGENT_TAB, "action": "query" })),
            ("browser_tab_clipboard", json!({ "tabId": AGENT_TAB, "action": "copy" })),
            ("browser_tab_screenshot", json!({ "tabId": AGENT_TAB })),
        ];

        for (req_type, payload) in &driving {
            let reply = handle_with_host("d".into(), req_type, payload, &env, &rig.host).await;
            assert_eq!(err_code(&reply), "forbidden", "agent drives: {req_type} {payload}");
        }
        for (req_type, payload) in &reading {
            let reply = handle_with_host("r".into(), req_type, payload, &env, &rig.host).await;
            assert_eq!(err_code(&reply), "not_found", "read stays allowed: {req_type}");
        }

        // The annotation overlay never runs in an agent tab, even after Stop:
        // its pins and DOM bridge would become a page-controlled user channel.
        for (req_type, payload) in [
            ("browser_tab_annotation_inject", json!({ "tabId": AGENT_TAB })),
            ("browser_tab_annotation_cmd", json!({
                "tabId": AGENT_TAB,
                "command": { "type": "set_active", "active": true }
            })),
            ("browser_tab_annotation_outbox", json!({ "tabId": AGENT_TAB })),
        ] {
            let reply = handle_with_host("an".into(), req_type, &payload, &env, &rig.host).await;
            assert_eq!(err_code(&reply), "forbidden", "agent annotation refused: {req_type}");
        }

        // The pane asks the automation host's Stop gate, which Stop latches.
        spy.stopped.lock().insert("chat-a".to_string());
        for (req_type, payload) in &driving {
            let reply = handle_with_host("s".into(), req_type, payload, &env, &rig.host).await;
            assert_eq!(err_code(&reply), "not_found", "stopped: user may drive {req_type}");
        }

        // The user's next turn clears Stop: the agent drives again.
        spy.stopped.lock().remove("chat-a");
        let reply = handle_with_host("c".into(), driving[0].0, &driving[0].1, &env, &rig.host).await;
        assert_eq!(err_code(&reply), "forbidden");
    });
}

/// `browser_tab_console` is read-only for the tab's owner but follows the same
/// stable-owner authorization as the pane's other requests.
#[test]
fn console_pages_the_owning_chat_and_refuses_other_chats() {
    let _host_lock = crate::browser_automation::TEST_HOST_LOCK.lock().unwrap();
    let _clear = ClearHost;
    let spy = Arc::new(SpyAutomationHost::default());
    crate::browser_automation::set_browser_host(spy);

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let rig = TestRig::new().await;
        rig.host.claim_user_tab(
            USER_TAB,
            TabOwner::new("chat-a", "proj-1", Some("host-token".into())),
        );
        rig.host.mark_test_tab_live(USER_TAB);
        let (owner_env, _owner_tx, _owner_rx) = rig.client_env(&["chat-a"], Some("device-a"));
        let reply = handle_with_host(
            "c1".into(),
            "browser_tab_console",
            &json!({ "tabId": USER_TAB, "cursor": 0, "limit": 50 }),
            &owner_env,
            &rig.host,
        )
        .await;
        assert!(reply.ok, "owner reads the console: {:?}", reply.err);
        let payload = reply.payload.expect("console payload");
        assert_eq!(payload["entries"][0]["text"], "ready");
        assert_eq!(payload["cursor"], 1);

        let (other_env, _other_tx, _other_rx) = rig.client_env(&["chat-b"], Some("device-a"));
        let refused = handle_with_host(
            "c2".into(),
            "browser_tab_console",
            &json!({ "tabId": USER_TAB }),
            &other_env,
            &rig.host,
        )
        .await;
        assert_eq!(err_code(&refused), "forbidden");

        let malformed = handle_with_host(
            "c3".into(),
            "browser_tab_console",
            &json!({ "tabId": USER_TAB, "unexpected": true }),
            &owner_env,
            &rig.host,
        )
        .await;
        assert_eq!(err_code(&malformed), "unsupported");
    });
}

/// The start page's server probe answers writers only, as `browser_tab_open`
/// does, and takes no payload fields.
#[tokio::test]
async fn local_server_probe_requires_write_access() {
    let rig = TestRig::new().await;
    let (writer, _tx1, _rx1) = rig.client_env(&[], Some("device-a"));
    let reply = handle_with_host("ls".into(), "browser_list_local_servers", &json!({}), &writer, &rig.host).await;
    assert!(reply.ok, "a writer gets the probe");
    assert!(reply.payload.as_ref().and_then(|p| p.get("servers")).is_some_and(Value::is_array));

    let malformed =
        handle_with_host("lm".into(), "browser_list_local_servers", &json!({ "ports": [22] }), &writer, &rig.host).await;
    assert_eq!(err_code(&malformed), "unsupported");

    for principal in [None, Some("remote-read-only")] {
        let (env, _tx, _rx) = rig.client_env(&[], None);
        if let Some(principal) = principal {
            let _ = env.browser_principal.set(principal.into());
        }
        let refused = handle_with_host("lr".into(), "browser_list_local_servers", &json!({}), &env, &rig.host).await;
        assert_eq!(err_code(&refused), "forbidden", "principal {principal:?}");
    }
}

/// One loopback port, writers only, and no extra fields a client could use
/// to turn the request into a scan of something else.
#[tokio::test]
async fn local_port_probe_requires_write_access_and_one_port() {
    let rig = TestRig::new().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let (writer, _tx, _rx) = rig.client_env(&[], Some("device-a"));
    let reply = handle_with_host(
        "cp".into(),
        "browser_check_local_port",
        &json!({ "port": port }),
        &writer,
        &rig.host,
    )
    .await;
    assert!(reply.ok, "a writer probes one port: {:?}", reply.err);
    assert_eq!(
        reply.payload.as_ref().and_then(|p| p.get("listening")).and_then(Value::as_bool),
        Some(true)
    );

    let closed = handle_with_host(
        "cz".into(),
        "browser_check_local_port",
        &json!({ "port": 0 }),
        &writer,
        &rig.host,
    )
    .await;
    assert!(closed.ok, "port 0 is a closed port, not an error");
    assert_eq!(
        closed.payload.as_ref().and_then(|p| p.get("listening")).and_then(Value::as_bool),
        Some(false)
    );

    let malformed = handle_with_host(
        "cm".into(),
        "browser_check_local_port",
        &json!({ "port": 80, "host": "10.0.0.1" }),
        &writer,
        &rig.host,
    )
    .await;
    assert_eq!(err_code(&malformed), "unsupported");

    for principal in [None, Some("remote-read-only")] {
        let (env, _tx, _rx) = rig.client_env(&[], None);
        if let Some(principal) = principal {
            let _ = env.browser_principal.set(principal.into());
        }
        let refused = handle_with_host(
            "cr".into(),
            "browser_check_local_port",
            &json!({ "port": 1 }),
            &env,
            &rig.host,
        )
        .await;
        assert_eq!(err_code(&refused), "forbidden", "principal {principal:?}");
    }
    drop(listener);
}

/// A release server has no debug console: even the tab's owner is refused,
/// as the desktop app refuses DevTools outside debug builds.
#[cfg(not(debug_assertions))]
#[tokio::test]
async fn release_build_refuses_debug_eval() {
    let rig = TestRig::new().await;
    let _dir = register_project(&rig, "proj-1");
    rig.host.claim_user_tab(USER_TAB, TabOwner::project_only("proj-1", Some("host-token".into())));
    rig.host.mark_test_tab_live(USER_TAB);
    let (owner_env, _tx, _rx) = rig.client_env(&[], Some("device-a"));
    let reply = handle_with_host(
        "rd".into(),
        "browser_tab_debug_eval",
        &json!({ "tabId": USER_TAB, "expression": "1", "projectId": "proj-1" }),
        &owner_env,
        &rig.host,
    )
    .await;
    assert_eq!(err_code(&reply), "unsupported");
}
