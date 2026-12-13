//! Troupe's Rune app root, shared by the web entry (`troupe-web`) and the desktop window
//! (`troupe-dev`). It connects to a Troupe server over `/ws`, authenticates, watches the
//! project registry, reads this device's shell layout and active project from the host store,
//! and draws the workspace shell: the rail with the server's projects, the main area's top row,
//! the side panel frame and the tool strip. Where the desktop window has no native titlebar
//! (Windows), the top row is the titlebar and the caption buttons sit over the tool strip's top
//! (`view`).
//!
//! The model crate owns the state rules (`projects`, `shell_layout`, `shortcuts`, `chats`); this
//! crate carries their effects to the host and draws. The rail's overlays live in `rail_menus`
//! and `rail_forms`, the theme picker in `theme_picker`, the shortcut menu and the key dispatch
//! in `keys`, and the phone shell in `phone`. Tabs, panes and the side panel's views are
//! placeholders here.
// At Rune 067b993 proving the clip thread's closure `Send` walks wgpu-core's shader
// validation types past the default depth of 128 (E0275 in `chat_clips.rs`).
#![recursion_limit = "256"]

#![forbid(unsafe_code)]

mod agent_auth;
#[cfg(test)]
mod agent_auth_tests;
mod agent_host;
mod agent_icons;
#[cfg(test)]
mod agent_icons_tests;
mod agent_switch;
#[cfg(test)]
mod agent_switch_tests;
mod answers;
#[cfg(test)]
mod answers_tests;
mod automation_canvas;
mod automation_editor;
mod automation_editor_view;
mod automation_fields;
mod automation_inspector;
mod automation_output_schema;
mod automation_policy;
mod automation_run_inspector;
mod automation_run_view;
mod automation_schedule;
mod automation_secrets;
mod automation_step_fields;
mod automation_templates;
mod automations;
#[cfg(test)]
mod automations_tests;
mod automations_view;
mod browser_host;
mod bug_report;
#[cfg(test)]
mod bug_report_tests;
mod canvas_host;
#[cfg(test)]
mod canvas_host_tests;
mod canvas_web;
#[cfg(test)]
mod cards_tests;
mod chat;
mod chat_changes;
mod chat_chips;
mod chat_diagrams;
mod chat_clips;
mod pending_prompts;
#[cfg(test)]
mod pending_prompts_tests;
#[cfg(test)]
mod chat_effects_tests;
mod chat_images;
mod chat_lifecycle;
#[cfg(test)]
mod chat_lifecycle_tests;
mod chat_lightbox;
mod chat_restore;
#[cfg(test)]
mod chat_restore_tests;
mod chat_route;
#[cfg(test)]
mod chat_route_tests;
mod chat_select;
mod chat_snapshot;
#[cfg(test)]
mod chat_snapshot_tests;
mod chat_start;
mod chat_start_pick;
#[cfg(test)]
mod chat_start_pick_tests;
#[cfg(test)]
mod chat_start_tests;
mod shell_frame;
mod chat_status_rail;
mod chat_strips;
#[cfg(test)]
mod chat_strips_tests;
mod chat_view;
mod client_switch;
#[cfg(test)]
mod client_switch_tests;
mod codex_auth;
#[cfg(test)]
mod codex_auth_tests;
mod command_editor;
mod command_editor_view;
mod command_history;
mod composer;
mod composer_accounts;
#[cfg(test)]
mod composer_accounts_tests;
mod composer_agents;
mod composer_attach;
#[cfg(target_arch = "wasm32")]
mod composer_attach_web;
mod composer_canvas;
#[cfg(test)]
mod composer_canvas_tests;
mod composer_connectors;
#[cfg(test)]
mod composer_connectors_tests;
mod composer_drafts;
#[cfg(test)]
mod composer_drafts_tests;
mod composer_fold;
#[cfg(test)]
mod composer_fold_tests;
mod composer_keys;
mod composer_mention_contexts;
#[cfg(test)]
mod composer_mention_contexts_tests;
#[cfg(test)]
mod composer_mention_launcher_tests;
mod composer_mentions;
#[cfg(test)]
mod composer_mentions_tests;
mod composer_selector;
mod composer_selector_rejected;
#[cfg(test)]
mod composer_selector_rejected_tests;
mod composer_selector_setup;
#[cfg(test)]
mod composer_selector_tests;
mod composer_selector_view;
mod composer_sheet;
#[cfg(test)]
mod composer_sheet_tests;
mod composer_slash;
#[cfg(test)]
mod composer_slash_tests;
mod composer_view;
mod consent_host;
#[cfg(test)]
mod consent_host_tests;
mod controls;
#[cfg(test)]
mod controls_tests;
mod device_trust;
mod device_trust_access;
mod device_trust_changes;
#[cfg(test)]
mod device_trust_changes_tests;
mod device_trust_changes_view;
mod device_trust_gate_view;
#[cfg(test)]
mod device_trust_tests;
mod device_trust_view;
mod editor_autosave;
#[cfg(test)]
mod editor_autosave_tests;
mod editor_diagrams;
#[cfg(test)]
mod editor_diagrams_tests;
mod editor_host;
#[cfg(test)]
mod editor_host_tests;
mod editor_images;
#[cfg(test)]
mod elicitation_tests;
mod explorer_host;
#[cfg(test)]
mod explorer_host_tests;
#[cfg(test)]
mod workspace_restore_tests;
mod file_link;
#[cfg(test)]
mod file_link_tests;
mod host_switcher;
mod host_switcher_picker;
#[cfg(test)]
mod host_switcher_tests;
mod host_switcher_view;
mod host_switcher_writes;
mod offline_host_view;
pub use remote_hosts::{WebBaseUrlResolution, resolve_web_launch_route};
mod first_run;
#[cfg(test)]
mod first_run_tests;
mod first_run_view;
mod first_run_fleet;
#[cfg(test)]
mod first_run_fleet_tests;
mod fs_watch;
#[cfg(test)]
mod fs_watch_tests;
mod git;
mod git_change_list;
#[cfg(test)]
mod git_change_list_tests;
mod git_diff;
#[cfg(test)]
mod git_diff_tests;
mod git_generate;
mod git_history;
mod git_history_keys;
#[cfg(test)]
mod git_history_keys_tests;
mod git_history_phone;
#[cfg(test)]
mod git_history_tests;
mod git_history_view;
#[cfg(test)]
mod git_tests;
mod git_view;
mod first_run_agents;
mod github;
mod github_checks_view;
mod github_handoff;
mod github_handoff_pr;
mod github_handoff_view;
mod github_item_view;
mod github_logic;
#[cfg(test)]
mod github_tests;
mod github_view;
#[cfg(test)]
mod handlers_tests;
mod history_host;
#[cfg(test)]
mod history_host_tests;
mod host;
mod host_motion;
mod host_fetch;
mod host_plaintext;
mod host_socket_http;
mod html_preview_host;
#[cfg(test)]
mod host_tests;
mod ids;
mod import_chats;
mod import_chats_view;
mod keys;
mod keys_route;
mod link_previews;
mod launch;
#[cfg(test)]
mod launch_claim_tests;
#[cfg(test)]
mod launch_saved_picks_tests;
#[cfg(test)]
mod launch_tests;
mod launcher_saved_picks;
mod limits;
#[cfg(test)]
mod limits_tests;
mod mcp_card;
#[cfg(test)]
mod mcp_card_tests;
mod mcp_catalog;
mod mcp_host;
mod mcp_icons;
mod mcp_install;
mod mcp_install_view;
mod model_sheet;
#[cfg(test)]
mod model_sheet_tests;
mod new_chat;
#[cfg(test)]
mod new_chat_tests;
mod new_project;
#[cfg(test)]
mod new_project_tests;
mod new_project_view;
mod notes;
mod notes_view;
mod notify;
#[cfg(test)]
mod notify_tests;
mod offline_chat_cache;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod offline_chat_cache_tests;
mod push;
mod push_deep_link;
mod push_move;
mod push_platform;
mod push_state;
mod push_storage;
mod push_view;
#[cfg(test)]
mod push_tests;
#[cfg(test)]
mod push_resilience_tests;
mod palette;
mod palette_launch;
mod phone;
mod phone_editors;
mod phone_files;
mod phone_recents;
mod phone_terminal_sheet;
mod phone_terminals;
#[cfg(test)]
mod plan_motion_tests;
#[cfg(test)]
mod poll_idle_tests;
mod poll_probe;
mod project_secrets;
mod project_accounts;
#[cfg(test)]
mod project_accounts_tests;
mod project_busy;
mod project_icons;
mod project_settings;
mod project_settings_view;
mod rail;
mod rail_actions;
mod rail_archive;
#[cfg(test)]
mod rail_archive_tests;
mod rail_delete;
mod rail_drag;
mod rail_forms;
mod rail_live;
mod rail_live_view;
mod rail_menus;
mod rail_peek;
mod rail_peek_view;
mod rail_project_drag;
mod rail_read;
mod rail_view;
mod thread_window;
mod relay_pairing;
mod remote_hosts;
mod remote_policy;
#[cfg(test)]
mod selected_agent_tests;
mod session_effects;
mod settings;
mod settings_about;
#[cfg(test)]
mod settings_about_tests;
mod settings_accounts;
mod settings_accounts_dialogs;
#[cfg(target_arch = "wasm32")]
mod settings_agent_icon_web;
mod settings_agents;
mod settings_agents_custom;
mod settings_browser;
#[cfg(test)]
mod settings_browser_tests;
mod settings_comu;
#[cfg(test)]
mod settings_comu_tests;
mod relay_auth;
mod settings_troupe_connect;
mod settings_troupe_connect_api;
mod settings_troupe_connect_control;
#[cfg(test)]
mod settings_troupe_connect_control_tests;
mod settings_troupe_connect_launch;
#[cfg(test)]
mod settings_troupe_connect_launch_tests;
mod settings_troupe_connect_oauth_route;
#[cfg(test)]
mod settings_troupe_connect_oauth_route_tests;
mod settings_troupe_connect_restore;
#[cfg(test)]
mod settings_troupe_connect_restore_tests;
#[cfg(test)]
mod settings_troupe_connect_session_tests;
#[cfg(test)]
mod settings_troupe_connect_tests;
mod settings_troupe_connect_view;
mod settings_lan;
#[cfg(test)]
mod settings_lan_tests;
mod settings_mcp;
mod settings_mcp_dialog;
mod settings_mcp_json;
mod settings_pages;
mod remote_access_setup;
#[cfg(test)]
mod remote_access_setup_tests;
mod remote_access_setup_view;
mod settings_remote_access;
mod settings_remote_access_approval;
#[cfg(test)]
mod settings_remote_access_approval_tests;
mod settings_remote_access_connection_view;
mod settings_remote_access_devices_view;
#[cfg(test)]
mod settings_remote_access_tests;
mod settings_remote_access_view;
#[cfg(test)]
mod settings_pairing_tests;
mod settings_policy;
mod settings_policy_view;
mod settings_profiles;
mod settings_search;
mod settings_server;
mod settings_shortcuts;
mod settings_subagent_picker;
mod settings_subagents;
#[cfg(test)]
mod settings_tests;
mod settings_troupe_mcp;
#[cfg(test)]
mod settings_troupe_mcp_tests;
mod settings_tunnel;
mod settings_view;
mod snapshots;
#[cfg(test)]
mod snapshots_tests;
mod snapshots_view;
mod ssh;
mod ssh_files_view;
mod ssh_form;
mod ssh_hosts_view;
mod ssh_view;
#[cfg(test)]
mod subagent_panel_tests;
mod subagent_panel_view;
mod subagent_tick;
#[cfg(test)]
mod subagent_tick_tests;
mod sync;
mod term_close;
mod term_host;
mod term_input;
mod term_keys;
mod term_layout;
mod term_menu;
mod term_select;
mod connection;
mod link_open;
mod tool_strip;
mod strip_qr;
#[cfg(test)]
mod connection_tests;
#[cfg(test)]
mod link_open_tests;
#[cfg(test)]
mod tool_strip_tests;
#[cfg(test)]
mod strip_qr_tests;
mod terminal;
mod terminal_view;
mod theme_picker;
#[cfg(test)]
mod turn_motion_tests;
mod updater;
mod updater_view;
mod view;
mod viewer_host;
pub mod whats_new;
mod worktree_launch;
#[cfg(test)]
mod worktree_launch_tests;
mod worktree_switcher;
mod worktrees;
#[cfg(test)]
mod worktrees_tests;
mod worktrees_view;

use client::Config;
use client::link::Status;
use model::chats::Chats;
use model::{projects, shell_layout, shortcuts};
use rune::{AppSpec, FontSmoothing, KeyEvent, Tx, Waker};
use std::sync::OnceLock;
use theme::Tokens;
use ui::overlay::{Hold, Overlays, ToastKind, Toasts};
use ui::workspace::{Uuids, Workspace};

pub use explorer_host::{Openers as ExplorerOpeners, set_openers as set_explorer_openers};
pub use host::Host;
pub use model::notify as notifications;
pub use notify::{Notifier, set_notifier};
pub use push::{DeepLink, ValidatedPush, build_deep_link, parse_deep_link, parse_push_payload};
pub use settings_about::{LogActions, set_build_version, set_log_actions, set_switch_back};
pub use updater::{ShellHooks, UpdaterHooks, set_updater, updater_available};
pub use view::view;

/// What the window shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Route {
    #[default]
    Workspace,
    /// The workspace snapshots page (`/snapshots`).
    Snapshots,
    /// The URL named no screen (`*` in the web client's router); holds the path it named.
    NotFound(String),
    /// One chat in its own window (`#/popout/c/<sessionId>`). No rail, tool strip or tabs.
    ThreadWindow(String),
}

impl Route {
    /// The screen a URL hash names, as the web client's hash router reads it.
    pub fn from_hash(hash: &str) -> Route {
        let (_, cleaned) = model::connect::take_connect_session_fragment(
            hash,
            model::connect::DEFAULT_CONNECT_URL,
        );
        if let Some(id) = model::thread_window::session_of(&cleaned) {
            return Route::ThreadWindow(id);
        }
        match cleaned.trim_start_matches('#') {
            "" | "/" => Route::Workspace,
            "/snapshots" => Route::Snapshots,
            // A chat route shows the workspace; `chat_route` opens its chat.
            path if path.starts_with("/c/") && model::chat_route::session_of(&cleaned).is_some() => {
                Route::Workspace
            }
            path if path.starts_with("token=") => Route::Workspace,
            path => Route::NotFound(path.to_owned()),
        }
    }
}

/// How an entry starts the app: the server to reach (none for a headless snapshot) and the
/// route the URL asked for.
#[derive(Clone, Debug, Default)]
pub struct Launch {
    pub config: Option<Config>,
    pub route: Route,
    /// The browser device-key security state; `Ready` outside the browser.
    pub device_security: client::device::DeviceSecurityState,
    /// The page's URL hash, for the web client's `#/c/<id>` chat route.
    pub hash: String,
    /// The page's URL query string, for push notification deep links (`?host=...&chat=...`).
    pub search: String,
}

static LAUNCH: OnceLock<Launch> = OnceLock::new();

/// The overlay key of the phone shell's rail drawer.
pub const DRAWER: &str = "rail-drawer";

#[cfg(not(target_arch = "wasm32"))]
pub use remote_hosts::install_dir as install_remote_hosts_dir;

pub struct State {
    pub(crate) host: Option<Host>,
    pub(crate) device_id: String,
    pub(crate) server: String,
    pub status: Status,
    /// The tool strip's connection lamp: both sockets, and the offline probe.
    pub(crate) connection: connection::Book,
    /// The "Open in Troupe browser" menu: the URL and where it was asked for.
    pub link_menu: Option<(String, rune::PointerPress)>,
    /// The tool strip terminal button's shell menu.
    pub strip_menu: Option<rune::PointerPress>,
    pub(crate) strip_qr: strip_qr::StripQr,
    pub projects: projects::Model,
    pub layout: shell_layout::State,
    pub overlays: Overlays,
    pub route: Route,
    /// The colour theme family (`settings/app` `colorTheme`) and its appearance.
    pub theme: &'static str,
    pub dark: bool,
    /// The theme id the picker previews while it is open.
    pub preview: Option<&'static str>,
    /// The rail or side panel width while its edge is dragged; committed on release.
    pub drag_width: Option<(Edge, f64)>,
    pub chats: Chats,
    /// The last chat-list read failed, and no list is loaded. A thread window offers Try again.
    pub(crate) chats_list_error: bool,
    /// Toast id and session after the browser blocked a pop-up. The action opens a tab.
    pub(crate) popout_blocked: std::collections::BTreeMap<u64, String>,
    pub shortcuts: shortcuts::State,
    pub toasts: Toasts,
    /// The frame clock (seconds) `poll` last saw: toasts expire on it.
    pub now: f64,
    pub rail: rail::RailUi,
    pub new_project: new_project::NewProjectUi,
    pub picker: theme_picker::Picker,
    pub palette: palette::PaletteUi,
    pub keys: keys::KeysUi,
    pub phone: phone::PhoneUi,
    /// `settings/app` `uiZoomLevel`.
    pub zoom: ui::Zoom,
    /// The visible project's panes and tabs.
    pub workspace: Workspace,
    /// The chats the workspace shows: their transcripts and the transcript's own UI state.
    pub chat: chat::ChatUi,
    /// The composers' drafts and what their menus list.
    pub composer: composer::ComposerUi,
    /// Agent logos, their overlay catalog and async raster cache.
    pub agent_icons: ui::agent_icon::AgentIcons,
    /// The quick chat view and a New chat waiting for its project to show.
    pub new_chat: new_chat::NewChatUi,
    /// The terminals: their link, sessions and cells.
    pub terms: terminal::TerminalUi,
    /// The open text files and their editor tabs.
    pub editors: ui::editor::Editors,
    pub viewers: ui::viewers::Viewers,
    pub(crate) editor_host: editor_host::EditorHost,
    pub explorer: ui::explorer::Explorer,
    pub(crate) explorer_host: explorer_host::ExplorerHost,
    pub(crate) fs_watch: fs_watch::FsWatch,
    /// The git cache and the Changes panel's own state.
    pub git: git::GitUi,
    /// The git history reads and the History tab's own state.
    pub history: git_history::HistoryUi,
    /// The GitHub cache and the area's own state.
    pub github: github::GithubUi,
    /// The shared `settings/app` record.
    pub settings: model::settings::State,
    /// The Settings window: which one is open, its page and its own fields.
    pub settings_ui: settings_view::SettingsUi,
    /// The project settings window's draft and its own fields.
    pub project_ui: project_settings::ProjectSettingsUi,
    /// Keychain calls for project environment secrets.
    pub(crate) secrets: project_secrets::Gate,
    /// The MCP servers page, its dialogs and the host side of the registry.
    pub mcp_ui: settings_mcp::McpUi,
    /// Resolved MCP server icons (`POST /mcp-servers/icons`).
    pub mcp_icons: mcp_icons::Icons,
    pub subagents_ui: settings_subagents::SubagentsUi,
    pub agents_ui: settings_agents::AgentsUi,
    pub accounts_ui: settings_accounts::AccountsUi,
    pub(crate) codex_auth: codex_auth::CodexAuth,
    /// The Browser and Computer Use pages' policy scopes, drafts and picks.
    pub policies: settings_policy::PoliciesUi,
    /// The Computer Use page's OS permissions check.
    pub comu_perms: settings_comu::PermissionsUi,
    /// Settings → Troupe Connect: account, fleet computers, and Composer target picks.
    pub troupe_connect: settings_troupe_connect::TroupeConnectUi,
    /// Settings → Remote access: the Add a device sheet, the Change pulse and the refresh clock.
    pub remote_access: settings_remote_access::RemoteAccessUi,
    /// "Set up remote access", the guided flow (#2840 spec section 3).
    pub remote_access_setup: remote_access_setup::SetupUi,
    /// Settings → Troupe MCP: the host's status, its refresh and the copy labels.
    pub troupe_mcp: settings_troupe_mcp::TroupeMcpUi,
    /// The browser-auth paste-back and device-code prompts.
    pub agent_auth: agent_auth::AgentAuthUi,
    pub(crate) remote_hosts: model::remote::SavedHosts,
    pub(crate) offline_chats: model::remote_cache::OfflineChatCache,
    pub host_switcher: host_switcher::HostSwitcherUi,
    pub device_security: client::device::DeviceSecurityState,
    pub device_trust: device_trust::DeviceTrustUi,
    pub(crate) remote_host: Option<model::remote::SavedHost>,
    pub(crate) remote_epoch: model::remote::ConnectivityEpoch,
    pub(crate) sync: sync::Sync,
    /// The Report a Bug dialog.
    pub bug: bug_report::BugReportUi,
    /// Settings → About: the web client's server settings and the log copy.
    pub about: settings_server::AboutUi,
    /// The web client's setup wizard, token screen and first-run onboarding.
    pub first_run: first_run::FirstRun,
    /// The snapshots page, its dialogs and `model::snapshots`.
    pub snapshots: snapshots::SnapshotsUi,
    /// SSH in the desktop app: `model::ssh`, its forms, explorers and confirms.
    pub ssh: ssh::SshUi,
    /// The Automations tab's reads, selection and canvases.
    pub automations: automations::AutomationsUi,
    /// The design canvases (FigCraft): per-project sessions, persistence and gateway.
    pub canvases: ui::canvas::Canvases,
    pub(crate) canvas_host: canvas_host::CanvasHost,
    /// The server-hosted browser panes: sessions, screencast pixels and agent control state.
    pub browser: browser_host::BrowserUi,
    /// Pictures for the Markdown editor preview's images.
    pub(crate) editor_images: Option<std::rc::Rc<editor_images::EditorImages>>,
    /// The HTML files' preview sessions.
    pub(crate) html_previews: html_preview_host::HtmlPreviews,
    /// The New Worktree dialog and the worktree progress ops.
    pub worktrees: worktrees::WorktreesUi,
    /// Busy refusals waiting for the user (`ProjectBusyDialog`).
    pub busy: project_busy::BusyUi,
    /// System notifications: what was seen, the timers and the clicks.
    pub notify: notify::NotifyUi,
    /// Web Push subscription state, notification privacy preference, and launch deep link.
    pub push: push::PushUi,
    /// The chat's agent-control strips and automation suggestion cards.
    pub(crate) strips: chat_strips::StripsUi,
    /// The web client's `#/c/<id>` chat route.
    pub(crate) chat_route: chat_route::ChatRouteUi,
    /// The Import chats dialog.
    pub import_ui: import_chats::ImportChatsUi,
    /// The desktop What's New check and modal.
    pub whats_new: whats_new::WhatsNewUi,
    /// The desktop updater (`updater`); idle on the web.
    pub updater: model::updater::Updater,
    /// The window's waker, kept for `reload`.
    pub(crate) waker: Option<Waker>,
}

/// A resizable edge of the shell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Rail,
    SidePanel,
}

impl Default for State {
    fn default() -> Self {
        let launch = LAUNCH.get().cloned().unwrap_or_default();
        let remote_hosts = remote_hosts::load();
        let mut host_switcher = host_switcher::HostSwitcherUi::default();
        host_switcher.device_auth = launch.config.as_ref().and_then(|c| c.device.clone());
        host_switcher.is_local_supervised = launch.config.as_ref().is_some_and(|c| c.host_local.is_some());
        if launch.config.is_none() && host_switcher.active_host_id != model::remote_cache::LOCAL_HOST_ID {
            let now = crate::ids::now_ms() as u64;
            if let remote_hosts::WebBaseUrlResolution::BlockedMixedContent { reason, .. } =
                remote_hosts::resolve_web_base_url(
                    "",
                    &host_switcher.active_host_id,
                    &remote_hosts,
                    remote_hosts::page_protocol().as_deref(),
                    now,
                )
            {
                host_switcher.blocked_route_reason = Some(reason.to_owned());
            }
        }
        let mut state = State {
            remote_hosts,
            offline_chats: remote_hosts::load_offline_chats(),
            host_switcher,
            device_security: launch.device_security,
            device_trust: device_trust::DeviceTrustUi::default(),
            remote_host: None,
            remote_epoch: model::remote::ConnectivityEpoch::new(
                launch.config.as_ref().map_or(1, |config| config.seed),
            ),
            host: None,
            device_id: launch
                .config
                .as_ref()
                .map(|c| c.device_id.clone())
                .unwrap_or_default(),
            server: launch
                .config
                .as_ref()
                .map(|c| c.base_url.clone())
                .unwrap_or_default(),
            status: Status::Stopped,
            connection: connection::Book::default(),
            link_menu: None,
            strip_menu: None,
            strip_qr: strip_qr::StripQr::default(),
            projects: projects::Model::default(),
            layout: shell_layout::State::default(),
            overlays: Overlays::default(),
            route: launch.route,
            theme: theme::DEFAULT_FAMILY,
            dark: true,
            preview: None,
            drag_width: None,
            chats: Chats::default(),
            chats_list_error: false,
            popout_blocked: std::collections::BTreeMap::new(),
            shortcuts: shortcuts::State::new(keys::platform()),
            toasts: Toasts::default(),
            now: 0.0,
            rail: rail::RailUi::default(),
            new_project: new_project::NewProjectUi::default(),
            picker: theme_picker::Picker::default(),
            palette: palette::PaletteUi::default(),
            keys: keys::KeysUi::default(),
            phone: phone::PhoneUi::default(),
            zoom: ui::Zoom::DEFAULT,
            workspace: Workspace::new(Box::new(Uuids::new(seed()))),
            chat: chat::ChatUi::default(),
            composer: composer::ComposerUi::default(),
            agent_icons: ui::agent_icon::AgentIcons::default(),
            new_chat: new_chat::NewChatUi::default(),
            terms: terminal::TerminalUi::default(),
            editors: ui::editor::Editors::default(),
            viewers: ui::viewers::Viewers::default(),
            editor_host: editor_host::EditorHost::default(),
            explorer: ui::explorer::Explorer::default(),
            explorer_host: explorer_host::ExplorerHost::default(),
            fs_watch: fs_watch::FsWatch::default(),
            git: git::GitUi::default(),
            history: git_history::HistoryUi::default(),
            github: github::GithubUi::default(),
            settings: model::settings::State::default(),
            settings_ui: settings_view::SettingsUi::default(),
            project_ui: project_settings::ProjectSettingsUi::default(),
            secrets: project_secrets::Gate::default(),
            mcp_ui: settings_mcp::McpUi::default(),
            mcp_icons: mcp_icons::Icons::default(),
            subagents_ui: settings_subagents::SubagentsUi::default(),
            agents_ui: settings_agents::AgentsUi::default(),
            accounts_ui: settings_accounts::AccountsUi::default(),
            codex_auth: codex_auth::CodexAuth::default(),
            policies: settings_policy::PoliciesUi::default(),
            comu_perms: settings_comu::PermissionsUi::default(),
            troupe_connect: settings_troupe_connect::TroupeConnectUi::default(),
            remote_access: settings_remote_access::RemoteAccessUi::default(),
            remote_access_setup: remote_access_setup::SetupUi::default(),
            troupe_mcp: settings_troupe_mcp::TroupeMcpUi::default(),
            agent_auth: agent_auth::AgentAuthUi::default(),
            sync: sync::Sync::default(),
            bug: bug_report::BugReportUi::default(),
            about: settings_server::AboutUi::default(),
            first_run: first_run::FirstRun::default(),
            snapshots: snapshots::SnapshotsUi::default(),
            ssh: ssh::SshUi::default(),
            automations: automations::AutomationsUi::default(),
            canvases: ui::canvas::Canvases::default(),
            canvas_host: canvas_host::CanvasHost::default(),
            browser: browser_host::BrowserUi::default(),
            editor_images: None,
            html_previews: html_preview_host::HtmlPreviews::default(),
            worktrees: worktrees::WorktreesUi::default(),
            busy: project_busy::BusyUi::default(),
            notify: notify::NotifyUi::default(),
            push: push::PushUi::default(),
            strips: chat_strips::StripsUi::default(),
            chat_route: chat_route::ChatRouteUi::default(),
            import_ui: import_chats::ImportChatsUi::default(),
            whats_new: whats_new::WhatsNewUi::default(),
            updater: model::updater::Updater::default(),
            waker: None,
        };
        // The Rune client draws the server's browser pane on desktop and on the
        // web, so an agent tab opens here the way the desktop store opens it.
        state.chat.acp.book.desktop = true;
        state
    }
}

impl State {
    /// The project the workspace shows.
    pub fn active_project(&self) -> Option<&projects::Project> {
        let store = &self.projects.store;
        store
            .projects
            .iter()
            .find(|p| p.id == store.active_project_id)
    }

    /// The tokens the window paints with: the picker's preview, else the saved theme.
    pub fn tokens(&self) -> &'static Tokens {
        self.preview
            .and_then(theme::by_id)
            .unwrap_or_else(|| theme::tokens(self.theme, self.dark))
    }

    /// Switches to `id`, closes the phone drawer and returns to the workspace.
    pub fn select_project(&mut self, id: &str) {
        self.leave_ssh_workspace_if_open();
        // A newer pick replaces the switch a deferred open waited on (`projectSwitch.request`
        // keeps only the latest `afterCommit`): its terminal or chat never opens later.
        if self
            .worktrees
            .switcher
            .terminal_when_shown
            .as_ref()
            .is_some_and(|(project, _)| project != id)
        {
            log::info!("[rail] deferred terminal dropped: another project was picked");
            self.worktrees.switcher.terminal_when_shown = None;
        }
        if self
            .chat
            .open_when_shown
            .as_ref()
            .is_some_and(|(project, _)| project != id)
        {
            self.chat.open_when_shown = None;
        }
        // Leaving the active project spends a notification's pending terminal click.
        if self.active_project().map(|p| p.id.as_str()) != Some(id) {
            self.notify.pending_terminal = None;
        }
        self.projects_step(projects::Event::SelectProject(id.to_owned()));
        // A project leaves the quick chat view (`leaveQuickChatView`).
        self.leave_quick_view("select-project");
        // Directly, without `forget`: keep an open terminal rename as the drawer does on blur.
        self.drawer_end_rename(true);
        self.close_drawer_raw();
        self.route = Route::Workspace;
    }

    /// Closes the drawer without `forget` (an open terminal rename stays), while an overlay
    /// it carried away still runs its own close: the Import chats dialog stops its run.
    pub(crate) fn close_drawer_raw(&mut self) {
        for closed in self.overlays.close(DRAWER) {
            if closed == crate::import_chats::IMPORT_CHATS {
                self.import_closed();
            }
        }
    }

    pub fn toast_error(&mut self, title: &str, detail: &str) {
        let detail = (!detail.is_empty()).then_some(detail);
        self.toasts.push(self.now, ToastKind::Error, title, detail);
    }

    /// A width the drag is moving, else the saved one.
    pub fn width(&self, edge: Edge) -> f64 {
        match self.drag_width {
            Some((dragged, width)) if dragged == edge => width,
            _ => match edge {
                Edge::Rail => self.layout.record.rail_width,
                Edge::SidePanel => self.layout.record.side_panel_width,
            },
        }
    }
}

/// A different seed each run, so pane ids minted now never repeat ids a saved tree holds.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn seed() -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    nanos ^ u64::from(std::process::id()).rotate_left(32)
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn seed() -> u64 {
    (js_sys::Math::random() * 9_007_199_254_740_992.0) as u64 ^ js_sys::Date::now() as u64
}

/// Drops every connection and all view state, then connects again as at launch: the desktop
/// menu's Reload, as a webview reload rebuilds the React client.
pub fn reload(state: &mut State) {
    let Some(wake) = state.waker.clone() else {
        return;
    };
    log::info!("[app] reload");
    *state = State::default();
    setup(state, wake);
}

/// Drops every connection and all view state without killing host PTYs, then connects to the
/// target host config (Rune's native equivalent of React's reload-on-switch `switchHost`).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn reload_for_host(
    state: &mut State,
    wake: Waker,
    active_host_id: String,
    is_local_supervised: bool,
    config: Option<Config>,
) {
    log::info!("[app] reload for host {active_host_id}");
    let desktop = state.host_switcher.is_desktop;
    *state = State::default();
    state.host_switcher.is_desktop = desktop;
    state.host_switcher.active_host_id = active_host_id;
    state.host_switcher.is_local_supervised = is_local_supervised;
    state.host_switcher.device_auth = config.as_ref().and_then(|c| c.device.clone());
    if let Some(config) = &config {
        state.server = config.base_url.clone();
        state.device_id = config.device_id.clone();
    }
    setup_with_config(state, wake, config);
}

fn setup(state: &mut State, wake: Waker) {
    let config = LAUNCH.get().and_then(|l| l.config.clone());
    setup_with_config(state, wake, config);
}

fn setup_with_config(state: &mut State, wake: Waker, config: Option<Config>) {
    state.waker = Some(wake.clone());
    let launch_hash = LAUNCH.get().map_or("", |l| l.hash.as_str());
    let cleaned_hash = state.troupe_connect_boot(launch_hash);
    // First run's `#setup=remote-access` landing opens "Set up remote access" once live.
    let cleaned_hash = state.remote_access_setup_boot(&cleaned_hash);
    if let Some(launch) = LAUNCH.get() {
        state.chat_route_start(&cleaned_hash);
        state.push_start(&launch.search);
    }
    state.whats_new_start();
    ui::overlay::history::install(wake.clone());
    state.chat.images = Some(chat_images::ChatImages::new(wake.clone()));
    state.chat.clips = std::rc::Rc::new(chat_clips::ChatClips::new(wake.clone()));
    state.agent_icons = ui::agent_icon::AgentIcons::new(wake.clone());
    state.viewers.images = Some(rune::ImageCache::new(wake.clone()));
    let editor_images = editor_images::EditorImages::new(wake.clone());
    let lookup = editor_images.clone();
    state.editors.images = Some(std::rc::Rc::new(move |file: &str, src: &str| {
        lookup.get(file, src)
    }));
    let svg = editor_images.clone();
    state.editors.svg = Some(std::rc::Rc::new(move |text: &str| svg.raster_svg(text)));
    state.editor_images = Some(editor_images);
    state.viewers.waker = Some(wake.clone());
    #[cfg(target_arch = "wasm32")]
    composer_attach_web::install_drop(wake.clone());
    if let Some(config) = config {
        // The web client asks `/health` first: a server in setup mode or one that refuses its
        // token shows a first-run screen before the link starts.
        if cfg!(target_arch = "wasm32") {
            state.first_run_start(config, wake);
            return;
        }
        state.remember_launch_config(&config);
        state.terms.host = Some(term_host::TermHost::connect(config.clone(), wake.clone()));
        let race = state.route_race_config(&config);
        state.connect(Host::connect_with_race(config, wake, race));
    }
}

fn poll(state: &mut State, now: f64, tx: &mut Tx) -> bool {
    state.now = now;
    // sonner's timers stop while the pointer rests on the stack and while the page is hidden.
    state.toasts.hold(Hold::Pointer, tx.is_hovered("toaster"), now);
    crate::poll_probe::mark("hold");
    let mut changed = state.toasts.expire(now);
    crate::poll_probe::mark_at("expire", changed);
    state.sweep_fs_reloads();
    crate::poll_probe::mark_at("sweep_fs_reloads", changed);
    for _ in 0..ui::overlay::history::take_back_presses() {
        changed |= state.close_top();
        crate::poll_probe::mark_at("close_top", changed);
    }
    changed |= state.pump(now);
    crate::poll_probe::mark_at("pump", changed);
    changed |= state.host_switcher_tick();
    crate::poll_probe::mark_at("host_switcher_tick", changed);
    changed |= state.worktree_autoname();
    crate::poll_probe::mark_at("worktree_autoname", changed);
    let next_worktrees = state.worktree_reconcile_tick(now);
    crate::poll_probe::mark_at("worktree_reconcile_tick", changed);
    changed |= state.pump_viewers();
    crate::poll_probe::mark_at("pump_viewers", changed);
    state.sync_terminal_close_setting();
    crate::poll_probe::mark_at("sync_terminal_close_setting", changed);
    changed |= state.pump_terminals(now);
    crate::poll_probe::mark_at("pump_terminals", changed);
    let (connection_changed, next_connection) = state.connection_tick();
    crate::poll_probe::mark_at("connection_tick", changed);
    changed |= connection_changed;
    crate::poll_probe::mark_at("connection_changed", changed);
    let (qr_changed, next_qr) = state.strip_qr_tick();
    crate::poll_probe::mark_at("strip_qr_tick", changed);
    changed |= qr_changed;
    crate::poll_probe::mark_at("qr_changed", changed);
    state.refocus_after_close(tx);
    crate::poll_probe::mark_at("refocus_after_close", changed);
    state.focus_new_terminal(tx);
    crate::poll_probe::mark_at("focus_new_terminal", changed);
    changed |= state.blink_flipped();
    crate::poll_probe::mark_at("blink_flipped", changed);
    state.sync_chats();
    crate::poll_probe::mark_at("sync_chats", changed);
    changed |= state.close_gone_chat_overlays();
    crate::poll_probe::mark_at("close_gone_chat_overlays", changed);
    // Before `sync_new_chat`, so the launcher New chat opened gets its focus this poll.
    changed |= state.run_workspace_requests();
    crate::poll_probe::mark_at("run_workspace_requests", changed);
    state.sync_new_chat(tx);
    crate::poll_probe::mark_at("sync_new_chat", changed);
    state.launcher_warm();
    crate::poll_probe::mark_at("launcher_warm", changed);
    state.selector_rejected_tick();
    crate::poll_probe::mark_at("selector_rejected_tick", changed);
    state.link_previews_tick();
    crate::poll_probe::mark_at("link_previews_tick", changed);
    state.project_icons_tick();
    crate::poll_probe::mark_at("project_icons_tick", changed);
    state.mcp_icons_tick();
    crate::poll_probe::mark_at("mcp_icons_tick", changed);
    state.read_agents();
    crate::poll_probe::mark_at("read_agents", changed);
    let (mention_search_changed, next_mention_search) = state.mention_search_tick();
    crate::poll_probe::mark_at("mention_search_tick", changed);
    changed |= mention_search_changed;
    crate::poll_probe::mark_at("mention_search_changed", changed);
    state.custom_agent_icon_tick();
    crate::poll_probe::mark_at("custom_agent_icon_tick", changed);
    state.subagents_tick();
    crate::poll_probe::mark_at("subagents_tick", changed);
    state.sync_subagent_sheet();
    crate::poll_probe::mark_at("sync_subagent_sheet", changed);
    state.approval_guard_tick(tx.window_visible());
    crate::poll_probe::mark_at("approval_guard_tick", changed);
    state.agent_auth_tick(tx);
    crate::poll_probe::mark_at("agent_auth_tick", changed);
    changed |= state.chat_tick(tx);
    crate::poll_probe::mark_at("chat_tick", changed);
    changed |= state.message_sheet_tick(now);
    crate::poll_probe::mark_at("message_sheet_tick", changed);
    changed |= state.copy_ticks_tick(now);
    crate::poll_probe::mark_at("copy_ticks_tick", changed);
    changed |= state.github_branch_copy_tick();
    crate::poll_probe::mark_at("github_branch_copy_tick", changed);
    state.note_composer_focus(tx.focused());
    crate::poll_probe::mark_at("note_composer_focus", changed);
    state.notes_tick();
    crate::poll_probe::mark_at("notes_tick", changed);
    changed |= state.poll_note_jump(tx);
    crate::poll_probe::mark_at("poll_note_jump", changed);
    state.settings_rescroll_tick(tx);
    crate::poll_probe::mark_at("settings_rescroll_tick", changed);
    let focused = tx.focused().map(str::to_owned);
    // The text field menu holds the keyboard while it is open: an inline rename or create
    // or a frontmatter draft it opened over is not blurred, as with the workspace rename below.
    if !ui::overlay::text_menu::is_open() {
        changed |= state.chat_rename_blur_tick(focused.as_deref());
        crate::poll_probe::mark_at("chat_rename_blur_tick", changed);
        changed |= state.explorer_name_blur(focused.as_deref());
        crate::poll_probe::mark_at("explorer_name_blur", changed);
        changed |= state.editors.frontmatter_blur(focused.as_deref());
        crate::poll_probe::mark_at("frontmatter_blur", changed);
    }
    changed |= state.composer_fold_tick(focused.as_deref(), tx);
    crate::poll_probe::mark_at("composer_fold_tick", changed);
    changed |= state.selector_flyout_focus_tick(focused.as_deref());
    crate::poll_probe::mark_at("selector_flyout_focus_tick", changed);
    changed |= state.drain_attachments();
    crate::poll_probe::mark_at("drain_attachments", changed);
    // A web picker answered this poll: the prompt takes focus back now that the browser has
    // closed it, as React's add menu does when it closes.
    if let Some(host) = state.take_pick_refocus() {
        state.refocus_field_quietly(&host, tx);
        crate::poll_probe::mark_at("refocus_field_quietly", changed);
    }
    changed |= state.new_project_tick();
    crate::poll_probe::mark_at("new_project_tick", changed);
    state.new_project_flush();
    crate::poll_probe::mark_at("new_project_flush", changed);
    let next_picker = state.folder_picker_tick(now);
    crate::poll_probe::mark_at("folder_picker_tick", changed);
    state.attach_tick();
    crate::poll_probe::mark_at("attach_tick", changed);
    state.prune_thumbs();
    crate::poll_probe::mark_at("prune_thumbs", changed);
    let (notified, next_notify) = state.notify_tick(now, tx.window_visible());
    crate::poll_probe::mark_at("notify_tick", changed);
    changed |= notified;
    crate::poll_probe::mark_at("notified", changed);
    let (push_changed, next_push) = state.push_tick(now);
    crate::poll_probe::mark_at("push_tick", changed);
    changed |= push_changed;
    crate::poll_probe::mark_at("push_changed", changed);
    if let Some(at) = next_push {
        tx.wake_at(at);
    }
    let (lifecycle, next_lifecycle) = state.lifecycle_tick(now);
    crate::poll_probe::mark_at("lifecycle_tick", changed);
    changed |= lifecycle;
    crate::poll_probe::mark_at("lifecycle", changed);
    let (retried, next_retry) = state.fire_retries(now);
    crate::poll_probe::mark_at("fire_retries", changed);
    let (waited, next_wait) = state.fire_readvertise_waits(now);
    crate::poll_probe::mark_at("fire_readvertise_waits", changed);
    let (gave_up, next_arm) = state.expire_pending_arms(now);
    crate::poll_probe::mark_at("expire_pending_arms", changed);
    changed |= retried | waited | gave_up;
    crate::poll_probe::mark_at("retried", changed);
    // After `pump`, so a ticket that came in this poll starts its wait now.
    let (consent_armed, next_consent) = state.consent_arm_tick(now);
    crate::poll_probe::mark_at("consent_arm_tick", changed);
    changed |= consent_armed;
    crate::poll_probe::mark_at("consent_armed", changed);
    state.editors.now = editor_host::epoch_ms();
    changed |= state.editors.expire_saved_flash();
    crate::poll_probe::mark_at("expire_saved_flash", changed);
    if let Some(wait) = state.editors.saved_flash_wait() {
        tx.wake_at(now + wait);
    }
    state.sync_drafts(now);
    crate::poll_probe::mark_at("sync_drafts", changed);
    // A tab closed this frame (Discard, Don't Save) drops its file before auto save looks.
    state.sync_editors();
    crate::poll_probe::mark_at("sync_editors", changed);
    state.auto_save_tick(now);
    crate::poll_probe::mark_at("auto_save_tick", changed);
    state.drop_unshown_launcher_reads();
    crate::poll_probe::mark_at("drop_unshown_launcher_reads", changed);
    let next_saved_draft = state.composer_drafts_tick();
    crate::poll_probe::mark_at("composer_drafts_tick", changed);
    let next_explorer = state.sync_explorer();
    crate::poll_probe::mark_at("sync_explorer", changed);
    let next_fs = state.sync_fs_watch();
    crate::poll_probe::mark_at("sync_fs_watch", changed);
    let next_git = state.git_tick();
    crate::poll_probe::mark_at("git_tick", changed);
    let (tables_changed, next_changes) = state.chat_changes_tick();
    crate::poll_probe::mark_at("chat_changes_tick", changed);
    changed |= tables_changed;
    crate::poll_probe::mark_at("tables_changed", changed);
    changed |= state.github_reap_owner();
    crate::poll_probe::mark_at("github_reap_owner", changed);
    let next_github = state.github_tick();
    crate::poll_probe::mark_at("github_tick", changed);
    let next_mcp = state.mcp_tick(now);
    crate::poll_probe::mark_at("mcp_tick", changed);
    let next_catalog = state.catalog_tick(now);
    crate::poll_probe::mark_at("catalog_tick", changed);
    let next_troupe_mcp = state.troupe_mcp_tick(now);
    crate::poll_probe::mark_at("troupe_mcp_tick", changed);
    let (troupe_connect_changed, next_troupe_connect) = state.troupe_connect_tick(now, tx);
    crate::poll_probe::mark_at("troupe_connect_tick", changed);
    changed |= troupe_connect_changed;
    crate::poll_probe::mark_at("troupe_connect_changed", changed);
    let (remote_access_changed, next_remote_access) = state.remote_access_tick(now, tx);
    crate::poll_probe::mark_at("remote_access_tick", changed);
    changed |= remote_access_changed;
    crate::poll_probe::mark_at("remote_access_changed", changed);
    let next_accounts = state.accounts_tick(now);
    crate::poll_probe::mark_at("accounts_tick", changed);
    let next_codex_auth = state.codex_auth_tick(now);
    crate::poll_probe::mark_at("codex_auth_tick", changed);
    let next_chips = state.account_chips_tick(now);
    crate::poll_probe::mark_at("account_chips_tick", changed);
    let next_limits = state.limits_tick(now);
    crate::poll_probe::mark_at("limits_tick", changed);
    let (target_ended, next_target) = state.settings_target_tick(now);
    crate::poll_probe::mark_at("settings_target_tick", changed);
    changed |= target_ended;
    crate::poll_probe::mark_at("target_ended", changed);
    let (clock_changed, next_clock) = state.subagent_clock_tick(now, tx.window_visible());
    crate::poll_probe::mark_at("subagent_clock_tick", changed);
    changed |= clock_changed;
    crate::poll_probe::mark_at("clock_changed", changed);
    let next_compact = state.compact_tick(now);
    crate::poll_probe::mark_at("compact_tick", changed);
    let next_launch_hold = state.launch_holds_tick(now);
    crate::poll_probe::mark_at("launch_holds_tick", changed);
    let next_selector = state.selector_tick(now);
    crate::poll_probe::mark_at("selector_tick", changed);
    let next_agents = state.agents_tick(now);
    crate::poll_probe::mark_at("agents_tick", changed);
    let next_sheet = state.model_sheet_tick(now);
    crate::poll_probe::mark_at("model_sheet_tick", changed);
    let next_completion = state.pump_command_editors(tx);
    crate::poll_probe::mark_at("pump_command_editors", changed);
    state.history_tick();
    crate::poll_probe::mark_at("history_tick", changed);
    let next_first_run = state.first_run_tick(now);
    crate::poll_probe::mark_at("first_run_tick", changed);
    let (device_trust_changed, next_device_trust) = state.device_trust_tick(now, tx);
    crate::poll_probe::mark_at("device_trust_tick", changed);
    changed |= device_trust_changed;
    crate::poll_probe::mark_at("device_trust_changed", changed);
    state.bug_report_tick(tx);
    crate::poll_probe::mark_at("bug_report_tick", changed);
    changed |= state.about_tick(tx);
    crate::poll_probe::mark_at("about_tick", changed);
    if state.route == Route::Snapshots {
        state.load_snapshots();
        crate::poll_probe::mark_at("load_snapshots", changed);
    }
    let next_automation = state.automations_tick(now);
    crate::poll_probe::mark_at("automations_tick", changed);
    let next_suggestion = state.suggestions_tick(now);
    crate::poll_probe::mark_at("suggestions_tick", changed);
    changed |= state.chat_route_tick();
    crate::poll_probe::mark_at("chat_route_tick", changed);
    changed |= state.seed_open_mcp_schema();
    crate::poll_probe::mark_at("seed_open_mcp_schema", changed);
    let next_preview = state.automation_editor_tick(now);
    crate::poll_probe::mark_at("automation_editor_tick", changed);
    let next_runs_preview = state.schedule_preview_tick(now);
    crate::poll_probe::mark_at("schedule_preview_tick", changed);
    changed |= state.terminal_sheet_tick();
    crate::poll_probe::mark_at("terminal_sheet_tick", changed);
    let (canvas_changed, next_canvas) = state.pump_canvases(tx);
    crate::poll_probe::mark_at("pump_canvases", changed);
    changed |= canvas_changed;
    crate::poll_probe::mark_at("canvas_changed", changed);
    changed |= state.pump_browsers(tx);
    crate::poll_probe::mark_at("pump_browsers", changed);
    state.pump_editor_images();
    crate::poll_probe::mark_at("pump_editor_images", changed);
    state.pump_chat_images();
    crate::poll_probe::mark_at("pump_chat_images", changed);
    changed |= state.chat.clips.playback_tick();
    crate::poll_probe::mark_at("playback_tick", changed);
    let next_html_preview = state.pump_html_previews(now);
    crate::poll_probe::mark_at("pump_html_previews", changed);
    let next_terminal_layout = state.terminal_layout_tick();
    crate::poll_probe::mark_at("terminal_layout_tick", changed);
    let (live_changed, next_live) = state.rail_live_tick(now);
    crate::poll_probe::mark_at("rail_live_tick", changed);
    let (drag_changed, next_drag_lift) = crate::rail_project_drag::tick(state, now);
    crate::poll_probe::mark("rail_project_drag::tick");
    changed |= drag_changed;
    crate::poll_probe::mark_at("drag_changed", changed);
    let (peek_changed, next_peek) = state.rail_peek_tick(now, focused.as_deref());
    crate::poll_probe::mark_at("rail_peek_tick", changed);
    changed |= peek_changed;
    crate::poll_probe::mark_at("peek_changed", changed);
    state.rail_read_marker();
    crate::poll_probe::mark_at("rail_read_marker", changed);
    state.end_unseen_history();
    crate::poll_probe::mark_at("end_unseen_history", changed);
    let next_read = state.rail_read_tick(now);
    crate::poll_probe::mark_at("rail_read_tick", changed);
    changed |= live_changed;
    crate::poll_probe::mark_at("live_changed", changed);
    let waits = [
        next_saved_draft,
        next_terminal_layout,
        next_live,
        next_drag_lift,
        next_peek,
        next_read,
        next_html_preview,
        next_worktrees,
        state.toasts.next_expiry(),
        next_retry,
        state.next_icon_retry(),
        next_wait,
        next_arm,
        next_consent,
        state.next_blink(),
        state.next_find_refresh(),
        state.next_draft_sync(),
        state.next_auto_save(),
        next_git,
        next_changes,
        next_explorer,
        next_fs,
        next_github,
        next_mcp,
        next_first_run,
        next_device_trust,
        next_catalog,
        next_troupe_mcp,
        next_troupe_connect,
        next_remote_access,
        next_accounts,
        next_codex_auth,
        next_chips,
        next_limits,
        next_target,
        next_clock,
        next_compact,
        next_launch_hold,
        next_selector,
        next_agents,
        next_sheet,
        next_completion,
        next_mention_search,
        next_automation,
        next_suggestion,
        next_preview,
        next_runs_preview,
        next_canvas,
        next_picker,
        next_notify,
        next_lifecycle,
        next_connection,
        next_qr,
    ];
    crate::poll_probe::waits(now, &waits);
    for due in waits.into_iter().flatten() {
        tx.wake_at(due);
    }
    // The text field menu holds the keyboard while it is open; the rename it opened over stays.
    if !ui::overlay::text_menu::is_open() {
        changed |= state.workspace.sync_rename_focus(focused.as_deref());
        crate::poll_probe::mark_at("sync_rename_focus", changed);
    }
    state.workspace.reveal_active_tabs(tx);
    crate::poll_probe::mark_at("reveal_active_tabs", changed);
    state.persist_workspace();
    crate::poll_probe::mark_at("persist_workspace", changed);
    // Last: the route the app moved to this poll, after the store effects wrote theirs.
    state.chat_route_sync();
    crate::poll_probe::mark_at("chat_route_sync", changed);
    changed
}

fn on_key(state: &mut State, key: &KeyEvent, tx: &mut Tx) -> bool {
    keys::on_key(state, key, tx)
}

/// The app for `launch`. The entries call `run` on it, the desktop one after linking the live
/// driver. Call it once per process.
pub use shell_frame::shell_compositor;

pub fn app(launch: Launch) -> rune::App<State> {
    app_with(spec(launch))
}

/// The app's spec for `launch`, for a shell that changes the window before `app_with` builds
/// it. Call it once per process.
pub fn spec(launch: Launch) -> AppSpec<State> {
    if LAUNCH.set(launch).is_err() {
        log::warn!("[app] launched twice; keeping the first launch");
    }
    AppSpec {
        fonts: theme::FONTS,
        families: theme::FAMILIES,
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        scenes: &[
            ("rail-archived", rail_archive::archived_scene),
            ("rail-empty", rail_archive::empty_scene),
        ],
        min_size: Some((360.0, 400.0)),
        ..AppSpec::new("Troupe", (1280.0, 800.0), State::default, view)
    }
}

pub fn app_with(spec: AppSpec<State>) -> rune::App<State> {
    // Chromium's text on Linux: the autohinted outline on whole-pixel pens.
    rune::App::new(spec)
        .font_smoothing(FontSmoothing::HintedGpu)
        .on_ime(editor_host::on_ime)
        .on_focus(notify::on_focus)
        // A hidden window hears it at once; sonner pauses its toast timers the same way.
        .on_visibility(|s: &mut State, visible: bool, tx: &mut Tx| {
            s.toasts.hold(Hold::Hidden, !visible, tx.clock());
        })
}

#[cfg(test)]
mod tests;
