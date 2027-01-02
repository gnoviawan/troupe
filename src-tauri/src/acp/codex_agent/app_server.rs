//! A few requests to a short-lived `codex app-server`, for launch preparation.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStdin, ChildStdout, Command};

const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// Where and how to start the probe.
pub(super) struct ProbeTarget<'a> {
    pub(super) home: &'a Path,
    pub(super) codex_bin: Option<&'a str>,
    pub(super) project_path: Option<&'a str>,
}

/// Start `codex app-server` with `overrides`, send one request and stop.
/// `None` when Codex cannot start, refuses the request or takes too long.
/// Neither the request nor the reply is logged.
pub(super) async fn request(
    target: &ProbeTarget<'_>,
    overrides: &[String],
    method: &str,
    params: Value,
) -> Option<Value> {
    requests(target, overrides, vec![(method, params)])
        .await?
        .pop()
}

/// [`request`] for several requests in one process. Any failure fails all.
pub(super) async fn requests(
    target: &ProbeTarget<'_>,
    overrides: &[String],
    calls: Vec<(&str, Value)>,
) -> Option<Vec<Value>> {
    let method = calls.first()?.0;
    let mut args = vec!["app-server"];
    args.extend(overrides.iter().map(String::as_str));
    let mut command: Command = crate::acp::commands::codex_command(
        &args,
        Some(target.home.to_str()?.to_string()),
        target.codex_bin,
        target.project_path,
    );
    command
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            log::info!(
                "[acp-codex] {method} probe could not start ({:?})",
                error.kind()
            );
            return None;
        }
    };
    let result = match (child.stdin.take(), child.stdout.take()) {
        (Some(mut stdin), Some(stdout)) => {
            let mut reader = BufReader::new(stdout);
            tokio::time::timeout(PROBE_TIMEOUT, exchange(&mut stdin, &mut reader, calls))
                .await
                .unwrap_or_else(|_| {
                    log::warn!("[acp-codex] {method} probe timed out");
                    None
                })
        }
        _ => None,
    };
    let _ = child.kill().await;
    result
}

async fn exchange(
    stdin: &mut ChildStdin,
    reader: &mut BufReader<ChildStdout>,
    calls: Vec<(&str, Value)>,
) -> Option<Vec<Value>> {
    let initialize = json!({
        "id": 1,
        "method": "initialize",
        "params": {
            "clientInfo": { "name": "troupe", "title": "Troupe", "version": "0.0.0" },
            "capabilities": { "experimentalApi": true }
        }
    });
    send(stdin, &initialize).await?;
    reply(reader, 1, "initialize").await?;
    send(stdin, &json!({ "method": "initialized" })).await?;
    let mut results = Vec::with_capacity(calls.len());
    for (id, (method, params)) in (2..).zip(calls) {
        send(
            stdin,
            &json!({ "id": id, "method": method, "params": params }),
        )
        .await?;
        results.push(reply(reader, id, method).await?);
    }
    Some(results)
}

async fn send(stdin: &mut ChildStdin, message: &Value) -> Option<()> {
    let mut line = message.to_string();
    line.push('\n');
    stdin.write_all(line.as_bytes()).await.ok()?;
    stdin.flush().await.ok()
}

/// The result of request `id`, skipping notifications.
async fn reply(reader: &mut BufReader<ChildStdout>, id: i64, method: &str) -> Option<Value> {
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line).await.ok()? == 0 {
            log::warn!("[acp-codex] {method} probe ended without a reply");
            return None;
        }
        let mut message: Value = serde_json::from_str(line.trim()).ok()?;
        // A server request can reuse the id; it has a method.
        if message.get("id").and_then(Value::as_i64) != Some(id) || message.get("method").is_some()
        {
            continue;
        }
        if let Some(error) = message.get("error") {
            let code = error.get("code").and_then(Value::as_i64).unwrap_or(0);
            log::warn!("[acp-codex] {method} probe failed with code {code}");
            return None;
        }
        return message.get_mut("result").map(Value::take);
    }
}
