//! The host has its own types for a terminal request and for what a new terminal is started with.
//! They must read what the shared protocol describes: a field one side calls differently is
//! dropped without a word, and a terminal starts in the wrong folder or a command runs twice.

use proptest::prelude::*;
use proptest::test_runner::TestCaseError;
use troupe_protocol::terminal::{TerminalKind, TerminalSpawnOptions, WebTerminalRequest, WebTerminalRequestType};

use super::*;

/// A field that is not there, or one of `values`.
fn field(values: Vec<Value>) -> impl Strategy<Value = Option<Value>> {
    prop_oneof![1 => Just(None), 5 => prop::sample::select(values).prop_map(Some)]
}

/// Frames as clients send them, and frames with a field missing, wrong or unknown.
fn frame() -> impl Strategy<Value = Value> {
    let known = WebTerminalRequestType::ALL.iter().map(|kind| json!(kind.as_str()));
    let kinds = known.chain([json!("no_such_request"), json!(""), json!(3)]).collect();
    (
        field(vec![json!("r1"), json!("r1"), json!(""), json!("\u{1f600}\n"), json!(1), Value::Null]),
        field(kinds),
        field(vec![json!({ "terminalId": "t", "data": "ls\n" }), json!({}), json!([1]), json!("text"), Value::Null]),
        field(vec![json!("c1"), json!("c1"), json!(""), json!(7), Value::Null]),
        field(vec![json!("other")]),
    )
        .prop_map(|(id, kind, payload, command_id, unknown)| {
            let fields = [("id", id), ("type", kind), ("payload", payload), ("commandId", command_id), ("command_id", unknown)];
            Value::Object(fields.into_iter().filter_map(|(name, value)| Some((name.to_owned(), value?))).collect())
        })
}

fn text() -> impl Strategy<Value = Option<String>> {
    prop::option::of("[a-z/ \u{e9}\u{1f600}]{0,6}")
}

fn spawn_options() -> impl Strategy<Value = TerminalSpawnOptions> {
    let env = prop::option::of(prop::collection::btree_map("[A-Z]{1,3}", "[a-z=]{0,4}", 0..3));
    let kind = prop::option::of(prop::sample::select(TerminalKind::ALL));
    let args = prop::option::of(prop::collection::vec("[a-z -]{0,5}", 0..3));
    let size = (any::<Option<u16>>(), any::<Option<u16>>());
    (text(), text(), env, size, text(), args, kind, text()).prop_map(
        |(shell, cwd, env, (cols, rows), program, args, kind, project_id)| TerminalSpawnOptions {
            shell,
            cwd,
            env,
            cols,
            rows,
            program,
            args,
            kind,
            project_id,
            extra: Default::default(),
        },
    )
}

proptest! {
    #[test]
    fn the_host_reads_a_request_as_the_protocol_does(frame in frame()) {
        let text = frame.to_string();
        let host = serde_json::from_str::<Request>(&text);
        match serde_json::from_str::<WebTerminalRequest>(&text) {
            Ok(request) => {
                let host = host.map_err(|error| TestCaseError::fail(format!("refused {text}: {error}")))?;
                // By name, so that a new field has to be compared here too.
                let WebTerminalRequest { id, kind, payload, command_id } = request;
                prop_assert_eq!((host.id, host.type_.as_str()), (id, kind.as_str()));
                prop_assert_eq!((host.payload, host.command_id), (payload, command_id));
            }
            // The one difference: the host still reads a type it doesn't know, to answer that request by its id.
            Err(_) => {
                let unknown = frame["type"].as_str().is_some_and(|kind| WebTerminalRequestType::ALL.iter().all(|known| known.as_str() != kind));
                prop_assert!(host.is_err() || unknown, "taken: {}", text);
            }
        }
    }

    #[test]
    fn the_host_starts_a_terminal_with_what_the_client_asked_for(sent in spawn_options()) {
        let text = serde_json::to_string(&sent).unwrap();
        let host: SpawnOptions = serde_json::from_str(&text).unwrap();
        let TerminalSpawnOptions { shell, cwd, env, cols, rows, program, args, kind, project_id, extra: _ } = sent;
        prop_assert_eq!((host.shell, host.cwd, host.project_id), (shell, cwd, project_id));
        prop_assert_eq!((host.cols, host.rows), (cols, rows));
        prop_assert_eq!((host.program, host.args), (program, args));
        prop_assert_eq!(host.env, env.map(|env| env.into_iter().collect()));
        prop_assert_eq!(host.kind.as_deref(), kind.map(TerminalKind::as_str));
        prop_assert_eq!(host.command_id, None);
    }
}
