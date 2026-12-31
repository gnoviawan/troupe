use std::collections::BTreeSet;
use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PushConfigPayload {}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PushConfigReply { pub public_key: String, pub supported: crate::True }
#[derive(Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PushKeys { pub p256dh: String, pub auth: String }
impl fmt::Debug for PushKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PushKeys").field("p256dh", &"<redacted>").field("auth", &"<redacted>").finish()
    }
}
#[derive(Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PushSubscription {
    pub endpoint: String, pub keys: PushKeys,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expiration_time: Option<u64>,
}
impl fmt::Debug for PushSubscription {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PushSubscription")
            .field("endpoint", &redacted_endpoint(&self.endpoint))
            .field("keys", &self.keys)
            .field("expiration_time", &self.expiration_time)
            .finish()
    }
}
fn redacted_endpoint(endpoint: &str) -> String {
    let Some(scheme_end) = endpoint.find("://") else { return "<redacted>".into() };
    let rest = &endpoint[scheme_end + 3..];
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let host = authority.rsplit('@').next().unwrap_or(authority);
    format!("{}://{}/<redacted>", &endpoint[..scheme_end], host)
}
/// A kind of push a device can ask for. `turn-failed` is a turn that ended with
/// `error`, `timeout` or `crashed`; `turn-finished` is every other end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PushKind {
    PermissionNeeded,
    QuestionWaiting,
    TurnFinished,
    TurnFailed,
    DevicePaired,
    DeviceChangesRequested,
    // A word from a newer client. It matches no push.
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}
#[derive(Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PushSubscribePayload {
    pub subscription: PushSubscription,
    pub origin: String,
    pub hide_content: bool,
    /// The only pushes to send. Absent means every push, empty means none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kinds: Option<BTreeSet<PushKind>>,
}
impl fmt::Debug for PushSubscribePayload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PushSubscribePayload")
            .field("subscription", &self.subscription)
            .field("origin", &self.origin)
            .field("hide_content", &self.hide_content)
            .field("kinds", &self.kinds)
            .finish()
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PushSubscribeReply { pub id: String }
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PushUnsubscribePayload { pub id: String }
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PushUnsubscribeReply {}
