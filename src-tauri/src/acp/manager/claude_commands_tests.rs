use agent_client_protocol::v1::schema::AvailableCommand;
use serde_json::{json, Value};

use super::*;

fn blocks(value: Value) -> Vec<ContentBlock> {
    serde_json::from_value(value).expect("blocks")
}

fn text(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

fn link_to(uri: &str) -> Value {
    json!({ "type": "resource_link", "uri": uri, "name": "a.rs" })
}

fn offered(name: &str) -> Option<&'static str> {
    match name {
        "review" | "mcp:srv:fix" | "usage" => Some("A command"),
        "plugin" => Some("Manage Claude Code plugins and marketplaces"),
        "remote-control" => Some("Continue this session from claude.ai/code"),
        "mcp" => Some("Show the MCP servers and their status, or reconnect"),
        _ => None,
    }
}

fn arranged(value: Value) -> (Arranged, Value) {
    let mut content = blocks(value);
    let how = arrange(&mut content, offered);
    (how, json!(content))
}

#[test]
fn a_known_command_goes_after_the_other_blocks() {
    let image = json!({ "type": "image", "data": "AAAA", "mimeType": "image/png" });
    let file = link_to("file:///w/a.rs");
    assert_eq!(
        arranged(json!([text("/review now"), file, image, text("role")])),
        (
            Arranged::Moved,
            json!([file, image, text("role"), text("/review now")])
        )
    );
    assert_eq!(
        arranged(json!([text("  /review"), text("role")])).1,
        json!([text("role"), text("/review")])
    );
}

#[test]
fn other_prompts_stay_as_they_are() {
    for prompt in [
        json!([text("/review")]),
        json!([text("/unknown"), text("role")]),
        json!([text("/usr/bin is here"), text("role")]),
        json!([text("please /review"), text("role")]),
        json!([text("/"), text("role")]),
        json!([link_to("file:///w/a.rs"), text("/review")]),
    ] {
        assert_eq!(arranged(prompt.clone()), (Arranged::Unchanged, prompt));
    }
}

#[test]
fn a_command_of_the_adapter_goes_alone() {
    for command in [
        "/plugin",
        "/plugin install x",
        "/plugins list",
        "/marketplace list",
        "/remote-control off",
        "/usage",
        "/mcp",
        "/mcp reconnect srv",
    ] {
        assert_eq!(
            arranged(json!([text(command), text("role")])),
            (Arranged::Alone, json!([text(command)])),
            "{command}"
        );
    }
    for command in ["/usage of this", "/mcp other"] {
        assert_eq!(
            arranged(json!([text(command), text("role")])).0,
            Arranged::Moved,
            "{command}"
        );
    }
}

/// The adapter skips U+FEFF before a command too.
#[test]
fn a_command_of_the_adapter_goes_alone_after_any_white_space_it_skips() {
    for command in ["\u{feff}/plugin install x", "\u{feff} /usage\u{feff}"] {
        let bare = command.trim_start_matches(['\u{feff}', ' ']);
        assert_eq!(
            arranged(json!([text(command), text("role")])),
            (Arranged::Alone, json!([text(bare)])),
            "{command:?}"
        );
    }
}

#[test]
fn a_users_own_command_of_that_name_keeps_its_context() {
    let mut content = blocks(json!([text("/plugin"), text("role")]));
    assert_eq!(
        arrange(&mut content, |_| Some("Mine (project)")),
        Arranged::Moved
    );
    let mut content = blocks(json!([text("/plugins"), text("role")]));
    let own = |name: &str| (name == "plugin").then_some("Mine (project)");
    assert_eq!(arrange(&mut content, own), Arranged::Unchanged);
}

#[test]
fn an_embedded_file_is_written_out_before_the_command() {
    let file =
        json!({ "type": "resource", "resource": { "uri": "file:///w/a.rs", "text": "fn a() {}" } });
    assert_eq!(
        arranged(json!([text("/review"), file, text("role")])).1,
        json!([
            text("[@a.rs](file:///w/a.rs)"),
            text("role"),
            text("\n<context ref=\"file:///w/a.rs\">\nfn a() {}\n</context>"),
            text("/review"),
        ])
    );
    assert_eq!(link("attachment:///a"), "attachment:///a");
}

#[test]
fn an_mcp_prompt_gets_the_name_claude_code_knows() {
    assert_eq!(
        arranged(json!([text("/mcp:srv:fix a b"), text("role")])).1,
        json!([text("role"), text("/srv:fix (MCP) a b")])
    );
    assert_eq!(
        mcp_command("/mcp:srv:fix").as_deref(),
        Some("/srv:fix (MCP)")
    );
    assert_eq!(mcp_command("/mcp::fix"), None);
}

fn claude_state(announces: bool) -> Mutex<DriverState> {
    let mut state = DriverState::new();
    state.claude().set_agent(true, announces);
    Mutex::new(state)
}

#[test]
fn another_agents_prompt_is_left_alone() {
    let mut state = DriverState::new();
    state.is_repeated_commands_update("s", &[AvailableCommand::new("review", "")]);
    let mut content = blocks(json!([text("/review"), text("role")]));
    assert_eq!(
        arrange_now(&mut state, "s", &mut content),
        Arranged::Unchanged
    );
}

#[tokio::test(start_paused = true)]
async fn a_prompt_right_after_setup_waits_for_the_commands() {
    let state = claude_state(true);
    let mut content = blocks(json!([text("/review"), text("role")]));
    let announce = async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        state
            .lock()
            .is_repeated_commands_update("s", &[AvailableCommand::new("review", "")]);
    };
    tokio::join!(arrange_prompt(&state, "s", &mut content), announce);
    assert_eq!(json!(content), json!([text("role"), text("/review")]));
}

#[tokio::test(start_paused = true)]
async fn a_session_that_lists_no_commands_is_waited_for_once() {
    let state = claude_state(true);
    for wait in [COMMANDS_WAIT, Duration::ZERO] {
        let mut content = blocks(json!([text("/review"), text("role")]));
        let start = tokio::time::Instant::now();
        arrange_prompt(&state, "s", &mut content).await;
        assert_eq!(start.elapsed().as_secs(), wait.as_secs());
        assert_eq!(json!(content), json!([text("/review"), text("role")]));
    }
}

#[test]
fn only_an_adapter_command_needs_a_turn_of_its_own() {
    let state = claude_state(false);
    let mut state = state.lock();
    let listed = [AvailableCommand::new(
        "plugin",
        "Manage Claude Code plugins",
    )];
    state.is_repeated_commands_update("s", &listed);
    assert!(needs_own_turn(
        &mut state,
        "s",
        &blocks(json!([text("/plugin")]))
    ));
    assert!(!needs_own_turn(
        &mut state,
        "s",
        &blocks(json!([text("hello")]))
    ));
    state.remove_session_root("s");
    assert!(!needs_own_turn(
        &mut state,
        "s",
        &blocks(json!([text("/plugin")]))
    ));
}
