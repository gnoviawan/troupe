//! The command class table: how every `/ws` request type is treated by the
//! receipt ledger. Mirrored 1:1 by `WS_COMMAND_CLASSES` in
//! `src/shared/types/web-protocol.types.ts`; `class_tests` pins the parity.
//!
//! | kind         | meaning                                                         |
//! |--------------|-----------------------------------------------------------------|
//! | `Create`     | makes a host-minted entity; the `commandId` is stamped on it    |
//! | `Command`    | mutates state, not naturally idempotent                         |
//! | `Idempotent` | sets a value or deletes by id; a repeat answers like the first  |
//! | `Read`       | no mutation                                                     |
//!
//! `Create` and `Command` carry a [`Replay`] policy: `Payload` replays the
//! stored (sanitized) reply, `Entity` rebuilds it from the entity the command
//! stamped, `ReceiptOnly` never stores a payload (kinds that carry credentials or drafts),
//! `Never` keeps the command out of the ledger (one-shot kinds whose reply
//! carries secrets).
//! `send_prompt` is `Command` + `Entity`: its `turnId` is its `commandId` and
//! `TurnWatermark` is its entity-lookup layer, so it never enters the ledger.

use serde_json::Value;
use sha2::{Digest, Sha256};

/// What a request type is, for the ledger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClassKind {
    Create,
    Command,
    Idempotent,
    Read,
}

/// How a settled command is answered on a same-id resend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Replay {
    /// The stored, size-bounded reply payload.
    Payload,
    /// Rebuilt from the entity that carries the `commandId`.
    Entity,
    /// Success only; the payload (it may carry secrets) is never stored.
    ReceiptOnly,
    /// Not ledgered and never replayed. The request refuses a repeat itself,
    /// and its reply carries secrets, so not even a receipt is kept.
    Never,
}

/// One row of the class table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandClass {
    pub kind: ClassKind,
    /// `Some` for `Create` and `Command`.
    pub replay: Option<Replay>,
}

impl CommandClass {
    pub(super) const fn create() -> Self {
        Self {
            kind: ClassKind::Create,
            replay: Some(Replay::Entity),
        }
    }
    pub(super) const fn command(replay: Replay) -> Self {
        Self {
            kind: ClassKind::Command,
            replay: Some(replay),
        }
    }
    pub(super) const fn idempotent() -> Self {
        Self {
            kind: ClassKind::Idempotent,
            replay: None,
        }
    }
    pub(super) const fn read() -> Self {
        Self {
            kind: ClassKind::Read,
            replay: None,
        }
    }

    /// Whether a request of this class with a `commandId` enters the ledger.
    /// `send_prompt` (`Command` + `Entity`) does not: `TurnWatermark` owns it.
    #[must_use]
    pub const fn ledgered(self) -> bool {
        match self.kind {
            ClassKind::Create => true,
            ClassKind::Command => !matches!(self.replay, Some(Replay::Entity | Replay::Never)),
            ClassKind::Idempotent | ClassKind::Read => false,
        }
    }

    /// Whether the entity the command created is looked up on a resend that
    /// finds no stored outcome.
    #[must_use]
    pub const fn creates_entity(self) -> bool {
        matches!(self.kind, ClassKind::Create)
    }

    /// Whether the reply payload may be stored for replay.
    #[must_use]
    pub const fn stores_payload(self) -> bool {
        !matches!(self.replay, Some(Replay::ReceiptOnly | Replay::Never))
    }
}

/// Every `/ws` request type and its class.
pub const WS_COMMAND_CLASSES: &[(&str, CommandClass)] = &[
    ("send_prompt", CommandClass::command(Replay::Entity)),
    ("cancel_prompt", CommandClass::idempotent()),
    // A resend of the same commandId must not inject the input twice.
    ("steer_prompt", CommandClass::command(Replay::Payload)),
    ("stop_subagent", CommandClass::idempotent()),
    ("subagent_settings_get", CommandClass::read()),
    ("subagent_settings_set", CommandClass::idempotent()),
    ("get_chat_mcp_servers", CommandClass::read()),
    ("set_chat_mcp_servers", CommandClass::idempotent()),
    ("crew_requests", CommandClass::read()),
    ("crew_rules", CommandClass::read()),
    ("crew_always_asks", CommandClass::read()),
    // The reply lists the pending requests with their drafts, which must not
    // outlive them.
    ("crew_request_edit", CommandClass::command(Replay::ReceiptOnly)),
    ("crew_request_check", CommandClass::command(Replay::ReceiptOnly)),
    ("crew_rule_set_enabled", CommandClass::command(Replay::Payload)),
    ("crew_rule_delete", CommandClass::command(Replay::Payload)),
    ("crew_rule_from_request", CommandClass::command(Replay::Payload)),
    ("crew_addresses", CommandClass::read()),
    ("crew_address_forget", CommandClass::command(Replay::Payload)),
    ("crew_rule_offers", CommandClass::read()),
    ("crew_rule_offer_answer", CommandClass::command(Replay::Payload)),
    ("crew_done_alone", CommandClass::read()),
    ("crew_skill_get", CommandClass::read()),
    ("crew_skill_write", CommandClass::command(Replay::Payload)),
    ("crew_skill_set", CommandClass::idempotent()),
    ("crew_skill_answer", CommandClass::idempotent()),
    ("crew_skill_undo", CommandClass::idempotent()),
    ("crew_skill_file", CommandClass::idempotent()),
    ("crew_skill_give", CommandClass::command(Replay::Payload)),
    ("crew_skill_delete", CommandClass::idempotent()),
    ("crew_routines", CommandClass::read()),
    ("crew_routine_runs", CommandClass::read()),
    ("crew_routine_save", CommandClass::command(Replay::Payload)),
    ("crew_routine_approve", CommandClass::command(Replay::Payload)),
    ("crew_routine_set_enabled", CommandClass::idempotent()),
    ("crew_routine_seen", CommandClass::idempotent()),
    ("crew_routine_run_now", CommandClass::command(Replay::Payload)),
    ("crew_routine_cancel_run", CommandClass::idempotent()),
    ("crew_routine_delete", CommandClass::idempotent()),
    ("crew_routine_ask", CommandClass::command(Replay::Payload)),
    // They change nothing here, but start the member's apps: Write access.
    ("crew_app_checks", CommandClass::read()),
    ("crew_app_sample", CommandClass::read()),
    ("crew_page_try", CommandClass::read()),
    ("crew_page_look", CommandClass::read()),
    ("crew_initiative", CommandClass::read()),
    ("crew_initiative_set", CommandClass::command(Replay::Payload)),
    ("crew_look_save", CommandClass::command(Replay::Payload)),
    ("crew_look_delete", CommandClass::idempotent()),
    ("crew_idea_start", CommandClass::command(Replay::Payload)),
    ("crew_idea_answer", CommandClass::idempotent()),
    ("crew_topic_unmute", CommandClass::idempotent()),
    ("crew_list", CommandClass::read()),
    ("crew_member_memory", CommandClass::read()),
    ("crew_member_memory_add", CommandClass::command(Replay::Payload)),
    ("crew_member_memory_everywhere", CommandClass::idempotent()),
    ("crew_member_memory_remove", CommandClass::command(Replay::Payload)),
    ("crew_member_memory_tidy", CommandClass::command(Replay::Payload)),
    ("crew_remembered_set", CommandClass::idempotent()),
    ("crew_member_upsert", CommandClass::idempotent()),
    // The first run moves the home folder; a resend of the same commandId
    // must replay that outcome, not answer `not_found`.
    ("crew_member_let_go", CommandClass::command(Replay::Payload)),
    // The same bytes are the same picture.
    ("crew_picture_add", CommandClass::idempotent()),
    ("crew_picture_get", CommandClass::read()),
    // The member keeps one entry for a folder, and an entry taken away stays so.
    ("crew_folder_add", CommandClass::idempotent()),
    ("crew_folder_remove", CommandClass::idempotent()),
    ("crew_projects_set", CommandClass::idempotent()),
    ("crew_group_upsert", CommandClass::idempotent()),
    ("crew_group_delete", CommandClass::idempotent()),
    ("crew_group_messages", CommandClass::read()),
    ("crew_turn_steps", CommandClass::read()),
    // The client names the file, so a repeat finds it stored.
    ("crew_group_file", CommandClass::idempotent()),
    // A resend after a lost reply must not post the message again.
    ("crew_group_send", CommandClass::command(Replay::Payload)),
    ("crew_group_mark_read", CommandClass::idempotent()),
    ("crew_talk_seen", CommandClass::idempotent()),
    ("crew_message_take_back", CommandClass::idempotent()),
    ("crew_turn_stop", CommandClass::idempotent()),
    ("crew_turn_retry", CommandClass::command(Replay::Payload)),
    ("crew_turn_continue", CommandClass::command(Replay::Payload)),
    ("crew_work_answer", CommandClass::command(Replay::Payload)),
    // The key goes in and the code of a hello comes out: nothing of it is kept.
    ("crew_messenger_connect", CommandClass::command(Replay::Never)),
    ("crew_messenger_set", CommandClass::idempotent()),
    ("crew_messenger_disconnect", CommandClass::idempotent()),
    ("crew_handoffs", CommandClass::read()),
    ("crew_set_paused", CommandClass::idempotent()),
    // Answers the member's one home chat; a repeat finds the chat the first
    // opened.
    ("crew_member_open_chat", CommandClass::idempotent()),
    ("set_config_option", CommandClass::idempotent()),
    ("set_mode", CommandClass::idempotent()),
    ("set_model", CommandClass::idempotent()),
    // One-shot tickets: a duplicate answer is `already_resolved`, so a lost
    // reply + resend of the same commandId must replay the original outcome.
    ("respond_permission", CommandClass::command(Replay::Payload)),
    ("answer_question", CommandClass::command(Replay::Payload)),
    // The payload carries secret field values. Nothing is ledgered.
    ("answer_mcp_install", CommandClass::command(Replay::Never)),
    ("browser_stop", CommandClass::idempotent()),
    ("create_session", CommandClass::create()),
    ("load_session", CommandClass::command(Replay::Payload)),
    ("resume_session", CommandClass::command(Replay::Payload)),
    ("close_session", CommandClass::command(Replay::Payload)),
    (
        "dispose_ephemeral_session",
        CommandClass::command(Replay::Payload),
    ),
    ("promote_session", CommandClass::command(Replay::Payload)),
    ("list_sessions", CommandClass::read()),
    (
        "register_discovered_session",
        CommandClass::command(Replay::Payload),
    ),
    (
        "import_agent_session",
        CommandClass::command(Replay::Payload),
    ),
    // The fork carries the commandId, so a resend finds it.
    ("fork_session", CommandClass::create()),
    ("spawn_agent", CommandClass::create()),
    ("list_claude_accounts", CommandClass::read()),
    ("list_claude_usage", CommandClass::read()),
    ("set_default_claude_account", CommandClass::idempotent()),
    ("set_project_claude_account", CommandClass::idempotent()),
    ("set_chat_claude_account", CommandClass::idempotent()),
    ("set_claude_auto_switch", CommandClass::idempotent()),
    ("set_claude_resume", CommandClass::idempotent()),
    // A resend of a lost reply answers with the Account the first run added,
    // instead of adding a second one.
    ("add_claude_account", CommandClass::command(Replay::Payload)),
    // Renaming sets a value; removing deletes by id and answers an Account
    // that is already gone with no moved Projects.
    ("rename_claude_account", CommandClass::idempotent()),
    ("remove_claude_account", CommandClass::idempotent()),
    // A new start replaces the running sign-in, and only the last link works.
    ("start_claude_link_login", CommandClass::idempotent()),
    // The code is one-shot (a second write finds the session gone), so a
    // resend replays the verdict. The request carries a credential.
    (
        "finish_claude_link_login",
        CommandClass::command(Replay::ReceiptOnly),
    ),
    ("cancel_claude_login", CommandClass::idempotent()),
    // A new sign-in replaces the running one, so a resend only restarts it.
    ("claude_account_login", CommandClass::idempotent()),
    ("list_codex_accounts", CommandClass::read()),
    ("list_codex_usage", CommandClass::read()),
    ("list_token_usage", CommandClass::read()),
    ("set_default_codex_account", CommandClass::idempotent()),
    ("set_project_codex_account", CommandClass::idempotent()),
    ("set_chat_codex_account", CommandClass::idempotent()),
    ("set_codex_auto_switch", CommandClass::idempotent()),
    ("set_codex_resume", CommandClass::idempotent()),
    // A resend answers with the Account the first run added.
    ("add_codex_account", CommandClass::command(Replay::Payload)),
    ("rename_codex_account", CommandClass::idempotent()),
    ("remove_codex_account", CommandClass::idempotent()),
    // The reply is the spawned agent. A resend returns that outcome instead
    // of starting a second process. The config env is not part of the
    // fingerprint.
    (
        "start_codex_account_login",
        CommandClass::command(Replay::Payload),
    ),
    ("list_antigravity_accounts", CommandClass::read()),
    ("list_antigravity_usage", CommandClass::read()),
    (
        "check_antigravity_usage",
        CommandClass::command(Replay::Payload),
    ),
    (
        "set_default_antigravity_account",
        CommandClass::idempotent(),
    ),
    (
        "set_project_antigravity_account",
        CommandClass::idempotent(),
    ),
    ("set_chat_antigravity_account", CommandClass::idempotent()),
    ("set_antigravity_auto_switch", CommandClass::idempotent()),
    ("set_antigravity_resume", CommandClass::idempotent()),
    // A resend answers with the Account the first run added.
    (
        "add_antigravity_account",
        CommandClass::command(Replay::Payload),
    ),
    ("rename_antigravity_account", CommandClass::idempotent()),
    ("remove_antigravity_account", CommandClass::idempotent()),
    // The reply is the spawned sign-in agent; a resend returns it. The config
    // env is not part of the fingerprint.
    (
        "start_antigravity_account_login",
        CommandClass::command(Replay::Payload),
    ),
    ("kill_agent", CommandClass::idempotent()),
    ("list_agents", CommandClass::read()),
    ("authenticate", CommandClass::read()),
    ("get_auth_status", CommandClass::read()),
    // The reply carries the one-time plaintext pairing code, so not even a
    // receipt may retain it; the redemption itself remains single-use.
    ("pairing.create", CommandClass::command(Replay::Never)),
    ("push.config", CommandClass::read()),
    ("push.subscribe", CommandClass::idempotent()),
    ("push.unsubscribe", CommandClass::idempotent()),
    ("devices.list", CommandClass::read()),
    ("devices.revoke", CommandClass::idempotent()),
    // The approval comparison code must not be retained even in a receipt.
    ("devices.approve", CommandClass::command(Replay::Never)),
    ("devices.reject", CommandClass::idempotent()),
    ("devices.set_access", CommandClass::idempotent()),
    // The owner expects every capability flip to be acknowledged exactly
    // once; a resend of the same commandId replays the first outcome.
    ("device_set_can_approve", CommandClass::command(Replay::Payload)),
    ("devices.restore", CommandClass::idempotent()),
    ("devices.forget", CommandClass::idempotent()),
    // The reply carries the comparison code, so not even a receipt keeps it.
    ("devices.request_changes", CommandClass::command(Replay::Never)),
    (
        "authenticate_agent",
        CommandClass::command(Replay::ReceiptOnly),
    ),
    ("cancel_agent_auth", CommandClass::idempotent()),
    ("logout_agent", CommandClass::idempotent()),
    ("delete_agent_session", CommandClass::idempotent()),
    (
        "respond_elicitation",
        CommandClass::command(Replay::ReceiptOnly),
    ),
    ("subscribe", CommandClass::read()),
    ("ping", CommandClass::read()),
    ("list_persisted_sessions", CommandClass::read()),
    ("delete_session", CommandClass::idempotent()),
    ("rename_session", CommandClass::idempotent()),
    ("open_persisted_session", CommandClass::read()),
    ("get_session_payload", CommandClass::read()),
    ("recover_session_snapshot", CommandClass::read()),
    ("get_session_cursor", CommandClass::read()),
    ("get_session_payload_tail", CommandClass::read()),
    ("get_session_payload_before", CommandClass::read()),
    ("list_acp_catalog", CommandClass::read()),
    ("set_catalog_opt_in", CommandClass::idempotent()),
    ("fetch_acp_registry_snapshot", CommandClass::read()),
    ("get_acp_agent_overlay", CommandClass::read()),
    ("search_mcp_catalog", CommandClass::read()),
    ("describe_mcp_install", CommandClass::read()),
    ("plan_mcp_install", CommandClass::idempotent()),
    // A plan commits once (a repeat is `MCP_PLAN_CONSUMED`), and the reply
    // carries the entry's secret values.
    ("commit_mcp_install", CommandClass::command(Replay::Never)),
    ("cancel_mcp_install", CommandClass::idempotent()),
    ("get_mcp_catalog_status", CommandClass::read()),
    ("set_mcp_catalog_sync", CommandClass::idempotent()),
    ("get_mcp_catalog_icon", CommandClass::read()),
    ("install_acp_agent", CommandClass::command(Replay::Payload)),
    (
        "acp_deliver_auth_redirect",
        CommandClass::command(Replay::ReceiptOnly),
    ),
    ("store_read", CommandClass::read()),
    ("store_write", CommandClass::idempotent()),
    ("store_delete", CommandClass::idempotent()),
    // Write operation (Requirement::Write in capabilities.rs); naturally
    // idempotent via the host's single-claim marker, and kept out of the ledger
    // because the payload carries `legacyToken`.
    ("store_migrate_legacy_device", CommandClass::idempotent()),
    ("add_project", CommandClass::idempotent()),
    ("update_project", CommandClass::idempotent()),
    ("remove_project", CommandClass::idempotent()),
    ("set_default_project", CommandClass::idempotent()),
    (
        "record_agent_switch",
        CommandClass::command(Replay::Payload),
    ),
    ("mark_chat_read", CommandClass::idempotent()),
    ("watch", CommandClass::read()),
    ("unwatch", CommandClass::read()),
    // The canvas gateway's renderer leg: re-sending a mount report or a
    // reply converges (a resolved call ignores a second answer).
    ("canvas_mount", CommandClass::idempotent()),
    ("canvas_unmount", CommandClass::idempotent()),
    ("canvas_reply", CommandClass::idempotent()),
    // SSH for the host-local desktop client. A command that fails on a
    // repeat (delete, mkdir, rename, create, a transfer) replays its first
    // answer. `ssh_session_open` and `listeners_rotate_token` answer a
    // terminal claim or token-bearing URLs, so their resends get a receipt.
    ("ssh_list_profiles", CommandClass::read()),
    ("ssh_save_profile", CommandClass::idempotent()),
    ("ssh_delete_profile", CommandClass::command(Replay::Payload)),
    ("ssh_duplicate_profile", CommandClass::command(Replay::Payload)),
    ("ssh_import_config", CommandClass::command(Replay::Payload)),
    ("ssh_inspect_key", CommandClass::read()),
    ("ssh_list_keys", CommandClass::read()),
    ("ssh_session_open", CommandClass::command(Replay::ReceiptOnly)),
    ("ssh_session_respond_host_key", CommandClass::command(Replay::Payload)),
    ("ssh_session_cancel", CommandClass::idempotent()),
    ("ssh_session_close", CommandClass::idempotent()),
    ("ssh_session_list", CommandClass::read()),
    ("sftp_list_dir", CommandClass::read()),
    ("sftp_realpath", CommandClass::read()),
    ("sftp_download", CommandClass::command(Replay::Payload)),
    ("sftp_upload", CommandClass::command(Replay::Payload)),
    ("sftp_delete", CommandClass::command(Replay::Payload)),
    ("sftp_mkdir", CommandClass::command(Replay::Payload)),
    ("sftp_rename", CommandClass::command(Replay::Payload)),
    ("sftp_read_file", CommandClass::read()),
    ("sftp_write_file", CommandClass::idempotent()),
    ("sftp_create_file", CommandClass::command(Replay::Payload)),
    ("listeners_status", CommandClass::read()),
    ("listeners_set_lan", CommandClass::idempotent()),
    ("listeners_set_tunnel", CommandClass::idempotent()),
    ("listeners_rotate_token", CommandClass::command(Replay::ReceiptOnly)),
    ("connect.status", CommandClass::read()),
    ("connect.link", CommandClass::idempotent()),
    ("connect.unlink", CommandClass::idempotent()),
    ("connect.settings", CommandClass::idempotent()),
    ("connect.github_repos", CommandClass::read()),
    ("projects.ensure_repo", CommandClass::command(Replay::Payload)),
    // Not ledgered on the socket: a replayed write carries its own
    // `X-Command-Id`, which the HTTP command ledger serves inside the router.
    ("http.invoke", CommandClass::read()),
];

/// The class of a `/ws` request type; `None` for a type the host does not
/// serve (it answers `not_implemented`).
#[must_use]
pub fn class_of(request_type: &str) -> Option<(&'static str, CommandClass)> {
    #[cfg(test)]
    if request_type == "panic_for_test" {
        return Some(("panic_for_test", CommandClass::command(Replay::Payload)));
    }
    WS_COMMAND_CLASSES
        .iter()
        .find(|(name, _)| *name == request_type)
        .map(|(name, class)| (*name, *class))
}

/// The payload fields that identify WHAT a request of this type acts on:
/// entity names only (dotted paths reach into objects). Never args, env, text,
/// urls, tokens or any other content, so a fingerprint derives from nothing
/// secret. The one url is `projects.ensure_repo`'s `cloneBaseUrl`: it names
/// which Git host the repository lives on, and a url carrying credentials is
/// refused before any clone. `crew_address_forget`'s `address` is the entry
/// itself: only its digest is kept, in memory and never logged.
fn identifying_fields(request_type: &str) -> &'static [&'static str] {
    match request_type {
        "create_session" => &["agentId", "cwd", "projectId", "kind"],
        "fork_session" => &["sessionId", "beforeMessageId"],
        "rename_session" => &["sessionId"],
        "spawn_agent" => &[
            "config.name",
            "config.command",
            "config.configId",
            "projectId",
        ],
        "load_session" | "resume_session" => &["agentId", "sessionId", "cwd"],
        "close_session"
        | "dispose_ephemeral_session"
        | "promote_session"
        | "delete_agent_session" => &["agentId", "sessionId"],
        "register_discovered_session" | "import_agent_session" => {
            &["agentId", "sessionId", "cwd", "projectId"]
        }
        "record_agent_switch" => &["sessionId", "fromConfigId", "toConfigId", "newSessionId"],
        "crew_request_edit" | "crew_request_check" | "crew_rule_from_request" => &["requestId"],
        "crew_rule_set_enabled" | "crew_rule_delete" => &["ruleId"],
        "crew_address_forget" => &["address", "undone"],
        "crew_rule_offer_answer" => &["offerId", "answer"],
        "crew_routine_save" => &["memberId", "routineId", "baseRevision"],
        "crew_routine_approve" => &["routineId", "revision", "enabled"],
        "crew_routine_run_now" => &["routineId", "revision"],
        "crew_routine_ask" => &["memberId"],
        "crew_group_send" => &["groupId"],
        "crew_turn_retry" | "crew_turn_continue" => &["turnId"],
        "crew_work_answer" => &["workId", "rev", "answer", "rounds"],
        "crew_initiative_set" => &["memberId", "baseRevision"],
        "crew_look_save" => &["memberId", "lookId", "baseRevision"],
        "crew_idea_start" => &["ideaId"],
        "respond_permission" => &["agentId", "requestId", "optionId"],
        "device_set_can_approve" => &["deviceId", "canApprove"],
        "answer_question" => &["agentId", "questionId"],
        "answer_mcp_install" => &["requestId"],
        "browser_stop" => &["sessionId"],
        "authenticate_agent" => &["agentId", "methodId"],
        "respond_elicitation" => &["agentId", "requestId", "action"],
        "acp_deliver_auth_redirect" | "install_acp_agent" | "logout_agent" | "kill_agent" => {
            &["agentId"]
        }
        "add_claude_account" => &["name"],
        "finish_claude_link_login" => &["accountId"],
        "add_codex_account" | "add_antigravity_account" => &["name"],
        "check_antigravity_usage" => &["accountId", "config.configId"],
        "start_codex_account_login" | "start_antigravity_account_login" => &[
            "accountId",
            "config.name",
            "config.command",
            "config.configId",
        ],
        "ssh_delete_profile" | "ssh_duplicate_profile" => &["profileId"],
        "ssh_session_open" => &["request.sessionId", "request.profileId"],
        "ssh_session_respond_host_key" => &["sessionId", "trust", "fingerprint"],
        "sftp_download" | "sftp_upload" => {
            &["request.connectionId", "request.remotePath", "request.localPath"]
        }
        "sftp_delete" | "sftp_mkdir" | "sftp_create_file" => {
            &["request.connectionId", "request.remotePath"]
        }
        "sftp_rename" => &["request.connectionId", "request.oldPath", "request.newPath"],
        "projects.ensure_repo" => &["repoFullName", "baseBranch", "createWorktree", "cloneBaseUrl"],
        _ => &[],
    }
}

/// The scalar (string, number or bool) at a dotted `path` of `payload`, in a
/// type-tagged form so `1`, `"1"` and `true` stay distinct. `null` and an
/// absent field are both "absent".
fn scalar_at(payload: &Value, path: &str) -> Option<String> {
    let value = path
        .split('.')
        .try_fold(payload, |value, key| value.get(key))?;
    match value {
        // Trimmed, and blank means absent: the same normalization the
        // handlers apply to ids (`projectId`), so a request differing only in
        // padding is the same command.
        Value::String(text) => {
            let text = text.trim();
            (!text.is_empty()).then(|| format!("s{text}"))
        }
        Value::Number(number) => Some(format!("n{number}")),
        Value::Bool(flag) => Some(format!("b{flag}")),
        _ => None,
    }
}

/// A 128-bit digest of the request type and its identifying fields. Two
/// requests with one `commandId` but different fingerprints are a
/// `command_conflict`; a request differing only in a non-identifying field
/// (args, env, text...) is the same command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fingerprint([u8; 16]);

impl Fingerprint {
    #[must_use]
    pub fn of(request_type: &str, payload: &Value) -> Self {
        let fields: Vec<(&str, String)> = identifying_fields(request_type)
            .iter()
            .filter_map(|path| scalar_at(payload, path).map(|value| (*path, value)))
            .collect();
        Self::digest(
            request_type,
            fields.iter().map(|(name, value)| (*name, value.as_str())),
        )
    }

    /// The digest of `request_type` and the named identifying string `fields`
    /// (for carriers that hold the fields directly, not as a JSON payload).
    /// Normalized exactly like [`Fingerprint::of`]: trimmed, blank = absent,
    /// string-tagged, so one request has one fingerprint on every carrier.
    #[must_use]
    pub fn of_fields<'a>(
        request_type: &str,
        fields: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Self {
        let tagged: Vec<(&str, String)> = fields
            .into_iter()
            .filter_map(|(name, value)| {
                let value = value.trim();
                (!value.is_empty()).then(|| (name, format!("s{value}")))
            })
            .collect();
        Self::digest(
            request_type,
            tagged.iter().map(|(name, value)| (*name, value.as_str())),
        )
    }

    /// Hash already-normalized `(name, tagged value)` pairs.
    fn digest<'a>(
        request_type: &str,
        fields: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Self {
        let mut hasher = Sha256::new();
        hasher.update(request_type.as_bytes());
        hasher.update([0]);
        for (name, value) in fields {
            hasher.update(name.as_bytes());
            hasher.update([1]);
            hasher.update(value.len().to_le_bytes());
            hasher.update(value.as_bytes());
        }
        let digest = hasher.finalize();
        let mut out = [0u8; 16];
        out.copy_from_slice(&digest[..16]);
        Self(out)
    }
}
