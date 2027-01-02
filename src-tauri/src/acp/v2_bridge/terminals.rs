//! Commands the agent shows. v2 gives each its own id and sends base64 bytes;
//! in v1 the output travels in the `_meta` of the tool call that ran it.

use std::collections::HashMap;

use base64::Engine as _;
use serde_json::{json, Value};

use super::Object;

/// The clients keep this much of an output.
const KEPT_BYTES: usize = 64 * 1024;

/// A snapshot at least this long is not in a later one by chance.
const TAIL_BYTES: usize = 1024;

#[derive(Debug, Default)]
pub(super) struct Terminals(HashMap<String, Terminal>);

#[derive(Debug, Default)]
struct Terminal {
    /// The tool call that shows it. Its updates can come first.
    tool_call: Option<String>,
    cwd: Option<String>,
    decoder: Decoder,
    /// The start of what the agent sent so far, to tell a longer snapshot
    /// from a new one.
    head: Vec<u8>,
    sent: usize,
    /// Output no tool call shows yet.
    waiting: String,
    exit: Option<Value>,
}

impl Terminals {
    /// A tool call shows terminal `id`. Its `_meta`, and the one after it, when
    /// this is the first time.
    pub(super) fn show(&mut self, id: &str, tool_call: &str) -> Option<(Object, Option<Object>)> {
        let terminal = self.0.entry(id.to_owned()).or_default();
        if terminal.tool_call.is_some() {
            return None;
        }
        terminal.tool_call = Some(tool_call.to_owned());
        let mut info = json!({ "terminal_id": id });
        if let Some(cwd) = &terminal.cwd {
            info["cwd"] = json!(cwd);
        }
        let output = std::mem::take(&mut terminal.waiting);
        let exit = terminal.exit.clone();
        let mut first = Object::new();
        first.insert("terminal_info".to_owned(), info);
        Some((first, meta(id, output, exit)))
    }

    /// A `terminal_update`: the tool call it belongs to and its new `_meta`.
    pub(super) fn update(&mut self, update: &Object) -> Option<(String, Object)> {
        let id = update.get("terminalId")?.as_str()?;
        let terminal = self.0.entry(id.to_owned()).or_default();
        if let Some(cwd) = update.get("cwd").and_then(Value::as_str) {
            terminal.cwd = Some(cwd.to_owned());
        }
        let mut output = match update.get("output") {
            Some(Value::Object(output)) => terminal.replace(&decode(output.get("data")?)?),
            _ => String::new(),
        };
        let exit = update
            .get("exitStatus")
            .filter(|exit| exit.is_object() && terminal.exit.as_ref() != Some(exit))
            .cloned();
        if exit.is_some() {
            output.push_str(&terminal.decoder.finish());
            terminal.head.truncate(TAIL_BYTES);
            terminal.head.shrink_to_fit();
            terminal.exit.clone_from(&exit);
        }
        terminal.tell(id, output, exit)
    }

    /// A `terminal_output_chunk`.
    pub(super) fn append(&mut self, update: &Object) -> Option<(String, Object)> {
        let id = update.get("terminalId")?.as_str()?;
        let bytes = decode(update.get("data")?)?;
        let terminal = self.0.entry(id.to_owned()).or_default();
        let output = terminal.take(&bytes);
        terminal.tell(id, output, None)
    }
}

impl Terminal {
    fn take(&mut self, bytes: &[u8]) -> String {
        let room = KEPT_BYTES.saturating_sub(self.head.len());
        // Past the start, or after the end, only the count matters.
        if self.sent == self.head.len() {
            self.head.extend_from_slice(&bytes[..bytes.len().min(room)]);
        }
        self.sent += bytes.len();
        self.decoder.push(bytes)
    }

    /// The agent sent the whole output again. v1 can only add to what is
    /// shown, so text that is not more of the same follows on a new line.
    fn replace(&mut self, bytes: &[u8]) -> String {
        if self.head.starts_with(bytes) {
            return String::new();
        }
        if bytes.len() >= self.sent && bytes.starts_with(&self.head) {
            return self.take(&bytes[self.sent..]);
        }
        if let Some(new) = self.after_tail(bytes) {
            let output = self.decoder.push(&bytes[new..]);
            self.head = bytes[..bytes.len().min(KEPT_BYTES)].to_vec();
            self.sent = bytes.len();
            return output;
        }
        let rest = self.decoder.finish();
        self.head = Vec::new();
        self.sent = 0;
        format!("{rest}\n{}", self.take(bytes))
    }

    /// Where `bytes` goes on after the snapshot sent before, when that was
    /// only the end of the output: Claude sends the last 8 KiB of a command
    /// that writes fast, and the whole output once it is over.
    fn after_tail(&self, bytes: &[u8]) -> Option<usize> {
        // Its first character may be cut.
        let cut = self
            .head
            .chunks(3)
            .take_while(|part| *part == "\u{fffd}".as_bytes())
            .count()
            * 3;
        let tail = &self.head[cut..];
        if tail.len() < TAIL_BYTES {
            return None;
        }
        // Output that repeats itself can match twice. The first match may show
        // some of it again, a later one could leave some out.
        let end = memchr::memmem::find(bytes, tail)? + self.sent - cut;
        (end <= bytes.len()).then_some(end)
    }

    fn tell(&mut self, id: &str, output: String, exit: Option<Value>) -> Option<(String, Object)> {
        let Some(tool_call) = self.tool_call.clone() else {
            let room = KEPT_BYTES.saturating_sub(self.waiting.len());
            self.waiting.extend(output.chars().take(room));
            return None;
        };
        Some((tool_call, meta(id, output, exit)?))
    }
}

/// The `_meta` the v1 adapters send for output and for the end of a command.
fn meta(id: &str, output: String, exit: Option<Value>) -> Option<Object> {
    let mut meta = Object::new();
    if !output.is_empty() {
        let delta = json!({ "terminal_id": id, "data": output });
        meta.insert("terminal_output_delta".to_owned(), delta);
    }
    if let Some(exit) = exit {
        let exit = json!({
            "terminal_id": id,
            "exit_code": exit["exitCode"],
            "signal": exit["signal"],
        });
        meta.insert("terminal_exit".to_owned(), exit);
    }
    (!meta.is_empty()).then_some(meta)
}

fn decode(data: &Value) -> Option<Vec<u8>> {
    let decoded = base64::engine::general_purpose::STANDARD.decode(data.as_str()?);
    if decoded.is_err() {
        log::debug!("[acp-v2] terminal output that is not base64 dropped");
    }
    decoded.ok()
}

/// Terminal bytes to the text v1 carries: UTF-8 cut anywhere, `\n` for `\r\n`.
#[derive(Debug, Default)]
struct Decoder {
    /// The start of a character, or a `\r` whose `\n` may still come.
    left: Vec<u8>,
}

impl Decoder {
    fn push(&mut self, bytes: &[u8]) -> String {
        let mut all = std::mem::take(&mut self.left);
        all.extend_from_slice(bytes);
        let cut = match std::str::from_utf8(&all) {
            Ok(_) => all.len(),
            Err(error) if error.error_len().is_none() => error.valid_up_to(),
            // Broken bytes, and maybe a cut character after them.
            Err(_) => all.len() - unfinished(&all),
        };
        let cut = if all[..cut].ends_with(b"\r") {
            cut - 1
        } else {
            cut
        };
        self.left = all.split_off(cut);
        String::from_utf8_lossy(&all).replace("\r\n", "\n")
    }

    fn finish(&mut self) -> String {
        String::from_utf8_lossy(&std::mem::take(&mut self.left)).into_owned()
    }
}

/// How many bytes at the end of `bytes` start a character they do not finish.
fn unfinished(bytes: &[u8]) -> usize {
    (1..=bytes.len().min(3))
        .find(|len| {
            let tail = &bytes[bytes.len() - len..];
            std::str::from_utf8(tail)
                .is_err_and(|error| error.valid_up_to() == 0 && error.error_len().is_none())
        })
        .unwrap_or(0)
}
