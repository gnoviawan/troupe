//! ACP (Agent Client Protocol) backend module.
//!
//! Provides the Rust runtime layer that spawns ACP coding-agent subprocesses,
//! completes the JSON-RPC handshake, manages sessions, streams prompt turns,
//! and bridges agent events to the renderer over Tauri IPC. The chat UI lives in
//! `src/renderer`.

pub mod account_choice;
pub mod agent_aliases;
pub mod agent_process;
pub mod agent_session_import;
pub mod antigravity_accounts;
pub mod antigravity_admin;
pub mod antigravity_agent;
pub mod antigravity_cli;
pub(crate) mod antigravity_guard;
pub mod antigravity_limit;
pub(crate) mod app_setting;
pub mod approval_reach;
pub mod archive;
pub mod atomic_file;
pub mod browser_policy;
pub mod browser_shim;
pub mod stderr_sign_in;
pub mod catalog;
pub mod chat_history_store;
pub mod chat_turn;
pub mod claude_accounts;
pub mod claude_admin;
pub mod claude_agent;
pub mod claude_limit;
pub mod client;
pub mod codex_accounts;
pub mod codex_admin;
pub mod codex_agent;
pub mod codex_limit;
pub mod commands;
pub mod config;
pub mod credentials;
pub mod destructive_guard;
pub mod events;
pub mod factory_key;
pub(crate) mod headless;
pub mod history_import;
pub mod host_mcp;
pub mod host_ticket;
pub mod https_only;
pub mod install;
pub mod legacy_models;
pub(crate) mod limit_recovery;
pub mod limit_runtime;
pub mod manager;
pub mod mcp_oauth;
pub mod mcp_probe;
pub mod no_browser;
pub mod oneshot;
pub(crate) mod opencode_turn;
pub(crate) mod opencode_launch;
pub mod opencode_version;
pub mod orchestrator;
pub mod project_registry;
pub mod provider_errors;
pub mod quick_chat;
pub(crate) mod removed_account;
pub mod safe_url;
pub mod session;
pub mod session_fork;
pub mod session_payload;
pub(crate) mod session_trace;
pub(crate) mod opencode_status;
pub mod session_persistence;
pub(crate) mod subagents;
pub mod terminal;
pub mod thread_control;
pub mod token_usage;
pub mod troupe_overlay;
pub(crate) mod v2_bridge;
pub(crate) mod vendor;
pub mod work_turn;
pub mod worker_chats;

// Re-exported for the renderer bridge and `lib.rs` wiring. `AcpManager`
// is used now (managed in `lib.rs`); the config/id types are part of the public
// surface the chat UI will consume, so they are intentionally re-exported even
// though nothing inside the crate references them through this path yet.
pub use antigravity_agent::{AntigravityAgentService, AntigravitySignInCheck};
#[allow(unused_imports)]
pub use catalog::{
    overlay_installed, AcpCatalog, AcpCatalogService, CatalogAgent, CatalogConfigFile,
    CatalogError, CatalogRuntimeAvailability, CatalogSource, HostCapability, InstalledCatalogInfo,
    PlatformTarget, SetCatalogOptInRequest, SupportedAcpAgentStatus,
};
#[allow(unused_imports)]
pub use chat_history_store::{
    ChatHistoryIndexEntry, ChatHistoryStatus, ChatHistoryStore, ChatHistoryStoreError,
};
#[allow(unused_imports)]
pub use claude_agent::{
    ClaudeAgentService, ClaudeAuthMode, ClaudeAuthStatus, LaunchChat, LinkCodeError, SignInCheck,
};
pub use codex_agent::{CodexAgentService, CodexSignInCheck};
#[allow(unused_imports)]
pub use config::{AgentConfig, AgentId, SessionId};
#[allow(unused_imports)]
pub use history_import::import_chat_history;
#[allow(unused_imports)]
pub use install::{
    AcpInstallService, DownloadedArchive, Downloader, Extractor, InstallError, InstallOutcome,
    InstallRequest, InstalledAgent, InstalledManifestFile,
};
#[allow(unused_imports)]
pub use manager::{
    AcpManager, AgentSummary, SessionCreationContext, SpawnOutcome, SpawnScope, SteerResult,
};
pub use project_registry::{FileProjectRegistry, ProjectRegistryError, RootCheck, VfsRoot};
pub use session::AgentActivity;
#[allow(unused_imports)]
pub use session_persistence::{
    PersistedEventRecord, PersistedSessionStatus, SessionIndexEntry, SessionPersistence,
    SessionPersistenceError, SessionRegistration,
};

#[cfg(test)]
mod antigravity_cli_tests;
#[cfg(test)]
mod tests;
pub(crate) mod async_answer;
