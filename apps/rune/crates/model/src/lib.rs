//! Troupe's client state for the Rune shell, with no UI and no I/O.
//!
//! Each store is a state type and a `step` function that applies one event
//! and returns the [`Effect`]s the caller carries out (send a host command,
//! move the route, write the device record, log). The TypeScript stores in
//! `src/renderer/stores/` are the reference: `tests/vectors.rs` replays what
//! `tools/parity/vectors/` recorded from them. `README.md` says which state
//! stays on the client and which the server already owns.

pub mod acp;
pub mod automation_suggestion;
pub mod automations;
pub mod browser;
pub mod canvas_mention;
pub mod bug_report;
pub mod chat_activity;
pub mod chat_media;
pub mod chat_route;
pub mod chats;
pub mod code_route;
pub mod diagram_view;
pub mod thread_window;
pub mod compact;
pub mod composer;
pub mod comu_control;
pub mod connect;
pub mod consent_arm;
pub mod crew;
pub mod crew_activity;
pub mod crew_activity_told;
pub mod crew_addresses;
pub mod crew_apart;
pub mod crew_app_source;
pub mod crew_apps;
pub mod crew_asks;
pub mod crew_box_words;
pub mod crew_brain;
pub mod crew_circles;
pub mod crew_face;
pub mod crew_intro;
pub mod crew_first_run;
pub mod crew_folders;
pub mod crew_group_files;
pub mod crew_group_unread;
pub mod crew_groups;
pub mod crew_groups_told;
pub mod crew_handoffs;
pub mod crew_hearing;
pub mod crew_initiative;
pub mod crew_initiative_settings;
pub mod crew_jobs;
pub mod crew_knows;
pub mod crew_learned;
pub mod crew_live;
pub mod crew_made;
pub mod crew_mentions;
pub mod crew_messenger;
pub mod crew_offers;
pub mod crew_picture;
pub mod crew_places;
pub mod crew_posts;
pub mod crew_profile;
pub mod crew_projects;
pub mod crew_record;
pub mod crew_remembered;
pub mod crew_requests;
pub mod crew_room_words;
pub mod crew_rooms;
pub mod crew_route;
pub mod crew_routine_event;
pub mod crew_routine_page;
pub mod crew_routine_when;
pub mod crew_routines;
pub mod crew_routines_ended;
pub mod crew_rules;
pub mod crew_schedule;
pub mod crew_signs;
pub mod crew_skills;
pub mod crew_skipped;
pub mod crew_sources;
pub mod crew_table;
pub mod crew_takes;
pub mod crew_trouble;
pub mod crew_via;
pub mod crew_viewer;
pub mod crew_works;
pub mod crew_works_told;
pub mod device_changes;
pub mod device_groups;
pub mod device_trust;
pub mod editor;
pub mod explorer;
pub mod file_links;
pub mod git;
pub mod github;
pub mod image_zoom;
pub mod import_chats;
pub mod link_previews;
pub mod log_ids;
pub mod login_terminal;
pub mod new_project;
pub mod notify;
pub mod prompt_suggestion;
pub mod note_markdown;
pub mod notes;
pub mod overlay;
pub mod persistence;
pub mod picture_bytes;
pub mod phone_shell;
pub mod prefs;
pub mod privacy;
pub mod projects;
pub mod prompt_history;
pub mod reported_cost;
pub mod rail_peek;
pub mod remote;
pub mod remote_access;
pub mod remote_cache;
pub mod selector;
pub mod settings;
pub mod setup;
pub mod shell_layout;
pub mod shortcuts;
pub mod sidebar_layout;
pub mod snapshots;
pub mod ssh;
pub mod terminal;
pub mod this_device;
pub mod whats_new;
pub mod updater;
pub mod updater_toast;
pub mod workspace;
pub mod working_copies;
pub mod worktrees;

use serde::{Deserialize, Serialize};
pub use troupe_crew_words::{
    finding_words as crew_finding_words, notices as crew_notice_words, request_words as crew_request_words, talks as crew_talks,
};

/// Where new ids come from. The app passes a random source; a replay passes
/// the ids the TypeScript store drew.
pub trait Ids {
    fn next_id(&mut self) -> String;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Info,
    Warn,
    Error,
}

/// What a step asks the world to do. The caller runs these in order.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Effect {
    /// A boundary log line for the host log.
    Log {
        level: Level,
        source: String,
        message: String,
    },
    /// Show the chat's route. With `replace_if_on`, replace the history entry
    /// when the current route is that chat's.
    NavigateToChat {
        session_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        replace_if_on: Option<String>,
    },
    /// Leave any chat route.
    ClearChatRoute,
    /// Save this device's active project.
    SaveActiveProject { project_id: String },
    /// Send `update_project` with the host fields that changed.
    UpdateProjectOnHost {
        project_id: String,
        patch: projects::HostPatch,
    },
    /// Start the delete flow of one project (canvases first, then the host).
    DeleteProject { project_id: String },
    /// Write the device's `project-prefs` record. On failure, send
    /// `prefsWriteFailed` with `signature` so the next persist retries.
    /// `drop_secrets` is not part of the recorded effect: the web store this
    /// replays has no keychain. The app fills env vars onto `record` first.
    /// It deletes those keys only after this prefs write succeeds, so a
    /// stored record never points at a secret that was already removed.
    WritePrefs {
        record: prefs::Record,
        #[serde(skip_serializing)]
        signature: String,
        #[serde(skip)]
        drop_secrets: Vec<prefs::SecretName>,
    },
    /// Run the owner's close of an overlay.
    CloseOverlay { id: String },
    /// Write the device's `shell-layout` record: now when `immediate`, else
    /// through the debounced writer.
    WriteShellLayout {
        record: shell_layout::Record,
        immediate: bool,
    },
    /// Forget the chats retained for a project that no longer exists.
    ForgetProjectChats { project_id: String },
    /// Delete one device key from the host store.
    DeleteStoreKey { key: String },
}

impl Effect {
    fn log(level: Level, source: &str, message: String) -> Self {
        Self::Log {
            level,
            source: source.to_owned(),
            message,
        }
    }
}

/// `String.prototype.trim`: JavaScript's whitespace includes U+FEFF and
/// excludes U+0085, unlike Rust's `str::trim`.
pub fn js_trim(text: &str) -> &str {
    text.trim_matches(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'))
}

/// A number the way JavaScript prints it in a template string, for log text.
fn js_number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e21 {
        format!("{value:.0}")
    } else {
        format!("{value}")
    }
}
