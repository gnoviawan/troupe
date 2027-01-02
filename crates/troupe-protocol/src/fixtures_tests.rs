//! Every recorded frame parses into its contract type and serializes back to
//! the same JSON value. A field the type drops or renames fails here.

use std::collections::BTreeMap;
use std::path::Path;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::terminal::*;
use crate::ws::*;

/// One hand-written fixture: a frame the recorder cannot produce live.
#[derive(Deserialize)]
struct Handwritten {
    file: String,
    name: String,
    #[serde(rename = "_handwritten")]
    handwritten: bool,
    source: String,
    frame: Value,
}

fn read(file: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join(file);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{file}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{file}: {e}"))
}

fn handwritten() -> Vec<Handwritten> {
    serde_json::from_value(read("handwritten.json")).expect("handwritten.json entries")
}

/// The live frames of `file` plus its hand-written ones, by name.
fn fixtures(file: &str) -> BTreeMap<String, Value> {
    let mut frames: BTreeMap<String, Value> =
        serde_json::from_value(read(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
    for entry in handwritten().into_iter().filter(|entry| entry.file == file) {
        assert!(
            frames.insert(entry.name.clone(), entry.frame).is_none(),
            "{file} {} is both live and hand-written",
            entry.name
        );
    }
    frames
}

/// Parse `value` as `T`, serialize it back and require the same JSON value.
fn round_trip<T: DeserializeOwned + Serialize>(label: &str, value: &Value) -> T {
    let parsed: T = serde_json::from_value(value.clone()).unwrap_or_else(|e| {
        panic!(
            "{label} does not parse as {}: {e}",
            std::any::type_name::<T>()
        )
    });
    let back = serde_json::to_value(&parsed).expect("serialize");
    assert_eq!(
        &back,
        value,
        "{label} changed on the round trip through {}",
        std::any::type_name::<T>()
    );
    parsed
}

fn payload<'a>(label: &str, frame: &'a Value) -> &'a Value {
    frame
        .get("payload")
        .unwrap_or_else(|| panic!("{label} has no payload"))
}

#[test]
fn every_ws_request_round_trips() {
    let frames = fixtures("ws-request.json");
    for kind in WsRequestType::ALL {
        assert!(
            frames.contains_key(kind.as_str()),
            "no ws-request fixture for {}",
            kind.as_str()
        );
    }
    for (name, frame) in &frames {
        let label = format!("ws-request {name}");
        let request: WsRequest = round_trip(&label, frame);
        assert_eq!(request.kind.as_str(), name);
        let body = &request.payload;
        match request.kind {
            WsRequestType::Authenticate => drop(round_trip::<AcpAuthenticatePayload>(&label, body)),
            WsRequestType::StoreRead => drop(round_trip::<StoreReadPayload>(&label, body)),
            WsRequestType::StoreWrite => drop(round_trip::<StoreWritePayload>(&label, body)),
            WsRequestType::StoreDelete => drop(round_trip::<StoreDeletePayload>(&label, body)),
            WsRequestType::StoreMigrateLegacyDevice => {
                drop(round_trip::<StoreMigrateLegacyDevicePayload>(&label, body));
            }
            WsRequestType::AddProject => drop(round_trip::<AddProjectPayload>(&label, body)),
            WsRequestType::UpdateProject => drop(round_trip::<UpdateProjectPayload>(&label, body)),
            WsRequestType::RemoveProject => drop(round_trip::<RemoveProjectPayload>(&label, body)),
            WsRequestType::DeleteSession => drop(round_trip::<DeleteSessionPayload>(&label, body)),
            WsRequestType::RecordAgentSwitch => {
                drop(round_trip::<RecordAgentSwitchPayload>(&label, body));
            }
            WsRequestType::MarkChatRead => drop(round_trip::<ChatReadMark>(&label, body)),
            WsRequestType::CancelPrompt => drop(round_trip::<CancelPromptPayload>(&label, body)),
            WsRequestType::SteerPrompt => drop(round_trip::<SteerPromptPayload>(&label, body)),
            WsRequestType::CanvasReply => drop(round_trip::<WsCanvasReplyPayload>(&label, body)),
            WsRequestType::PairingCreate => {
                let _ = round_trip::<PairingCreatePayload>(&label, body);
            }
            WsRequestType::PushConfig => drop(round_trip::<PushConfigPayload>(&label, body)),
            WsRequestType::PushSubscribe => drop(round_trip::<PushSubscribePayload>(&label, body)),
            WsRequestType::PushUnsubscribe => drop(round_trip::<PushUnsubscribePayload>(&label, body)),
            WsRequestType::DevicesList => drop(round_trip::<DevicesListPayload>(&label, body)),
            WsRequestType::DevicesRevoke => drop(round_trip::<DevicesRevokePayload>(&label, body)),
            WsRequestType::DevicesApprove => drop(round_trip::<DevicesApprovePayload>(&label, body)),
            WsRequestType::DevicesReject => drop(round_trip::<DevicesRejectPayload>(&label, body)),
            WsRequestType::DevicesSetAccess => drop(round_trip::<DevicesSetAccessPayload>(&label, body)),
            WsRequestType::DeviceSetCanApprove => {
                drop(round_trip::<DeviceSetCanApprovePayload>(&label, body));
            }
            WsRequestType::DevicesRequestChanges => {
                let _ = round_trip::<DevicesRequestChangesPayload>(&label, body);
            }
            WsRequestType::DevicesRestore => drop(round_trip::<DevicesRestorePayload>(&label, body)),
            WsRequestType::DevicesForget => drop(round_trip::<DevicesForgetPayload>(&label, body)),
            WsRequestType::HttpInvoke => drop(round_trip::<HttpInvokeRequest>(&label, body)),
            WsRequestType::CrewWorkAnswer => {
                drop(round_trip::<CrewWorkAnswerPayload>(&label, body));
            }
            WsRequestType::CrewPageTry => drop(round_trip::<CrewPageTryPayload>(&label, body)),
            WsRequestType::CrewPageLook => drop(round_trip::<CrewPageLookPayload>(&label, body)),
            WsRequestType::CrewPictureAdd => {
                drop(round_trip::<CrewPictureAddPayload>(&label, body));
            }
            WsRequestType::CrewPictureGet => {
                drop(round_trip::<CrewPictureGetPayload>(&label, body));
            }
            WsRequestType::CrewFolderAdd => {
                drop(round_trip::<CrewFolderAddPayload>(&label, body));
            }
            WsRequestType::CrewFolderRemove => {
                drop(round_trip::<CrewFolderRemovePayload>(&label, body));
            }
            WsRequestType::CrewProjectsSet => {
                drop(round_trip::<CrewProjectsSetPayload>(&label, body));
            }
            WsRequestType::CrewTeamAnswer => {
                drop(round_trip::<CrewTeamAnswerPayload>(&label, body));
            }
            WsRequestType::CrewMessengerConnect => {
                drop(round_trip::<CrewMessengerConnectPayload>(&label, body));
            }
            WsRequestType::CrewMessengerSet => {
                let _ = round_trip::<CrewMessengerSetPayload>(&label, body);
            }
            WsRequestType::SshSessionRespondHostKey => {
                drop(round_trip::<SshHostKeyAnswer>(&label, body));
            }
            _ => {}
        }
    }
}

/// The typed reply payload of a request, where the contract names one. A
/// fixture named `<request>.<case>` is a second reply to the same request.
fn check_reply_payload(name: &str, label: &str, body: &Value) {
    match name {
        "authenticate" if body.get("device").is_some() => {
            drop(round_trip::<DeviceAuthenticateReply>(label, body));
        }
        "authenticate" => drop(round_trip::<AcpAuthenticateReply>(label, body)),
        "get_auth_status" => drop(round_trip::<DeviceAuthStatus>(label, body)),
        "pairing.create" => drop(round_trip::<PairingCreateReply>(label, body)),
        "push.config" => drop(round_trip::<PushConfigReply>(label, body)),
        "steer_prompt" => drop(round_trip::<SteerPromptReply>(label, body)),
        "push.subscribe" => drop(round_trip::<PushSubscribeReply>(label, body)),
        "push.unsubscribe" => drop(round_trip::<PushUnsubscribeReply>(label, body)),
        "devices.list" => drop(round_trip::<DevicesListReply>(label, body)),
        "devices.revoke" => drop(round_trip::<DevicesRevokeReply>(label, body)),
        "devices.approve" => drop(round_trip::<DevicePublic>(label, body)),
        "devices.reject" => drop(round_trip::<DevicesRejectReply>(label, body)),
        "devices.set_access" => drop(round_trip::<DevicePublic>(label, body)),
        "device_set_can_approve" => drop(round_trip::<DevicePublic>(label, body)),
        "devices.request_changes" => drop(round_trip::<DevicesRequestChangesReply>(label, body)),
        "devices.restore" => drop(round_trip::<DevicePublic>(label, body)),
        "devices.forget" => drop(round_trip::<DevicesForgetReply>(label, body)),
        "subscribe" | "open_persisted_session" => {
            drop(round_trip::<SessionSubscribeReply>(label, body));
        }
        "recover_session_snapshot" => drop(round_trip::<SessionSnapshotEvent>(label, body)),
        "get_session_cursor" => drop(round_trip::<SessionCursorReply>(label, body)),
        "list_persisted_sessions" => drop(round_trip::<Vec<PersistedSessionSummary>>(label, body)),
        "list_agents" => drop(round_trip::<Vec<WsAgentSummary>>(label, body)),
        "store_read" => drop(round_trip::<StoreReadReply>(label, body)),
        "store_write" => drop(round_trip::<StoreDeviceWriteReply>(label, body)),
        "store_delete" => drop(round_trip::<StoreDeleteReply>(label, body)),
        "store_migrate_legacy_device" => {
            let _ = round_trip::<StoreMigrateLegacyDeviceReply>(label, body);
        }
        "watch" => drop(round_trip::<WsWatchReply>(label, body)),
        "mark_chat_read" => drop(round_trip::<ChatReadMarkReply>(label, body)),
        "crew_work_answer" => drop(round_trip::<CrewWorkReply>(label, body)),
        "crew_page_try" => drop(round_trip::<CrewPageTried>(label, body)),
        "crew_routines" => {
            let routines = body["routines"].as_array().into_iter().flatten();
            for page in routines.filter_map(|routine| routine.get("page")) {
                drop(round_trip::<CrewRoutinePage>(label, page));
            }
        }
        "crew_picture_add" => drop(round_trip::<CrewPictureAdded>(label, body)),
        "crew_picture_get" => drop(round_trip::<CrewPicture>(label, body)),
        "crew_folder_add" | "crew_folder_remove" => drop(round_trip::<CrewFolders>(label, body)),
        "crew_projects_set" => drop(round_trip::<CrewProjects>(label, body)),
        "crew_team_answer" => drop(round_trip::<CrewTeamProposal>(label, body)),
        "crew_messenger_connect" | "crew_messenger_set" | "crew_messenger_disconnect" => {
            drop(round_trip::<CrewMessengerReply>(label, body));
        }
        "canvas_mount" => drop(round_trip::<WsCanvasMountReply>(label, body)),
        "http.invoke" => drop(round_trip::<HttpInvokeReply>(label, body)),
        _ => {}
    }
}

#[test]
fn every_ws_reply_round_trips() {
    let frames = fixtures("ws-reply.json");
    for kind in WsRequestType::ALL {
        assert!(
            frames.contains_key(kind.as_str()),
            "no ws-reply fixture for {}",
            kind.as_str()
        );
    }
    for (name, frame) in &frames {
        let label = format!("ws-reply {name}");
        round_trip::<WsServerFrame>(&label, frame);
        match round_trip::<WsReply>(&label, frame) {
            WsReply::Ok(reply) => {
                if let Some(body) = &reply.payload {
                    let request = if WsRequestType::ALL.iter().any(|kind| kind.as_str() == name) {
                        name.as_str()
                    } else {
                        name.split('.').next().unwrap_or(name)
                    };
                    check_reply_payload(request, &label, body);
                }
            }
            WsReply::Err(reply) => {
                let code = &reply.err.code;
                let known = WsErrorCode::ALL.iter().any(|known| known.as_str() == code);
                let domain = code.bytes().all(|b| b.is_ascii_uppercase() || b == b'_');
                assert!(known || domain, "{label}: unknown error code {code}");
                let of_a_job = reply.err.details.as_ref();
                if let Some(details) = of_a_job.filter(|_| code.starts_with("CREW_WORK_")) {
                    round_trip::<CrewWorkReply>(&label, details);
                }
                if let Some(details) = of_a_job.filter(|_| name.starts_with("crew_team_answer.")) {
                    round_trip::<CrewTeamRefused>(&label, details);
                }
            }
        }
    }
}

/// Event types that never travel as a `/ws` event: the two delivery frames,
/// and the agent-level facts the `agents` watch carries.
fn carried_elsewhere(kind: WsEventType) -> Option<(&'static str, &'static str)> {
    match kind {
        WsEventType::Gap => Some(("ws-frame.json", "gap")),
        WsEventType::Heartbeat => Some(("ws-frame.json", "heartbeat")),
        WsEventType::AgentSpawned => Some(("ws-watch.json", "agents.delta.agent_spawned")),
        WsEventType::AgentDisconnected => {
            Some(("ws-watch.json", "agents.delta.agent_disconnected"))
        }
        _ => None,
    }
}

#[test]
fn every_ws_event_round_trips() {
    let frames = fixtures("ws-event.json");
    for kind in WsEventType::ALL {
        match carried_elsewhere(*kind) {
            Some((file, name)) => assert!(
                fixtures(file).contains_key(name),
                "no {file} fixture {name} for event {}",
                kind.as_str()
            ),
            None => assert!(
                frames.contains_key(kind.as_str()),
                "no ws-event fixture for {}",
                kind.as_str()
            ),
        }
    }
    for (name, frame) in &frames {
        let label = format!("ws-event {name}");
        round_trip::<WsServerFrame>(&label, frame);
        let event: WsEvent = round_trip(&label, frame);
        // `user_prompt.knows` is one more `user_prompt`.
        let kind = event.kind.as_str();
        let variant = name.strip_prefix(kind).expect("named after its type");
        assert!(variant.is_empty() || variant.starts_with('.'), "{label}");
        if event.kind == WsEventType::UserPrompt {
            round_trip::<UserPromptEvent>(&label, &event.payload);
        }
        if event.kind == WsEventType::UserSteer {
            round_trip::<UserSteerEvent>(&label, &event.payload);
        }
        if event.kind == WsEventType::DevicePaired {
            round_trip::<DevicePairedEvent>(&label, &event.payload);
        }
        if event.kind == WsEventType::DeviceApproved {
            round_trip::<DeviceApprovedEvent>(&label, &event.payload);
        }
        if event.kind == WsEventType::DeviceRevoked {
            round_trip::<DeviceRevokedEvent>(&label, &event.payload);
        }
        if event.kind == WsEventType::DeviceEnrolled {
            round_trip::<DeviceEnrolledEvent>(&label, &event.payload);
        }
    }
}

#[test]
fn every_ws_frame_round_trips() {
    for (name, frame) in &fixtures("ws-frame.json") {
        let label = format!("ws-frame {name}");
        round_trip::<WsServerFrame>(&label, frame);
        match name.as_str() {
            "events" => {
                let batch: WsEventBatchFrame = round_trip(&label, frame);
                assert!(batch.events.len() > 1, "{label} holds one event");
            }
            "gap" => drop(round_trip::<WsGapFrame>(&label, frame)),
            "heartbeat" => drop(round_trip::<WsHeartbeatFrame>(&label, frame)),
            "canvas_call" => drop(round_trip::<WsCanvasCallFrame>(&label, frame)),
            "canvas_lease_lost" => drop(round_trip::<WsCanvasLeaseLostFrame>(&label, frame)),
            other => panic!("unexpected ws-frame fixture {other}"),
        }
    }
}

fn check_watch_body(name: &str, label: &str, body: &Value) {
    match name {
        "chat_activity.state" => drop(round_trip::<ChatActivityWatchState>(label, body)),
        "chat_activity.delta" => drop(round_trip::<ChatActivityWatchDelta>(label, body)),
        "chat_details.state" => drop(round_trip::<ChatDetailsWatchState>(label, body)),
        details if details.starts_with("chat_details.delta") => {
            drop(round_trip::<ChatDetailsWatchDelta>(label, body));
        }
        "chat_history.delta" => drop(round_trip::<ChatHistoryWatchDelta>(label, body)),
        "fs.state" => drop(round_trip::<FsWatchState>(label, body)),
        "fs.delta" => drop(round_trip::<FsWatchDelta>(label, body)),
        "store.state" | "store.delta" => drop(round_trip::<StoreWatchState>(label, body)),
        "terminals.state" | "terminals.delta" => {
            drop(round_trip::<TerminalsWatchState>(label, body));
        }
        agents if agents.starts_with("agents.delta.") => {
            drop(round_trip::<AgentsWatchDelta>(label, body));
        }
        "crew.teams.state" | "crew.teams.delta" => drop(round_trip::<CrewTeams>(label, body)),
        "crew.works.state" => drop(round_trip::<CrewWorksWatchState>(label, body)),
        "crew.works.delta" => drop(round_trip::<CrewWorksWatchDelta>(label, body)),
        "crew.messenger.state" | "crew.messenger.delta" => {
            drop(round_trip::<CrewMessengerWatchState>(label, body));
        }
        "ssh.state" => drop(round_trip::<SshWatchState>(label, body)),
        ssh if ssh.starts_with("ssh.delta.") => {
            let delta: SshWatchDelta = round_trip(label, body);
            assert_eq!(
                body["event"].as_str(),
                ssh.strip_prefix("ssh.delta."),
                "{label} names its event"
            );
            drop(delta);
        }
        _ => {}
    }
}

#[test]
fn every_watch_frame_round_trips() {
    let frames = fixtures("ws-watch.json");
    for watch in WsWatchName::ALL {
        let watch = watch.as_str();
        assert!(
            frames.contains_key(&format!("{watch}.state")),
            "no {watch} state fixture"
        );
        assert!(
            frames
                .keys()
                .any(|name| name.starts_with(&format!("{watch}.delta"))),
            "no {watch} delta fixture"
        );
    }
    for (name, frame) in &frames {
        let label = format!("ws-watch {name}");
        round_trip::<WsServerFrame>(&label, frame);
        let body = match round_trip::<WsWatchFrame>(&label, frame) {
            WsWatchFrame::State(state) => {
                assert!(name.ends_with(".state"), "{label} is a state frame");
                state.state
            }
            WsWatchFrame::Delta(delta) => {
                assert!(name.contains(".delta"), "{label} is a delta frame");
                delta.delta
            }
        };
        check_watch_body(name, &label, &body);
    }
}

#[test]
fn every_terminal_request_round_trips() {
    let frames = fixtures("terminal-request.json");
    for kind in WebTerminalRequestType::ALL {
        assert!(
            frames.contains_key(kind.as_str()),
            "no terminal-request fixture for {}",
            kind.as_str()
        );
    }
    for (name, frame) in &frames {
        let label = format!("terminal-request {name}");
        let request: WebTerminalRequest = round_trip(&label, frame);
        assert_eq!(request.kind.as_str(), name);
        if request.kind == WebTerminalRequestType::Spawn {
            round_trip::<TerminalSpawnOptions>(&label, &request.payload);
        }
    }
}

#[test]
fn every_terminal_reply_round_trips() {
    let frames = fixtures("terminal-reply.json");
    for kind in WebTerminalRequestType::ALL {
        assert!(
            frames.contains_key(kind.as_str()),
            "no terminal-reply fixture for {}",
            kind.as_str()
        );
    }
    for (name, frame) in &frames {
        let label = format!("terminal-reply {name}");
        round_trip::<WebTerminalFrame>(&label, frame);
        let WebTerminalReply::Ok(reply) = round_trip::<WebTerminalReply>(&label, frame) else {
            continue;
        };
        match name.as_str() {
            "spawn" => drop(round_trip::<SpawnedTerminal>(&label, &reply.data)),
            "attach" => drop(round_trip::<TerminalAttachResult>(&label, &reply.data)),
            "rotate_claim" => drop(round_trip::<RotatedClaim>(&label, &reply.data)),
            "get_git_status" => drop(round_trip::<Option<GitStatus>>(&label, &reply.data)),
            "get_auth_status" => drop(round_trip::<DeviceAuthStatus>(&label, &reply.data)),
            _ => {}
        }
    }
}

#[test]
fn every_terminal_frame_round_trips() {
    let frames = fixtures("terminal-frame.json");
    for name in [
        "data",
        "replay",
        "gap",
        "event.session_lifecycle",
        "event.exit",
        "event.cwd_changed",
        "event.git_branch_changed",
        "event.git_status_changed",
        "event.exit_code_changed",
    ] {
        assert!(
            frames.contains_key(name),
            "no terminal-frame fixture {name}"
        );
    }
    for (name, frame) in &frames {
        let label = format!("terminal-frame {name}");
        round_trip::<WebTerminalFrame>(&label, frame);
        match name.as_str() {
            "auth_challenge" => drop(round_trip::<WebTerminalAuthChallenge>(&label, frame)),
            "data" => drop(round_trip::<WebTerminalDataFrame>(&label, frame)),
            "replay" => drop(round_trip::<WebTerminalReplayFrame>(&label, frame)),
            "gap" => drop(round_trip::<WebTerminalGapFrame>(&label, frame)),
            _ => {
                let event: WebTerminalEventFrame = round_trip(&label, frame);
                let kind = payload(&label, frame)["type"].as_str().unwrap_or_default();
                assert_eq!(name.strip_prefix("event."), Some(kind));
                drop(event);
            }
        }
    }
}

#[test]
fn handwritten_fixtures_name_their_source() {
    let entries = handwritten();
    assert!(!entries.is_empty());
    for entry in entries {
        assert!(
            entry.handwritten,
            "{} {} is not marked _handwritten",
            entry.file, entry.name
        );
        assert!(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .join(entry.source.split_whitespace().next().unwrap_or_default())
                .exists(),
            "{} {}: source {} does not name a file",
            entry.file,
            entry.name,
            entry.source
        );
    }
}

#[test]
fn a_read_mark_reply_with_a_new_field_still_parses_and_a_request_does_not() {
    let body = serde_json::json!({
        "sessionId": "s1",
        "seq": 7,
        "logEpoch": "e1",
        "unreadCount": 0
    });
    let reply: ChatReadMarkReply = serde_json::from_value(body.clone()).expect("lenient reply");
    assert_eq!(
        reply,
        ChatReadMarkReply {
            session_id: "s1".into(),
            seq: 7,
            log_epoch: Some("e1".into()),
        }
    );
    assert!(serde_json::from_value::<ChatReadMark>(body).is_err());
}

/// An app from before base64 output can't read it, so it must never be sent there unasked.
#[test]
fn base64_output_frames_round_trip_and_are_no_ordinary_frames() {
    let frames = fixtures("terminal-base64-frame.json");
    for name in ["data_base64", "replay_base64"] {
        let frame = &frames[name];
        assert_eq!(frame["type"], name);
        round_trip::<WebTerminalBase64Frame>(name, frame);
        assert!(serde_json::from_value::<WebTerminalFrame>(frame.clone()).is_err(), "{name}");
    }
    assert_eq!(frames.len(), 2);
}

#[test]
fn terminal_route_control_frames_round_trip() {
    for (name, frame) in fixtures("terminal-control-frame.json") {
        round_trip::<WebTerminalRoutesChanged>(&name, &frame);
    }
}

#[test]
fn pairing_create_reply_debug_redacts_the_one_time_url() {
    let reply = PairingCreateReply {
        url: "https://host.example/#pair=pairing-plaintext-secret&host=h&key=k".to_string(),
        expires_at: 123_456,
    };
    let rendered = format!("{reply:?}");
    assert!(!rendered.contains("pairing-plaintext-secret"), "{rendered}");
    assert!(rendered.contains("<redacted>"), "{rendered}");
    assert!(rendered.contains("123456"), "{rendered}");
}


#[test]
fn devices_approve_payload_debug_redacts_the_approval_code() {
    let payload = DevicesApprovePayload {
        device_id: "device-to-approve".to_string(),
        approval_code: "123456".to_string(),
        access: DeviceAccess::FullControl,
    };
    let rendered = format!("{payload:?}");
    assert!(!rendered.contains("123456"), "{rendered}");
    assert!(rendered.contains("<redacted>"), "{rendered}");
    assert!(rendered.contains("device-to-approve"), "{rendered}");
}

#[test]
fn device_authenticate_reply_debug_redacts_enrollment_secrets() {
    let reply = DeviceAuthenticateReply {
        routes: None,
        version: 2,
        host: AuthHost {
            id: "host-id".to_string(),
            display_name: "Host".to_string(),
            public_spki: "host-public-key".to_string(),
            generation: 1,
        },
        device: AuthDevice {
            id: "device-id".to_string(),
            approval: DeviceApproval::Pending,
            access: DeviceAccess::FullControl,
        },
        capabilities: DeviceAuthCapabilities {
            write: false,
            host_local: false,
        },
        history_mode: None,
        runtime_policy: None,
        protocol_version: Some(2),
        credential: Some("device-credential-secret".to_string()),
        approval_code: Some("approval-comparison-secret".to_string()),
        changes_requested: false,
        can_request_changes: false,
    };
    let rendered = format!("{reply:?}");
    assert!(!rendered.contains("device-credential-secret"), "{rendered}");
    assert!(!rendered.contains("approval-comparison-secret"), "{rendered}");
    assert!(rendered.contains("<redacted>"), "{rendered}");
    assert!(rendered.contains("device-id"), "{rendered}");
}

#[test]
fn authenticate_reply_debug_redacts_credential() {
    let reply = crate::ws::AcpAuthenticateReply {
        history_mode: None,
        runtime_policy: None,
        protocol_version: None,
        credential: Some("literal-private-enrollment-credential".into()),
    };
    let debug = format!("{reply:?}");
    assert!(!debug.contains("literal-private-enrollment-credential"));
    assert!(debug.contains("[REDACTED]"));
}

#[test]
fn p1b_push_contract_fixtures() {
    every_ws_request_round_trips();
    every_ws_reply_round_trips();
}

/// The chats of the members on the crew and of the ones who were let go.
#[test]
fn the_crew_view_names_every_chat_with_its_place() {
    let frames = fixtures("ws-reply.json");
    let view = &frames["crew_list.chats"]["payload"];
    let list = |value: &Value| value.as_array().expect("a list").clone();
    let mut places = Vec::new();
    for member in list(&view["members"]) {
        for chat in list(&member["chats"]) {
            places.push(round_trip::<CrewMemberChat>("a member's chat", &chat).place);
        }
    }
    assert_eq!(
        places,
        [
            CrewPlace::Personal,
            CrewPlace::Group {
                id: "front-desk".into()
            },
            CrewPlace::Teammates,
            CrewPlace::Initiative,
            CrewPlace::Group {
                id: "night-desk".into()
            },
        ]
    );
    for chat in list(&view["retainedChats"]) {
        round_trip::<CrewRetainedChat>("a retained chat", &chat);
    }
}

#[test]
fn the_changes_of_notes_keep_every_field() {
    let watch = fixtures("ws-watch.json");
    let state = &watch["crew.remembered.state"]["state"]["changes"];
    let delta = &watch["crew.remembered.delta"]["delta"]["changes"];
    let mut changes = Vec::new();
    for of in [state, delta] {
        for change in of.as_array().expect("a list") {
            changes.push(round_trip::<CrewRemembered>("a change of a note", change));
        }
    }
    assert_eq!(changes[0].from.by, CrewNoteBy::Unclear);
    assert_eq!(changes[0].text, None);
    assert_eq!(changes[1].only_in, ["shop"]);
    assert!(changes[2].undone && changes[2].rev > changes[1].rev);
    let set = &fixtures("ws-request.json")["crew_remembered_set"]["payload"];
    round_trip::<CrewRememberedSetPayload>("take a change back", set);
}

#[test]
fn the_skills_of_members_keep_every_field() {
    let watch = fixtures("ws-watch.json");
    let skills = &watch["crew.skills.state"]["state"];
    let skills = round_trip::<CrewSkills>("the skills", skills);
    assert_eq!(skills.members[1].read_only, Some(true));
    round_trip::<CrewSkills>("later skills", &watch["crew.skills.delta"]["delta"]);

    let requests = fixtures("ws-request.json");
    let request = |name: &str| &requests[name]["payload"];
    round_trip::<CrewSkillPayload>("get", request("crew_skill_get"));
    round_trip::<CrewSkillWritePayload>("write", request("crew_skill_write"));
    round_trip::<CrewSkillSetPayload>("set", request("crew_skill_set"));
    round_trip::<CrewSkillAnswerPayload>("answer", request("crew_skill_answer"));
    round_trip::<CrewSkillUndoPayload>("undo", request("crew_skill_undo"));
    let file = round_trip::<CrewSkillFilePayload>("file", request("crew_skill_file"));
    let give = round_trip::<CrewSkillGivePayload>("give", request("crew_skill_give"));
    round_trip::<CrewSkillPayload>("delete", request("crew_skill_delete"));

    let replies = fixtures("ws-reply.json");
    let reply = |name: &str| &replies[name]["payload"];
    round_trip::<CrewSkillDetail>("a skill", reply("crew_skill_get"));
    let changed = reply("crew_skill_get.file_changed");
    let changed = round_trip::<CrewSkillDetail>("a file", changed);
    assert!(file.seen.is_some() && file.seen == changed.file_hash);
    round_trip::<CrewSkillDetail>("a written skill", reply("crew_skill_write"));
    round_trip::<CrewMemberSkills>("a member", reply("crew_skill_set"));
    round_trip::<CrewSkillOffer>("an answered offer", reply("crew_skill_answer"));
    round_trip::<CrewSkillChange>("an undo", reply("crew_skill_undo"));
    round_trip::<CrewSkillDetail>("a taken file", reply("crew_skill_file"));
    let given = round_trip::<CrewSkillGiven>("given", reply("crew_skill_give"));
    let to: Vec<_> = given.gifts.iter().map(|gift| &gift.member_id).collect();
    assert_eq!(to, give.to.iter().collect::<Vec<_>>());
    assert_eq!(given.gifts[0].on, Some(false));
    assert!(given.gifts[0].change_id.is_some());
    assert_eq!(given.gifts[1].state, CrewSkillGiftState::SameName);
    assert_eq!(given.gifts[2].reason, Some(CrewSkillRefusal::Full));
    round_trip::<CrewSkillChange>("a deleted skill", reply("crew_skill_delete"));
    let details = |name: &str| &replies[name]["err"]["details"];
    let refused = "crew_skill_write.changed_since";
    let refused: CrewSkillRefused = round_trip(refused, details(refused));
    assert!(refused.current.is_some());
    let taken = "crew_skill_write.name_taken";
    round_trip::<CrewSkillRefused>(taken, details(taken));
}

/// A host that is newer than the client may say a word the client never heard,
/// and send a field it does not know. The rest of the list still shows.
#[test]
fn a_new_word_about_a_skill_does_not_cost_the_list() {
    let watch = fixtures("ws-watch.json");
    let mut newer = watch["crew.skills.state"]["state"].clone();
    newer["changes"][0]["kind"] = "merged".into();
    newer["changes"][1]["shared"] = true.into();
    let offer = &mut newer["members"][0]["offers"][1];
    offer["why"] = "tooFar".into();
    offer["state"] = "asleep".into();
    offer["text"]["steps"][0]["by"] = "teacher".into();

    let skills: CrewSkills = serde_json::from_value(newer).expect("the list still parses");
    assert_eq!(skills.changes[0].kind, CrewSkillChangeKind::Unknown);
    assert_eq!(skills.changes[1].kind, CrewSkillChangeKind::Changed);
    let offer = &skills.members[0].offers[1];
    assert_eq!(offer.why, CrewSkillWhy::Unknown);
    // Neither can be pressed, nor changed without asking.
    assert_eq!(offer.state, CrewSkillOfferState::Gone);
    assert_eq!(offer.text.steps[0].by, CrewSkillLineBy::User);
}

/// What a host from before the places wrote still reads.
#[test]
fn a_retained_chat_without_a_place_still_parses() {
    let old = serde_json::json!({ "chatId": "s-1", "memberId": "ana", "home": null });
    let chat: CrewRetainedChat = round_trip("an old retained chat", &old);
    assert_eq!((chat.place, chat.name, chat.left_at), (None, None, None));
}
