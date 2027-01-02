//! The class table: Rust <-> TS parity, dispatch completeness and the
//! fingerprint rules that keep secrets out of the ledger.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;

use super::*;

const TS_PROTOCOL: &str = include_str!("../../../../src/shared/types/web-protocol.types.ts");
const TS_GENERATED: &str = include_str!("../../../../src/shared/types/generated/protocol.ts");
const DISPATCH: &str = include_str!("../ws/dispatch.rs");

/// The quoted names inside the generated
/// `export const WsRequestTypeValues = [ ... ] as const`, which
/// `WS_REQUEST_TYPES` re-exports.
fn ts_request_types() -> BTreeSet<String> {
    let body = TS_GENERATED
        .split("export const WsRequestTypeValues = [")
        .nth(1)
        .and_then(|rest| rest.split("] as const").next())
        .expect("WsRequestTypeValues block");
    body.lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .flat_map(|line| line.split('\'').skip(1).step_by(2))
        .map(str::to_string)
        .collect()
}

/// `name: ['kind', 'replay' | null],` rows of `WS_COMMAND_CLASSES`.
fn ts_command_classes() -> BTreeMap<String, (String, Option<String>)> {
    let body = TS_PROTOCOL
        .split("export const WS_COMMAND_CLASSES")
        .nth(1)
        .and_then(|rest| rest.split("\n}\n").next())
        .expect("WS_COMMAND_CLASSES block");
    body.lines()
        .filter_map(|line| {
            let (name, rest) = line.trim().split_once(": [")?;
            let (kind, replay) = rest.trim_end_matches([',', ']']).split_once(", ")?;
            let unquote = |text: &str| text.trim_matches('\'').to_string();
            let replay = (replay != "null").then(|| unquote(replay));
            Some((unquote(name), (unquote(kind), replay)))
        })
        .collect()
}

fn kind_name(kind: ClassKind) -> &'static str {
    match kind {
        ClassKind::Create => "create",
        ClassKind::Command => "command",
        ClassKind::Idempotent => "idempotent",
        ClassKind::Read => "read",
    }
}

fn replay_name(replay: Replay) -> &'static str {
    match replay {
        Replay::Payload => "payload",
        Replay::Entity => "entity",
        Replay::ReceiptOnly => "receipt-only",
        Replay::Never => "never",
    }
}

#[test]
fn the_rust_table_and_the_ts_registries_list_the_same_request_types() {
    let rust: BTreeSet<String> = WS_COMMAND_CLASSES
        .iter()
        .map(|(name, _)| (*name).to_string())
        .collect();

    assert_eq!(rust.len(), WS_COMMAND_CLASSES.len(), "no duplicate rows");
    assert_eq!(
        rust,
        ts_request_types(),
        "WS_REQUEST_TYPES drifted from the Rust table"
    );
}

#[test]
fn every_row_has_the_same_class_and_replay_policy_in_ts() {
    let ts = ts_command_classes();

    for (name, class) in WS_COMMAND_CLASSES {
        let (kind, replay) = ts.get(*name).unwrap_or_else(|| panic!("TS lacks {name}"));
        assert_eq!(kind, kind_name(class.kind), "{name} kind");
        assert_eq!(
            replay.as_deref(),
            class.replay.map(replay_name),
            "{name} replay policy"
        );
    }
    assert_eq!(ts.len(), WS_COMMAND_CLASSES.len());
}

#[test]
fn every_routed_request_type_has_a_class() {
    let routed = DISPATCH
        .split("match req.type_.as_str() {")
        .nth(1)
        .expect("route_request match");
    let mut names: BTreeSet<&str> = routed
        .lines()
        .filter_map(|line| {
            let rest = line.trim_start().strip_prefix('"')?;
            let (name, tail) = rest.split_once('"')?;
            let tail = tail.trim_start();
            (tail.starts_with("=>") || tail.starts_with('|')).then_some(name)
        })
        .collect();
    names.remove("panic_for_test");
    names.insert("send_prompt");
    // SSH and remote access route by table (`t if SSH_WS_REQUESTS...`).
    names.extend(crate::web::ws::SSH_WS_REQUESTS);
    names.extend(crate::web::ws::LISTENERS_WS_REQUESTS);

    for name in &names {
        assert!(
            class_of(name).is_some(),
            "`{name}` is routed but has no class"
        );
    }
    for (name, _) in WS_COMMAND_CLASSES {
        assert!(names.contains(name), "`{name}` has a class but no route");
    }
}

#[test]
fn only_creates_and_non_prompt_commands_enter_the_ledger() {
    let ledgered: BTreeSet<&str> = WS_COMMAND_CLASSES
        .iter()
        .filter(|(_, class)| class.ledgered())
        .map(|(name, _)| *name)
        .collect();

    assert_eq!(
        ledgered,
        BTreeSet::from([
            "create_session",
            "spawn_agent",
            "load_session",
            "resume_session",
            "close_session",
            "respond_permission",
            "answer_question",
            "dispose_ephemeral_session",
            "promote_session",
            "register_discovered_session",
            "import_agent_session",
            "fork_session",
            "authenticate_agent",
            "respond_elicitation",
            "install_acp_agent",
            "acp_deliver_auth_redirect",
            "record_agent_switch",
            "steer_prompt",
            "add_claude_account",
            "finish_claude_link_login",
            "add_codex_account",
            "start_codex_account_login",
            "add_antigravity_account",
            "start_antigravity_account_login",
            "check_antigravity_usage",
            "ssh_delete_profile",
            "ssh_duplicate_profile",
            "ssh_import_config",
            "ssh_session_open",
            "ssh_session_respond_host_key",
            "sftp_download",
            "sftp_upload",
            "sftp_delete",
            "sftp_mkdir",
            "sftp_rename",
            "sftp_create_file",
            "listeners_rotate_token",
            "projects.ensure_repo",
            "crew_member_let_go",
            "crew_member_memory_add",
            "crew_member_memory_remove",
            "crew_member_memory_tidy",
            "crew_request_edit",
            "crew_request_check",
            "crew_rule_set_enabled",
            "crew_rule_delete",
            "crew_rule_from_request",
            "crew_address_forget",
            "crew_rule_offer_answer",
            "crew_skill_write",
            "crew_skill_give",
            "crew_routine_save",
            "crew_routine_approve",
            "crew_routine_run_now",
            "crew_routine_ask",
            "crew_group_send",
            "crew_turn_retry",
            "crew_turn_continue",
            "crew_work_answer",
            "crew_initiative_set",
            "crew_look_save",
            "crew_idea_start",
            "device_set_can_approve",
        ])
    );
    assert!(
        !class_of("send_prompt").unwrap().1.ledgered(),
        "TurnWatermark owns prompts"
    );
}

#[test]
fn kinds_with_credentials_or_drafts_are_receipt_only() {
    for name in [
        "authenticate_agent",
        "respond_elicitation",
        "acp_deliver_auth_redirect",
        "finish_claude_link_login",
        // A terminal claim and token-bearing share URLs.
        "ssh_session_open",
        "listeners_rotate_token",
        // The drafts of every pending request.
        "crew_request_edit",
        "crew_request_check",
    ] {
        assert!(!class_of(name).unwrap().1.stores_payload(), "{name}");
    }
}

#[test]
fn an_ssh_fingerprint_never_derives_from_a_password_or_file_contents() {
    let open = |secret: &str| {
        Fingerprint::of(
            "ssh_session_open",
            &json!({"request": {"sessionId": "s1", "profileId": "p1", "cols": 80,
                    "rows": 24, "secret": secret, "saveSecret": true}}),
        )
    };
    assert_eq!(open("hunter2"), open("other"));
    let other_session = Fingerprint::of(
        "ssh_session_open",
        &json!({"request": {"sessionId": "s2", "profileId": "p1"}}),
    );
    assert_ne!(open("hunter2"), other_session);

    let answer = |trust: bool, fingerprint: &str| {
        Fingerprint::of(
            "ssh_session_respond_host_key",
            &json!({"sessionId": "s1", "trust": trust, "fingerprint": fingerprint}),
        )
    };
    assert_ne!(answer(true, "SHA256:a"), answer(false, "SHA256:a"));
    assert_ne!(answer(true, "SHA256:a"), answer(true, "SHA256:b"));

    let rename = |to: &str| {
        Fingerprint::of(
            "sftp_rename",
            &json!({"request": {"connectionId": "s1", "oldPath": "/a", "newPath": to}}),
        )
    };
    assert_ne!(rename("/b"), rename("/c"));
}

#[test]
fn a_routine_started_at_another_revision_is_another_command() {
    let run = |payload| Fingerprint::of("crew_routine_run_now", &payload);
    let read = run(json!({"routineId": "r", "revision": 3}));
    assert_eq!(read, run(json!({"revision": 3, "routineId": "r"})));
    assert_ne!(read, run(json!({"routineId": "r", "revision": 4})));
    assert_ne!(read, run(json!({"routineId": "r"})));
}

#[test]
fn a_fingerprint_covers_identifying_fields_only() {
    let base = Fingerprint::of("create_session", &json!({"agentId": "x", "cwd": "/a"}));
    let reordered = Fingerprint::of("create_session", &json!({"cwd": "/a", "agentId": "x"}));
    let other_cwd = Fingerprint::of("create_session", &json!({"agentId": "x", "cwd": "/b"}));
    let other_type = Fingerprint::of("load_session", &json!({"agentId": "x", "cwd": "/a"}));
    let extra = Fingerprint::of(
        "create_session",
        &json!({"agentId": "x", "cwd": "/a", "mcpServers": [{"env": "SECRET"}], "ephemeral": true}),
    );

    assert_eq!(base, reordered);
    assert_ne!(base, other_cwd, "an identifying field differs");
    assert_ne!(
        base, other_type,
        "the request type is part of the fingerprint"
    );
    assert_eq!(base, extra, "non-identifying fields are not digested");
}

#[test]
fn a_fingerprint_never_derives_from_args_env_text_or_credentials() {
    let spawn = |args: &str, env: &str| {
        Fingerprint::of(
            "spawn_agent",
            &json!({"config": {
                "name": "n", "command": "c", "configId": "id",
                "args": [args], "env": {"API_KEY": env},
            }}),
        )
    };
    assert_eq!(spawn("--a", "one"), spawn("--b", "two"));
    let other_command = Fingerprint::of(
        "spawn_agent",
        &json!({"config": {"name": "n", "command": "other", "configId": "id"}}),
    );
    assert_ne!(spawn("--a", "one"), other_command);

    let auth = |gateway: &str| {
        Fingerprint::of(
            "authenticate_agent",
            &json!({"agentId": "a", "methodId": "m", "gateway": {"apiKey": gateway}}),
        )
    };
    assert_eq!(auth("one"), auth("two"));
    let other_method = Fingerprint::of(
        "authenticate_agent",
        &json!({"agentId": "a", "methodId": "other"}),
    );
    assert_ne!(auth("one"), other_method, "identifying fields still count");

    let switch = |summary: &str| {
        Fingerprint::of(
            "record_agent_switch",
            &json!({"sessionId": "s", "fromConfigId": "a", "toConfigId": "b",
                    "newSessionId": "n", "summaryText": summary}),
        )
    };
    assert_eq!(switch("one"), switch("another summary"));

    let finish = |account: &str, code: &str| {
        Fingerprint::of(
            "finish_claude_link_login",
            &json!({"accountId": account, "code": code}),
        )
    };
    assert_eq!(finish("ab12", "one#code"), finish("ab12", "other#code"));
    assert_ne!(finish("ab12", "one#code"), finish("cd34", "one#code"));
}

#[test]
fn identifying_fields_do_not_bleed_into_each_other() {
    let a = Fingerprint::of("close_session", &json!({"agentId": "ab", "sessionId": "c"}));
    let b = Fingerprint::of("close_session", &json!({"agentId": "a", "sessionId": "bc"}));
    assert_ne!(a, b);
}

#[test]
fn identifying_fields_hash_numbers_and_bools_and_keep_types_apart() {
    let print = |value: serde_json::Value| {
        Fingerprint::of(
            "create_session",
            &json!({"agentId": "x", "cwd": "/a", "projectId": value}),
        )
    };

    assert_ne!(print(json!(1)), print(json!(2)));
    assert_ne!(print(json!(true)), print(json!(false)));
    assert_ne!(
        print(json!(1)),
        print(json!("1")),
        "a number is not its string form"
    );
    assert_eq!(
        print(json!(null)),
        Fingerprint::of("create_session", &json!({"agentId": "x", "cwd": "/a"}))
    );
}

#[test]
fn blank_and_padded_ids_normalize_like_the_handlers_do() {
    let print = |project: serde_json::Value| {
        Fingerprint::of(
            "create_session",
            &json!({"agentId": "x", "cwd": "/a", "projectId": project}),
        )
    };
    let absent = Fingerprint::of("create_session", &json!({"agentId": "x", "cwd": "/a"}));

    assert_eq!(
        print(json!("   ")),
        absent,
        "a blank projectId is no projectId"
    );
    assert_eq!(print(json!(" p1 ")), print(json!("p1")));
    assert_ne!(print(json!("p1")), print(json!("p2")));
}

#[test]
fn a_command_that_carries_a_secret_is_kept_out_of_the_ledger() {
    for name in ["commit_mcp_install", "crew_messenger_connect"] {
        let (_, class) = class_of(name).unwrap();
        assert_eq!(
            (
                class.kind,
                class.replay,
                class.ledgered(),
                class.stores_payload()
            ),
            (ClassKind::Command, Some(Replay::Never), false, false),
            "{name}"
        );
    }
}

#[test]
fn projects_ensure_repo_fingerprint_keeps_clone_target_but_not_the_token() {
    let fp_with_token = |tok: &str, url: &str| {
        Fingerprint::of(
            "projects.ensure_repo",
            &json!({
                "repoFullName": "gnoviawan/troupe",
                "baseBranch": "dev",
                "createWorktree": true,
                "ephemeralCloneToken": { "token": tok, "expiresAtMs": 123456 },
                "cloneBaseUrl": url
            }),
        )
    };
    assert_eq!(
        fp_with_token("ghs_secret_1", "https://github.com"),
        fp_with_token("ghs_refreshed_secret_2", "https://github.com"),
        "a refreshed ephemeralCloneToken is the same command"
    );
    assert_ne!(
        fp_with_token("ghs_secret_1", "https://github.com"),
        fp_with_token("ghs_secret_1", "https://git.example.com"),
        "a different clone host is a different repository"
    );

    let fp_no_wt = Fingerprint::of(
        "projects.ensure_repo",
        &json!({
            "repoFullName": "gnoviawan/troupe",
            "baseBranch": "dev",
            "createWorktree": false,
            "cloneBaseUrl": "https://github.com"
        }),
    );
    assert_ne!(
        fp_with_token("ghs_secret_1", "https://github.com"),
        fp_no_wt,
        "createWorktree is an identifying field"
    );
}

#[test]
fn store_migrate_legacy_device_is_an_idempotent_write_kept_out_of_the_ledger() {
    let (_, class) = class_of("store_migrate_legacy_device").unwrap();
    assert_eq!(
        (class.kind, class.replay, class.ledgered()),
        (ClassKind::Idempotent, None, false)
    );
}

#[test]
fn the_handwritten_ensure_repo_request_carries_a_valid_command_id() {
    let fixtures: Vec<serde_json::Value> = serde_json::from_str(include_str!(
        "../../../../crates/troupe-protocol/fixtures/handwritten.json"
    ))
    .expect("handwritten.json");
    let frame = fixtures
        .iter()
        .find(|e| e["file"] == "ws-request.json" && e["name"] == "projects.ensure_repo")
        .map(|e| &e["frame"])
        .expect("projects.ensure_repo request fixture");
    assert!(class_of("projects.ensure_repo").unwrap().1.ledgered());
    let command_id = frame["command_id"].as_str().expect("a ledgered request needs command_id");
    assert!(
        (1..=128).contains(&command_id.len())
            && command_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'),
        "{command_id:?}"
    );
}
