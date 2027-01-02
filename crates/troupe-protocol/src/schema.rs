//! The JSON Schema of every contract type, the input of
//! `scripts/protocol/gen-ts.mjs`.

use schemars::generate::SchemaSettings;
use schemars::transform::{transform_subschemas, Transform};
use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde_json::{json, Map, Value};

use crate::{terminal, version, ws};

/// Path of the committed schema, relative to the crate root.
pub const SCHEMA_PATH: &str = "schema/protocol.schema.json";

/// Marks a property whose `null` differs from absent (`Option<Option<T>>`).
const NULLABLE_KEY: &str = "x-nullable";

/// The schemas describe what each side writes. An optional property is left
/// out when empty, never written as `null`, so its `null` branch is dropped
/// unless the property carries [`NULLABLE_KEY`].
#[derive(Clone)]
struct OptionalIsNeverNull;

impl Transform for OptionalIsNeverNull {
    fn transform(&mut self, schema: &mut Schema) {
        transform_subschemas(self, schema);
        let Some(object) = schema.as_object_mut() else {
            return;
        };
        let required: Vec<Value> = object
            .get("required")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let Some(Value::Object(properties)) = object.get_mut("properties") else {
            return;
        };
        for (name, property) in properties.iter_mut() {
            let Some(property) = property.as_object_mut() else {
                continue;
            };
            if property.remove(NULLABLE_KEY).is_some() || required.contains(&json!(name)) {
                continue;
            }
            drop_null_branch(property);
        }
    }
}

fn drop_null_branch(property: &mut Map<String, Value>) {
    let null = json!({ "type": "null" });
    if let Some(Value::Array(types)) = property.get_mut("type") {
        types.retain(|kind| kind != "null");
        if let [only] = types.as_slice() {
            let only = only.clone();
            property.insert("type".into(), only);
        }
    }
    if let Some(Value::Array(values)) = property.get_mut("enum") {
        values.retain(|value| !value.is_null());
        if let [only] = values.as_slice() {
            let only = only.clone();
            property.remove("enum");
            property.insert("const".into(), only);
        }
    }
    if let Some(Value::Array(branches)) = property.get_mut("anyOf") {
        branches.retain(|branch| *branch != null);
        if let [only] = branches.as_slice() {
            let Value::Object(only) = only.clone() else {
                return;
            };
            property.remove("anyOf");
            property.extend(only);
        }
    }
}

fn add<T: JsonSchema>(generator: &mut SchemaGenerator) {
    generator.subschema_for::<T>();
}

/// One document: the protocol constants and a `$defs` entry per type.
#[must_use]
pub fn protocol_schema() -> Value {
    let mut generator = SchemaSettings::draft2020_12()
        .for_serialize()
        .with_transform(OptionalIsNeverNull)
        .into_generator();
    let g = &mut generator;
    add::<ws::WsRequestType>(g);
    add::<ws::WsEventType>(g);
    add::<ws::WsWatchName>(g);
    add::<ws::WsErrorCode>(g);
    add::<ws::ReliabilityTier>(g);
    add::<ws::WsRequest>(g);
    add::<ws::WsServerFrame>(g);
    add::<ws::WsWatchReply>(g);
    add::<ws::WatchResyncDelta>(g);
    add::<ws::ChatHistoryWatchDelta>(g);
    add::<ws::AgentsWatchDelta>(g);
    add::<ws::ChatActivityWatchState>(g);
    add::<ws::ChatActivityWatchDelta>(g);
    add::<ws::ChatDetailsWatchState>(g);
    add::<ws::ChatDetailsWatchDelta>(g);
    add::<ws::FsWatchState>(g);
    add::<ws::FsWatchDelta>(g);
    add::<ws::StoreWatchState>(g);
    add::<ws::TerminalsWatchState>(g);
    add::<ws::SshWatchState>(g);
    add::<ws::SshWatchDelta>(g);
    add::<ws::SshHostKeyAnswer>(g);
    add::<ws::AuthHost>(g);
    add::<ws::AuthDevice>(g);
    add::<ws::DeviceAuthStatus>(g);
    add::<ws::DeviceAuthenticateReply>(g);
    add::<ws::RoutesChanged>(g);
    add::<ws::AuthChallenge>(g);
    add::<ws::DeviceAuthenticatePayload>(g);
    add::<ws::PairingCreatePayload>(g);
    add::<ws::PairingCreateReply>(g);
    add::<ws::DevicePublic>(g);
    add::<ws::DevicePairedEvent>(g);
    add::<ws::PushConfigPayload>(g);
    add::<ws::PushConfigReply>(g);
    add::<ws::PushKeys>(g);
    add::<ws::PushSubscription>(g);
    add::<ws::PushSubscribePayload>(g);
    add::<ws::PushSubscribeReply>(g);
    add::<ws::PushUnsubscribePayload>(g);
    add::<ws::PushUnsubscribeReply>(g);
    add::<ws::DevicesListPayload>(g);
    add::<ws::DevicesListReply>(g);
    add::<ws::DevicesRevokePayload>(g);
    add::<ws::DevicesRevokeReply>(g);
    add::<ws::DevicesApprovePayload>(g);
    add::<ws::DevicesRejectPayload>(g);
    add::<ws::DevicesSetAccessPayload>(g);
    add::<ws::DeviceSetCanApprovePayload>(g);
    add::<ws::DevicesRequestChangesPayload>(g);
    add::<ws::DevicesRequestChangesReply>(g);
    add::<ws::DevicesRejectReply>(g);
    add::<ws::DevicesRestorePayload>(g);
    add::<ws::DevicesForgetPayload>(g);
    add::<ws::DevicesForgetReply>(g);
    add::<ws::DeviceApprovedEvent>(g);
    add::<ws::DeviceRevokedEvent>(g);
    add::<ws::DeviceEnrolledEvent>(g);
    add::<ws::AcpAuthenticatePayload>(g);
    add::<ws::AcpAuthenticateReply>(g);
    add::<ws::DeleteSessionPayload>(g);
    add::<ws::RecordAgentSwitchPayload>(g);
    add::<ws::ChatReadMark>(g);
    add::<ws::ChatReadMarkReply>(g);
    add::<ws::SessionSubscribeReply>(g);
    add::<ws::SessionSnapshotEvent>(g);
    add::<ws::SessionCursorReply>(g);
    add::<ws::PersistedSessionSummary>(g);
    add::<ws::UserPromptEvent>(g);
    add::<ws::UserSteerEvent>(g);
    add::<ws::CancelPromptPayload>(g);
    add::<ws::SteerPromptPayload>(g);
    add::<ws::TextBlockMeta>(g);
    add::<ws::WrittenBy>(g);
    add::<ws::SteerOutcome>(g);
    add::<ws::SteerPromptReply>(g);
    add::<ws::StoreReadPayload>(g);
    add::<ws::StoreReadReply>(g);
    add::<ws::StoreWritePayload>(g);
    add::<ws::StoreDeviceWriteReply>(g);
    add::<ws::StoreSharedWriteReply>(g);
    add::<ws::StoreDeletePayload>(g);
    add::<ws::StoreDeleteReply>(g);
    add::<ws::StoreMigrateLegacyDevicePayload>(g);
    add::<ws::StoreMigrateLegacyDeviceReply>(g);
    add::<ws::AddProjectPayload>(g);
    add::<ws::UpdateProjectPayload>(g);
    add::<ws::RemoveProjectPayload>(g);
    add::<ws::ProjectBusyDetails>(g);
    add::<ws::WsCanvasMountReply>(g);
    add::<ws::WsCanvasReplyPayload>(g);
    add::<ws::WsAgentSummary>(g);
    add::<ws::BackgroundCommandList>(g);
    add::<ws::CrewMemberChat>(g);
    add::<ws::CrewRetainedChat>(g);
    add::<ws::CrewSkills>(g);
    add::<ws::CrewSkillDetail>(g);
    add::<ws::CrewSkillRefused>(g);
    add::<ws::CrewSkillPayload>(g);
    add::<ws::CrewSkillWritePayload>(g);
    add::<ws::CrewSkillSetPayload>(g);
    add::<ws::CrewSkillAnswerPayload>(g);
    add::<ws::CrewSkillUndoPayload>(g);
    add::<ws::CrewSkillFilePayload>(g);
    add::<ws::CrewSkillGivePayload>(g);
    add::<ws::CrewSkillGiven>(g);
    add::<ws::CrewPageTryPayload>(g);
    add::<ws::CrewPageTried>(g);
    add::<ws::CrewPageLookPayload>(g);
    add::<ws::CrewRoutinePage>(g);
    add::<ws::CrewPictureAddPayload>(g);
    add::<ws::CrewPictureAdded>(g);
    add::<ws::CrewPictureGetPayload>(g);
    add::<ws::CrewPicture>(g);
    add::<ws::CrewFolderAddPayload>(g);
    add::<ws::CrewFolderRemovePayload>(g);
    add::<ws::CrewFolders>(g);
    add::<ws::CrewProjectsSetPayload>(g);
    add::<ws::CrewProjects>(g);
    add::<ws::CrewTeams>(g);
    add::<ws::CrewTeamAnswerPayload>(g);
    add::<ws::CrewTeamRefused>(g);
    add::<ws::CrewRemembered>(g);
    add::<ws::CrewRememberedSetPayload>(g);
    add::<ws::CrewMade>(g);
    add::<ws::CrewMadeItems>(g);
    add::<ws::CrewWorksWatchState>(g);
    add::<ws::CrewWorksWatchDelta>(g);
    add::<ws::CrewWorkAnswerPayload>(g);
    add::<ws::CrewWorkReply>(g);
    add::<ws::CrewMessengerWatchState>(g);
    add::<ws::CrewMessengerConnectPayload>(g);
    add::<ws::CrewMessengerSetPayload>(g);
    add::<ws::CrewMessengerReply>(g);
    add::<ws::AccountEnrollmentGrantClaims>(g);
    add::<ws::EphemeralGithubCloneToken>(g);
    add::<ws::EnsureGithubRepoRequest>(g);
    add::<ws::EnsureGithubRepoReply>(g);
    add::<ws::GithubAccessibleRepo>(g);
    add::<ws::GithubReposReply>(g);
    add::<ws::ConnectLinkStatus>(g);
    add::<ws::HttpInvokeRequest>(g);
    add::<ws::HttpInvokeReply>(g);
    add::<terminal::WebTerminalRequestType>(g);
    add::<terminal::WebTerminalErrorCode>(g);
    add::<terminal::WebTerminalRequest>(g);
    add::<terminal::WebTerminalFrame>(g);
    add::<terminal::WebTerminalRoutesChanged>(g);
    add::<terminal::TerminalOutputFormat>(g);
    add::<terminal::WebTerminalBase64Frame>(g);
    add::<terminal::TerminalSpawnOptions>(g);
    add::<terminal::SpawnedTerminal>(g);
    add::<terminal::TerminalAttachResult>(g);
    add::<terminal::RotatedClaim>(g);
    let defs: Map<String, Value> = generator.take_definitions(true).into_iter().collect();
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "troupe-protocol",
        "x-constants": {
            "WS_PROTOCOL_VERSION": version::WS_PROTOCOL_VERSION,
            "MAX_CLIENT_ID_LEN": version::MAX_CLIENT_ID_LEN,
            "MAX_COMMAND_ID_LEN": version::MAX_COMMAND_ID_LEN,
            "STORE_VALUE_MAX_BYTES": version::STORE_VALUE_MAX_BYTES,
        },
        "$defs": defs,
    })
}
