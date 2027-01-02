use std::time::Duration;

use super::*;
use crate::acp::antigravity_agent::AntigravityAgentService;

fn pending() -> (AntigravityAgentService, Arc<SignIn>) {
    let service = AntigravityAgentService::without_host_state();
    let id = AgentId("a1".to_string());
    let config: AgentConfig = serde_json::from_value(serde_json::json!({
        "configId": ANTIGRAVITY_ACP_CONFIG_ID, "name": "A", "command": "agy", "args": ["acp"],
    }))
    .unwrap();
    service.add_sign_in(&id, "default", config, false, |_| true);
    let sign_in = service.sign_in(&id).unwrap();
    (service, sign_in)
}

#[tokio::test]
async fn a_sign_in_ends_at_its_limit_or_when_cancelled() {
    let (service, sign_in) = pending();
    let never = std::future::pending::<Result<(), String>>;
    assert_eq!(
        bounded(&sign_in, never(), Duration::from_millis(10)).await,
        Err(sign_in::TIMED_OUT.to_string())
    );
    service.end_sign_in(&AgentId("a1".to_string()));
    assert_eq!(
        bounded(&sign_in, never(), Duration::from_secs(60)).await,
        Err(sign_in::CANCELLED.to_string())
    );
}

#[cfg(unix)]
mod with_cli {
    use super::*;
    use crate::acp::antigravity_agent::runtime::tests::{calls, fake_cli, steer};

    #[derive(Default)]
    struct Links(Mutex<Vec<serde_json::Value>>);

    impl EventSink for Links {
        fn emit(&self, event: &crate::web::sink::AcpEvent) {
            if event.type_ == events::EVENT_BROWSER_OPEN_REQUEST {
                self.0.lock().push(event.payload.clone());
            }
        }
    }

    struct Host {
        root: tempfile::TempDir,
        acp: Arc<AcpManager>,
        links: Arc<Links>,
    }

    fn host() -> Option<Host> {
        let root = tempfile::tempdir().unwrap();
        fake_cli(root.path())?;
        let links = Arc::new(Links::default());
        let service = AntigravityAgentService::with_runtime_for_test(root.path());
        let acp = AcpManager::new(vec![links.clone()]).with_antigravity_agent(Arc::new(service));
        Some(Host {
            root,
            acp: Arc::new(acp),
            links,
        })
    }

    impl Host {
        async fn start(&self, account: &str, link: bool) -> AgentId {
            let config = self
                .acp
                .antigravity_agent()
                .agent_config(None)
                .await
                .unwrap();
            let (outcome, used) = self
                .acp
                .spawn_antigravity_sign_in(config, account, None, link)
                .await
                .unwrap();
            assert_eq!(used, link);
            outcome.agent_id
        }

        fn authenticate(&self, id: &AgentId) -> tokio::task::JoinHandle<Result<(), String>> {
            let (acp, id) = (Arc::clone(&self.acp), id.clone());
            tokio::spawn(async move {
                acp.authenticate(&id, sign_in::GOOGLE_METHOD.to_string(), None)
                    .await
            })
        }

        async fn until(&self, done: impl Fn() -> bool) {
            for _ in 0..400 {
                if done() {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            panic!("timed out: {}", calls(self.root.path()));
        }

        async fn signed_in(&self, account: &str) -> Option<bool> {
            let snapshot = self
                .acp
                .antigravity_agent()
                .accounts_snapshot()
                .await
                .unwrap();
            snapshot
                .profiles
                .into_iter()
                .find(|row| row.id == account)
                .unwrap()
                .signed_in
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_pasted_code_signs_in_an_added_account() {
        let Some(h) = host() else { return };
        let work = h.acp.antigravity_agent().add_account("Work").unwrap().id;
        assert_eq!(h.signed_in(&work).await, Some(false));
        let id = h.start(&work, true).await;
        h.acp.logout(&id).await.unwrap();
        let run = h.authenticate(&id);
        h.until(|| !h.links.0.lock().is_empty()).await;
        let event = h.links.0.lock()[0].clone();
        assert_eq!(event["agentId"], id.0.as_str());
        assert_eq!(event["pasteCode"], true);
        assert_eq!(event["agentName"], "Google Antigravity");
        assert!(h
            .acp
            .deliver_auth_redirect(&id, String::new())
            .await
            .is_err());
        assert_eq!(
            h.acp.deliver_auth_redirect(&id, "good".to_string()).await,
            Ok(200)
        );
        assert_eq!(run.await.unwrap(), Ok(()));
        assert_eq!(h.signed_in(&work).await, Some(true));
        assert_eq!(h.signed_in("default").await, Some(false));
        assert!(!calls(h.root.path()).contains("rpc authenticate"));
        h.acp.kill(&id).await.unwrap();

        let config = h.acp.antigravity_agent().agent_config(None).await.unwrap();
        let usage = crate::acp::antigravity_agent::check_antigravity_usage(&h.acp, &work, config)
            .await
            .unwrap();
        assert_eq!(usage.windows[0].label, "Gemini Models · Weekly Limit");
        assert_eq!(usage.windows[0].percent, 40.0);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_browser_sign_in_shows_in_the_next_list() {
        let Some(h) = host() else { return };
        assert_eq!(h.signed_in("default").await, Some(false));
        let id = h.start("default", false).await;
        h.acp.logout(&id).await.unwrap();
        assert!(calls(h.root.path()).contains("rpc logout"));
        assert_eq!(h.authenticate(&id).await.unwrap(), Ok(()));
        assert_eq!(h.signed_in("default").await, Some(true));
        h.acp.kill(&id).await.unwrap();

        let config = h.acp.antigravity_agent().agent_config(None).await.unwrap();
        let usage =
            crate::acp::antigravity_agent::check_antigravity_usage(&h.acp, "default", config)
                .await
                .unwrap();
        assert_eq!(usage.windows[0].percent, 25.0);
        assert!(calls(h.root.path()).contains("usage --json"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn stopping_the_agent_ends_either_sign_in() {
        let Some(h) = host() else { return };
        steer(h.root.path(), "hang", "1");
        for link in [false, true] {
            let id = h.start("default", link).await;
            let run = h.authenticate(&id);
            h.until(|| {
                if link {
                    !h.links.0.lock().is_empty()
                } else {
                    calls(h.root.path()).contains("rpc authenticate")
                }
            })
            .await;
            h.acp.kill(&id).await.unwrap();
            let ended = tokio::time::timeout(Duration::from_secs(10), run)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(ended, Err(sign_in::CANCELLED.to_string()));
        }
    }
}
