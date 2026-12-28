//! The marks (MCP `annotations`) of every tool the host `troupe` MCP server
//! offers, by name. Codex asks before a tool that is not marked read-only when
//! it is marked destructive or open-world, or when either mark is missing. So
//! a wrong mark lets an agent act without a question the user asked for.
//!
//! To add a tool, decide its marks and add a row:
//! - `readOnlyHint` for a tool that changes nothing. One that starts work,
//!   writes to a chat, or changes files or settings is not.
//! - `destructiveHint` for one that can lose work or data.
//! - `openWorldHint` for one whose effect leaves the machine or reaches another
//!   agent. `message_parent` and `subagent_answer` are the two exceptions, see
//!   `subagents.rs`.

use std::collections::BTreeMap;

use serde_json::Value;

use super::tests::list_tools;
use super::ChildConfig;
use crate::acp::host_mcp::comu_tools::parse_tool_definitions;

/// `readOnlyHint`, `destructiveHint` and `openWorldHint` as served.
type Marks = (Option<bool>, Option<bool>, Option<bool>);

/// Changes nothing.
const READS: Marks = (Some(true), None, Some(false));
/// Changes something of Troupe's own on this machine.
const WRITES: Marks = (None, Some(false), Some(false));
/// Can lose work or data on this machine.
const DESTROYS: Marks = (None, Some(true), Some(false));
/// Reaches another agent or leaves the machine.
const REACHES_OUT: Marks = (None, Some(false), Some(true));
/// Stops the work of another agent.
const STOPS_ANOTHER: Marks = (None, Some(true), Some(true));
/// No marks. A client then takes the tool for destructive and open-world.
const UNMARKED: Marks = (None, None, None);

/// Crates that write every mark out.
const READS_IN_FULL: Marks = (Some(true), Some(false), Some(false));
const WRITES_IN_FULL: Marks = (Some(false), Some(false), Some(false));
const DESTROYS_IN_FULL: Marks = (Some(false), Some(true), Some(false));
const REACHES_OUT_IN_FULL: Marks = (Some(false), Some(false), Some(true));
const DESTROYS_AND_REACHES_OUT: Marks = (Some(false), Some(true), Some(true));

const HOST_TOOLS: &[(&str, Marks)] = &[
    ("ask_user", WRITES),
    ("automation_apply_ops", DESTROYS),
    ("automation_capabilities", READS),
    ("automation_create", WRITES),
    ("automation_get", READS),
    ("automation_guide", READS),
    ("automation_list", READS),
    ("automation_propose", WRITES),
    ("browser", UNMARKED),
    ("comu_guide", READS),
    ("crew_hand_off", REACHES_OUT_IN_FULL),
    ("crew_routine_propose", WRITES),
    ("get_canvas_style", READS),
    ("list_started_chats", READS),
    ("mcp_install", REACHES_OUT),
    ("message_parent", WRITES),
    ("plan", WRITES),
    ("read_canvas_guide", READS),
    ("read_cards_guide", READS),
    ("read_chat", READS),
    ("send_to_chat", REACHES_OUT_IN_FULL),
    ("set_session_title", WRITES),
    ("start_chat", REACHES_OUT_IN_FULL),
    ("subagent_answer", WRITES),
    ("subagent_list_agents", READS),
    ("subagent_send", REACHES_OUT),
    ("subagent_start", REACHES_OUT),
    ("subagent_status", READS),
    ("subagent_stop", STOPS_ANOTHER),
    ("subagent_task_cancel", STOPS_ANOTHER),
    ("subagent_task_create", REACHES_OUT),
    ("subagent_task_list", READS),
    ("subagent_wait", READS),
];

/// figcraft's, on this project's canvas.
const CANVAS_TOOLS: &[(&str, Marks)] = &[
    ("batch", WRITES_IN_FULL),
    ("create_node", WRITES_IN_FULL),
    ("design_context", READS_IN_FULL),
    ("export", DESTROYS_IN_FULL),
    ("get_node", READS_IN_FULL),
    ("inspect_document", READS_IN_FULL),
    ("inspect_ui", READS_IN_FULL),
    ("key", WRITES_IN_FULL),
    ("list_commands", READS_IN_FULL),
    ("list_issues", READS_IN_FULL),
    ("open_file", WRITES_IN_FULL),
    ("pointer", WRITES_IN_FULL),
    ("redo", WRITES_IN_FULL),
    ("run_command", WRITES_IN_FULL),
    ("save_file", WRITES_IN_FULL),
    ("screenshot", READS_IN_FULL),
    ("select", WRITES_IN_FULL),
    ("set_properties", WRITES_IN_FULL),
    ("type_text", WRITES_IN_FULL),
    ("undo", WRITES_IN_FULL),
    ("wait_for_changes", READS_IN_FULL),
];

/// On macOS the check can show the system's permission dialog.
const CHECKS_PERMISSIONS: Marks = if cfg!(target_os = "macos") {
    WRITES_IN_FULL
} else {
    READS_IN_FULL
};

/// The Computer Use engine's, on the user's desktop.
const COMU_TOOLS: &[(&str, Marks)] = &[
    ("comu_bring_to_front", WRITES_IN_FULL),
    ("comu_check_permissions", CHECKS_PERMISSIONS),
    ("comu_click", DESTROYS_AND_REACHES_OUT),
    ("comu_clipboard_read", READS_IN_FULL),
    ("comu_clipboard_write", DESTROYS_IN_FULL),
    ("comu_double_click", DESTROYS_AND_REACHES_OUT),
    ("comu_drag", DESTROYS_AND_REACHES_OUT),
    ("comu_get_cursor_position", READS_IN_FULL),
    ("comu_get_desktop_state", READS_IN_FULL),
    ("comu_get_screen_size", READS_IN_FULL),
    ("comu_get_window_state", READS_IN_FULL),
    ("comu_hotkey", DESTROYS_AND_REACHES_OUT),
    ("comu_invoke_menu", DESTROYS_AND_REACHES_OUT),
    ("comu_kill_app", DESTROYS_IN_FULL),
    ("comu_launch_app", REACHES_OUT_IN_FULL),
    ("comu_list_apps", READS_IN_FULL),
    ("comu_list_windows", READS_IN_FULL),
    ("comu_move_cursor", WRITES_IN_FULL),
    ("comu_press_key", DESTROYS_AND_REACHES_OUT),
    ("comu_right_click", DESTROYS_AND_REACHES_OUT),
    ("comu_run_steps", DESTROYS_AND_REACHES_OUT),
    ("comu_scroll", REACHES_OUT_IN_FULL),
    ("comu_set_value", DESTROYS_AND_REACHES_OUT),
    ("comu_set_window_frame", WRITES_IN_FULL),
    ("comu_type_text", DESTROYS_AND_REACHES_OUT),
    ("comu_verify_state", READS_IN_FULL),
    ("comu_zoom", READS_IN_FULL),
];

fn decided(tables: &[&[(&str, Marks)]]) -> BTreeMap<String, Marks> {
    tables
        .iter()
        .flat_map(|table| table.iter())
        .map(|(name, marks)| ((*name).to_string(), *marks))
        .collect()
}

fn served(tools: &[Value]) -> BTreeMap<String, Marks> {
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
    })));
    // Without a desktop these are placeholders that only say so. The engine's
    // own are checked below.
    tools.retain(|name, _| !COMU_TOOLS.iter().any(|(comu, _)| comu == name));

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
