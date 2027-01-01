//! The answer to a permission that comes from outside a screen: a push action,
//! or a button in the messenger. Who may answer at all is for the way in to
//! say. What is the same for both is here: the policy of the host, whether the
//! request can be answered now, the first answer that wins, and what the crew's
//! ledger and the screens are told.

use std::sync::Arc;

use crate::crew::CrewStore;
use crate::web::host_policy::{self, RemotePolicy};
use crate::web::permissions::{PermissionRendezvous, RespondError};
use crate::web::sink::{ClientId, WsRelaySink};

/// Administrator policy is the one ceiling the owner cannot raise with the
/// per-device approve capability: a remote approval is still a remote write.
pub(crate) fn policy_refusal(policy: RemotePolicy) -> Option<(&'static str, &'static str)> {
    if policy.is_off() {
        Some((
            host_policy::REMOTE_POLICY_OFF_CODE,
            host_policy::ADMIN_OFF_MESSAGE,
        ))
    } else if policy.forces_view_only() {
        Some((
            crate::web::auth::devices::REMOTE_POLICY_VIEW_ONLY_CODE,
            host_policy::ADMIN_VIEW_ONLY_MESSAGE,
        ))
    } else {
        None
    }
}

/// Why a request takes no answer from outside now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NotNow {
    /// It can only be refused here: something in it has to be read on a screen.
    NeedsScreen,
    /// The host takes no answers yet.
    NotAttached,
    /// Another permission of its chat comes first.
    Queued,
}

/// Who answers, as the ledger and the screens name them.
pub(crate) struct Outside {
    pub(crate) device_id: String,
    pub(crate) device_name: String,
    /// What the other screens show: "Pixel (push)".
    pub(crate) answered_by: String,
}

/// A request that can be answered now.
pub(crate) struct Ready {
    relay: Arc<WsRelaySink>,
    rendezvous: Arc<PermissionRendezvous>,
    crew: Option<Arc<CrewStore>>,
    request_id: String,
}

/// Whether `request_id` can be answered now, and with a yes when `approve`.
/// Nothing is used up by asking.
pub(crate) fn ready(
    relay: &Arc<WsRelaySink>,
    crew: Option<Arc<CrewStore>>,
    request_id: &str,
    approve: bool,
) -> Result<Ready, NotNow> {
    let needs_screen = crew
        .as_ref()
        .is_some_and(|store| store.requests.needs_screen(request_id));
    if approve && needs_screen {
        return Err(NotNow::NeedsScreen);
    }
    let rendezvous = relay.rendezvous().ok_or(NotNow::NotAttached)?;
    if rendezvous.is_queued(request_id) {
        return Err(NotNow::Queued);
    }
    Ok(Ready {
        relay: Arc::clone(relay),
        rendezvous,
        crew,
        request_id: request_id.to_string(),
    })
}

impl Ready {
    /// Gives `option_id` as the answer. The first answer wins, wherever it came
    /// from. Without an option the request is cancelled.
    pub(crate) async fn give(
        self,
        option_id: Option<String>,
        by: Outside,
    ) -> Result<(), RespondError> {
        let (agent_id, session_id) = self
            .rendezvous
            .try_respond_as(
                ClientId::new(),
                &self.request_id,
                option_id.as_deref(),
                Some(by.answered_by.clone()),
            )
            .await?;
        if let Some(store) = &self.crew {
            let recorded = Some((by.device_id, Some(by.device_name)));
            if store
                .requests
                .answer(&self.request_id, option_id, recorded, None)
                .is_err()
            {
                tracing::warn!(
                    target: "termul::web::answer_outside",
                    "crew approval attribution could not be saved"
                );
            }
        }
        self.relay.notify_permission_resolved(
            &agent_id,
            &session_id,
            &self.request_id,
            Some(by.answered_by),
        );
        self.relay.refresh_pending_chat_activity();
        Ok(())
    }
}
