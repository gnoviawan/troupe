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

mod add_computer;
#[cfg(test)]
mod add_computer_tests;
mod add_computer_view;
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
#[cfg(test)]
mod quick_chat_switch_tests;
mod answers;
#[cfg(test)]
mod child_requests_tests;
#[cfg(test)]
mod answers_tests;
mod automation_agents;
#[cfg(test)]
mod automation_agents_tests;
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
mod automation_suggestions;
#[cfg(test)]
mod automation_suggestions_tests;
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
mod card_calls;
mod card_pages;
#[cfg(test)]
mod cards_tests;
mod chat;
mod chat_chips;
mod chat_cards;
mod chat_diagrams;
mod chat_docks;
mod chat_goal;
#[cfg(test)]
mod chat_goal_tests;
#[cfg(test)]
mod chat_docks_tests;
#[cfg(test)]
mod claude_cards_tests;
#[cfg(test)]
mod opencode_cards_tests;
mod chat_clips;
#[cfg(test)]
mod panel_motion_tests;
mod pending_prompts;
#[cfg(test)]
mod pending_prompts_tests;
#[cfg(test)]
mod chat_effects_tests;
mod chat_selection;
mod chat_agents_tray;
mod chat_images;
mod chat_follows;
mod chat_fork;
#[cfg(test)]
mod chat_follows_tests;
#[cfg(test)]
mod opencode_turns_tests;
mod chat_lifecycle;
#[cfg(test)]
mod chat_lifecycle_tests;
mod chat_lightbox;
mod chat_notices;
mod codex_reopen;
#[cfg(test)]
mod codex_reopen_tests;
mod chat_reopen_events;
#[cfg(test)]
mod chat_reopen_events_tests;
mod chat_restore;
#[cfg(test)]
mod chat_restore_tests;
mod chat_route;
#[cfg(test)]
mod chat_route_tests;
mod chat_select;
mod chat_snapshot;
#[cfg(test)]
mod chat_snapshot_props_tests;
#[cfg(test)]
mod chat_snapshot_tests;
mod chat_start;
mod chat_steer;
#[cfg(test)]
mod chat_steer_tests;
mod chat_start_pick;
#[cfg(test)]
mod chat_start_pick_tests;
#[cfg(test)]
mod chat_start_tests;
mod screen_swap;
mod shell_frame;
mod chat_strips;
#[cfg(test)]
mod chat_strips_tests;
mod chat_view;
mod client_reports;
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
#[cfg(test)]
mod account_lifecycle_tests;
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
mod composer_drafts_props_tests;
#[cfg(test)]
mod composer_drafts_tests;
mod composer_fold;
#[cfg(test)]
mod composer_fold_tests;
mod composer_from_ai;
mod composer_keys;
mod composer_launch_focus;
#[cfg(test)]
mod composer_launch_focus_tests;
mod composer_suggestion;
#[cfg(test)]
mod composer_suggestion_tests;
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
mod login_terminal;
#[cfg(test)]
mod composer_selector_tests;
mod composer_selector_view;
mod composer_sheet;
#[cfg(test)]
mod composer_sheet_tests;
mod composer_opencode;
mod composer_skills;
mod composer_opencode_controls;
mod composer_slash;
#[cfg(test)]
mod composer_slash_tests;
mod composer_view;
mod consent_host;
#[cfg(test)]
mod consent_host_tests;
#[cfg(test)]
mod consent_props_tests;
mod controls;
#[cfg(test)]
mod controls_tests;
mod crew;
#[cfg(test)]
mod crew_about_tests;
#[cfg(test)]
mod crew_about_files_tests;
#[cfg(test)]
mod crew_about_head_tests;
#[cfg(test)]
mod crew_about_pages_tests;
#[cfg(test)]
mod crew_role_saves_tests;
#[cfg(test)]
mod crew_apps_tests;
#[cfg(test)]
mod crew_tests;
#[cfg(test)]
mod crew_approval_guard_tests;
#[cfg(test)]
mod crew_approval_words_tests;
#[cfg(test)]
mod crew_today_tests;
#[cfg(test)]
mod crew_approvals_tests;
#[cfg(test)]
mod crew_check_tests;
#[cfg(test)]
mod crew_intro_tests;
#[cfg(test)]
mod crew_members_tests;
#[cfg(test)]
mod crew_code_rail_tests;
#[cfg(test)]
mod crew_code_home_tests;
#[cfg(test)]
mod crew_code_stay_tests;
#[cfg(test)]
mod crew_code_automations_tests;
#[cfg(test)]
mod crew_group_routines_tests;
#[cfg(test)]
mod crew_group_routine_form_tests;
#[cfg(test)]
mod crew_group_routine_talk_tests;
#[cfg(test)]
mod crew_code_tabs_tests;
#[cfg(test)]
mod crew_approval_settings_tests;
#[cfg(test)]
mod crew_fidelity_tests;
#[cfg(test)]
mod crew_notices_tests;
#[cfg(test)]
mod crew_first_look_tests;
#[cfg(test)]
mod crew_first_run_tests;
#[cfg(test)]
mod crew_groups_tests;
#[cfg(test)]
mod crew_group_page_tests;
#[cfg(test)]
mod crew_group_tab_tests;
#[cfg(test)]
mod crew_group_undo_tests;
#[cfg(test)]
mod crew_handoffs_tests;
#[cfg(test)]
mod crew_rooms_tests;
#[cfg(test)]
mod crew_live_tests;
#[cfg(test)]
mod crew_routine_events_tests;
#[cfg(test)]
mod crew_initiative_tests;
#[cfg(test)]
mod crew_member_initiative_tests;
#[cfg(test)]
mod crew_knows_tests;
#[cfg(test)]
mod crew_via_tests;
#[cfg(test)]
mod crew_remembered_tests;
#[cfg(test)]
mod crew_made_tests;
#[cfg(test)]
mod crew_learned_tests;
#[cfg(test)]
mod crew_skill_give_tests;
#[cfg(test)]
mod crew_skill_offer_tests;
#[cfg(test)]
mod crew_skill_press_tests;
#[cfg(test)]
mod crew_skill_sheet_tests;
#[cfg(test)]
mod crew_skill_states_tests;
#[cfg(test)]
mod crew_skills_tests;
#[cfg(test)]
mod crew_suggested_tests;
#[cfg(test)]
mod crew_use_skill_tests;
#[cfg(test)]
mod crew_look_hours_tests;
#[cfg(test)]
mod crew_offers_tests;
#[cfg(test)]
mod crew_idea_places_tests;
#[cfg(test)]
mod crew_routine_keep_tests;
#[cfg(test)]
mod crew_hire_keep_tests;
#[cfg(test)]
mod crew_page_looks_tests;
#[cfg(test)]
mod crew_page_routines_tests;
#[cfg(test)]
mod crew_routines_tests;
#[cfg(test)]
mod crew_schedule_tests;
#[cfg(test)]
mod crew_works_tests;
#[cfg(test)]
mod crew_works_halts_tests;
#[cfg(test)]
mod crew_works_today_tests;
#[cfg(test)]
mod crew_activity_tests;
#[cfg(test)]
mod crew_activity_told_tests;
#[cfg(test)]
mod crew_small_phone_tests;
#[cfg(test)]
mod crew_phone_feet_tests;
#[cfg(test)]
mod crew_page_switch_tests;
#[cfg(test)]
mod crew_shell_tests;
#[cfg(test)]
mod crew_rail_tests;
#[cfg(test)]
mod crew_group_read_tests;
#[cfg(test)]
mod crew_talk_tests;
#[cfg(test)]
mod crew_phone_room_tests;
#[cfg(test)]
mod crew_transcript_tests;
mod device_trust;
mod device_trust_access;
mod device_trust_allow;
#[cfg(test)]
mod device_trust_allow_tests;
mod device_trust_changes;
#[cfg(test)]
mod device_trust_changes_tests;
mod device_trust_changes_view;
mod device_trust_gate_view;
mod device_trust_removed;
#[cfg(test)]
mod device_trust_removed_tests;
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
mod editor_host_props_tests;
#[cfg(test)]
mod editor_host_tests;
mod editor_images;
mod editor_tab_limit;
#[cfg(test)]
mod editor_tab_limit_tests;
#[cfg(test)]
mod unsupported_reveal_tests;
#[cfg(test)]
mod elicitation_tests;
mod async_question;
#[cfg(test)]
mod async_question_tests;
mod explorer_host;
#[cfg(test)]
mod explorer_host_tests;
#[cfg(test)]
mod workspace_browser_url_tests;
#[cfg(test)]
mod workspace_restore_tests;
mod file_link;
#[cfg(test)]
mod file_link_tests;
mod fleet;
#[cfg(test)]
mod fleet_tests;
mod host_session;
mod host_local;
#[cfg(test)]
mod host_local_tests;
mod host_switcher;
mod host_switcher_picker;
#[cfg(test)]
mod host_switcher_tests;
mod host_switcher_view;
mod host_switcher_writes;
mod offline_host_view;
mod opening;
#[cfg(test)]
mod opening_tests;
mod opening_view;
pub use remote_hosts::{WebBaseUrlResolution, resolve_web_launch_route};
mod first_run;
#[cfg(test)]
mod first_run_tests;
mod first_run_view;
mod first_run_privacy;
mod first_run_fleet;
mod first_run_direct;
#[cfg(test)]
mod first_run_fleet_tests;
#[cfg(test)]
mod first_run_direct_tests;
#[cfg(test)]
mod first_run_direct_props_tests;
mod fs_watch;
#[cfg(test)]
mod fs_watch_tests;
mod git;
mod git_change_list;
#[cfg(test)]
mod git_change_list_tests;
mod git_diff;
mod git_diff_pane;
mod git_gate;
mod git_tracked;
#[cfg(test)]
mod git_diff_tests;
#[cfg(test)]
mod git_gate_tests;
#[cfg(test)]
mod git_tracked_tests;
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
#[cfg(test)]
mod followed_switch_tests;
mod github;
mod github_checks_view;
mod github_handoff;
mod github_handoff_pr;
mod github_handoff_view;
mod github_item_view;
mod github_logic;
#[cfg(test)]
mod github_tests;
mod glass;
mod github_view;
#[cfg(test)]
mod handlers_tests;
mod history_host;
#[cfg(test)]
mod history_host_tests;
#[cfg(test)]
mod history_relink_tests;
mod host;
mod host_motion;
mod host_fetch;
mod host_plaintext;
mod host_route;
mod host_session_backstop;
mod host_session_wait;
mod host_socket_http;
mod html_preview_host;
#[cfg(test)]
mod host_tests;
mod ids;
mod import_chats;
mod import_chats_view;
mod keys;
mod keys_route;
mod markdown_links;
#[cfg(test)]
mod markdown_links_tests;
mod link_previews;
mod launch;
mod launch_failed;
#[cfg(test)]
mod launch_failed_tests;
mod launch_holds;
#[cfg(test)]
mod launch_claim_tests;
#[cfg(test)]
mod launch_saved_picks_tests;
#[cfg(test)]
mod launch_model_props_tests;
#[cfg(test)]
mod rail_rows_props_tests;
#[cfg(test)]
mod launch_tests;
mod launcher_saved_picks;
mod limits;
#[cfg(test)]
mod codex_limits_tests;
mod codex_failure;
#[cfg(test)]
mod limits_tests;
#[cfg(test)]
mod settings_accounts_live_tests;
mod look;
mod mcp_card;
#[cfg(test)]
mod mcp_card_tests;
mod mcp_catalog;
mod mcp_host;
mod rail_arrange;
mod rail_filter;
mod rail_keys;
mod sidebar_sync;
mod mcp_icons;
mod mcp_install;
mod mcp_install_view;
mod media_read;
mod model_picker;
mod model_sheet;
#[cfg(test)]
mod model_sheet_install_tests;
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
#[cfg(test)]
mod notes_switch_tests;
mod notes_view;
mod notify;
#[cfg(test)]
mod notify_tests;
mod offline_chat_cache;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod offline_chat_cache_tests;
mod push;
mod quit;
pub use quit::{FLUSH_SECS as QUIT_FLUSH_SECS, QuitStep};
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
mod phone_header;
mod phone_header_sheets;
mod phone_recents;
mod phone_terminal_sheet;
mod phone_terminals;
#[cfg(test)]
mod plan_motion_tests;
#[cfg(test)]
mod poll_idle_tests;
#[cfg(test)]
mod pointer_cursor_tests;
mod privacy;
mod privacy_notice;
mod prefs_save;
#[cfg(test)]
mod prefs_save_tests;
mod project_secrets;
mod project_accounts;
#[cfg(test)]
mod project_accounts_tests;
mod project_busy;
mod project_custom_icons;
mod project_icon_upload;
#[cfg(target_arch = "wasm32")]
mod project_icon_upload_web;
mod project_icons;
mod project_settings;
mod project_settings_view;
mod rail;
mod rail_actions;
mod rail_archive;
#[cfg(test)]
mod rail_archive_tests;
mod rail_delete;
mod opencode_delete;
mod rail_drag;
mod rail_forms;
mod rail_live;
mod rail_hosts_view;
#[cfg(test)]
mod rail_hosts_view_tests;
mod rail_live_view;
mod rail_menus;
mod rail_peek;
mod rail_peek_view;
mod rail_project_drag;
mod rail_sections;
mod rail_read;
mod rail_stamp;
mod rail_view;
mod rail_view_options;
pub mod thread_window;
mod relay_pairing;
mod remote_hosts;
mod remote_policy;
mod saved_chat_view;
#[cfg(test)]
mod selected_agent_tests;
mod session_effects;
mod settings;
mod settings_about;
#[cfg(test)]
mod settings_about_tests;
#[cfg(test)]
mod settings_computers_tests;
mod settings_accounts;
mod settings_accounts_dialogs;
mod settings_token_usage;
#[cfg(target_arch = "wasm32")]
mod settings_agent_icon_web;
mod settings_agents;
#[cfg(test)]
mod opencode_install_tests;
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
#[cfg(test)]
mod settings_troupe_connect_oauth_route_vectors_tests;
mod settings_troupe_connect_restore;
#[cfg(test)]
mod settings_troupe_connect_restore_tests;
#[cfg(test)]
mod settings_troupe_connect_session_tests;
#[cfg(test)]
mod settings_troupe_connect_tests;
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
mod settings_remote_access_computers_view;
#[cfg(test)]
mod settings_remote_access_computers_view_tests;
mod settings_remote_access_connection_view;
mod settings_remote_access_devices_view;
#[cfg(test)]
mod settings_remote_access_devices_view_tests;
#[cfg(test)]
mod settings_remote_access_tests;
mod settings_remote_access_view;
#[cfg(test)]
mod settings_pairing_tests;
mod settings_policy;
mod settings_privacy;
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
mod ssh_keys;
mod ssh_keys_view;
mod ssh_view;
#[cfg(test)]
mod subagent_detail_tests;
#[cfg(test)]
mod subagent_panel_tests;
#[cfg(test)]
mod past_agents_tests;
#[cfg(test)]
mod subagent_update_tests;
mod subagent_panel_view;
mod subagent_tick;
#[cfg(test)]
mod subagent_tick_tests;
mod policy_off;
mod policy_off_view;
#[cfg(test)]
mod first_run_sign_in_tests;
mod sync;
mod sync_legacy;
#[cfg(test)]
mod sync_legacy_tests;
#[cfg(test)]
mod sync_replaced_tests;
mod sync_lost_fetch;
mod sync_lost_write;
#[cfg(test)]
mod sync_lost_write_props_tests;
#[cfg(test)]
mod sync_agents_props_tests;
mod sync_unread;
#[cfg(test)]
mod sync_unread_tests;
#[cfg(test)]
mod sync_unread_props_tests;
mod term_close;
mod term_history;
mod term_host;
mod term_input;
mod term_keys;
mod term_kill;
mod term_layout;
mod term_menu;
mod term_paste;
mod term_reclaim;
#[cfg(target_arch = "wasm32")]
mod term_paste_web;
mod term_select;
mod term_state;
mod connection;
mod link_open;
mod tool_strip;
mod remote_access_popover;
#[cfg(test)]
mod toast_pile_tests;
mod remote_access_popover_open_view;
mod remote_access_popover_view;
mod project_switch;
mod project_switch_view;
mod shell_ticks;
mod crash_screen;
#[cfg(test)]
mod connection_tests;
#[cfg(test)]
mod link_open_tests;
#[cfg(test)]
mod tool_strip_tests;
#[cfg(test)]
mod remote_access_popover_tests;
mod terminal;
mod terminal_view;
mod theme_picker;
#[cfg(test)]
mod tab_close_motion_tests;
#[cfg(test)]
mod turn_motion_tests;
mod updater;
mod updater_toast;
mod updater_view;
mod view;
mod viewer_host;
pub mod whats_new;
#[cfg(all(test, not(target_os = "macos")))]
mod window_buttons_tests;
mod window_caption;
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
use host_session::HostSession;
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
pub use notify::{Notifier, Permission as NotificationPermission, PermissionRead, set_notifier, set_permission_reader};
pub use push::{DeepLink, ValidatedPush, build_deep_link, parse_deep_link, parse_push_payload};
pub use settings_about::{COPY_LOG, LogActions, set_build_version, set_log_actions, set_switch_back};
pub use crash_screen::set_recovered_hook as set_panic_recovered_hook;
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
            // So does a page of Crew, in either workspace, and a group; `chat_route` opens it.
            _ if model::crew_route::Place::of(&cleaned).is_some() => Route::Workspace,
            _ if model::code_route::CrewAt::of(&cleaned).is_some() => Route::Workspace,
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
    /// The durable identity reported by the managed desktop server's readiness probe.
    pub local_host_id: Option<String>,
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
    pub(crate) session: HostSession,
    /// The "Open in Troupe browser" menu: the URL and where it was asked for.
    pub link_menu: Option<(String, rune::PointerPress)>,
    /// The tool strip terminal button's shell menu.
    pub strip_menu: Option<rune::PointerPress>,
    /// The tool strip's Remote button and popover.
    pub(crate) remote_popover: remote_access_popover::RemoteAccessPopover,
    /// The "Switching project…" pill's clock.
    pub(crate) project_switch: project_switch::SwitchUi,
    pub layout: shell_layout::State,
    pub overlays: Overlays,
    /// The system asks where to keep a file. It refuses a second question meanwhile.
    pub(crate) asks_where: bool,
    pub route: Route,
    /// A snapshot scene shows the window's own buttons over the view (`window_caption`).
    pub(crate) draws_caption: bool,
    /// This app's look, one for every window and computer.
    pub(crate) look: std::rc::Rc<look::Look>,
    pub(crate) look_ui: look::LookUi,
    /// The colour theme family of the look (`colorTheme`) and its appearance.
    pub theme: &'static str,
    pub dark: bool,
    /// The theme id the picker previews while it is open.
    pub preview: Option<&'static str>,
    /// The rail or side panel width while its edge is dragged; committed on release.
    pub drag_width: Option<(Edge, f64)>,
    /// Toast id and session after the browser blocked a pop-up. The action opens a tab.
    pub(crate) popout_blocked: std::collections::BTreeMap<u64, String>,
    pub shortcuts: shortcuts::State,
    pub toasts: Toasts,
    /// Whether the app is quitting (`quit`).
    pub(crate) quit: quit::Quit,
    /// The frame clock (seconds) `poll` last saw: toasts expire on it.
    pub now: f64,
    pub rail: rail::RailUi,
    /// Code vs Crew, each place, and the authoritative host member view.
    pub crew: model::crew::State,
    pub(crate) crew_ui: crew::members::Ui,
    /// Crew Settings → Apps. Not in `crew_ui`, which a new link rebuilds.
    pub(crate) crew_apps: crew::apps::Ui,
    /// Where the browser is on its way through Crew's pages.
    pub(crate) crew_address: crew::address::Address,
    pub new_project: new_project::NewProjectUi,
    pub picker: theme_picker::Picker,
    pub palette: palette::PaletteUi,
    pub keys: keys::KeysUi,
    pub phone: phone::PhoneUi,
    /// `settings/app` `uiZoomLevel`.
    pub zoom: ui::Zoom,
    /// The Glass look's slider drag and what the window was asked for.
    pub glass: glass::GlassUi,
    /// Agent logos, their overlay catalog and async raster cache.
    pub agent_icons: ui::agent_icon::AgentIcons,
    /// Crew members' face rasters.
    pub crew_faces: ui::crew_face::Faces,
    /// The quick chat view and a New chat waiting for its project to show.
    pub new_chat: new_chat::NewChatUi,
    /// The shared `settings/app` record.
    pub settings: model::settings::State,
    /// The Settings window: which one is open, its page and its own fields.
    pub settings_ui: settings_view::SettingsUi,
    /// The MCP servers page, its dialogs and the host side of the registry.
    pub mcp_ui: settings_mcp::McpUi,
    /// Resolved MCP server icons (`POST /mcp-servers/icons`).
    pub mcp_icons: mcp_icons::Icons,
    pub subagents_ui: settings_subagents::SubagentsUi,
    pub(crate) model_picker: model_picker::ModelPicker,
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
    /// Add a computer's steps (screen, server, link), wherever a surface shows them.
    pub add_computer: add_computer::AddComputerUi,
    /// Your computers on the token screen and the computer it is opening.
    pub home: first_run_fleet::Home,
    /// Settings → Troupe MCP: the host's status, its refresh and the copy labels.
    pub troupe_mcp: settings_troupe_mcp::TroupeMcpUi,
    /// The browser-auth paste-back and device-code prompts.
    pub agent_auth: agent_auth::AgentAuthUi,
    pub(crate) remote_hosts: model::remote::SavedHosts,
    pub(crate) offline_chats: model::remote_cache::OfflineChatCache,
    pub host_switcher: host_switcher::HostSwitcherUi,
    pub device_security: client::device::DeviceSecurityState,
    pub device_trust: device_trust::DeviceTrustUi,
    /// The Report a Bug dialog.
    pub bug: bug_report::BugReportUi,
    /// Crashes the host has not taken yet.
    pub(crate) client_reports: client_reports::ClientReports,
    /// Settings → About: the web client's server settings and the log copy.
    pub about: settings_server::AboutUi,
    /// The web client's setup wizard, token screen and first-run onboarding.
    pub first_run: first_run::FirstRun,
    /// SSH in the desktop app: `model::ssh`, its forms, explorers and confirms.
    pub ssh: ssh::SshUi,
    /// The server-hosted browser panes: sessions, screencast pixels and agent control state.
    pub browser: browser_host::BrowserUi,
    /// System notifications: what was seen, the timers and the clicks.
    pub notify: notify::NotifyUi,
    /// Web Push subscription state, notification privacy preference, and launch deep link.
    pub push: push::PushUi,
    /// The Import chats dialog.
    pub import_ui: import_chats::ImportChatsUi,
    /// The desktop What's New check and modal.
    pub whats_new: whats_new::WhatsNewUi,
    /// The desktop updater (`updater`); idle on the web.
    pub updater: model::updater::Updater,
    /// The window's waker, kept for `reload`.
    pub(crate) waker: Option<Waker>,
    /// This window's part in the formulas its cards draw.
    pub(crate) formulas: ui::markdown::Formulas,
    /// The other computers this window has shown, parked with their links.
    pub(crate) fleet: fleet::Fleet,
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
                    remote_hosts::page_host_id().as_deref(),
                    &remote_hosts,
                    remote_hosts::page_protocol().as_deref(),
                    now,
                )
            {
                host_switcher.blocked_route_reason = Some(reason.to_owned());
            }
        }
        let mut state = State {
            session: HostSession {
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
                remote_host: None,
                remote_epoch: model::remote::ConnectivityEpoch::new(
                    launch.config.as_ref().map_or(1, |config| config.seed),
                ),
                sync: sync::Sync::default(),
                projects: projects::Model::default(),
                chats: Chats::default(),
                chats_list_error: false,
                workspace: Workspace::new(Box::new(Uuids::new(seed()))),
                terms: terminal::TerminalUi::default(),
                chat: chat::ChatUi::default(),
                composer: composer::ComposerUi::default(),
                strips: chat_strips::StripsUi::default(),
                chat_route: chat_route::ChatRouteUi::default(),
                editors: ui::editor::Editors::default(),
                viewers: ui::viewers::Viewers::default(),
                editor_host: editor_host::EditorHost::default(),
                explorer: ui::explorer::Explorer::default(),
                explorer_host: explorer_host::ExplorerHost::default(),
                fs_watch: fs_watch::FsWatch::default(),
                editor_images: None,
                html_previews: html_preview_host::HtmlPreviews::default(),
                canvases: ui::canvas::Canvases::default(),
                canvas_host: canvas_host::CanvasHost::default(),
                git: git::GitUi::default(),
                history: git_history::HistoryUi::default(),
                github: github::GithubUi::default(),
                automations: automations::AutomationsUi::default(),
                worktrees: worktrees::WorktreesUi::default(),
                busy: project_busy::BusyUi::default(),
                secrets: project_secrets::Gate::default(),
                prefs_save: prefs_save::PrefsSave::default(),
                project_ui: project_settings::ProjectSettingsUi::default(),
                snapshots: snapshots::SnapshotsUi::default(),
                sidebar: sidebar_sync::SidebarSync::default(),
                privacy: privacy::PrivacyUi::default(),
                #[cfg(test)]
                race_host: None,
            },
            remote_hosts,
            offline_chats: remote_hosts::load_offline_chats(),
            host_switcher,
            device_security: launch.device_security,
            device_trust: device_trust::DeviceTrustUi::default(),
            link_menu: None,
            strip_menu: None,
            remote_popover: remote_access_popover::RemoteAccessPopover::default(),
            project_switch: project_switch::SwitchUi::default(),
            layout: shell_layout::State::default(),
            overlays: Overlays::default(),
            asks_where: false,
            route: launch.route,
            draws_caption: false,
            look: look::Look::load(),
            look_ui: look::LookUi::default(),
            theme: theme::DEFAULT_FAMILY,
            dark: true,
            preview: None,
            drag_width: None,
            popout_blocked: std::collections::BTreeMap::new(),
            shortcuts: shortcuts::State::new(keys::platform()),
            toasts: Toasts::default(),
            quit: quit::Quit::default(),
            now: 0.0,
            rail: rail::RailUi::default(),
            crew: model::crew::State::default(),
            crew_ui: crew::members::Ui::default(),
            crew_apps: crew::apps::Ui::default(),
            crew_address: crew::address::Address::default(),
            new_project: new_project::NewProjectUi::default(),
            picker: theme_picker::Picker::default(),
            palette: palette::PaletteUi::default(),
            keys: keys::KeysUi::default(),
            phone: phone::PhoneUi::default(),
            zoom: ui::Zoom::DEFAULT,
            glass: glass::GlassUi::default(),
            agent_icons: ui::agent_icon::AgentIcons::default(),
            crew_faces: ui::crew_face::Faces::default(),
            new_chat: new_chat::NewChatUi::default(),
            settings: model::settings::State::default(),
            settings_ui: settings_view::SettingsUi::default(),
            mcp_ui: settings_mcp::McpUi::default(),
            mcp_icons: mcp_icons::Icons::default(),
            subagents_ui: settings_subagents::SubagentsUi::default(),
            model_picker: model_picker::ModelPicker::default(),
            agents_ui: settings_agents::AgentsUi::default(),
            accounts_ui: settings_accounts::AccountsUi::default(),
            codex_auth: codex_auth::CodexAuth::default(),
            policies: settings_policy::PoliciesUi::default(),
            comu_perms: settings_comu::PermissionsUi::default(),
            troupe_connect: settings_troupe_connect::TroupeConnectUi::default(),
            remote_access: settings_remote_access::RemoteAccessUi::default(),
            remote_access_setup: remote_access_setup::SetupUi::default(),
            add_computer: add_computer::AddComputerUi::default(),
            home: first_run_fleet::Home::default(),
            troupe_mcp: settings_troupe_mcp::TroupeMcpUi::default(),
            agent_auth: agent_auth::AgentAuthUi::default(),
            bug: bug_report::BugReportUi::default(),
            client_reports: client_reports::ClientReports::default(),
            about: settings_server::AboutUi::default(),
            first_run: first_run::FirstRun::default(),
            ssh: ssh::SshUi::default(),
            browser: browser_host::BrowserUi::default(),
            notify: notify::NotifyUi::default(),
            push: push::PushUi::default(),
            import_ui: import_chats::ImportChatsUi::default(),
            whats_new: whats_new::WhatsNewUi::default(),
            updater: model::updater::Updater::default(),
            waker: None,
            formulas: ui::markdown::Formulas::default(),
            fleet: fleet::Fleet::default(),
        };
        // The Rune client draws the server's browser pane on desktop and on the
        // web, so an agent tab opens here the way the desktop store opens it.
        state.session.chat.acp.book.desktop = true;
        // The first frame already has this device's theme.
        state.read_look();
        state
    }
}

impl State {
    /// The project the workspace shows.
    pub fn active_project(&self) -> Option<&projects::Project> {
        let store = &self.session.projects.store;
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
            .session.worktrees
            .switcher
            .terminal_when_shown
            .as_ref()
            .is_some_and(|(project, _)| project != id)
        {
            log::info!("[rail] deferred terminal dropped: another project was picked");
            self.session.worktrees.switcher.terminal_when_shown = None;
        }
        if self
            .session.chat
            .open_when_shown
            .as_ref()
            .is_some_and(|(project, _)| project != id)
        {
            self.session.chat.open_when_shown = None;
        }
        // Leaving the active project spends a notification's pending terminal click.
        if self.active_project().map(|p| p.id.as_str()) != Some(id) {
            self.notify.pending_terminal = None;
        }
        self.projects_step(projects::Event::SelectProject(id.to_owned()));
        // A project leaves the quick chat view (`leaveQuickChatView`).
        self.leave_quick_view("select-project");
        // A member's chat still on its way must not land as a tab of this project.
        self.crew_ui.code_open = None;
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

    /// The same with "Try again", in one notice, since a desktop shows only the newest whole. Whoever
    /// pushed it knows by its number what the button does.
    pub(crate) fn toast_try_again(&mut self, title: &str, detail: &str) -> u64 {
        let toast = self.toasts.push(self.now, ToastKind::Error, title, Some(detail));
        self.toasts.action(toast, "Try again");
        toast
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
    #[cfg(not(target_arch = "wasm32"))]
    if let Route::ThreadWindow(session) = state.route.clone() {
        thread_window::native::reload(state, &session, wake);
        return;
    }
    let mut fresh = State::default();
    // Open thread windows go on sharing it.
    fresh.share_look(state);
    *state = fresh;
    setup(state, wake);
}

/// Shows the target host (Rune's native equivalent of React's reload-on-switch `switchHost`).
/// A host this window showed before is still parked with its links, so it comes back as it
/// was. Otherwise a fresh state connects with `config`. Either way the host shown until now
/// is parked, not dropped, and host PTYs are never killed.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn reload_for_host(
    state: &mut State,
    wake: Waker,
    active_host_id: String,
    is_local_supervised: bool,
    config: Option<Config>,
) {
    if state.focus_parked(&active_host_id) {
        log::info!("[app] show parked host {active_host_id}");
        return;
    }
    log::info!("[app] connect host {active_host_id}");
    let mut fresh = State::default();
    fresh.host_switcher.is_desktop = state.host_switcher.is_desktop;
    fresh.host_switcher.active_host_id = active_host_id;
    fresh.host_switcher.is_local_supervised = is_local_supervised;
    fresh.host_switcher.device_auth = config.as_ref().and_then(|c| c.device.clone());
    if let Some(config) = &config {
        fresh.session.server = config.base_url.clone();
        fresh.session.device_id = config.device_id.clone();
    }
    state.focus(fresh);
    setup_with_config(state, wake, config);
}

fn setup(state: &mut State, wake: Waker) {
    theme::apply_inter_features();
    let launch = LAUNCH.get();
    let config = launch.and_then(|l| l.config.clone());
    setup_with_config(state, wake, config);
    // Every saved computer connects in the background, so the Projects list can show its
    // projects without switching to it.
    #[cfg(not(target_arch = "wasm32"))]
    state.start_saved_hosts(launch.and_then(|l| l.local_host_id.clone()));
}

fn setup_with_config(state: &mut State, wake: Waker, config: Option<Config>) {
    state.waker = Some(wake.clone());
    let launch_hash = LAUNCH.get().map_or("", |l| l.hash.as_str());
    let cleaned_hash = state.troupe_connect_boot(launch_hash);
    // First run's `#setup=remote-access` landing opens "Set up remote access" once live.
    let cleaned_hash = state.remote_access_setup_boot(&cleaned_hash);
    if let Some(launch) = LAUNCH.get() {
        let load = chat_route::load_type();
        if let Some(load) = &load {
            state.crew_address.reopened(load, chat_route::entry_state().as_deref());
        }
        state.chat_route_start(&cleaned_hash);
        if let Some(load) = load {
            state.chat_route_linked(&load);
        }
        state.push_start(&launch.search);
    }
    state.whats_new_start();
    #[cfg(target_arch = "wasm32")]
    look::follow_other_tabs(&state.look);
    ui::overlay::history::install(wake.clone());
    ui::markdown::wake_on_web_diagrams(wake.clone());
    state.formulas.set_waker(wake.clone());
    #[cfg(target_arch = "wasm32")]
    {
        composer_attach_web::install_drop(wake.clone());
        term_paste_web::install(wake.clone());
    }
    if let Some(config) = config {
        // The web client asks `/health` first: a server in setup mode or one that refuses its
        // token shows a first-run screen before the link starts.
        if cfg!(target_arch = "wasm32") {
            setup_host_caches(state, &wake);
            state.first_run_start(config, wake);
            return;
        }
        setup_host(state, wake, config, None, true);
    } else {
        setup_host_caches(state, &wake);
    }
}

/// The per-host half of `setup_with_config`: the image and clip caches that wake the
/// window, then the terminal and `/ws` links. A parked host is set up with this alone,
/// since the launch hash, push, What's New and back-press hooks belong to the window.
///
/// `host_id` names the saved host the route race is built from. Without it the race finds
/// the host by `config`'s URL, which is ambiguous when two saved hosts share a relay origin.
///
/// `terminals` false skips the terminal link: a computer connected in the background under
/// Light sync, whose terminals connect when it is shown.
pub(crate) fn setup_host(state: &mut State, wake: Waker, config: Config, host_id: Option<&str>, terminals: bool) {
    setup_host_caches(state, &wake);
    state.remember_launch_config(&config);
    let race = state.route_race_config_for(host_id, &config);
    state.connect_links(config, wake, race, terminals);
}

fn setup_host_caches(state: &mut State, wake: &Waker) {
    state.waker = Some(wake.clone());
    // Only a scene brings pictures of its own, drawn from a state that was filled before this.
    state.session.chat.images.get_or_insert_with(|| chat_images::ChatImages::new(wake.clone()));
    state.session.chat.clips = std::rc::Rc::new(chat_clips::ChatClips::new(wake.clone()));
    state.agent_icons = ui::agent_icon::AgentIcons::new(wake.clone());
    state.crew_faces = ui::crew_face::Faces::new(wake.clone()).with_pictures_of(std::mem::take(&mut state.crew_faces));
    state.session.viewers.images = Some(rune::ImageCache::new(wake.clone()));
    let editor_images = editor_images::EditorImages::new(wake.clone());
    let lookup = editor_images.clone();
    state.session.editors.images = Some(std::rc::Rc::new(move |file: &str, src: &str| {
        lookup.get(file, src)
    }));
    let svg = editor_images.clone();
    state.session.editors.svg = Some(std::rc::Rc::new(move |text: &str| svg.raster_svg(text)));
    state.session.editor_images = Some(editor_images);
    state.session.viewers.waker = Some(wake.clone());
}

fn poll(state: &mut State, now: f64, tx: &mut Tx) -> bool {
    ui::window::enter(tx.window_key());
    #[cfg(not(target_arch = "wasm32"))]
    if state.thread_window_ended() {
        return false;
    }
    state.now = now;
    // sonner's timers stop while the pointer rests on the stack and while the page is hidden.
    state.toasts.hold(Hold::Pointer, tx.is_hovered("toaster"), now);
    let mut changed = state.toasts.expire(now);
    state.sweep_fs_reloads();
    for _ in 0..ui::overlay::history::take_back_presses() {
        changed |= state.close_top();
    }
    changed |= state.pump(now);
    state.failed_launch_rows_tick();
    let (parked_changed, next_parked) = state.tick_parked(now);
    changed |= parked_changed;
    changed |= state.host_switcher_tick();
    changed |= state.worktree_autoname();
    let next_worktrees = state.worktree_reconcile_tick(now);
    let next_prefs = state.sidebar_prefs_tick(now);
    let next_import = state.sidebar_import_tick(now);
    let next_prefs_save = state.prefs_save_tick(now);
    let next_page = state.session.viewers.take_turn(now);
    changed |= state.pump_viewers();
    state.sync_terminal_close_setting();
    changed |= state.pump_terminals(now);
    state.reclaim_shown_terminals();
    let (connection_changed, next_connection) = state.connection_tick();
    changed |= connection_changed;
    let (shell_changed, next_shell) = state.shell_ticks(now, tx);
    changed |= shell_changed;
    state.refocus_after_close(tx);
    state.focus_new_terminal(tx);
    changed |= state.blink_flipped();
    state.sync_chats();
    changed |= state.close_gone_chat_overlays();
    // Before `sync_new_chat`, so the launcher New chat opened gets its focus this poll.
    changed |= state.run_workspace_requests();
    state.sync_new_chat(tx);
    state.launch_focus_tick(tx);
    state.launcher_warm();
    state.selector_rejected_tick();
    state.link_previews_tick();
    ui::markdown::release_idle(now);
    state.custom_icons_tick();
    changed |= state.project_icon_inbox_tick();
    state.project_icons_tick();
    state.mcp_icons_tick();
    state.read_agents();
    let (mention_search_changed, next_mention_search) = state.mention_search_tick();
    changed |= mention_search_changed;
    state.custom_agent_icon_tick();
    state.subagents_tick();
    if let Some(row) = state.sync_subagent_sheet() {
        tx.focus_when_shown(row, tx.focus_visible());
    }
    state.approval_guard_tick(tx.window_visible());
    state.agent_auth_tick(tx);
    changed |= state.chat_tick(tx);
    changed |= state.message_sheet_tick(now);
    changed |= state.copy_ticks_tick(now);
    changed |= state.github_branch_copy_tick();
    state.note_composer_focus(tx.focused());
    state.notes_tick();
    changed |= state.poll_note_jump(tx);
    state.phone_folder_tick();
    changed |= state.message_select_tick();
    state.settings_rescroll_tick(tx);
    let focused = tx.focused().map(str::to_owned);
    // The text field menu holds the keyboard while it is open: an inline rename or create
    // or a frontmatter draft it opened over is not blurred, as with the workspace rename below.
    if !ui::overlay::text_menu::is_open() {
        changed |= state.chat_rename_blur_tick(focused.as_deref());
        changed |= state.explorer_name_blur(focused.as_deref());
        changed |= state.session.editors.frontmatter_blur(focused.as_deref());
        changed |= state.crew_about_tick(focused.as_deref());
    }
    changed |= state.selector_flyout_focus_tick(focused.as_deref());
    changed |= state.selector_setup_tick();
    changed |= state.selector_search_tick();
    changed |= state.model_picker_tick();
    changed |= state.drain_attachments();
    if let Some((row, tile)) = state.take_added_tile() {
        tx.scroll_into_view_in(row, tile);
    }
    // A web picker answered this poll: the prompt takes focus back now that the browser has
    // closed it, as React's add menu does when it closes.
    if let Some(host) = state.take_pick_refocus() {
        state.refocus_field(&host, tx);
    }
    changed |= state.new_project_tick();
    state.new_project_flush();
    let next_picker = state.folder_picker_tick(now);
    state.attach_tick();
    state.prune_thumbs();
    let (notified, next_notify) = state.notify_tick(now, tx.window_visible());
    changed |= notified;
    let (push_changed, next_push) = state.push_tick(now);
    changed |= push_changed;
    if let Some(at) = next_push {
        tx.wake_at(at);
    }
    let (lifecycle, next_lifecycle) = state.lifecycle_tick(now);
    changed |= lifecycle;
    let (retried, next_retry) = state.fire_retries(now);
    let (waited, next_wait) = state.fire_readvertise_waits(now);
    let (gave_up, next_arm) = state.expire_pending_arms(now);
    changed |= retried | waited | gave_up;
    // After `pump`, so a ticket that came in this poll starts its wait now.
    let (consent_armed, next_consent) = state.consent_arm_tick(now);
    changed |= consent_armed;
    state.session.editors.now = editor_host::epoch_ms();
    changed |= state.session.editors.expire_saved_flash();
    if let Some(wait) = state.session.editors.saved_flash_wait() {
        tx.wake_at(now + wait);
    }
    state.sync_drafts(now);
    // A tab closed this frame (Discard, Don't Save) drops its file before auto save looks.
    state.sync_editors();
    changed |= state.revealed_line_tick(tx);
    state.auto_save_tick(now);
    state.drop_unshown_launcher_reads();
    let next_saved_draft = state.composer_drafts_tick();
    let next_group_draft = state.group_drafts_tick();
    let next_explorer = state.sync_explorer();
    let next_fs = state.sync_fs_watch();
    state.session.git.hidden = !tx.window_visible();
    let next_git = state.git_tick();
    // After `pump`, which hands over the answers whose next steps run here.
    let next_card_call = state.card_calls_tick(now, tx);
    if let Some(at) = next_card_call {
        tx.wake_at(at);
    }
    let (tables_changed, next_card) = state.selection_tick();
    changed |= tables_changed;
    changed |= state.github_reap_owner();
    let next_github = state.github_tick();
    state.mcp_open_sign_in(tx);
    let next_mcp = state.mcp_tick(now);
    let next_catalog = state.catalog_tick(now);
    let next_troupe_mcp = state.troupe_mcp_tick(now);
    let (privacy_changed, next_privacy) = state.privacy_tick(now);
    changed |= privacy_changed;
    let next_client_report = state.client_reports_tick(now);
    let (troupe_connect_changed, next_troupe_connect) = state.troupe_connect_tick(now, tx);
    changed |= troupe_connect_changed;
    let (remote_access_changed, next_remote_access) = state.remote_access_tick(now, tx);
    changed |= remote_access_changed;
    let (add_computer_changed, next_add_computer) = state.add_computer_tick(now);
    changed |= add_computer_changed;
    let (usage_settled, next_accounts) = state.accounts_tick(now, tx.window_visible());
    changed |= usage_settled;
    let next_codex_auth = state.codex_auth_tick(now);
    let next_chips = state.account_chips_tick(now);
    let next_plans = state.plan_usage_tick(now, tx.window_visible());
    let (limit_passed, next_limits) = state.limits_tick(now);
    changed |= limit_passed;
    let (target_ended, next_target) = state.settings_target_tick(now);
    changed |= target_ended;
    let (clock_changed, next_clock) = state.subagent_clock_tick(now, tx.window_visible());
    changed |= clock_changed;
    let next_compact = state.compact_tick(now);
    let next_launch_hold = state.launch_holds_tick(now);
    let next_selector = state.selector_tick(now);
    let next_agents = state.agents_tick(now);
    let next_sheet = state.model_sheet_tick(now);
    let next_completion = state.pump_command_editors(tx);
    state.history_tick();
    let (first_run_changed, next_first_run) = state.first_run_tick(now);
    changed |= first_run_changed;
    let (device_trust_changed, next_device_trust) = state.device_trust_tick(now, tx);
    changed |= device_trust_changed;
    state.bug_report_tick(tx);
    changed |= state.about_tick(tx);
    if state.route == Route::Snapshots {
        state.load_snapshots();
    }
    let next_automation = state.automations_tick(now);
    let next_suggestion = state.suggestions_tick(now);
    changed |= state.chat_route_tick();
    changed |= state.seed_open_mcp_schema();
    let next_preview = state.automation_editor_tick(now);
    let next_runs_preview = state.schedule_preview_tick(now);
    changed |= state.terminal_sheet_tick();
    let (canvas_changed, next_canvas) = state.pump_canvases(tx);
    changed |= canvas_changed;
    changed |= state.pump_browsers(tx);
    state.pump_editor_images();
    state.pump_chat_images();
    changed |= state.session.chat.clips.playback_tick();
    let next_html_preview = state.pump_html_previews(now);
    let next_terminal_layout = state.terminal_layout_tick();
    let (live_changed, next_live) = state.rail_live_tick(now);
    let (drag_changed, next_drag_lift) = crate::rail_project_drag::tick(state, now);
    changed |= drag_changed;
    let (peek_changed, next_peek) = state.rail_peek_tick(now, focused.as_deref());
    changed |= peek_changed;
    let (hold_changed, next_hold) = state.rail_hold_tick(now);
    changed |= hold_changed;
    state.rail_read_marker();
    state.end_unseen_history();
    let next_read = state.rail_read_tick(now);
    changed |= live_changed;
    changed |= state.crew_pause_tick(now, tx);
    changed |= state.crew_wait_tick(now, tx);
    changed |= state.crew_faces.arrived() | state.crew_pictures_tick();
    changed |= state.crew_code_tick();
    changed |= state.crew_routines_tick();
    state.page_shown_tick(tx);
    state.crew_suggested_tick();
    changed |= state.crew_source_tick();
    changed |= state.crew_initiative_poll(tx);
    state.about_tab_poll(tx);
    changed |= state.crew_apart_tick(tx);
    changed |= state.crew_rooms_tick();
    state.crew_long_talk_tick();
    let (files_changed, next_file_line) = state.crew_outbox_tick(now);
    changed |= files_changed;
    state.crew_remembered_tick();
    let (made_changed, next_made) = state.crew_made_tick(now, tx);
    changed |= made_changed;
    state.crew_skills_tick();
    state.crew_skill_offers_tick();
    state.skill_sheets_tick();
    state.skill_giving_tick();
    state.crew_works_tick();
    changed |= state.crew_phone_tick(now, tx);
    let (viewer_changed, next_viewer) = state.viewer_tick(now, tx);
    changed |= viewer_changed;
    let (talk_changed, next_talk) = state.crew_talk_tick(now);
    changed |= talk_changed;
    let (read_changed, next_group_read) = state.crew_groups_read_tick(now, tx);
    changed |= read_changed;
    let (look_changed, next_look) = state.crew_unseen_tick(now, tx);
    changed |= look_changed;
    state.crew_rooms_keep(tx);
    changed |= state.crew_activity_poll(tx);
    changed |= state.crew_talk_end_tick(tx);
    changed |= state.crew_work_way_tick(tx);
    changed |= state.crew_intro_tick();
    changed |= state.crew_left_words_tick();
    changed |= state.crew_other_ai_tick();
    changed |= state.crew_approvals_tick(now, tx);
    state.crew_approval_settings_tick();
    changed |= state.crew_apps_tick();
    let waits = [
        next_saved_draft,
        next_group_draft,
        next_card,
        next_terminal_layout,
        next_live,
        next_drag_lift,
        next_peek,
        next_hold,
        next_read,
        next_talk,
        next_file_line,
        next_made,
        next_group_read,
        next_look,
        next_html_preview,
        next_worktrees,
        next_prefs,
        next_import,
        next_prefs_save,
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
        next_explorer,
        next_fs,
        next_github,
        next_mcp,
        next_first_run,
        next_device_trust,
        next_catalog,
        next_troupe_mcp,
        next_privacy,
        next_client_report,
        next_troupe_connect,
        next_remote_access,
        next_add_computer,
        next_accounts,
        next_codex_auth,
        next_chips,
        next_plans,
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
        next_parked,
        next_shell,
        next_viewer,
        next_page,
    ];
    for due in waits.into_iter().flatten() {
        tx.wake_at(due);
    }
    // The text field menu holds the keyboard while it is open; the rename it opened over stays.
    if !ui::overlay::text_menu::is_open() {
        changed |= state.session.workspace.sync_rename_focus(focused.as_deref());
    }
    state.session.workspace.reveal_active_tabs(tx);
    state.persist_workspace();
    if let Some(due) = state.pages_wake() {
        tx.wake_at(due);
    }
    // After every save of this poll.
    let (quit_changed, next_quit) = state.quit_tick(now, tx);
    changed |= quit_changed;
    if let Some(due) = next_quit {
        tx.wake_at(due);
    }
    // Last among the host work: requests held for the `/ws` sign-in this poll start their clock.
    if let Some(due) = state.session.host.as_mut().and_then(|host| host.session_wait_due(now)) {
        tx.wake_at(due);
    }
    // Last: the route the app moved to this poll, after the store effects wrote theirs.
    state.chat_route_sync();
    #[cfg(not(target_arch = "wasm32"))]
    state.thread_window_tick(tx);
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
    window_spec()
}

/// The spec every window of the app has in common: the shell's, and each chat popped out of it.
fn window_spec() -> AppSpec<State> {
    AppSpec {
        fonts: theme::FONTS,
        families: theme::FAMILIES,
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        // Only the tools draw these, and a browser has none of them.
        scenes: if cfg!(target_arch = "wasm32") { &[] } else { &[
            ("rail-archived", rail_archive::archived_scene),
            ("rail-empty", rail_archive::empty_scene),
            ("crew-today-first", crew::first_scene),
            ("crew-stopped", crew::stopped_scene),
            ("crew-stopped-failed", crew::stopped_failed_scene),
            ("crew-stopped-details", crew::stopped_details_scene),
            ("crew-stopped-signed-out", crew::stopped_signed_out_scene),
            ("crew-stopped-model-gone", crew::stopped_model_gone_scene),
            ("crew-member-queued", crew::member_queued_scene),
            ("crew-settings-approvals", crew::approval_settings_scene),
            ("crew-settings-approvals-empty", crew::approval_settings_empty_scene),
            ("crew-settings-approvals-free", crew::approval_settings_free_scene),
            ("crew-settings-approvals-sometimes", crew::approval_settings_sometimes_scene),
            ("crew-settings-approvals-waiting", crew::approval_settings_waiting_scene),
            ("crew-settings-approvals-rule", crew::approval_rule_scene),
            ("crew-settings-addresses", crew::settings_addresses_scene),
            ("crew-settings-addresses-empty", crew::settings_addresses_empty_scene),
            ("crew-settings-addresses-light", crew::settings_addresses_light_scene),
            ("crew-phone-blocked", crew::phone_blocked_scene),
            ("crew-phone-disconnect", crew::phone_disconnect_scene),
            ("crew-phone-elsewhere", crew::phone_elsewhere_scene),
            ("crew-phone-goes-on", crew::phone_goes_on_scene),
            ("crew-phone-hello", crew::phone_hello_scene),
            ("crew-phone-key-refused", crew::phone_key_refused_scene),
            ("crew-phone-no-line", crew::phone_no_line_scene),
            ("crew-phone-not-allowed", crew::phone_not_allowed_scene),
            ("crew-phone-on", crew::phone_on_scene),
            ("crew-phone-on-light", crew::phone_on_light_scene),
            ("crew-phone-steps", crew::phone_steps_scene),
            ("crew-phone-steps-light", crew::phone_steps_light_scene),
            ("crew-phone-turned-off", crew::phone_turned_off_scene),
            ("crew-today-phone-broken", crew::today_phone_broken_scene),
            ("crew-today-phone-broken-light", crew::today_phone_broken_light_scene),
            ("crew-topic", crew::new_topic_scenes::chat_scene),
            ("crew-topic-light", crew::new_topic_scenes::chat_light_scene),
            ("code-crew-topic", crew::new_topic_scenes::code_chat_scene),
            ("crew-topic-waits", crew::new_topic_scenes::waits_scene),
            ("crew-topic-refused", crew::new_topic_scenes::refused_scene),
            ("code-crew-topic-refused", crew::new_topic_scenes::code_refused_scene),
            ("code-crew-topic-away", crew::new_topic_scenes::code_away_scene),
            ("crew-topic-reply", crew::new_topic_scenes::reply_scene),
            ("code-crew-topic-reply", crew::new_topic_scenes::code_reply_scene),
            ("crew-topic-add", crew::new_topic_scenes::add_scene),
            ("code-crew-topic-add", crew::new_topic_scenes::code_add_scene),
            ("crew-topic-left", crew::new_topic_scenes::left_scene),
            ("code-crew-topic-left", crew::new_topic_scenes::code_left_scene),
            ("crew-topics", crew::new_topic_scenes::topics_scene),
            ("crew-topics-light", crew::new_topic_scenes::topics_light_scene),
            ("code-crew-topics", crew::new_topic_scenes::code_topics_scene),
            ("crew-topic-new", crew::new_topic_scenes::new_scene),
            ("crew-long-talk", crew::new_topic_scenes::long_scene),
            ("crew-long-talk-light", crew::new_topic_scenes::long_light_scene),
            ("code-crew-long-talk", crew::new_topic_scenes::code_long_scene),
            ("crew-group-topic", crew::new_topic_scenes::group_scene),
            ("code-crew-group-topic", crew::new_topic_scenes::code_group_scene),
            ("crew-group-topics", crew::new_topic_scenes::group_topics_scene),
            ("crew-group-topics-light", crew::new_topic_scenes::group_topics_light_scene),
            ("code-crew-group-topics", crew::new_topic_scenes::code_group_topics_scene),
            ("crew-group-topic-add", crew::new_topic_scenes::group_add_scene),
            ("crew-group-topic-asks", crew::new_topic_scenes::group_asks_scene),
            ("crew-group-topic-stopped", crew::new_topic_scenes::group_stopped_scene),
            ("code-crew-group-topic-stopped", crew::new_topic_scenes::code_group_stopped_scene),
            ("crew-group-topic-waits", crew::new_topic_scenes::group_waits_scene),
            ("code-crew-group-topic-waits", crew::new_topic_scenes::code_group_waits_scene),
            ("crew-group-long-talk", crew::new_topic_scenes::group_long_scene),
            ("code-crew-group-long-talk", crew::new_topic_scenes::code_group_long_scene),
            ("crew-chat-reply", crew::chat_reply_scene),
            ("crew-group-reply", crew::group_reply_scene),
            ("crew-group-replied", crew::group_replied_scene),
            ("code-crew-chat-reply", crew::code_chat_reply_scene),
            ("code-crew-group-reply", crew::code_group_reply_scene),
            ("code-crew-group-replied", crew::code_group_replied_scene),
            ("crew-chat-reply-light", crew::chat_reply_light_scene),
            ("crew-chat-reply-sheet", crew::chat_sheet_scene),
            ("crew-group-replied-light", crew::group_replied_light_scene),
            ("crew-group-reply-marked", crew::group_marked_scene),
            ("code-crew-chat-reply-light", crew::code_chat_reply_light_scene),
            ("code-crew-chat-reply-marked", crew::code_chat_marked_scene),
            ("crew-chat-via", crew::chat_via_scene),
            ("crew-chat-via-light", crew::chat_via_light_scene),
            ("crew-group-via", crew::group_via_scene),
            ("crew-group-via-light", crew::group_via_light_scene),
            ("code-crew-chat-via", crew::code_chat_via_scene),
            ("code-crew-chat-via-light", crew::code_chat_via_light_scene),
            ("crew-approval-answered-there", crew::approval_answered_there_scene),
            ("crew-approval-answered-there-light", crew::approval_answered_there_light_scene),
            ("crew-pause-all", crew::pause_scene),
            ("crew-paused", crew::paused_scene),
            ("crew-let-go", crew::let_go_scene),
            ("crew-let-go-since", crew::let_go_since_scene),
            ("crew-about", crew::about_scene),
            ("crew-about-abilities", crew::about_abilities_scene),
            ("crew-about-abilities-empty", crew::about_abilities_empty_scene),
            ("crew-about-brain", crew::about_brain_scene),
            ("crew-about-brain-account", crew::about_brain_account_scene),
            ("crew-about-brain-account-used", crew::about_brain_account_used_scene),
            ("crew-about-brain-go-on", crew::about_brain_go_on_scene),
            ("crew-about-brain-none", crew::about_brain_none_scene),
            ("crew-about-brain-other-ai", crew::about_brain_other_ai_scene),
            ("crew-about-brain-signed-out", crew::about_brain_signed_out_scene),
            ("crew-about-folders", crew::where_scenes::folders_scene),
            ("crew-about-folders-light", crew::where_scenes::folders_light_scene),
            ("crew-about-folders-indonesian", crew::where_scenes::folders_indonesian_scene),
            ("crew-about-folders-none", crew::where_scenes::folders_none_scene),
            ("crew-about-folders-adding", crew::where_scenes::folders_adding_scene),
            ("crew-about-folders-refused", crew::where_scenes::folders_refused_scene),
            ("crew-about-folders-gone", crew::where_scenes::folders_gone_scene),
            ("crew-about-folders-full", crew::where_scenes::folders_full_scene),
            ("crew-about-folders-cannot", crew::where_scenes::folders_cannot_scene),
            ("crew-about-folders-pick", crew::where_scenes::folders_pick_scene),
            ("crew-about-projects", crew::projects::scenes::about_scene),
            ("crew-about-job-full", crew::about_job_full_scene),
            ("crew-about-job-saved", crew::about_job_saved_scene),
            ("crew-about-job-shared", crew::about_job_shared_scene),
            ("crew-about-memory", crew::about_memory_scene),
            ("crew-about-memory-detailed", crew::about_memory_detailed_scene),
            ("crew-about-memory-empty", crew::about_memory_empty_scene),
            ("crew-about-memory-light", crew::about_memory_light_scene),
            ("crew-about-memory-menu", crew::about_memory_menu_scene),
            ("crew-about-older", crew::about_older_scene),
            ("crew-member-working", crew::working_scene),
            ("crew-switch", crew::switch_scene),
            ("crew-switch-computers", crew::switch_computers_scene),
            ("crew-computer-off", crew::computer_off_scene),
            ("crew-computer-off-chat", crew::computer_off_chat_scene),
            ("crew-computer-off-light", crew::computer_off_light_scene),
            ("crew-computer-off-other", crew::computer_off_other_scene),
            ("crew-rail", crew::rail_scene),
            ("crew-rail-light", crew::rail_light_scene),
            ("crew-rail-folded", crew::rail_folded_scene),
            ("crew-rail-phone", crew::rail_phone_scene),
            ("crew-people-menu", crew::people_menu_scene),
            ("crew-people-empty", crew::people_empty_scene),
            ("crew-projects", crew::projects::scenes::scene),
            ("crew-projects-light", crew::projects::scenes::light_scene),
            ("crew-projects-none", crew::projects::scenes::none_scene),
            ("crew-projects-gone", crew::projects::scenes::gone_scene),
            ("crew-projects-full", crew::projects::scenes::full_scene),
            ("crew-projects-cannot", crew::projects::scenes::cannot_scene),
            ("crew-projects-older", crew::projects::scenes::older_scene),
            ("crew-projects-adding", crew::projects::scenes::adding_scene),
            ("crew-projects-taken", crew::projects::scenes::taken_scene),
            ("crew-projects-failed", crew::projects::scenes::failed_scene),
            ("crew-projects-add", crew::projects::scenes::add_scene),
            ("crew-projects-add-light", crew::projects::scenes::add_light_scene),
            ("crew-projects-add-folder", crew::projects::scenes::add_folder_scene),
            ("crew-settings-list", crew::settings_list_scene),
            ("crew-member-menu", crew::steps_menu_scene),
            ("crew-from-code", crew::from_code_scene),
            ("crew-chat-paused", crew::chat_paused_scene),
            ("crew-chat-routine", crew::routine_chat_scene),
            ("crew-chat-routine-closed", crew::routine_chat_closed_scene),
            ("crew-chat-opening", crew::chat_opening_scene),
            ("crew-chat-hired", crew::new_hire_opening_scene),
            ("crew-chat-failed", crew::chat_failed_scene),
            ("crew-chat-circles", crew::failures::circle_scenes::chat_scene),
            ("crew-chat-circles-light", crew::failures::circle_scenes::chat_light_scene),
            ("crew-chat-circles-reads", crew::failures::circle_scenes::chat_reads_scene),
            ("code-crew-chat-circles", crew::failures::circle_scenes::code_chat_scene),
            ("crew-apart-circles", crew::failures::circle_scenes::apart_scene),
            ("crew-group-circles", crew::failures::circle_scenes::group_scene),
            ("crew-until-circles", crew::failures::circle_scenes::until_scene),
            ("crew-routine-circles", crew::failures::circle_scenes::panel_scene),
            ("crew-schedule-circles", crew::failures::circle_scenes::schedule_scene),
            ("crew-schedule-circles-all", crew::failures::circle_scenes::schedule_all_scene),
            ("crew-schedule-long-all", crew::failures::circle_scenes::schedule_long_scene),
            ("crew-activity-circles", crew::failures::circle_scenes::activity_scene),
            ("code-crew-rail", crew::code_rail_scene),
            ("code-crew-rail-folded", crew::code_rail_folded_scene),
            ("crew-shell", crew::shell_scene),
            ("crew-shell-phone", crew::shell_phone_scene),
            ("crew-members", crew::members_scene),
            ("code-crew-expanded", crew::code_expanded_scene),
            ("code-crew-collapsed", crew::code_collapsed_scene),
            ("code-crew-menu", crew::code_menu_scene),
            ("code-crew-home-empty", crew::code_home_empty_scene),
            ("code-crew-home", crew::code_home_scene),
            ("code-crew-home-light", crew::code_home_light_scene),
            ("code-crew-home-projects", crew::projects::scenes::code_home_scene),
            ("code-crew-about-folders", crew::where_scenes::code_folders_scene),
            ("code-crew-about-projects", crew::projects::scenes::code_about_scene),
            ("code-crew-hire-folders", crew::where_scenes::code_hire_folders_scene),
            ("code-crew-hire-profile", crew::code_hire_profile_scene),
            ("code-crew-chat-apps", crew::code_chat_apps_scene),
            ("code-crew-chat-group", crew::code_chat_group_scene),
            ("code-crew-first-chat", crew::code_first_chat_scene),
            ("crew-member-simple", crew::simple_scene),
            ("crew-member-detailed", crew::detailed_scene),
            ("crew-member-window-buttons", crew::member_window_buttons_scene),
            ("crew-hire", crew::hire_scene),
            ("crew-hire-light", crew::hire_light_scene),
            ("crew-hire-form", crew::hire_form_scene),
            ("crew-hire-jobs", crew::hire_jobs_scene),
            ("crew-hire-reconnected", crew::hire_reconnected_scene),
            ("crew-hire-refused", crew::hire_refused_scene),
            ("crew-hire-signed-out", crew::hire_signed_out_scene),
            ("crew-hire-throw-away", crew::hire_throw_away_scene),
            ("crew-hire-instead", crew::hire_instead_scene),
            ("crew-brain-pick", crew::brain_pick_scenes::open_scene),
            ("crew-brain-pick-effort", crew::brain_pick_scenes::effort_scene),
            ("crew-brain-pick-favorites", crew::brain_pick_scenes::favorites_scene),
            ("crew-brain-pick-gone", crew::brain_pick_scenes::gone_scene),
            ("crew-brain-pick-light", crew::brain_pick_scenes::light_scene),
            ("crew-brain-pick-loading", crew::brain_pick_scenes::loading_scene),
            ("crew-brain-pick-other", crew::brain_pick_scenes::other_scene),
            ("crew-brain-pick-failed", crew::brain_pick_scenes::failed_scene),
            ("crew-brain-pick-read-only", crew::brain_pick_scenes::read_only_scene),
            ("crew-brain-pick-saving", crew::brain_pick_scenes::saving_scene),
            ("crew-brain-pick-search", crew::brain_pick_scenes::search_scene),
            ("crew-brain-pick-unlisted", crew::brain_pick_scenes::unlisted_scene),
            ("crew-brain-pick-usual", crew::brain_pick_scenes::usual_scene),
            ("crew-hire-pick", crew::brain_pick_scenes::hire_scene),
            ("crew-initiative-pick", crew::brain_pick_scenes::looks_scene),
            ("code-crew-hire-pick", crew::brain_pick_scenes::code_hire_scene),
            ("code-model-picker", crew::brain_pick_scenes::composer_scene),
            ("code-model-sheet", crew::brain_pick_scenes::composer_sheet_scene),
            ("crew-edit-name", crew::edit_name_scene),
            ("crew-face-character", crew::face_picker::scenes::character_scene),
            ("crew-face-picture-empty", crew::face_picker::scenes::empty_scene),
            ("crew-face-picture", crew::face_picker::scenes::chosen_scene),
            ("crew-face-picture-moved", crew::face_picker::scenes::moved_scene),
            ("crew-face-picture-light", crew::face_picker::scenes::light_scene),
            ("crew-face-picture-error", crew::face_picker::scenes::error_scene),
            ("crew-face-picture-error-kept", crew::face_picker::scenes::error_kept_scene),
            ("crew-face-picture-opens", crew::face_picker::scenes::opens_scene),
            ("crew-face-picture-opens-another", crew::face_picker::scenes::opens_another_scene),
            ("crew-face-picture-saved", crew::face_picker::scenes::saved_scene),
            ("crew-face-picture-chat", crew::face_picker::scenes::chat_scene),
            ("crew-face-picture-chat-light", crew::face_picker::scenes::chat_light_scene),
            ("crew-face-picture-group", crew::face_picker::scenes::group_scene),
            ("crew-face-picture-about", crew::face_picker::scenes::about_scene),
            ("code-crew-face-picture", crew::face_picker::scenes::code_chat_scene),
            ("code-crew-face-picture-home", crew::face_picker::scenes::code_home_scene),
            ("crew-hire-face", crew::face_picker::scenes::hire_scene),
            ("crew-hire-face-picture", crew::face_picker::scenes::hire_picture_scene),
            ("code-crew-hire-face-picture", crew::face_picker::scenes::code_hire_picture_scene),
            ("crew-hire-apps", crew::hire_apps_scene),
            ("crew-hire-no-apps", crew::hire_no_apps_scene),
            ("crew-hire-no-agent", crew::hire_no_agent_scene),
            ("crew-first-chat", crew::first_chat_scene),
            ("crew-today-first-day", crew::today_first_day_scene),
            ("crew-today-ideas", crew::today_ideas_scene),
            ("crew-member-phone", crew::phone_scene),
            ("crew-faces-idle", crew::faces_idle_scene),
            ("crew-faces-working", crew::faces_working_scene),
            ("crew-faces-done", crew::faces_done_scene),
            ("crew-routines", crew::routines_scene),
            ("crew-routines-empty", crew::routines_empty_scene),
            ("crew-routines-proposal", crew::routines_proposal_scene),
            ("crew-routines-unsupported", crew::routines_unsupported_scene),
            ("crew-routines-paused", crew::routines_paused_scene),
            ("crew-routines-failing", crew::routines_failing_scene),
            ("crew-routines-light", crew::routines_light_scene),
            ("crew-routines-runs", crew::routines_runs_scene),
            ("crew-routine-new", crew::dialog_new_scene),
            ("crew-routine-31st", crew::dialog_late_date_scene),
            ("crew-routine-31st-saved", crew::panel_late_date_scene),
            ("crew-routine-throw-away", crew::dialog_throw_away_scene),
            ("crew-routine-throw-changes", crew::dialog_throw_changes_scene),
            ("crew-routine-rename", crew::dialog_rename_scene),
            ("crew-routine-delete", crew::routine_delete_scene),
            ("crew-routine-proposal", crew::dialog_proposal_scene),
            ("crew-routine-late", crew::dialog_late_scene),
            ("crew-routine-custom", crew::dialog_custom_scene),
            ("crew-routine-changed", crew::dialog_changed_scene),
            ("crew-routine-off", crew::dialog_off_scene),
            ("crew-routine-panel", crew::panel_scene),
            ("crew-routine-sign-in", crew::panel_sign_in_scene),
            ("crew-routine-once-failed", crew::once_failed_scene),
            ("crew-routine-app", crew::event_pick_scene),
            ("crew-routine-app-none", crew::event_none_scene),
            ("crew-routine-app-older", crew::event_older_scene),
            ("crew-routine-app-sign-in", crew::event_sign_in_scene),
            ("crew-routine-app-details", crew::event_details_scene),
            ("crew-routine-app-found", crew::event_found_scene),
            ("crew-routine-app-edit", crew::event_edit_scene),
            ("crew-routine-group-new", crew::routines::group_scenes::new_scene),
            ("crew-routine-group-new-light", crew::routines::group_scenes::new_light_scene),
            ("crew-routine-group-who", crew::routines::group_scenes::who_scene),
            ("crew-routine-group-answers", crew::routines::group_scenes::answers_scene),
            ("crew-routine-group-nobody", crew::routines::group_scenes::nobody_scene),
            ("crew-routine-group-suggested", crew::routines::group_scenes::suggested_scene),
            ("crew-routine-group-panel", crew::routines::group_scenes::panel_scene),
            ("crew-routine-group-panel-light", crew::routines::group_scenes::panel_light_scene),
            ("crew-routine-group-delete", crew::routines::group_scenes::delete_scene),
            ("crew-schedule-group-ask", crew::routines::group_scenes::ask_scene),
            ("crew-schedule-group-asked", crew::routines::group_scenes::asked_scene),
            ("crew-schedule-group-asked-light", crew::routines::group_scenes::asked_light_scene),
            ("code-crew-routine-group-new", crew::routines::group_scenes::code_new_scene),
            ("code-crew-routine-group-panel", crew::routines::group_scenes::code_panel_scene),
            ("crew-routine-page-new", crew::routines::page_scenes::new_scene),
            ("crew-routine-page-new-light", crew::routines::page_scenes::new_light_scene),
            ("crew-routine-page-looking", crew::routines::page_scenes::looking_scene),
            ("crew-routine-page-price", crew::routines::page_scenes::price_scene),
            ("crew-routine-page-prices", crew::routines::page_scenes::prices_scene),
            ("crew-routine-page-prices-light", crew::routines::page_scenes::prices_light_scene),
            ("crew-routine-page-changes", crew::routines::page_scenes::changes_scene),
            ("crew-routine-page-currency", crew::routines::page_scenes::currency_scene),
            ("crew-routine-page-failed", crew::routines::page_scenes::failed_scene),
            ("crew-routine-page-low", crew::routines::page_scenes::low_scene),
            ("crew-routine-page-lower", crew::routines::page_scenes::lower_scene),
            ("crew-routine-page-suggested", crew::routines::page_scenes::suggested_scene),
            ("crew-routine-page-suggested-found", crew::routines::page_scenes::suggested_found_scene),
            ("crew-routine-page-edit", crew::routines::page_scenes::edit_scene),
            ("crew-routine-page-panel", crew::routines::page_scenes::panel_scene),
            ("crew-routine-page-panel-changes", crew::routines::page_scenes::panel_changes_scene),
            ("crew-routine-page-panel-gone", crew::routines::page_scenes::panel_gone_scene),
            ("crew-routine-page-panel-looked", crew::routines::page_scenes::panel_looked_scene),
            ("crew-routine-page-panel-reached", crew::routines::page_scenes::panel_reached_scene),
            ("crew-routine-page-panel-reached-light", crew::routines::page_scenes::panel_reached_light_scene),
            ("crew-routine-page-panel-unclear", crew::routines::page_scenes::panel_unclear_scene),
            ("crew-routines-pages", crew::routines::page_scenes::rows_scene),
            ("crew-schedule-pages", crew::routines::page_scenes::schedule_scene),
            ("crew-schedule-pages-light", crew::routines::page_scenes::schedule_light_scene),
            ("crew-schedule-pages-all", crew::routines::page_scenes::schedule_all_scene),
            ("code-automations-crew-pages", crew::routines::page_scenes::code_scene),
            ("crew-group-routines", crew::routines::talk_scenes::talk_scene),
            ("crew-group-routines-detailed", crew::routines::talk_scenes::detailed_scene),
            ("crew-group-routines-light", crew::routines::talk_scenes::light_scene),
            ("crew-group-routines-none", crew::routines::talk_scenes::none_scene),
            ("crew-group-about-routines", crew::routines::talk_scenes::about_scene),
            ("crew-group-routine-offer", crew::routines::talk_scenes::offer_scene),
            ("crew-group-delete-routines", crew::routines::talk_scenes::delete_scene),
            ("crew-group-archive-routines", crew::routines::talk_scenes::archive_scene),
            ("code-crew-group-routines", crew::routines::talk_scenes::code_scene),
            ("code-crew-group-routine-new", crew::routines::talk_scenes::code_new_scene),
            ("crew-about-routines", crew::about_phone_scene),
            ("crew-today-ask", crew::today_ask_scene),
            ("crew-today-ask-files", crew::today_ask_files_scene),
            ("crew-today-ask-drop", crew::today_ask_drop_scene),
            ("crew-today-busy", crew::today_busy_scene),
            ("crew-today-busy-light", crew::today_busy_light_scene),
            ("crew-today-checking", crew::today_checking_scene),
            ("crew-today-group-routine", crew::today_group_routine_scene),
            ("crew-today-hello", crew::today_hello_scene),
            ("crew-today-projects", crew::projects::scenes::today_scene),
            ("crew-today-projects-offer", crew::projects::scenes::today_offer_scene),
            ("crew-today-link-back", crew::today_link_back_scene),
            ("crew-today-menu", crew::today_menu_scene),
            ("crew-today-paused", crew::today_paused_scene),
            ("crew-today-paused-light", crew::today_paused_light_scene),
            ("crew-today-quiet", crew::today_quiet_scene),
            ("crew-today-routines", crew::today_columns_scene),
            ("crew-today-routines-all", crew::today_all_scene),
            ("crew-today-routines-failed", crew::today_routines_failed_scene),
            ("crew-today-routines-loading", crew::today_routines_loading_scene),
            ("crew-today-runs-failed", crew::today_runs_failed_scene),
            ("crew-routine-marker-simple", crew::marker_simple_scene),
            ("crew-routine-marker-detailed", crew::marker_detailed_scene),
            ("crew-ideas", crew::ideas_scene),
            ("crew-ideas-starting", crew::ideas_starting_scene),
            ("crew-ideas-notes", crew::ideas_notes_scene),
            ("crew-ideas-menu", crew::ideas_menu_scene),
            ("crew-ideas-edit", crew::ideas_edit_scene),
            ("crew-ideas-hard", crew::ideas_hard_scene),
            ("crew-looking-around", crew::looking_around_scene),
            ("crew-idea-marker", crew::idea_marker_scene),
            ("crew-offers", crew::offers_scene),
            ("crew-offers-view-only", crew::offers_view_only_scene),
            ("crew-offers-answered", crew::offers_answered_scene),
            ("crew-done-alone", crew::done_alone_scene),
            ("crew-done-alone-menu", crew::done_menu_scene),
            ("crew-done-alone-page", crew::done_page_scene),
            ("crew-initiative-own", crew::own_rules_scene),
            ("crew-initiative", crew::initiative_scene),
            ("crew-initiative-quiet", crew::initiative_quiet_scene),
            ("crew-initiative-unasked", crew::initiative_unasked_scene),
            ("crew-initiative-hours", crew::initiative_hours_scene),
            ("crew-initiative-light", crew::initiative_light_scene),
            ("crew-initiative-limit", crew::initiative_limit_scene),
            ("crew-initiative-limits", crew::initiative_limits_scene),
            ("crew-initiative-plan-unknown", crew::initiative_unknown_scene),
            ("crew-initiative-failing", crew::initiative_failing_scene),
            ("crew-initiative-muted", crew::initiative_muted_scene),
            ("crew-initiative-look", crew::initiative_look_scene),
            ("crew-settings-initiative", crew::initiative_settings_scene),
            ("crew-schedule", crew::schedule_scene),
            ("crew-schedule-all", crew::schedule_all_scene),
            ("crew-schedule-empty", crew::schedule_empty_scene),
            ("crew-schedule-failed", crew::schedule_failed_scene),
            ("crew-schedule-group", crew::schedule_group_scene),
            ("crew-schedule-group-all", crew::schedule_group_all_scene),
            ("crew-schedule-group-light", crew::schedule_group_light_scene),
            ("crew-schedule-light", crew::schedule_light_scene),
            ("crew-activity", crew::activity_scene),
            ("crew-activity-needs-you", crew::activity_needs_you_scene),
            ("crew-activity-failed", crew::activity_failed_scene),
            ("crew-activity-group", crew::activity_group_scene),
            ("crew-activity-light", crew::activity_light_scene),
            ("crew-activity-no-match", crew::activity_no_match_scene),
            ("crew-activity-search", crew::activity_search_scene),
            ("crew-activity-times", crew::activity_times_scene),
            ("crew-activity-told", crew::activity_told_scene),
            ("crew-activity-unread", crew::activity_unread_scene),
            ("crew-activity-requests-refused", crew::activity_requests_refused_scene),
            ("crew-today-waiting", crew::today_waiting_day_scene),
            ("crew-approval-chat", crew::approval_chat_scene),
            ("crew-approval-command", crew::approval_command_scene),
            ("crew-approval-many", crew::approval_many_scene),
            ("crew-approval-unread", crew::approval_unread_scene),
            ("crew-approval-unseen", crew::approval_unseen_scene),
            ("crew-approval-command-today", crew::approval_command_today_scene),
            ("crew-approval-comment", crew::approval_comment_scene),
            ("crew-approval-long", crew::approval_long_scene),
            ("crew-approval-gone", crew::approval_gone_scene),
            ("crew-approval-lost", crew::approval_lost_scene),
            ("crew-approval-many-light", crew::approval_many_light_scene),
            ("crew-approval-two", crew::approval_two_scene),
            ("crew-approval-own-answers", crew::own_answers_scene),
            ("code-crew-approval-own-answers", crew::code_own_answers_scene),
            ("crew-work-question", crew::work_question_scene),
            ("crew-group-command", crew::command_group_scene),
            ("crew-question", crew::question_scene),
            ("crew-question-explained", crew::question_explained_scene),
            ("crew-question-light", crew::question_light_scene),
            ("crew-approval-edit", crew::approval_edit_scene),
            ("crew-approval-sent", crew::approval_sent_scene),
            ("crew-approval-went", crew::approval_went_scene),
            ("crew-approval-shape", crew::approval_shape_scene),
            ("crew-approval-payment", crew::approval_payment_scene),
            ("crew-approval-picture", crew::approval_picture_scenes::picture_scene),
            ("crew-approval-picture-light", crew::approval_picture_scenes::light_scene),
            ("crew-approval-picture-coming", crew::approval_picture_scenes::coming_scene),
            ("crew-approval-picture-slow", crew::approval_picture_scenes::slow_scene),
            ("crew-approval-picture-many", crew::approval_picture_scenes::many_scene),
            ("crew-approval-picture-unreadable", crew::approval_picture_scenes::unreadable_scene),
            ("crew-approval-picture-online", crew::approval_picture_scenes::online_scene),
            ("crew-approval-picture-changed", crew::approval_picture_scenes::changed_scene),
            ("crew-approval-picture-after", crew::approval_picture_scenes::after_scene),
            ("crew-approval-picture-pdf", crew::approval_picture_scenes::pdf_scene),
            ("crew-approval-picture-today", crew::approval_picture_scenes::today_scene),
            ("crew-approval-picture-checks", crew::approval_picture_scenes::checks_scene),
            ("crew-approval-picture-group", crew::approval_picture_scenes::group_scene),
            ("crew-approval-panel", crew::approval_picture_scenes::panel_scene),
            ("crew-approval-marks", crew::approval_marks_scenes::marks_scene),
            ("crew-approval-marks-light", crew::approval_marks_scenes::light_scene),
            ("crew-approval-marks-gone", crew::approval_marks_scenes::gone_scene),
            ("crew-approval-marks-new", crew::approval_marks_scenes::new_scene),
            ("crew-approval-marks-same", crew::approval_marks_scenes::same_scene),
            ("crew-approval-marks-long", crew::approval_marks_scenes::long_scene),
            ("crew-approval-marks-check", crew::approval_marks_scenes::check_scene),
            ("crew-approval-marks-group", crew::approval_marks_scenes::group_scene),
            ("crew-approval-marks-today", crew::approval_marks_scenes::today_scene),
            ("code-crew-approval-marks", crew::approval_marks_scenes::code_scene),
            ("crew-check-account", crew::check_account_scene),
            ("crew-check-again", crew::check_again_scene),
            ("crew-check-alike", crew::check_alike_scene),
            ("crew-check-alike-light", crew::check_alike_light_scene),
            ("crew-check-amount", crew::check_amount_scene),
            ("crew-check-asked", crew::check_asked_scene),
            ("crew-check-button", crew::check_button_scene),
            ("crew-check-button-light", crew::check_button_light_scene),
            ("crew-check-command", crew::check_command_scene),
            ("crew-check-edit", crew::check_edit_scene),
            ("crew-check-group", crew::check_group_scene),
            ("crew-check-link", crew::check_link_scene),
            ("crew-check-many", crew::check_many_scene),
            ("crew-check-many-open", crew::check_many_open_scene),
            ("crew-check-older-host", crew::check_older_host_scene),
            ("crew-check-rtl", crew::check_rtl_scene),
            ("crew-check-several", crew::check_several_scene),
            ("crew-check-today", crew::check_today_scene),
            ("code-crew-check", crew::check_code_scene),
            ("crew-welcome", crew::welcome_scene),
            ("crew-welcome-code", crew::welcome_code_scene),
            ("crew-welcome-off", crew::welcome_off_scene),
            ("crew-unavailable", crew::unavailable_scene),
            ("crew-first-ai", crew::ai_ready_scene),
            ("crew-first-ai-failed", crew::ai_failed_scene),
            ("crew-first-ai-installing", crew::ai_installing_scene),
            ("crew-first-ai-other", crew::ai_other_scene),
            ("crew-first-ai-sign-in", crew::ai_sign_in_scene),
            ("crew-first-ai-why", crew::ai_why_scene),
            ("crew-first-meet", crew::meet_scene),
            ("crew-first-suggested", crew::suggested_scene),
            ("crew-first-suggested-light", crew::suggested_light_scene),
            ("crew-first-hiring", crew::hiring_scene),
            ("crew-first-refused", crew::refused_scene),
            ("crew-first-refused-all", crew::refused_all_scene),
            ("crew-first-apps", crew::apps_step_scene),
            ("crew-first-apps-added", crew::first_apps_added_scene),
            ("crew-first-apps-connect", crew::first_apps_connect_scene),
            ("crew-first-apps-empty", crew::first_apps_empty_scene),
            ("crew-first-apps-loading", crew::first_apps_loading_scene),
            ("crew-first-apps-offer", crew::first_apps_offer_scene),
            ("crew-first-apps-offers", crew::first_apps_offers_scene),
            ("crew-first-apps-offers-light", crew::first_apps_offers_light_scene),
            ("crew-first-apps-projects", crew::projects::scenes::first_run_scene),
            ("crew-first-apps-projects-none", crew::projects::scenes::first_run_none_scene),
            ("crew-first-apps-waiting", crew::apps_waiting_scene),
            ("crew-zero", crew::zero_scene),
            ("crew-apps", crew::apps_scene),
            ("crew-apps-all", crew::apps_all_scene),
            ("crew-apps-all-light", crew::apps_all_light_scene),
            ("crew-apps-away", crew::apps_away_scene),
            ("crew-apps-away-light", crew::apps_away_light_scene),
            ("crew-apps-searching", crew::apps_searching_scene),
            ("crew-apps-empty", crew::apps_empty_scene),
            ("crew-apps-failed", crew::apps_failed_scene),
            ("crew-apps-sheet", crew::apps_sheet_scene),
            ("crew-apps-connect", crew::apps_connect_scene),
            ("crew-apps-who", crew::apps_who_scene),
            ("crew-apps-sign-in", crew::apps_sign_in_scene),
            ("crew-apps-found", crew::apps_found_scene),
            ("crew-apps-hidden", crew::apps_hidden_scene),
            ("crew-apps-nothing", crew::apps_nothing_scene),
            ("crew-apps-connect-details", crew::apps_connect_details_scene),
            ("crew-apps-who-nobody", crew::apps_who_nobody_scene),
            ("crew-apps-sheet-refused", crew::apps_sheet_refused_scene),
            ("crew-apps-remove", crew::apps_remove_scene),
            ("crew-apps-sign-out", crew::apps_sign_out_scene),
            ("crew-apps-who-free", crew::apps_who_free_scene),
            ("crew-group-new", crew::group_new_scene),
            ("crew-group-new-phone", crew::group_new_phone_scene),
            ("crew-group-new-early", crew::group_new_early_scene),
            ("crew-group-new-many", crew::group_new_many_scene),
            ("crew-group-panel-closed", crew::group_panel_closed_scene),
            ("crew-group-paused", crew::group_paused_scene),
            ("crew-group-menu", crew::group_menu_scene),
            ("crew-group-about", crew::group_about_scene),
            ("crew-group-about-phone", crew::group_about_phone_scene),
            ("crew-group-about-asks", crew::group_about_asks_scene),
            ("crew-group-about-asks-older", crew::group_about_asks_older_scene),
            ("crew-group-empty-rail", crew::group_empty_rail_scene),
            ("crew-group-archive-undo", crew::group_archive_undo_scene),
            ("crew-group-archived", crew::group_archived_scene),
            ("crew-group-changed", crew::group_changed_scene),
            ("crew-group-delete-working", crew::group_delete_working_scene),
            ("crew-group-lead-removed", crew::group_lead_removed_scene),
            ("crew-group-new-at-once", crew::group_new_at_once_scene),
            ("crew-group-throw-away", crew::group_throw_away_scene),
            ("crew-group", crew::group_chat_scene),
            ("crew-group-master", crew::master_in_group_scene),
            ("crew-group-phone", crew::group_chat_phone_scene),
            ("crew-group-window-buttons", crew::group_window_buttons_scene),
            ("crew-group-detailed", crew::group_detailed_scene),
            ("crew-group-mention", crew::group_mention_scene),
            ("crew-group-draft", crew::group_draft_scene),
            ("crew-group-nobody", crew::group_nobody_scene),
            ("crew-group-only-words", crew::group_only_words_scene),
            ("crew-group-send-failed", crew::group_send_failed_scene),
            ("crew-group-files", crew::group_files_scene),
            ("crew-group-files-box", crew::group_files_box_scene),
            ("crew-group-files-box-many", crew::group_files_box_many_scene),
            ("crew-group-files-missing", crew::group_files_missing_scene),
            ("crew-group-files-sending", crew::group_files_sending_scene),
            ("crew-group-picture", crew::group_picture_scene),
            ("crew-group-picture-words", crew::group_picture_words_scene),
            ("crew-group-picture-words-light", crew::group_picture_words_light_scene),
            ("crew-group-pictures", crew::group_pictures_scene),
            ("crew-group-pictures-coming", crew::group_pictures_coming_scene),
            ("crew-group-pictures-coming-light", crew::group_pictures_coming_light_scene),
            ("crew-group-pictures-missing", crew::group_pictures_missing_scene),
            ("crew-group-pictures-missing-light", crew::group_pictures_missing_light_scene),
            ("crew-group-pictures-mixed", crew::group_pictures_mixed_scene),
            ("crew-group-pictures-mixed-light", crew::group_pictures_mixed_light_scene),
            ("crew-group-pictures-shapes", crew::group_pictures_shapes_scene),
            ("crew-chat-pictures", crew::chat_pictures_scene),
            ("crew-group-take-back", crew::group_take_back_scene),
            ("crew-group-read-already", crew::group_read_already_scene),
            ("crew-group-words-back", crew::group_words_back_scene),
            ("crew-group-files-back", crew::group_files_back_scene),
            ("crew-group-limit", crew::group_limit_scene),
            ("crew-group-limit-phone", crew::group_limit_phone_scene),
            ("crew-group-approval", crew::group_approval_scene),
            ("crew-group-waiting", crew::group_waiting_scene),
            ("crew-group-waiting-answer", crew::group_waiting_answer_scene),
            ("crew-group-waiting-apps", crew::group_waiting_apps_scene),
            ("crew-group-unread", crew::group_new_line_scene),
            ("crew-group-unread-long", crew::group_unread_long_scene),
            ("crew-group-writing", crew::group_writing_scene),
            ("crew-group-writing-held", crew::group_writing_held_scene),
            ("crew-group-writing-two", crew::group_writing_two_scene),
            ("crew-group-deciding", crew::deciding_scenes::three),
            ("crew-group-deciding-light", crew::deciding_scenes::three_light),
            ("crew-group-deciding-many", crew::deciding_scenes::many),
            ("crew-group-deciding-many-light", crew::deciding_scenes::many_light),
            ("crew-group-deciding-pair", crew::deciding_scenes::two),
            ("crew-group-deciding-answered", crew::deciding_scenes::one_answered),
            ("crew-group-deciding-two", crew::deciding_scenes::two_answer),
            ("crew-group-deciding-nobody", crew::deciding_scenes::lead_steps_in),
            ("crew-group-deciding-stopped", crew::deciding_scenes::stopped),
            ("code-crew-group-deciding", crew::deciding_scenes::three_code),
            ("code-crew-group-deciding-light", crew::deciding_scenes::three_code_light),
            ("code-crew-group-deciding-many", crew::deciding_scenes::many_code),
            ("code-crew-group-deciding-answered", crew::deciding_scenes::one_answered_code),
            ("code-crew-group-deciding-two", crew::deciding_scenes::two_answer_code),
            ("code-crew-group-deciding-nobody", crew::deciding_scenes::lead_steps_in_code),
            ("crew-group-order", crew::deciding_scenes::order::both_work),
            ("crew-group-order-first", crew::deciding_scenes::order::one_done),
            ("crew-group-order-both", crew::deciding_scenes::order::both_done),
            ("crew-group-at-work", crew::deciding_scenes::order::some),
            ("crew-group-at-work-light", crew::deciding_scenes::order::some_light),
            ("crew-group-at-work-many", crew::deciding_scenes::order::many),
            ("crew-group-at-work-open", crew::deciding_scenes::order::many_open),
            ("crew-group-at-work-half", crew::deciding_scenes::order::many_half),
            ("code-crew-group-at-work-open", crew::deciding_scenes::order::many_open_code),
            ("crew-group-at-work-detailed", crew::deciding_scenes::order::detailed),
            ("crew-group-at-work-asks", crew::deciding_scenes::order::asks),
            ("crew-group-at-work-writes", crew::deciding_scenes::order::writes),
            ("crew-group-reactions", crew::deciding_scenes::order::reactions),
            ("crew-group-reactions-light", crew::deciding_scenes::order::reactions_light),
            ("code-crew-group-order-first", crew::deciding_scenes::order::one_done_code),
            ("code-crew-group-at-work", crew::deciding_scenes::order::some_code),
            ("code-crew-group-at-work-many", crew::deciding_scenes::order::many_code),
            ("code-crew-group-at-work-asks", crew::deciding_scenes::order::asks_code),
            ("code-crew-group-reactions", crew::deciding_scenes::order::reactions_code),
            ("code-crew-group-reactions-light", crew::deciding_scenes::order::reactions_code_light),
            ("crew-group-answers-menu", crew::deciding_scenes::answers_menu),
            ("crew-group-answers-lead", crew::deciding_scenes::answers_lead),
            ("crew-group-answers-older", crew::deciding_scenes::answers_older),
            ("crew-group-failed", crew::group_failed_scene),
            ("crew-group-empty", crew::group_empty_scene),
            ("crew-group-unsupported", crew::group_unsupported_scene),
            ("crew-group-stray", crew::group_stray_scene),
            ("crew-apart", crew::apart_scene),
            ("crew-apart-waiting", crew::apart_waiting_scene),
            ("crew-apart-open", crew::apart_open_scene),
            ("crew-apart-asks", crew::apart_asks_scene),
            ("crew-apart-earlier", crew::apart_earlier_scene),
            ("crew-apart-left", crew::apart_left_scene),
            ("crew-apart-ideas", crew::apart_ideas_scene),
            ("code-crew-apart", crew::apart_code_scene),
            ("code-crew-apart-asks", crew::apart_asks_code_scene),
            ("code-crew-apart-open", crew::apart_open_code_scene),
            ("crew-work", crew::work_scene),
            ("crew-work-waiting", crew::work_waiting_scene),
            ("crew-work-passed", crew::work_passed_scene),
            ("code-crew-work-passed", crew::code_work_passed_scene),
            ("crew-work-asked", crew::work_asked_scene),
            ("code-crew-work", crew::code_work_scene),
            ("crew-member-detailed-apps", crew::member_detailed_apps_scene),
            ("crew-member-doing", crew::member_doing_scene),
            ("crew-member-days", crew::member_days_scene),
            ("crew-member-limit", crew::member_limit_scene),
            ("crew-member-limit-pick", crew::member_limit_pick_scene),
            ("crew-member-went-over", crew::member_went_over_scene),
            ("crew-member-limit-told", crew::member_limit_told_scene),
            ("crew-member-limit-wait", crew::member_limit_wait_scene),
            ("crew-member-app-sign-in", crew::member_app_sign_in_scene),
            ("crew-member-app-signing-in", crew::member_app_signing_in_scene),
            ("crew-member-arrived", crew::member_arrived_scene),
            ("crew-group-long-words", crew::group_long_words_scene),
            ("crew-group-left", crew::group_left_scene),
            ("crew-chat-group-gone", crew::chat_group_gone_scene),
            ("crew-chat-knows", crew::chat_knows_scene),
            ("crew-chat-knows-text", crew::chat_knows_text_scene),
            ("crew-chat-knows-many", crew::chat_knows_many_scene),
            ("crew-chat-knows-detailed", crew::chat_knows_detailed_scene),
            ("code-crew-chat-knows", crew::code_chat_knows_scene),
            ("code-crew-chat-learned", crew::code_chat_learned_scene),
            ("crew-chat-followed", crew::chat_followed_scene),
            ("crew-chat-learning", crew::chat_learning_scene),
            ("crew-chat-learned", crew::chat_learned_scene),
            ("crew-chat-learned-changed", crew::chat_learned_changed_scene),
            ("crew-chat-learned-open", crew::chat_learned_open_scene),
            ("crew-chat-learned-since", crew::chat_learned_since_scene),
            ("crew-chat-learned-undone", crew::chat_learned_undone_scene),
            ("crew-group-learned", crew::group_learned_scene),
            ("crew-chat-skill-kept", crew::chat_skill_kept_scene),
            ("crew-chat-skill-offer", crew::chat_skill_offer_scene),
            ("crew-chat-skill-offer-light", crew::chat_skill_offer_light_scene),
            ("crew-chat-teach", crew::chat_teach_scene),
            ("crew-group-skill-answered", crew::group_skill_answered_scene),
            ("crew-today-skill-offer", crew::today_skill_offer_scene),
            ("crew-chat-remembered", crew::chat_remembered_scene),
            ("crew-chat-remembered-undone", crew::chat_remembered_undone_scene),
            ("code-crew-chat-remembered", crew::code_chat_remembered_scene),
            ("crew-group-remembered", crew::group_remembered_scene),
            ("crew-group-remembered-kept", crew::group_remembered_kept_scene),
            ("crew-work-remembered", crew::work_remembered_scene),
            ("crew-made-one", crew::made_scenes::one_scene),
            ("crew-made-one-light", crew::made_scenes::one_light_scene),
            ("crew-made-one-indonesian", crew::made_scenes::one_indonesian_scene),
            ("crew-made-three", crew::made_scenes::three_scene),
            ("crew-made-kept", crew::made_scenes::kept_scene),
            ("crew-made-folder", crew::made_scenes::folder_scene),
            ("crew-made-list", crew::made_scenes::list_scene),
            ("crew-made-changed", crew::made_scenes::changed_scene),
            ("crew-made-gone", crew::made_scenes::gone_scene),
            ("crew-made-picture-coming", crew::made_scenes::picture_coming_scene),
            ("crew-made-group-simple", crew::made_scenes::group_simple_scene),
            ("crew-made-group-detailed", crew::made_scenes::group_detailed_scene),
            ("crew-made-hand-off", crew::made_scenes::hand_off_scene),
            ("crew-made-job", crew::made_scenes::job_scene),
            ("crew-made-code", crew::made_scenes::code_scene),
            ("code-crew-about-skills", crew::code_about_skills_scene),
            ("crew-about-skills", crew::about_skills_scene),
            ("crew-about-skills-detailed", crew::about_skills_detailed_scene),
            ("crew-about-skills-empty", crew::about_skills_empty_scene),
            ("crew-about-skills-failed", crew::about_skills_failed_scene),
            ("crew-about-skills-full", crew::about_skills_full_scene),
            ("crew-about-skills-light", crew::about_skills_light_scene),
            ("crew-about-skills-loading", crew::about_skills_loading_scene),
            ("crew-about-skills-long", crew::about_skills_long_scene),
            ("crew-about-skills-older", crew::about_skills_older_scene),
            ("crew-about-skills-unreadable", crew::about_skills_unreadable_scene),
            ("crew-about-skills-view-only", crew::about_skills_view_only_scene),
            ("code-crew-box-skills", crew::code_box_skills_scene),
            ("code-crew-group-box-skills", crew::code_group_box_skills_scene),
            ("crew-box-ask", crew::box_ask_scene),
            ("crew-box-skills", crew::box_skills_scene),
            ("crew-box-skills-add", crew::box_skills_add_scene),
            ("crew-box-skills-light", crew::box_skills_light_scene),
            ("crew-box-skills-long", crew::box_skills_long_scene),
            ("crew-box-skills-written", crew::box_skills_written_scene),
            ("crew-group-box-ask", crew::group_box_ask_scene),
            ("crew-group-box-skills", crew::group_box_skills_scene),
            ("crew-group-box-skills-many", crew::group_box_skills_many_scene),
            ("code-crew-skill-give", crew::code_skill_give_scene),
            ("crew-skill-give", crew::skill_give_scene),
            ("crew-skill-give-failed", crew::skill_give_failed_scene),
            ("crew-skill-give-has-one", crew::skill_give_has_one_scene),
            ("crew-skill-give-light", crew::skill_give_light_scene),
            ("crew-skill-give-nobody", crew::skill_give_nobody_scene),
            ("crew-skill-give-off", crew::skill_give_off_scene),
            ("crew-skill-give-older", crew::skill_give_older_scene),
            ("crew-skill-give-only-in-group", crew::skill_give_only_in_group_scene),
            ("crew-skill-give-replaced", crew::skill_give_replaced_scene),
            ("crew-skill-give-same-name", crew::skill_give_same_name_scene),
            ("crew-skill-give-waits", crew::skill_give_waits_scene),
            ("crew-skill-sheet", crew::skill_sheet_scene),
            ("crew-skill-sheet-change", crew::skill_sheet_change_scene),
            ("crew-skill-sheet-change-private", crew::skill_sheet_change_private_scene),
            ("crew-skill-sheet-conflict", crew::skill_sheet_conflict_scene),
            ("crew-skill-sheet-failed", crew::skill_sheet_failed_scene),
            ("crew-skill-sheet-file", crew::skill_sheet_file_scene),
            ("crew-skill-sheet-light", crew::skill_sheet_light_scene),
            ("crew-skill-sheet-long", crew::skill_sheet_long_scene),
            ("crew-skill-sheet-new", crew::skill_sheet_new_scene),
            ("crew-skill-sheet-off", crew::skill_sheet_off_scene),
            ("crew-skill-sheet-offer", crew::skill_sheet_offer_scene),
            ("crew-skill-sheet-offer-closed", crew::skill_sheet_offer_closed_scene),
            ("crew-skill-sheet-offer-closed-private", crew::skill_sheet_offer_closed_private_scene),
            ("crew-skill-sheet-offer-full", crew::skill_sheet_offer_full_scene),
            ("crew-skill-sheet-versions", crew::skill_sheet_versions_scene),
            ("crew-skill-sheet-view-only", crew::skill_sheet_view_only_scene),
            ("crew-chat-routine-offer", crew::chat_routine_offer_scene),
            ("crew-chat-routine-on", crew::chat_routine_on_scene),
            ("code-crew-chat-routine", crew::code_chat_routine_scene),
            ("crew-group-routine", crew::group_routine_scene),
            ("crew-today-routine-offer", crew::today_routine_offer_scene),
            ("crew-today-until", crew::today_until_scene),
            ("crew-today-until-light", crew::today_until_light_scene),
            ("crew-today-until-needs", crew::today_until_needs_scene),
            ("crew-until-offer", crew::until_offer_scene),
            ("crew-until-offer-light", crew::until_offer_light_scene),
            ("crew-until-offer-rounds", crew::until_offer_rounds_scene),
            ("crew-until-working", crew::until_working_scene),
            ("crew-until-between", crew::until_between_scene),
            ("crew-until-working-many", crew::until_working_many_scene),
            ("crew-until-proof", crew::until_proof_scene),
            ("crew-until-last-look", crew::until_last_look_scene),
            ("crew-until-done", crew::until_done_scene),
            ("crew-until-done-unchecked", crew::until_done_unchecked_scene),
            ("crew-until-left", crew::until_left_scene),
            ("code-crew-until", crew::code_until_scene),
            ("crew-group-until", crew::group_until_scene),
            ("crew-group-until-hand-offs", crew::group_until_hand_offs_scene),
            ("crew-group-until-detailed", crew::group_until_detailed_scene),
            ("crew-group-until-away", crew::group_until_away_scene),
            ("crew-group-until-away-light", crew::group_until_away_light_scene),
            ("code-crew-group-until-away", crew::group_until_away_code_scene),
            ("crew-until-hand-offs", crew::until_hand_offs_scene),
            ("crew-until-away", crew::until_away_scene),
            ("code-crew-until-away", crew::code_until_away_scene),
            ("crew-until-limit", crew::until_limit_scene),
            ("crew-until-stuck", crew::until_stuck_scene),
            ("crew-until-cannot", crew::until_cannot_scene),
            ("crew-until-asks", crew::until_asks_scene),
            ("crew-until-needs-yes", crew::until_needs_yes_scene),
            ("crew-until-waits", crew::until_waits_scene),
            ("crew-until-ai-limit", crew::until_ai_limit_scene),
            ("crew-until-failed", crew::until_failed_scene),
            ("crew-until-restarted", crew::until_restarted_scene),
            ("crew-until-paused", crew::until_paused_scene),
            ("crew-until-stopped", crew::until_stopped_scene),
            ("crew-until-by-words", crew::until_by_words_scene),
            ("crew-until-rounds", crew::until_rounds_scene),
            ("crew-until-rounds-open", crew::until_rounds_open_scene),
            ("code-crew-until-rounds", crew::code_until_rounds_scene),
            ("crew-group-until-rounds", crew::group_until_rounds_scene),
            ("crew-group-until-asks", crew::group_until_asks_scene),
            ("crew-group-until-asked-often", crew::group_until_asked_often_scene),
            ("crew-about-memory-from", crew::memory_from_scene),
            ("crew-about-memory-kept", crew::memory_kept_scene),
            ("crew-about-memory-alike", crew::memory_alike_scene),
            ("crew-about-memory-tidy", crew::memory_tidy_scenes::tidy_scene),
            ("crew-about-memory-tidy-busy", crew::memory_tidy_scenes::tidy_busy_scene),
            ("crew-about-memory-tidy-light", crew::memory_tidy_scenes::tidy_light_scene),
            ("crew-chat-tidied", crew::memory_tidy_scenes::tidied_scene),
            ("crew-chat-tidied-light", crew::memory_tidy_scenes::tidied_light_scene),
            ("crew-viewer-cannot", crew::viewer_scenes::cannot_scene),
            ("crew-viewer-changed", crew::viewer_scenes::changed_scene),
            ("crew-viewer-coming", crew::viewer_scenes::coming_scene),
            ("crew-viewer-failed", crew::viewer_scenes::failed_scene),
            ("crew-viewer-page", crew::viewer_scenes::page_scene),
            ("crew-viewer-pdf", crew::viewer_scenes::pdf_scene),
            ("crew-viewer-pdf-light", crew::viewer_scenes::pdf_light_scene),
            ("crew-viewer-picture-changed", crew::made_scenes::picture_changed_scene),
            ("crew-viewer-table", crew::viewer_scenes::table_scene),
            ("crew-viewer-table-light", crew::viewer_scenes::table_light_scene),
            ("crew-viewer-text", crew::viewer_scenes::text_scene),
            ("crew-viewer-too-big", crew::viewer_scenes::too_big_scene),
            ("crew-group-kept", crew::group_kept_scene),
            ("crew-group-looked", crew::group_looked_scene),
            ("crew-chat-handoff", crew::chat_hand_offs_scene),
            ("crew-chat-handoff-phone", crew::chat_hand_offs_phone_scene),
            ("crew-chat-handoff-detailed", crew::chat_hand_offs_detailed_scene),
            ("crew-activity-handoffs", crew::activity_hand_offs_scene),
            ("code-crew-groups", crew::code_groups_scene),
            ("code-crew-group", crew::code_group_scene),
            ("code-crew-group-beside", crew::code_group_beside_scene),
            ("code-crew-group-settings", crew::code_group_settings_scene),
            ("code-crew-new-group", crew::code_new_group_scene),
            ("code-crew-about", crew::code_about_scene),
            ("code-crew-about-from-home", crew::code_about_from_home_scene),
            ("code-crew-about-initiative", crew::code_initiative_scene),
            ("code-crew-routine", crew::code_routine_scene),
            ("code-automations-crew", crew::code_automations_scene),
            ("code-automations-crew-first", crew::code_automations_first_scene),
            ("code-automations-crew-groups", crew::code_automations_groups_scene),
            ("code-automations-crew-light", crew::code_automations_light_scene),
            ("code-automations-crew-only", crew::code_automations_filter_scene),
            ("code-automations-none", crew::code_automations_none_scene),
            ("code-automations-none-light", crew::code_automations_none_light_scene),
            ("crew-apps-from-code", crew::apps_from_code_scene),
            ("code-crew-activity", crew::code_activity_scene),
            ("code-crew-activity-narrow", crew::code_activity_narrow_scene),
            ("code-crew-activity-told", crew::code_activity_told_scene),
            ("code-crew-approval", crew::code_approval_scene),
            ("code-crew-folded", crew::code_folded_scene),
            ("code-crew-palette", crew::code_palette_scene),
            ("code-crew-settings", crew::code_settings_scene),
            ("code-crew-working", crew::code_working_scene),
            ("code-crew-unasked", crew::code_unasked_scene),
        ] },
        min_size: Some((360.0, 400.0)),
        ..AppSpec::new("Troupe", (1280.0, 800.0), State::default, view)
    }
}

pub fn app_with(spec: AppSpec<State>) -> rune::App<State> {
    // Chromium's weight and gamma over the outline as it was drawn. The light autohint sets the dot of
    // "i" and "j" right on the stem at 100 % scale, so "Brain" reads "BraIn".
    rune::App::new(spec)
        // A panic while building a frame or running a handler shows the crash screen, not a
        // closed window (React's `ErrorBoundary`).
        .recover_panics_with(crash_screen::view)
        .on_panic(crash_screen::caught)
        // Only a picture taken with `--settle` asks.
        .settle_ready(std::time::Duration::from_secs(5), |s: &State| s.crew_faces.settled())
        .font_smoothing(FontSmoothing::WindfoilChromium)
        .on_ime(editor_host::on_ime)
        .on_focus(notify::on_focus)
        // A hidden window hears it at once; sonner pauses its toast timers the same way.
        .on_visibility(|s: &mut State, visible: bool, tx: &mut Tx| {
            s.toasts.hold(Hold::Hidden, !visible, tx.clock());
        })
}

#[cfg(test)]
mod tests;
