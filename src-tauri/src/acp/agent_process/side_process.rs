//! An agent process the host talks to in plain JSON-RPC lines, for a short
//! exchange beside the agents that hold chats (`acp::session_fork`). It gets
//! the same launch and whole-tree teardown as those.

use std::pin::Pin;

use agent_client_protocol::v1::schema::McpServer;
use futures::StreamExt as _;
use serde_json::{json, Value};
use tokio_util::task::AbortOnDropHandle;

use super::{bounded_lines, drain_stderr, process, spare_null, write_line, SHUTDOWN_GRACE_PERIOD};

/// Why a request got no result.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SideError {
    /// The agent answered with an error.
    Refused { code: i64, message: String },
    /// The process ended or its output could not be read.
    Gone(String),
}

pub(crate) struct SideProcess {
    stdin: Option<process::Stdin>,
    stdout: Pin<Box<dyn futures::Stream<Item = std::io::Result<String>> + Send>>,
    guard: process::TreeGuard,
    _drain: AbortOnDropHandle<()>,
    next_id: u64,
}

impl SideProcess {
    pub(crate) fn spawn(server: &McpServer) -> Result<Self, String> {
        let (stdin, stdout, stderr, guard) = process::spawn(server).map_err(|e| e.to_string())?;
        let drain = tokio::spawn(async move {
            drain_stderr(stderr, None).await;
        });
        Ok(Self {
            stdin: Some(stdin),
            stdout: Box::pin(bounded_lines::bounded_lines(
                futures::io::BufReader::new(stdout),
                bounded_lines::MAX_AGENT_STDOUT_LINE_BYTES,
            )),
            guard,
            _drain: AbortOnDropHandle::new(drain),
            next_id: 0,
        })
    }

    async fn send(&mut self, frame: Value) -> Result<(), SideError> {
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| SideError::Gone("the agent takes no more input".into()))?;
        write_line(stdin, frame.to_string())
            .await
            .map_err(|error| SideError::Gone(error.to_string()))
    }

    /// Send one request and wait for its result. `notified` gets each
    /// notification that comes before it. Whatever the agent asks meanwhile
    /// is refused.
    pub(crate) async fn request(
        &mut self,
        method: &str,
        params: Value,
        mut notified: impl FnMut(&str, Value),
    ) -> Result<Value, SideError> {
        self.next_id += 1;
        let id = self.next_id;
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
            .await?;
        loop {
            let line = match self.stdout.next().await {
                Some(Ok(line)) => spare_null::without_spare_null(line),
                Some(Err(error)) => return Err(SideError::Gone(error.to_string())),
                None => return Err(SideError::Gone("the agent stopped".into())),
            };
            // A launcher may print a line of its own.
            let Ok(mut frame) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if let Some(asked) = frame
                .get("method")
                .and_then(Value::as_str)
                .map(str::to_owned)
            {
                let params = frame.get_mut("params").map(Value::take).unwrap_or_default();
                match frame.get("id").filter(|id| !id.is_null()) {
                    Some(theirs) => {
                        let refusal = refusal(theirs, &asked);
                        self.send(refusal).await?;
                    }
                    None => notified(&asked, params),
                }
                continue;
            }
            if frame.get("id").and_then(Value::as_u64) != Some(id) {
                continue;
            }
            if let Some(error) = frame.get("error").filter(|error| !error.is_null()) {
                return Err(SideError::Refused {
                    code: error.get("code").and_then(Value::as_i64).unwrap_or(0),
                    message: error
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                });
            }
            return Ok(frame.get_mut("result").map(Value::take).unwrap_or_default());
        }
    }

    /// Let the agent end by itself for a moment, then end its tree.
    pub(crate) async fn stop(mut self) {
        self.stdin = None;
        let _ = tokio::time::timeout(SHUTDOWN_GRACE_PERIOD, self.guard.wait()).await;
        self.guard.terminate();
    }
}

fn refusal(id: &Value, method: &str) -> Value {
    if method == "session/request_permission" {
        return json!({ "jsonrpc": "2.0", "id": id, "result": { "outcome": { "outcome": "cancelled" } } });
    }
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "Method not found" } })
}
