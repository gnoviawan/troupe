//! Troupe's HTTP routes: bearer auth, the `{ success, data }` body, and
//! `X-Command-Id` on ledgered mutations. [`parse_body`] is the contract; the
//! backends ([`crate::native::http_send`], [`crate::web::http_send`]) move
//! the bytes.

use serde::de::DeserializeOwned;
use serde_json::Value;

/// The header that carries a ledgered mutation's command id.
pub const COMMAND_ID_HEADER: &str = "X-Command-Id";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
    Delete,
}

impl Method {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Delete => "DELETE",
        }
    }
}

/// One HTTP request against the host. `Debug` redacts the body of a request that carries a
/// secret value (the automation secrets route).
#[derive(Clone, PartialEq)]
pub struct HttpRequest {
    pub method: Method,
    /// Starts with `/`.
    pub path: String,
    pub body: Option<Value>,
    pub command_id: Option<String>,
}

/// Paths whose request bodies carry secret values.
const SECRET_PATHS: &[&str] = &["/api/automation-secrets", "/host/project-secrets", MCP_CALL, FACTORY_KEY];

/// Saves the Factory API key the user typed.
const FACTORY_KEY: &str = "/acp/factory-key";

/// One MCP tool call for a chat card. Its arguments can hold what the user typed.
const MCP_CALL: &str = "/mcp-servers/call";

impl std::fmt::Debug for HttpRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let secret =
            self.body.is_some() && SECRET_PATHS.iter().any(|p| self.path.starts_with(p));
        let mut out = f.debug_struct("HttpRequest");
        out.field("method", &self.method).field("path", &self.path);
        if secret {
            out.field("body", &"<redacted>");
        } else {
            out.field("body", &self.body);
        }
        out.field("command_id", &self.command_id).finish()
    }
}

/// How long an ordinary request may take, in milliseconds.
pub const HTTP_BUDGET_MS: u64 = 30_000;

/// `POST /projects/ensure-repo` clones the repository before it answers, and the host gives a
/// clone 180 s: its reply gets the same 240 s React gives `projects.ensure_repo`.
pub const ENSURE_REPO_BUDGET_MS: u64 = 240_000;

/// The host gives an MCP tool 60 s, and then says so itself.
pub const MCP_CALL_BUDGET_MS: u64 = 70_000;

impl HttpRequest {
    #[must_use]
    pub fn get(path: &str) -> Self {
        Self {
            method: Method::Get,
            path: path.to_owned(),
            body: None,
            command_id: None,
        }
    }

    /// How long this request may take before it is given up, in milliseconds.
    #[must_use]
    pub fn budget_ms(&self) -> u64 {
        if self.method == Method::Post && self.path == "/projects/ensure-repo" {
            ENSURE_REPO_BUDGET_MS
        } else if self.path == MCP_CALL {
            MCP_CALL_BUDGET_MS
        } else {
            HTTP_BUDGET_MS
        }
    }

    /// Refuses to send a typed Factory API key to `base_url` over plain `http:`, except to this
    /// machine (React's `requireSecureTransport`).
    pub(crate) fn check_transport(&self, base_url: &str) -> Result<(), HttpError> {
        let secure = crate::relay_bearer::issuer_origin(base_url).is_some();
        if secure || self.path != FACTORY_KEY || self.body.is_none() {
            return Ok(());
        }
        Err(HttpError::Refused {
            status: 0,
            code: "INSECURE_TRANSPORT".to_owned(),
            message: "Connect to Troupe over HTTPS to send a Factory API key.".to_owned(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HttpError {
    /// No answer, or an answer that is not a Troupe body.
    Network(String),
    /// The host refused with its own code (`UNAUTHORIZED`, `NOT_FOUND`, ...).
    Refused {
        status: u16,
        code: String,
        message: String,
    },
    /// A resend whose first run is still going.
    InProgress,
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Network(detail) => write!(f, "network error: {detail}"),
            Self::Refused {
                status,
                code,
                message,
            } => write!(f, "{code} (HTTP {status}): {message}"),
            Self::InProgress => f.write_str("the first run of this command is still going"),
        }
    }
}

impl std::error::Error for HttpError {}

/// Read a response body. A failure body keeps the host's code on any status;
/// a 2xx without a readable body is a network error. A unit reply has no
/// `data` and reads as `Value::Null`.
pub fn parse_body(status: u16, body: &[u8]) -> Result<Value, HttpError> {
    let ok = (200..300).contains(&status);
    let Ok(parsed) = serde_json::from_slice::<Value>(body) else {
        return Err(HttpError::Network(if ok {
            "invalid JSON body".into()
        } else {
            format!("HTTP {status}")
        }));
    };
    match parsed.get("success").and_then(Value::as_bool) {
        Some(false) => {
            let code = parsed.get("code").and_then(Value::as_str);
            let message = parsed.get("error").and_then(Value::as_str);
            match (code, message) {
                (Some(code), Some(message)) => Err(HttpError::Refused {
                    status,
                    code: code.to_owned(),
                    message: message.to_owned(),
                }),
                _ => Err(HttpError::Network(format!("HTTP {status}"))),
            }
        }
        Some(true) if ok => {
            if parsed.get("receipt").and_then(Value::as_str) == Some("in_progress") {
                return Err(HttpError::InProgress);
            }
            Ok(parsed.get("data").cloned().unwrap_or(Value::Null))
        }
        _ => Err(HttpError::Network(format!(
            "HTTP {status}: not a Troupe body"
        ))),
    }
}

/// A raw route's failure: the host's refusal, else the status.
fn raw_failure(status: u16, body: &[u8]) -> HttpError {
    match parse_body(status, body) {
        Err(error) => error,
        Ok(_) => HttpError::Network(format!("HTTP {status}")),
    }
}

/// Read a raw route's reply (`/fs/raw`, the image proxy): the bytes on a 2xx.
pub fn raw_body(status: u16, body: Vec<u8>) -> Result<Vec<u8>, HttpError> {
    if (200..300).contains(&status) {
        Ok(body)
    } else {
        Err(raw_failure(status, &body))
    }
}

/// One `GET /fs/raw` byte window's reply, told apart by its status.
#[derive(Debug, PartialEq)]
pub enum RawWindow {
    /// 200: the whole file. A host that predates windows answers this to every window.
    Whole(Vec<u8>),
    /// 206: the bytes of the window asked for.
    Part(Vec<u8>),
    /// 416: the window starts at or past the end of the file.
    PastEnd,
}

/// Read a `GET /fs/raw` byte window's reply.
pub fn raw_window(status: u16, body: Vec<u8>) -> Result<RawWindow, HttpError> {
    match status {
        200 => Ok(RawWindow::Whole(body)),
        206 => Ok(RawWindow::Part(body)),
        416 => Ok(RawWindow::PastEnd),
        _ => Err(raw_failure(status, &body)),
    }
}

/// Decode a route's `data` into its type.
pub fn decode<T: DeserializeOwned>(data: Value) -> Result<T, HttpError> {
    serde_json::from_value(data).map_err(|e| HttpError::Network(format!("unexpected body: {e}")))
}

/// The bytes of a streamed `application/x-ndjson` reply, cut into JSON frames as they come.
/// A line that is not JSON is skipped.
#[derive(Debug, Default)]
pub struct NdjsonLines {
    buf: Vec<u8>,
}

impl NdjsonLines {
    /// The frames `chunk` completes.
    pub fn push(&mut self, chunk: &[u8]) -> Vec<Value> {
        self.buf.extend_from_slice(chunk);
        let mut out = Vec::new();
        while let Some(at) = self.buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=at).collect();
            out.extend(frame(&line));
        }
        out
    }

    /// The last frame when the body ends without a newline.
    pub fn finish(&mut self) -> Option<Value> {
        let rest = std::mem::take(&mut self.buf);
        frame(&rest)
    }
}

fn frame(line: &[u8]) -> Option<Value> {
    let text = std::str::from_utf8(line).ok()?.trim();
    if text.is_empty() {
        return None;
    }
    serde_json::from_str(text).ok()
}

/// A streamed reply's outcome: its `{type: "result", result}` frame read as a body.
#[must_use]
pub fn stream_result(frame: &Value) -> Option<Result<Value, HttpError>> {
    if frame.get("type").and_then(Value::as_str) != Some("result") {
        return None;
    }
    let result = frame.get("result")?;
    Some(parse_body(200, result.to_string().as_bytes()))
}

/// Whether a `Content-Type` is a streamed NDJSON reply.
#[must_use]
pub fn is_ndjson(content_type: &str) -> bool {
    content_type.trim_start().starts_with("application/x-ndjson")
}

/// One project of `GET /projects`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSummary {
    pub id: String,
    pub name: String,
    pub color: String,
    /// `None` when the project has no working directory.
    pub path: Option<String>,
    #[serde(default)]
    pub is_archived: bool,
    #[serde(default)]
    pub is_default: bool,
}

/// `GET /projects` data.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectList {
    pub projects: Vec<ProjectSummary>,
    pub default_project_id: Option<String>,
}

#[cfg(test)]
mod debug_tests {
    use super::*;

    #[test]
    fn ndjson_frames_split_across_chunks() {
        let mut lines = NdjsonLines::default();
        assert!(lines.push(b"{\"type\":\"prep").is_empty());
        let got = lines.push(b"aring\"}\n{\"type\":\"progress\",\"line\":\"a\"}\nnot json\n{\"type\":\"result\",");
        assert_eq!(got.len(), 2);
        assert_eq!(got[1]["line"], "a");
        assert!(lines.push(b"\"result\":{\"success\":true,\"data\":{\"path\":\"/w\"}}}").is_empty());
        let last = lines.finish().expect("the unterminated last frame");
        assert_eq!(stream_result(&last), Some(Ok(serde_json::json!({"path": "/w"}))));
        assert_eq!(stream_result(&got[0]), None);
        let refused = serde_json::json!({"type": "result", "result": {"success": false, "error": "e", "code": "BRANCH_EXISTS"}});
        assert!(matches!(stream_result(&refused), Some(Err(HttpError::Refused { code, .. })) if code == "BRANCH_EXISTS"));
        assert!(is_ndjson("application/x-ndjson"));
        assert!(!is_ndjson("application/json"));
    }

    #[test]
    fn a_secret_body_never_prints() {
        let write = HttpRequest {
            method: Method::Put,
            path: "/api/automation-secrets".to_owned(),
            body: Some(serde_json::json!({ "name": "K", "value": "hunter2" })),
            command_id: None,
        };
        let text = format!("{write:?}");
        assert!(!text.contains("hunter2"));
        assert!(text.contains("<redacted>"));
        let plain = HttpRequest {
            path: "/api/automations".to_owned(),
            ..write
        };
        assert!(format!("{plain:?}").contains("hunter2"));
    }
}
