//! The marks (MCP `annotations`) of every tool Troupe's own MCP servers offer,
//! by name: the host server in a chat, and the one other AI apps connect to
//! (`web/troupe_mcp`). Codex asks before a tool that is not marked read-only
//! when it is marked destructive or open-world, or when either mark is missing.
//! So a wrong mark lets an agent act without a question the user asked for.
//!
//! To add a tool, add a row with the farthest thing it touches ([`Touches`])
//! and its marks:
//! - `readOnlyHint` for a tool that changes nothing. One that starts work,
//!   writes to a chat, or changes files or settings is not.
//! - `destructiveHint` for one that can lose work or data.
//! - `openWorldHint` for one whose effect leaves the machine or reaches another
//!   agent. [`EXCEPTIONS`] do, and are not marked so.

use std::collections::BTreeMap;

use serde_json::Value;

use super::tests::list_tools;
use super::ChildConfig;
use crate::acp::host_mcp::comu_tools::parse_tool_definitions;

/// The farthest thing a tool touches, to check its row by.
#[derive(Clone, Copy)]
pub(crate) enum Touches {
    /// It only reads.
    Reads,
    /// The chat that calls it: its title, its plan, a question in it.
    OwnChat,
    /// Adds to the automations and routines that Troupe stores.
    TroupeData,
    /// Changes or removes what is stored there.
    LosesTroupeData,
    /// The project's canvas and the file the canvas saves to.
    Canvas,
    /// Any file in the project.
    ProjectFile,
    /// The work of an agent in another chat, or of a sub-agent.
    OtherAgent,
    /// The user's windows and apps, where nothing gets lost.
    Desktop,
    /// The same, where something can: a click can do anything in an app.
    LosesOnDesktop,
    /// Something beyond this machine.
    Outside,
}
use Touches::{
    Canvas, Desktop, LosesOnDesktop, LosesTroupeData, OtherAgent, Outside, OwnChat, ProjectFile,
    Reads, TroupeData,
};

/// `readOnlyHint`, `destructiveHint` and `openWorldHint` as served.
pub(crate) type Marks = (Option<bool>, Option<bool>, Option<bool>);
pub(crate) type Row = (&'static str, Touches, Marks);

const READ_ONLY: Marks = (Some(true), None, Some(false));
const CLOSED: Marks = (None, Some(false), Some(false));
const DESTRUCTIVE: Marks = (None, Some(true), Some(false));
const OPEN: Marks = (None, Some(false), Some(true));
const DESTRUCTIVE_OPEN: Marks = (None, Some(true), Some(true));
/// A client takes the tool for destructive and open-world.
const UNMARKED: Marks = (None, None, None);

/// The same with every mark written out.
const ALL_READ_ONLY: Marks = (Some(true), Some(false), Some(false));
const ALL_CLOSED: Marks = (Some(false), Some(false), Some(false));
const ALL_DESTRUCTIVE: Marks = (Some(false), Some(true), Some(false));
const ALL_OPEN: Marks = (Some(false), Some(false), Some(true));
const ALL_DESTRUCTIVE_OPEN: Marks = (Some(false), Some(true), Some(true));

/// Tools that reach another agent and are closed, so that Codex does not ask.
/// Each says why where it is defined.
const EXCEPTIONS: [&str; 3] = ["crew_hand_off", "message_parent", "subagent_answer"];

const HOST_TOOLS: &[Row] = &[
    ("ask_user", Reads, READ_ONLY),
    ("automation_apply_ops", LosesTroupeData, DESTRUCTIVE),
    ("automation_capabilities", Reads, READ_ONLY),
    ("automation_create", TroupeData, CLOSED),
    ("automation_get", Reads, READ_ONLY),
    ("automation_guide", Reads, READ_ONLY),
    ("automation_list", Reads, READ_ONLY),
    ("automation_propose", TroupeData, CLOSED),
    ("browser", Outside, UNMARKED),
    ("comu_guide", Reads, READ_ONLY),
    ("crew_hand_off", OtherAgent, ALL_CLOSED),
    ("crew_look_back", Reads, READ_ONLY),
    ("crew_projects", Reads, READ_ONLY),
    ("crew_note_change", TroupeData, ALL_CLOSED),
    ("crew_routine_propose", TroupeData, CLOSED),
    ("crew_skill_read", Reads, READ_ONLY),
    ("crew_skill_save", TroupeData, ALL_CLOSED),
    ("crew_team_propose", TroupeData, ALL_CLOSED),
    ("crew_until_done", OwnChat, ALL_CLOSED),
    ("get_canvas_style", Reads, READ_ONLY),
    ("list_started_chats", Reads, READ_ONLY),
    ("mcp_install", Outside, OPEN),
    ("message_parent", OtherAgent, CLOSED),
    ("plan", OwnChat, CLOSED),
    ("read_canvas_guide", Reads, READ_ONLY),
    ("read_cards_guide", Reads, READ_ONLY),
    ("read_chat", Reads, READ_ONLY),
    ("send_to_chat", OtherAgent, ALL_OPEN),
    ("set_session_title", OwnChat, CLOSED),
    ("start_chat", OtherAgent, ALL_OPEN),
    ("subagent_answer", OtherAgent, CLOSED),
    ("subagent_list_agents", Reads, READ_ONLY),
    ("subagent_send", OtherAgent, OPEN),
    ("subagent_start", OtherAgent, OPEN),
    ("subagent_status", Reads, READ_ONLY),
    ("subagent_stop", OtherAgent, DESTRUCTIVE_OPEN),
    ("subagent_task_cancel", OtherAgent, DESTRUCTIVE_OPEN),
    ("subagent_task_create", OtherAgent, OPEN),
    ("subagent_task_list", Reads, READ_ONLY),
    ("subagent_wait", Reads, READ_ONLY),
];

/// figcraft's. `run_command`, `batch` and `key` run any command of the editor,
/// so `canvas_policy` refuses the ones that touch more than the canvas.
const CANVAS_TOOLS: &[Row] = &[
    ("batch", Canvas, ALL_CLOSED),
    ("create_node", Canvas, ALL_CLOSED),
    ("design_context", Reads, ALL_READ_ONLY),
    ("export", ProjectFile, ALL_DESTRUCTIVE),
    ("get_node", Reads, ALL_READ_ONLY),
    ("inspect_document", Reads, ALL_READ_ONLY),
    ("inspect_ui", Reads, ALL_READ_ONLY),
    ("key", Canvas, ALL_CLOSED),
    ("list_commands", Reads, ALL_READ_ONLY),
    ("list_issues", Reads, ALL_READ_ONLY),
    ("open_file", Canvas, ALL_CLOSED),
    ("pointer", Canvas, ALL_CLOSED),
    ("redo", Canvas, ALL_CLOSED),
    ("run_command", Canvas, ALL_CLOSED),
    ("save_file", Canvas, ALL_CLOSED),
    ("screenshot", Reads, ALL_READ_ONLY),
    ("select", Canvas, ALL_CLOSED),
    ("set_properties", Canvas, ALL_CLOSED),
    ("type_text", Canvas, ALL_CLOSED),
    ("undo", Canvas, ALL_CLOSED),
    ("wait_for_changes", Reads, ALL_READ_ONLY),
];

/// On macOS the check can show the system's permission dialog.
const CHECK_PERMISSIONS: Row = if cfg!(target_os = "macos") {
    ("comu_check_permissions", Desktop, ALL_CLOSED)
} else {
    ("comu_check_permissions", Reads, ALL_READ_ONLY)
};

/// The Computer Use engine's.
const COMU_TOOLS: &[Row] = &[
    ("comu_bring_to_front", Desktop, ALL_CLOSED),
    CHECK_PERMISSIONS,
    ("comu_click", LosesOnDesktop, ALL_DESTRUCTIVE_OPEN),
    ("comu_clipboard_read", Reads, ALL_READ_ONLY),
    ("comu_clipboard_write", LosesOnDesktop, ALL_DESTRUCTIVE),
    ("comu_double_click", LosesOnDesktop, ALL_DESTRUCTIVE_OPEN),
    ("comu_drag", LosesOnDesktop, ALL_DESTRUCTIVE_OPEN),
    ("comu_get_cursor_position", Reads, ALL_READ_ONLY),
    ("comu_get_desktop_state", Reads, ALL_READ_ONLY),
    ("comu_get_screen_size", Reads, ALL_READ_ONLY),
    ("comu_get_window_state", Reads, ALL_READ_ONLY),
    ("comu_hotkey", LosesOnDesktop, ALL_DESTRUCTIVE_OPEN),
    ("comu_invoke_menu", LosesOnDesktop, ALL_DESTRUCTIVE_OPEN),
    ("comu_kill_app", LosesOnDesktop, ALL_DESTRUCTIVE),
    ("comu_launch_app", Desktop, ALL_OPEN),
    ("comu_list_apps", Reads, ALL_READ_ONLY),
    ("comu_list_windows", Reads, ALL_READ_ONLY),
    ("comu_move_cursor", Desktop, ALL_CLOSED),
    ("comu_press_key", LosesOnDesktop, ALL_DESTRUCTIVE_OPEN),
    ("comu_right_click", LosesOnDesktop, ALL_DESTRUCTIVE_OPEN),
    ("comu_run_steps", LosesOnDesktop, ALL_DESTRUCTIVE_OPEN),
    ("comu_scroll", Desktop, ALL_OPEN),
    ("comu_set_value", LosesOnDesktop, ALL_DESTRUCTIVE_OPEN),
    ("comu_set_window_frame", Desktop, ALL_CLOSED),
    ("comu_type_text", LosesOnDesktop, ALL_DESTRUCTIVE_OPEN),
    ("comu_verify_state", Reads, ALL_READ_ONLY),
    ("comu_zoom", Reads, ALL_READ_ONLY),
];

/// Those of `web/troupe_mcp`, whose own test compares them.
pub(crate) const THREAD_TOOLS: &[Row] = &[
    ("cancel_thread", OtherAgent, ALL_DESTRUCTIVE_OPEN),
    ("get_thread_status", Reads, READ_ONLY),
    ("list_agents", Reads, READ_ONLY),
    ("list_pending_approvals", Reads, READ_ONLY),
    ("list_projects", Reads, READ_ONLY),
    ("list_threads", Reads, READ_ONLY),
    ("read_thread", Reads, READ_ONLY),
    ("respond_approval", OtherAgent, ALL_DESTRUCTIVE_OPEN),
    ("send_to_thread", OtherAgent, ALL_OPEN),
    ("start_thread", OtherAgent, ALL_OPEN),
];

/// Whether `marks`, read as Codex reads them, say what a tool that touches
/// this does.
fn fits(touches: Touches, marks: Marks) -> bool {
    let reads = marks.0.unwrap_or(false);
    let destructive = marks.1.unwrap_or(true);
    let open = marks.2.unwrap_or(true);
    match touches {
        Reads => reads,
        OwnChat | Canvas | TroupeData => !reads && !destructive && !open,
        ProjectFile | LosesTroupeData => !reads && destructive && !open,
        OtherAgent | Outside => !reads && open,
        Desktop => !reads && !destructive,
        LosesOnDesktop => !reads && destructive,
    }
}

pub(crate) fn decided(tables: &[&[Row]]) -> BTreeMap<String, Marks> {
    tables
        .iter()
        .flat_map(|table| table.iter())
        .map(|(name, _, marks)| ((*name).to_string(), *marks))
        .collect()
}

pub(crate) fn served(tools: &[Value]) -> BTreeMap<String, Marks> {
    let mark = |tool: &Value, name: &str| tool["annotations"][name].as_bool();
    tools
        .iter()
        .map(|tool| {
            let marks = (
                mark(tool, "readOnlyHint"),
                mark(tool, "destructiveHint"),
                mark(tool, "openWorldHint"),
            );
            (tool["name"].as_str().unwrap().to_string(), marks)
        })
        .collect()
}

#[test]
fn only_the_named_exceptions_have_marks_that_do_not_fit_what_they_touch() {
    let mut odd: Vec<&str> = [HOST_TOOLS, CANVAS_TOOLS, COMU_TOOLS, THREAD_TOOLS]
        .concat()
        .into_iter()
        .filter(|(_, touches, marks)| !fits(*touches, *marks))
        .map(|(name, ..)| name)
        .collect();
    odd.sort_unstable();

    assert_eq!(odd, EXCEPTIONS);
}

/// A tool without a row, a row without a tool and a changed mark all fail.
#[test]
fn every_tool_has_the_marks_decided_for_it() {
    let _guard = crate::browser_automation::TEST_HOST_LOCK.lock().unwrap();
    crate::browser_automation::clear_browser_host();
    let parent = crate::acp::host_mcp::parent::HostPlanServer::start(vec![], None);
    let (port, token, provisional) = parent.register_session("agent-1");
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mut tools = served(&runtime.block_on(list_tools(ChildConfig {
        port,
        token,
        session_id: provisional,
        agent_id: "agent-1".to_string(),
        cards: true,
        member: true,
    })));
    // Without a desktop these are placeholders that only say so. The engine's
    // own are checked below.
    tools.retain(|name, _| !COMU_TOOLS.iter().any(|(comu, ..)| comu == name));

    assert_eq!(tools, decided(&[HOST_TOOLS, CANVAS_TOOLS]));
}

#[test]
fn every_computer_use_tool_has_the_marks_decided_for_it() {
    let tools: Vec<Value> = parse_tool_definitions(troupe_comu_engine::tool_definitions())
        .iter()
        .map(|tool| serde_json::to_value(tool).unwrap())
        .collect();

    assert_eq!(served(&tools), decided(&[COMU_TOOLS]));
}
