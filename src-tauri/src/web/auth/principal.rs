use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, Weak};

use parking_lot::{Mutex, RwLock};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::identity::HostIdentity;
use super::persistence::{Error, Result};
use super::registry::{Access, Approval, Device, DeviceRegistry};
use troupe_protocol::ws::{DeviceAccess, DeviceApproval, DeviceAuthStatus};

pub const DEVICE_PENDING_CODE: &str = "DEVICE_PENDING";
pub const DEVICE_REVOKED_CODE: &str = "DEVICE_REVOKED";
pub const DEVICE_REJECTED_CODE: &str = "DEVICE_REJECTED";
pub const AUTH_STATUS_REQUEST: &str = "get_auth_status";
pub const DEVICE_PENDING_MESSAGE: &str = "device is waiting for approval";
pub const DEVICE_REVOKED_MESSAGE: &str = "device authorization was revoked";
pub const DEVICE_REJECTED_MESSAGE: &str = "device authorization was rejected";

/// The authenticated device identity of one socket. `device_id` is the
/// registry-backed device id on a signed v2 socket and stays distinct from
/// the tab-scoped `clientInstanceId`. Legacy bearer sockets are explicitly
/// marked so later enrollment work cannot mistake them for proof of a device
/// key; host-local sockets keep their separate host privilege.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DevicePrincipal {
    Device {
        device_id: String,
        access: Access,
        approval: Approval,
    },
    Legacy {
        device_id: String,
    },
    HostLocal {
        device_id: String,
    },
}

impl DevicePrincipal {
    pub fn device_id(&self) -> &str {
        match self {
            Self::Device { device_id, .. } | Self::Legacy { device_id } | Self::HostLocal { device_id } => device_id,
        }
    }

    pub fn signed_device(&self) -> Option<(&str, &Access, &Approval)> {
        match self {
            Self::Device { device_id, access, approval } => Some((device_id, access, approval)),
            _ => None,
        }
    }
}

/// The live approval state of a registry-backed device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveDeviceState {
    Approved,
    Pending,
    Rejected,
    Revoked,
}

/// One host's in-memory device registry. Authentication refreshes it from
/// the crash-safe files; after that every socket operation reads this cheap
/// shared handle. Mutations go through this service so a revoke or approval
/// is visible to every live socket as soon as it is committed.
pub(crate) struct DeviceSocketCancellation {
    pub(crate) device_id: String,
    pub(crate) connection_id: String,
    pub(crate) token: CancellationToken,
    pub(crate) teardown: tokio::sync::watch::Receiver<bool>,
}

/// Removes a signed socket's cancellation entry when its connection drops.
pub(crate) struct DeviceSocketRegistration {
    auth: Weak<RemoteAuth>,
    connection_id: String,
    teardown: tokio::sync::watch::Sender<bool>,
}

impl Drop for DeviceSocketRegistration {
    fn drop(&mut self) {
        if let Some(auth) = self.auth.upgrade() {
            auth.device_cancellations
                .lock()
                .retain(|socket| socket.connection_id != self.connection_id);
        }
        let _ = self.teardown.send(true);
    }
}

pub struct RemoteAuth {
    pub(crate) push: Mutex<crate::web::push::subscriptions::Subscriptions>,
    dir: PathBuf,
    pub(crate) storage_dir: PathBuf,
    host: RwLock<HostIdentity>,
    pub(crate) registry: RwLock<DeviceRegistry>,
    pub(crate) pairing: Mutex<super::pairing::PairingStore>,
    pub(crate) trust_sockets: Mutex<Vec<super::pairing::TrustSocket>>,
    pub(crate) device_cancellations: Mutex<Vec<DeviceSocketCancellation>>,
    /// In-memory state of requests to make changes (codes, cooldowns).
    pub(crate) change_requests: Mutex<super::change_requests::ChangeRequests>,
    /// Push-answer token issuer/verifier for this host. Shared by the push
    /// dispatcher and the unauthenticated answer endpoint.
    pub(crate) push_answers: crate::web::push::answer_token::AnswerAuthority,
}

/// The computer's one name when nothing better is saved: the Connect name,
/// else the OS hostname (#2840 H1). Never the old literal "Troupe".
fn preferred_host_name(dir: &Path) -> String {
    super::connect_grant::ConnectConfigFile::load_or_default(dir)
        .display_name
        .and_then(|name| super::identity::clean_display_name(&name))
        .unwrap_or_else(crate::remote::connect_service::default_host_display_name)
}

/// Load (or create) the host identity under its one name. An identity still
/// named the pre-#2840 default takes the preferred name once. The first start's
/// registry seed creates it here too, so a new install never names itself "Host".
pub(super) fn open_host_identity(dir: &Path) -> Result<HostIdentity> {
    let preferred = preferred_host_name(dir);
    let host = HostIdentity::load_or_create(dir, &preferred)?;
    if host.display_name == super::identity::LEGACY_DEFAULT_NAME
        && preferred != super::identity::LEGACY_DEFAULT_NAME
    {
        match HostIdentity::rename(dir, &preferred) {
            Ok(renamed) => {
                log::info!("Remote host identity took its computer name");
                return Ok(renamed);
            }
            Err(_) => log::warn!("Remote host identity kept its legacy name: rename failed"),
        }
    }
    Ok(host)
}

impl RemoteAuth {
    fn open(dir: PathBuf, normalized_dir: PathBuf) -> Result<Arc<Self>> {
        crate::web::host_secrets::protect_auth_dir(&dir);
        let host = open_host_identity(&dir)?;
        // The first start could not write the registry: write it now, approval on, rather
        // than let `load` create it with approval off. Still failing, remote auth stays shut.
        if DeviceRegistry::seed_pending(&normalized_dir) {
            DeviceRegistry::seed_new_install(&dir)?;
        }
        let registry = DeviceRegistry::load(&dir)?;
        Ok(Arc::new(Self {
            push: Mutex::new(crate::web::push::subscriptions::Subscriptions::default()),
            dir: normalized_dir,
            storage_dir: dir.clone(),
            host: RwLock::new(host),
            registry: RwLock::new(registry),
            pairing: Mutex::new(super::pairing::PairingStore::new()),
            trust_sockets: Mutex::new(Vec::new()),
            device_cancellations: Mutex::new(Vec::new()),
            change_requests: Mutex::new(super::change_requests::ChangeRequests::default()),
            push_answers: crate::web::push::answer_token::AnswerAuthority::new(dir),
        }))
    }

    /// The shared service for one state directory. The cache holds only a
    /// weak reference: a host keeps the service in its connection runtime,
    /// while tests and one-shot sockets cannot leak one service per tempdir.
    pub fn shared(dir: PathBuf) -> Result<Arc<Self>> {
        let key = normalized_state_dir(&dir);
        let cache = REGISTRIES.get_or_init(|| RwLock::new(HashMap::new()));
        let mut cache = cache.write();
        if let Some(service) = cache.get(&key).and_then(Weak::upgrade) {
            service.activate_host_local_sockets();
            return Ok(service);
        }
        let service = Self::open(dir, key.clone())?;
        service.activate_host_local_sockets();
        cache.insert(key, Arc::downgrade(&service));
        Ok(service)
    }

    pub fn dir(&self) -> &std::path::Path { &self.dir }

    /// The already-open shared service for `dir`, if remote access has been
    /// activated. Unlike [`Self::shared`], this never creates identity files.
    #[must_use]
    pub fn shared_open(dir: &Path) -> Option<Arc<Self>> {
        let key = normalized_state_dir(dir);
        REGISTRIES
            .get()
            .and_then(|cache| cache.read().get(&key).and_then(Weak::upgrade))
    }

    /// This host's identity. A copy: a rename may replace it at any time.
    pub fn host(&self) -> HostIdentity {
        self.host.read().clone()
    }

    /// Rename this computer (#2840 H1): the device-trust name follows the
    /// Troupe Connect computer name, so every device sees one name. Applies
    /// to new challenges at once; no restart.
    pub fn rename_host(&self, name: &str) -> Result<HostIdentity> {
        let mut host = self.host.write();
        let renamed = HostIdentity::rename(&self.storage_dir, name)?;
        *host = renamed.clone();
        Ok(renamed)
    }

    pub fn refresh(&self) -> Result<()> {
        let mut current = self.registry.write();
        let fresh = DeviceRegistry::load(&self.storage_dir)?;
        *current = fresh;
        Ok(())
    }

    pub fn with_registry<R>(&self, read: impl FnOnce(&DeviceRegistry) -> R) -> R {
        read(&self.registry.read())
    }

    pub fn device(&self, id: &str) -> Option<Device> {
        self.registry.read().devices.iter().find(|device| device.id == id).cloned()
    }

    pub fn approve(&self, id: &str, access: Access) -> Result<()> {
        self.registry.write().approve(&self.storage_dir, id, access)
    }

    /// A device signed in with its saved credential: it was seen now. A failed write
    /// only leaves the older time; the sign-in stands.
    pub fn note_seen(&self, id: &str, time: u64) {
        if self.registry.write().touch_last_seen(&self.storage_dir, id, time).is_err() {
            log::warn!("Remote device last-seen update failed");
        }
    }

    pub fn revoke(&self, id: &str) -> Result<()> {
        self.registry.write().revoke(&self.storage_dir, id)?;
        if self.push.lock().revoke(self, id).is_err() { log::warn!("Remote push cleanup failed after revocation"); }
        crate::web::push::events::notify_device_revoked(&self.host.read().id, id);
        Ok(())
    }

    /// Register one signed socket for targeted revocation. `/ws` additionally
    /// uses its trust-socket outbound queue so its close frame is typed and
    /// ordered; this token is the shared cancellation signal every surface
    /// watches while its connection owns teardown.
    pub(crate) fn register_device_cancellation(
        self: &Arc<Self>,
        connection_id: String,
        device_id: String,
        token: CancellationToken,
    ) -> DeviceSocketRegistration {
        let (teardown_tx, teardown_rx) = tokio::sync::watch::channel(false);
        let mut sockets = self.device_cancellations.lock();
        sockets.retain(|socket| socket.connection_id != connection_id);
        sockets.push(DeviceSocketCancellation {
            device_id,
            connection_id: connection_id.clone(),
            token,
            teardown: teardown_rx,
        });
        DeviceSocketRegistration {
            auth: Arc::downgrade(self),
            connection_id,
            teardown: teardown_tx,
        }
    }

    /// Cancel every signed socket belonging to `device_id`. The caller
    /// invokes this only after the registry mutation has committed.
    /// Cancel every signed socket belonging to `device_id` except one
    /// connection. The excluded self-revoking `/ws` connection still converges
    /// through its live-state watchdog after its acknowledgement is queued.
    pub(crate) fn cancel_device_sockets_except(
        &self,
        device_id: &str,
        except: Option<&str>,
    ) -> Vec<tokio::sync::watch::Receiver<bool>> {
        let targets: Vec<(CancellationToken, tokio::sync::watch::Receiver<bool>)> = self
            .device_cancellations
            .lock()
            .iter()
            .filter(|socket| socket.device_id == device_id)
            .filter(|socket| except != Some(socket.connection_id.as_str()))
            .map(|socket| (socket.token.clone(), socket.teardown.clone()))
            .collect();
        for (token, _) in &targets {
            token.cancel();
        }
        targets.into_iter().map(|(_, teardown)| teardown).collect()
    }

    pub fn live_state(&self, id: &str) -> LiveDeviceState {
        let Some(device) = self.device(id) else {
            return LiveDeviceState::Revoked;
        };
        if device.revoked {
            LiveDeviceState::Revoked
        } else {
            match device.approval {
                Approval::Approved => LiveDeviceState::Approved,
                Approval::Pending => LiveDeviceState::Pending,
                Approval::Rejected => LiveDeviceState::Rejected,
            }
        }
    }

    pub fn status_payload(&self, id: &str) -> Result<Value> {
        let device = self.device(id).ok_or(Error::MissingDevice)?;
        if device.revoked {
            return Err(Error::MissingDevice);
        }
        Ok(serde_json::to_value(DeviceAuthStatus {
            device_id: device.id,
            approval: wire_approval(&device.approval),
            access: wire_access(&device.access),
        })
        .expect("device auth status serializes"))
    }
}


fn wire_access(access: &Access) -> DeviceAccess {
    match access {
        Access::ViewOnly => DeviceAccess::ViewOnly,
        Access::FullControl => DeviceAccess::FullControl,
    }
}

fn wire_approval(approval: &Approval) -> DeviceApproval {
    match approval {
        Approval::Pending => DeviceApproval::Pending,
        Approval::Approved => DeviceApproval::Approved,
        Approval::Rejected => DeviceApproval::Rejected,
    }
}

pub(crate) fn normalized_state_dir(dir: &Path) -> PathBuf {
    let absolute = std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
    if let Ok(canonical) = std::fs::canonicalize(&absolute) {
        return canonical;
    }
    // Canonicalize the nearest existing ancestor so symlinked parents produce
    // the same key before and after `dir` is created, without creating dirs.
    let mut suffix = Vec::new();
    let mut ancestor = absolute.as_path();
    while let Some(name) = ancestor.file_name() {
        suffix.push(name.to_os_string());
        let Some(parent) = ancestor.parent() else {
            break;
        };
        if let Ok(mut canonical) = std::fs::canonicalize(parent) {
            for component in suffix.into_iter().rev() {
                canonical.push(component);
            }
            return canonical;
        }
        ancestor = parent;
    }
    absolute
}

static REGISTRIES: OnceLock<RwLock<HashMap<PathBuf, Weak<RemoteAuth>>>> = OnceLock::new();

/// Whether a socket authenticated with `authenticated_approval` must be
/// disconnected for `state`. Pending sockets stay open so they can poll
/// `get_auth_status`; an approved socket closes when the registry no longer
/// says Approved, and every signed socket closes on rejection or revocation.
pub(crate) fn device_socket_must_close(
    state: LiveDeviceState,
    authenticated_approval: &Approval,
) -> bool {
    match state {
        LiveDeviceState::Approved => false,
        LiveDeviceState::Pending => matches!(authenticated_approval, Approval::Approved),
        LiveDeviceState::Rejected | LiveDeviceState::Revoked => true,
    }
}

/// The refusal for a live registry state. `Approved` has no refusal.
pub fn state_refusal(state: LiveDeviceState) -> Option<(&'static str, &'static str)> {
    match state {
        LiveDeviceState::Approved => None,
        LiveDeviceState::Pending => Some((DEVICE_PENDING_CODE, DEVICE_PENDING_MESSAGE)),
        LiveDeviceState::Rejected => Some((DEVICE_REJECTED_CODE, DEVICE_REJECTED_MESSAGE)),
        LiveDeviceState::Revoked => Some((DEVICE_REVOKED_CODE, DEVICE_REVOKED_MESSAGE)),
    }
}
