//! Which requests are given up after 50 minutes without a connection, and which go out again.
//! Every kind that carries a command id is on one list here, so a new one makes someone decide:
//! does a second run do harm, and does the host know the request without its id?

use std::fs;
use std::path::Path;

use serde_json::json;
use troupe_protocol::ws::WsRequestType::{self, *};

use crate::ledger_tests::pass_minutes;
use crate::reconnect_tests::Host;
use crate::ws::{Command, Output, runs_twice_with_harm};

/// The host forgets their id after an hour, and a second run does harm.
const GIVEN_UP: &[WsRequestType] = &[
    SteerPrompt,
    ListenersRotateToken,
    AddClaudeAccount,
    AddCodexAccount,
    AddAntigravityAccount,
    SshDuplicateProfile,
    StartCodexAccountLogin,
    StartAntigravityAccountLogin,
    AuthenticateAgent,
    LogoutAgent,
    SshSessionOpen,
    SftpUpload,
    SftpDownload,
    SftpDelete,
    SftpRename,
    CrewRoutineRunNow,
    CrewRoutineAsk,
    CrewIdeaStart,
    CrewMemberMemoryTidy,
    CrewRoutineSave,
    CrewLookSave,
    CrewSkillWrite,
    CrewSkillGive,
    CrewMemberMemoryAdd,
    CrewRuleSetEnabled,
    CrewRoutineApprove,
    CrewRoutineSetEnabled,
    CrewAddressForget,
    CrewFolderAdd,
    CrewFolderRemove,
    CrewProjectsSet,
    DeviceSetCanApprove,
    CrewSetPaused,
    CrewTopicUnmute,
    CrewMemberUpsert,
    CrewMemberLetGo,
    CrewGroupUpsert,
    CrewSkillSet,
    CrewSkillUndo,
    CrewMemberMemoryRemove,
    CrewMemberMemoryEverywhere,
    CrewRememberedSet,
    CrewMessengerConnect,
    CrewMessengerSet,
    CrewMessengerDisconnect,
];

/// The host knows them without the id, refuses the second run, or ends up the same after it.
const SENT_AGAIN: &[WsRequestType] = &[
    CancelPrompt,
    // Known by the turn, and by the chat or agent that came of them.
    SendPrompt,
    CreateSession,
    ForkSession,
    SpawnAgent,
    // The sidebar layout: the record keeps the id, and else the host answers a conflict.
    StoreWrite,
    // One-shot questions and codes.
    RespondPermission,
    AnswerQuestion,
    AnswerMcpInstall,
    RespondElicitation,
    SshSessionRespondHostKey,
    FinishClaudeLinkLogin,
    AcpDeliverAuthRedirect,
    // By id. Closing a chat is what the user asked for, however late.
    CloseSession,
    KillAgent,
    DisposeEphemeralSession,
    DeleteSession,
    DeleteAgentSession,
    SshDeleteProfile,
    LoadSession,
    ResumeSession,
    PromoteSession,
    ImportAgentSession,
    PushSubscribe,
    PushUnsubscribe,
    // What is there already is skipped, refused or put there again.
    InstallAcpAgent,
    SshImportConfig,
    SftpMkdir,
    SftpCreateFile,
    // The app folds the same marker into one.
    RecordAgentSwitch,
    // It only looks.
    CheckAntigravityUsage,
    // The host keeps the id with the message, the turn or the work.
    CrewGroupSend,
    CrewTurnRetry,
    CrewTurnContinue,
    CrewWorkAnswer,
    // One question, one answer.
    CrewRequestEdit,
    CrewRequestCheck,
    CrewRuleFromRequest,
    CrewRuleOfferAnswer,
    CrewSkillAnswer,
    CrewIdeaAnswer,
    // Refused when it was changed since.
    CrewInitiativeSet,
    CrewSkillFile,
    // By id, and gone or stopped is gone or stopped.
    CrewRuleDelete,
    CrewSkillDelete,
    CrewRoutineCancelRun,
    CrewRoutineDelete,
    CrewLookDelete,
    CrewGroupDelete,
    CrewMessageTakeBack,
    CrewTurnStop,
    // The same file, the same mark, the same chat.
    CrewGroupFile,
    CrewPictureAdd,
    CrewRoutineSeen,
    CrewGroupMarkRead,
    CrewTalkSeen,
    CrewMemberOpenChat,
];

/// The host keeps an id for them, and this app doesn't send them. Decide when it does.
const NOT_SENT_YET: &[WsRequestType] = &[
    RegisterDiscoveredSession,
    PairingCreate,
    DevicesApprove,
    DevicesRequestChanges,
    CommitMcpInstall,
    ProjectsEnsureRepo,
];

/// The names the host's table classes as `create` or `command`: it keeps their ids. And Crew's
/// `idempotent` ones, which the app sends by name and with an id.
fn ledgered_by_the_host() -> Vec<&'static str> {
    let table = include_str!("../../../../../src-tauri/src/web/command_ledger/class.rs");
    let flat: String = table.split_whitespace().collect();
    let kept = |row: &str| {
        let (name, class) = row.split_once("\",")?;
        let by_name = name.starts_with("crew_") && class.starts_with("CommandClass::idempotent(");
        let kept = by_name || class.starts_with("CommandClass::create(") || class.starts_with("CommandClass::command(");
        WsRequestType::ALL.iter().map(|kind| kind.as_str()).find(|known| kept && *known == name)
    };
    flat.split("(\"").skip(1).filter_map(kept).collect()
}

/// The code of the crate at `crates/<name>`, without its tests and without whitespace.
fn code_of(name: &str) -> String {
    let mut dirs = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(name).join("src")];
    let mut code = String::new();
    while let Some(dir) = dirs.pop() {
        for path in fs::read_dir(&dir).unwrap().flatten().map(|entry| entry.path()) {
            let file = path.to_string_lossy().into_owned();
            if path.is_dir() {
                dirs.push(path);
            } else if file.ends_with(".rs") && !file.ends_with("tests.rs") {
                code.extend(fs::read_to_string(&path).unwrap().split_whitespace());
            }
        }
    }
    code
}

#[test]
fn every_request_with_a_command_id_is_decided_on() {
    let ledgered = ledgered_by_the_host();
    assert!(ledgered.len() > 50, "the host's table was read: {ledgered:?}");
    for kind in WsRequestType::ALL {
        let lists = [GIVEN_UP, SENT_AGAIN, NOT_SENT_YET].iter().filter(|list| list.contains(kind)).count();
        assert!(lists <= 1, "{kind:?} is on two lists");
        assert!(lists == 1 || !ledgered.contains(&kind.as_str()), "{kind:?} carries a command id. Put it on a list in {}", file!());
        assert_eq!(runs_twice_with_harm(*kind), GIVEN_UP.contains(kind), "{kind:?}");
    }
}

/// `State::command` gives a request its id, also where the host needs none.
#[test]
fn every_request_the_app_sends_with_a_command_id_is_decided_on() {
    let app = code_of("app");
    let sent: Vec<WsRequestType> = app
        .split(".command(")
        .skip(1)
        .filter_map(|call| {
            let name = call.strip_prefix("troupe_protocol::ws::").unwrap_or(call).strip_prefix("WsRequestType::")?.split_once(',')?.0;
            WsRequestType::ALL.iter().copied().find(|kind| format!("{kind:?}") == name)
        })
        .collect();
    assert!(sent.contains(&CancelPrompt) && sent.contains(&StoreWrite), "the calls were found: {sent:?}");
    for kind in sent {
        assert!(GIVEN_UP.contains(&kind) || SENT_AGAIN.contains(&kind), "{kind:?} is sent with a command id. Put it on a list in {}", file!());
    }
    let model = code_of("model");
    for kind in NOT_SENT_YET {
        let used = app.contains(&format!("::{kind:?},")) || app.contains(&format!("::{kind:?})")) || model.contains(&format!("kind:\"{}\"", kind.as_str())) || app.contains(&format!("\"{}\"", kind.as_str()));
        assert!(!used, "{kind:?} is sent now. Does a second run after an hour do harm?");
    }
}

/// The request was sent, and the connection was gone for `minutes`. How often it went out again, and the replies.
fn sent_again_after(minutes: u64, kind: WsRequestType) -> (usize, Vec<Output>) {
    let mut host = Host::new();
    host.connect();
    host.command(Command::Call { call: 9, kind, payload: json!({ "sessionId": "s1" }), ledgered: true });
    pass_minutes(minutes);
    let out = host.reconnect();
    let replies = out.into_iter().filter(|output| matches!(output, Output::Reply { .. })).collect();
    (host.requests(kind.as_str()).len() - 1, replies)
}

/// Sent again after more than an hour, the agent would be steered twice, or a second account be there.
#[test]
fn a_request_that_does_harm_twice_is_given_up_after_50_minutes() {
    for kind in GIVEN_UP {
        assert_eq!(sent_again_after(49, *kind), (1, vec![]), "{kind:?}");
        let (again, replies) = sent_again_after(51, *kind);
        assert_eq!(again, 0, "{kind:?}");
        assert!(matches!(&replies[..], [Output::Reply { call: 9, result: Err(error) }] if error.code == "outcome_unknown"), "{kind:?}: {replies:?}");
    }
}

/// The app sends most of Crew's requests by name.
#[test]
fn a_request_sent_by_name_is_given_up_like_the_others() {
    let sent_again = |name: &str| {
        let mut host = Host::new();
        host.connect();
        host.command(Command::RawCall { call: 9, kind: name.into(), payload: json!({}), command_id: Some("press-1".into()) });
        pass_minutes(51);
        let out = host.reconnect();
        let is_unknown = |output: &Output| matches!(output, Output::Reply { call: 9, result: Err(error) } if error.code == "closed");
        (host.requests(name).len() - 1, out.iter().any(is_unknown))
    };
    assert_eq!(sent_again("crew_routine_run_now"), (0, true));
    assert_eq!(sent_again("crew_group_send"), (1, false));
    assert_eq!(sent_again("a_name_of_a_newer_host"), (0, true));
}

#[test]
fn every_other_request_goes_out_again_however_long_it_took() {
    for kind in SENT_AGAIN {
        assert_eq!(sent_again_after(24 * 60, *kind), (1, vec![]), "{kind:?}");
    }
}

/// Given up, the user's change of the sidebar would be lost. The host knows its id for good, and
/// answers a conflict where another device was faster.
#[test]
fn a_change_of_the_sidebar_goes_out_again_as_it_was() {
    let mut host = Host::new();
    host.connect();
    let payload = json!({ "key": "shared/cas/sidebar-layout", "value": { "data": 2 }, "expected": { "data": 1 }, "commandId": "write-1" });
    host.command(Command::Call { call: 9, kind: StoreWrite, payload: payload.clone(), ledgered: true });
    pass_minutes(61);
    let out = host.reconnect();
    assert!(!out.iter().any(|output| matches!(output, Output::Reply { .. })), "{out:?}");
    let writes = host.requests("store_write");
    assert_eq!(writes.len(), 2);
    assert!(writes.iter().all(|write| write["payload"] == payload), "{writes:?}");

    let conflict = json!({ "id": writes[1]["id"], "ok": false, "err": { "code": "STORE_CAS_FAILED", "message": "expected value mismatch" } });
    let out = host.frame(conflict);
    assert!(matches!(&out[..], [Output::Reply { call: 9, result: Err(error) }] if error.code == "STORE_CAS_FAILED"), "{out:?}");
}
