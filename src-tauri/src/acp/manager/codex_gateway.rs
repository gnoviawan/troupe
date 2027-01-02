//! The custom model gateway of codex-acp.
//!
//! codex-acp offers its `gateway` sign-in only to a client that declares
//! `auth._meta.gateway: true`, and keeps the gateway for one process. The host
//! remembers the gateway in memory and gives it to later processes of the same
//! config and Codex home. Nothing of it reaches the disk or the log. A sign-in
//! with another method, or a sign-out, forgets it.

use std::sync::Weak;

use super::*;
use crate::acp::codex_agent::{CODEX_ACP_CONFIG_ID, CODEX_HOME_ENV};

const METHOD: &str = "gateway";
/// codex-acp restarts its app server to take a gateway.
const RESTORE_LIMIT: Duration = Duration::from_secs(20);

type Registry = Mutex<HashMap<AgentId, AgentEntry>>;

/// Whose gateway it is: one manager, one config, one Codex home.
#[derive(Clone)]
struct Owner {
    /// Held weakly, so the address of a dropped manager is not reused.
    manager: Weak<Registry>,
    config: String,
    home: String,
}

impl Owner {
    fn is(&self, other: &Owner) -> bool {
        self.manager.ptr_eq(&other.manager)
            && self.config == other.config
            && self.home == other.home
    }
}

#[derive(Default)]
struct Memory {
    running: HashMap<AgentId, Owner>,
    gateways: Vec<(Owner, GatewayAuthInput)>,
}

impl Memory {
    fn of(&self, owner: &Owner) -> Option<GatewayAuthInput> {
        self.gateways
            .iter()
            .find(|(held, _)| held.is(owner))
            .map(|(_, gateway)| gateway.clone())
    }

    fn set(&mut self, owner: Owner, gateway: Option<GatewayAuthInput>) -> bool {
        self.gateways
            .retain(|(held, _)| held.manager.strong_count() > 0);
        let before = self.gateways.len();
        self.gateways.retain(|(held, _)| !held.is(&owner));
        let forgotten = self.gateways.len() < before;
        if let Some(gateway) = gateway {
            self.gateways.push((owner, gateway));
        }
        forgotten
    }
}

static MEMORY: LazyLock<Mutex<Memory>> = LazyLock::new(Mutex::default);

/// True for the managed Codex agent and for a process launched from the
/// `codex-acp` package or binary.
pub(super) fn is_codex_acp(config: &AgentConfig) -> bool {
    matches!(
        config.config_id.as_deref(),
        Some(CODEX_ACP_CONFIG_ID | "codex-acp")
    ) || std::iter::once(&config.command)
        .chain(&config.args)
        .any(|part| part.contains("codex-acp"))
}

/// Lists a running Codex agent until dropped.
pub(super) struct Attached(Option<AgentId>);

impl Drop for Attached {
    fn drop(&mut self) {
        if let Some(agent_id) = &self.0 {
            MEMORY.lock().running.remove(agent_id);
        }
    }
}

/// `config` is the prepared one: its `CODEX_HOME` names the account.
pub(super) fn attach(
    agent_id: &AgentId,
    config: &AgentConfig,
    manager: &Arc<Registry>,
) -> Attached {
    if !is_codex_acp(config) {
        return Attached(None);
    }
    let owner = Owner {
        manager: Arc::downgrade(manager),
        config: stable_agent_namespace(config).unwrap_or_else(|| config.command.clone()),
        home: config
            .env
            .get(CODEX_HOME_ENV)
            .map(|home| home.trim().to_string())
            .unwrap_or_default(),
    };
    MEMORY.lock().running.insert(agent_id.clone(), owner);
    Attached(Some(agent_id.clone()))
}

pub(super) fn is_codex(agent_id: &AgentId) -> bool {
    MEMORY.lock().running.contains_key(agent_id)
}

/// Declare gateway support the way codex-acp reads it. Other agents keep the
/// default capabilities.
pub(super) fn advertise(agent_id: &AgentId, mut initialize: UntypedMessage) -> UntypedMessage {
    advertise_in(agent_id, &mut initialize.params);
    initialize
}

/// [`advertise`] on the params of an `initialize`.
pub(super) fn advertise_in(agent_id: &AgentId, params: &mut Value) {
    if !is_codex(agent_id) {
        return;
    }
    if let Some(auth) = params
        .pointer_mut("/clientCapabilities/auth")
        .and_then(Value::as_object_mut)
    {
        let meta = auth.entry("_meta").or_insert_with(|| serde_json::json!({}));
        if let Some(meta) = meta.as_object_mut() {
            meta.insert(METHOD.to_string(), Value::Bool(true));
        }
    }
}

/// Give a new process the gateway remembered for its config, before anyone
/// can open a session on it.
pub(super) async fn restore(
    cx: &ConnectionTo<Agent>,
    agent_id: &AgentId,
    methods: &[AuthMethodInfo],
) {
    let gateway = {
        let memory = MEMORY.lock();
        memory
            .running
            .get(agent_id)
            .and_then(|owner| memory.of(owner))
    };
    let Some(gateway) = gateway else { return };
    if !methods.iter().any(|method| method.id == METHOD) {
        log::warn!(
            "[acp] agent {agent_id} no longer offers a gateway; the remembered one is unused"
        );
        return;
    }
    let request = AuthenticateRequest::new(METHOD).meta(gateway_auth_meta(&gateway));
    match tokio::time::timeout(RESTORE_LIMIT, cx.send_request(request).block_task()).await {
        Ok(Ok(_)) => log::info!("[acp] agent {agent_id} uses the remembered gateway"),
        // The error may repeat the gateway's address.
        Ok(Err(error)) => {
            log::warn!(
                "[acp] agent {agent_id} refused the remembered gateway ({:?})",
                error.code
            );
            remember(agent_id, None);
        }
        Err(_) => log::warn!("[acp] agent {agent_id} did not take the remembered gateway in time"),
    }
}

/// An `authenticate` succeeded. Every method but `gateway` clears the gateway
/// in codex-acp.
pub(super) fn signed_in(agent_id: &AgentId, credential: Option<&AuthCredential>) {
    match credential {
        Some(AuthCredential::Gateway(gateway)) => remember(agent_id, Some(gateway.clone())),
        _ => remember(agent_id, None),
    }
}

pub(super) fn signed_out(agent_id: &AgentId) {
    remember(agent_id, None);
}

fn remember(agent_id: &AgentId, gateway: Option<GatewayAuthInput>) {
    let mut memory = MEMORY.lock();
    let Some(owner) = memory.running.get(agent_id).cloned() else {
        return;
    };
    let kept = gateway.is_some();
    let forgotten = memory.set(owner, gateway);
    if kept {
        log::info!("[acp] agent {agent_id}: gateway remembered for later starts");
    } else if forgotten {
        log::info!("[acp] agent {agent_id}: remembered gateway forgotten");
    }
}

#[cfg(test)]
#[path = "codex_gateway_tests.rs"]
mod tests;
