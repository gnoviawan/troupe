use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use serde_json::json;

use super::*;
use crate::acp::codex_agent::{CodexLaunchAuth, CodexLoginStatus, CodexSignInCheck};

type Hook = Box<dyn Fn() + Send + Sync>;

/// One login state for every home, with a count of the probes.
pub(crate) struct CountingLogins {
    signed_in: AtomicBool,
    probes: AtomicUsize,
    fails: AtomicBool,
    gate: tokio::sync::Semaphore,
    on_logout: parking_lot::Mutex<Option<Hook>>,
}

impl CountingLogins {
    pub(crate) fn set(&self, signed_in: bool) {
        self.signed_in.store(signed_in, Ordering::SeqCst);
    }

    pub(crate) fn probes(&self) -> usize {
        self.probes.load(Ordering::SeqCst)
    }

    pub(crate) fn on_logout(&self, hook: impl Fn() + Send + Sync + 'static) {
        *self.on_logout.lock() = Some(Box::new(hook));
    }
}

#[async_trait::async_trait]
impl CodexLoginStatus for CountingLogins {
    async fn login_status(
        &self,
        _home: Option<&Path>,
        _bin: Option<&str>,
        _path: Option<&str>,
    ) -> Result<Option<bool>, String> {
        self.probes.fetch_add(1, Ordering::SeqCst);
        let state = self.signed_in.load(Ordering::SeqCst);
        let _open = self.gate.acquire().await.unwrap();
        if self.fails.load(Ordering::SeqCst) {
            return Err("probe failed".to_string());
        }
        Ok(Some(state))
    }

    async fn logout(&self, _home: Option<&Path>) -> Result<(), String> {
        if let Some(hook) = self.on_logout.lock().as_ref() {
            hook();
        }
        Ok(())
    }
}

impl CodexAgentService {
    pub(crate) fn with_counted_logins_for_test(state_dir: &Path) -> (Self, Arc<CountingLogins>) {
        let probe = Arc::new(CountingLogins {
            signed_in: AtomicBool::new(true),
            probes: AtomicUsize::new(0),
            fails: AtomicBool::new(false),
            gate: tokio::sync::Semaphore::new(1000),
            on_logout: parking_lot::Mutex::default(),
        });
        let store = Arc::new(CodexAccountStore::new(state_dir, state_dir.join("shared")));
        (Self::with_probe(store, probe.clone()), probe)
    }
}

fn host() -> (
    tempfile::TempDir,
    Arc<CodexAgentService>,
    Arc<CountingLogins>,
) {
    let root = tempfile::tempdir().unwrap();
    let (service, probe) = CodexAgentService::with_counted_logins_for_test(root.path());
    (root, Arc::new(service), probe)
}

async fn listed(service: &CodexAgentService) -> Option<bool> {
    service.accounts_snapshot().await.unwrap().profiles[0].signed_in
}

fn on_default(service: &CodexAgentService) -> AgentId {
    let agent = AgentId::new();
    service.note_live_agent(&agent, &CodexLaunchAuth::Account("default".into()));
    agent
}

#[tokio::test(start_paused = true)]
async fn a_probe_is_shared_until_it_is_too_old() {
    let (_root, service, probe) = host();
    assert_eq!(listed(&service).await, Some(true));
    probe.set(false);
    assert_eq!(listed(&service).await, Some(true));
    assert_eq!(probe.probes(), 1);
    tokio::time::advance(LOGIN_MAX_AGE).await;
    assert_eq!(listed(&service).await, Some(false));
    assert_eq!(probe.probes(), 2);
}

#[tokio::test]
async fn callers_at_the_same_time_share_one_probe() {
    let (_root, service, probe) = host();
    let held = probe.gate.acquire_many(1000).await.unwrap();
    let lists: Vec<_> = (0..4)
        .map(|_| {
            let service = service.clone();
            tokio::spawn(async move { listed(&service).await })
        })
        .collect();
    while probe.probes() == 0 {
        tokio::task::yield_now().await;
    }
    tokio::task::yield_now().await;
    drop(held);
    for list in lists {
        assert_eq!(list.await.unwrap(), Some(true));
    }
    assert_eq!(probe.probes(), 1);
}

#[tokio::test]
async fn a_probe_that_began_before_an_invalidation_is_not_kept() {
    let (_root, service, probe) = host();
    probe.set(false);
    let held = probe.gate.acquire_many(1000).await.unwrap();
    let early = {
        let service = service.clone();
        tokio::spawn(async move { listed(&service).await })
    };
    while probe.probes() == 0 {
        tokio::task::yield_now().await;
    }
    probe.set(true);
    service.forget_login("default");
    drop(held);
    assert_eq!(early.await.unwrap(), Some(false));
    assert_eq!(listed(&service).await, Some(true));
}

#[tokio::test]
async fn a_failed_probe_is_not_kept() {
    let (_root, service, probe) = host();
    probe.fails.store(true, Ordering::SeqCst);
    assert_eq!(listed(&service).await, None);
    probe.fails.store(false, Ordering::SeqCst);
    assert_eq!(listed(&service).await, Some(true));
}

#[tokio::test]
async fn a_changed_auth_file_is_seen_at_once() {
    let (root, service, probe) = host();
    probe.set(false);
    assert_eq!(listed(&service).await, Some(false));
    probe.set(true);
    std::fs::create_dir_all(root.path().join("shared")).unwrap();
    std::fs::write(root.path().join("shared").join("auth.json"), "{}").unwrap();
    assert_eq!(listed(&service).await, Some(true));
}

#[tokio::test]
async fn a_choice_probes_afresh_and_corrects_the_cache() {
    let (_root, service, probe) = host();
    probe.set(false);
    assert_eq!(listed(&service).await, Some(false));
    probe.set(true);
    service
        .set_default_account("default", CodexSignInCheck::Required)
        .await
        .unwrap();
    assert_eq!(listed(&service).await, Some(true));
}

#[tokio::test]
async fn sign_in_and_removal_drop_the_cached_state() {
    let (_root, service, probe) = host();
    let work = service.insert_profile("Work").unwrap().id;
    listed(&service).await;
    assert_eq!(probe.probes(), 2);

    let mut config = crate::acp::config::AgentConfig {
        config_id: Some(crate::acp::codex_agent::CODEX_ACP_CONFIG_ID.into()),
        name: "Codex".into(),
        command: "npx".into(),
        args: vec![],
        env: HashMap::new(),
        allow_terminal: false,
    };
    service
        .prepare_sign_in_config(&mut config, &work)
        .await
        .unwrap();
    listed(&service).await;
    assert_eq!(probe.probes(), 3);

    let agent = AgentId::new();
    service.note_sign_in_agent(&agent, &work);
    service.agent_login_changed(&agent);
    listed(&service).await;
    assert_eq!(probe.probes(), 4);
    service.forget_live_agent(&agent);
    listed(&service).await;
    assert_eq!(probe.probes(), 5);

    service.remove_account(&work).await.unwrap();
    assert!(!service.auth.logins.slots.lock().contains_key(&work));
}

#[tokio::test]
async fn a_live_report_drops_the_cache_on_a_change() {
    let (_root, service, probe) = host();
    listed(&service).await;
    let agent = on_default(&service);
    let signed_in = json!({ "state": "authenticated", "accounts": [{ "label": "ChatGPT" }] });
    let signed_out = json!({ "state": "unauthenticated" });

    service.take_live_login(&agent, &signed_in, false);
    service.take_live_login(&agent, &json!({ "state": "unknown" }), false);
    service.take_live_login(&agent, &json!({ "authStatus": { "kind": "none" } }), true);
    listed(&service).await;
    assert_eq!(probe.probes(), 1, "an agreeing or unclear report keeps it");

    probe.set(false);
    service.take_live_login(&agent, &signed_out, false);
    assert_eq!(listed(&service).await, Some(false));
    assert_eq!(probe.probes(), 2);
}

#[tokio::test]
async fn a_first_report_before_the_agent_is_recorded_still_counts() {
    let (_root, service, probe) = host();
    listed(&service).await;
    probe.set(false);
    let agent = AgentId::new();
    service.take_live_login(&agent, &json!({ "authStatus": { "kind": "none" } }), true);
    assert_eq!(listed(&service).await, Some(true));
    service.note_live_agent(&agent, &CodexLaunchAuth::Account("default".into()));
    assert_eq!(listed(&service).await, Some(false));
}
