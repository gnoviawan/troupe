//! Reads an agent's stderr: bounded lines for the debug callback, and a
//! bounded tail for exit reporting.

use std::collections::VecDeque;

use agent_client_protocol::LineDirection;

use super::DebugCallback;

const STDERR_CAPTURE_LIMIT: usize = 64 * 1024;
const STDERR_READ_BUFFER_SIZE: usize = 8 * 1024;
const STDERR_LINE_TRUNCATION_MARKER: &str = "… [stderr line truncated]";

#[derive(Default)]
struct StderrTail {
    bytes: VecDeque<u8>,
    truncated: bool,
}

impl StderrTail {
    fn push(&mut self, bytes: &[u8]) {
        self.bytes.extend(bytes.iter().copied());
        let overflow = self.bytes.len().saturating_sub(STDERR_CAPTURE_LIMIT);
        if overflow > 0 {
            self.truncated = true;
            drop(self.bytes.drain(..overflow));
        }
    }

    fn into_string(mut self) -> String {
        let stderr = String::from_utf8_lossy(self.bytes.make_contiguous()).into_owned();
        if self.truncated {
            format!("[stderr truncated; showing last {STDERR_CAPTURE_LIMIT} bytes]\n{stderr}")
        } else {
            stderr
        }
    }
}

/// Splits stderr bytes into bounded lines (`\n` or `\r\n`) for the debug
/// callback.
#[derive(Default)]
struct StderrDebugLines {
    current: Vec<u8>,
    truncated: bool,
}

impl StderrDebugLines {
    fn push(&mut self, bytes: &[u8], callback: &DebugCallback) {
        for &byte in bytes {
            if byte == b'\n' {
                self.emit(callback);
            } else if self.current.len() < STDERR_CAPTURE_LIMIT {
                self.current.push(byte);
            } else {
                self.truncated = true;
            }
        }
    }

    fn finish(&mut self, callback: &DebugCallback) {
        if !self.current.is_empty() || self.truncated {
            self.emit(callback);
        }
    }

    fn emit(&mut self, callback: &DebugCallback) {
        if self.current.last() == Some(&b'\r') {
            self.current.pop();
        }
        let mut line = String::from_utf8_lossy(&self.current).into_owned();
        if self.truncated {
            line.push_str(STDERR_LINE_TRUNCATION_MARKER);
        }
        callback(&line, LineDirection::Stderr);
        self.current.clear();
        self.truncated = false;
    }
}

/// Read stderr to EOF, feeding the debug callback, and return the bounded
/// tail for exit reporting.
pub(super) async fn drain_stderr(
    mut stderr: impl futures::AsyncRead + Unpin,
    debug_callback: Option<DebugCallback>,
) -> String {
    use futures::AsyncReadExt as _;

    let mut tail = StderrTail::default();
    let mut lines = StderrDebugLines::default();
    let mut buffer = vec![0_u8; STDERR_READ_BUFFER_SIZE];
    loop {
        match stderr.read(&mut buffer).await {
            Ok(0) => break,
            Ok(read) => {
                tail.push(&buffer[..read]);
                if let Some(callback) = debug_callback.as_ref() {
                    lines.push(&buffer[..read], callback);
                }
            }
            Err(error) => {
                log::warn!("[acp] failed to read agent stderr; no longer capturing: {error}");
                break;
            }
        }
    }
    if let Some(callback) = debug_callback.as_ref() {
        lines.finish(callback);
    }
    tail.into_string()
}
