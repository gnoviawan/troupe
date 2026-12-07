//! One CDP connection to a Chromium process.
//!
//! On Unix, CDP runs over the pipe Chromium opens for `--remote-debugging-pipe`:
//! the host writes requests to the child's fd 3 and reads replies and events
//! from its fd 4, each message one JSON object followed by a NUL byte. A reader
//! thread and a writer thread own the two pipe ends so no async task blocks on
//! the pipe.
//!
//! On Windows, CDP runs over a loopback WebSocket from
//! `--remote-debugging-port=0`, each message one WebSocket text frame.
//!
//! When the transport closes, every pending call fails with `NoReply` and the
//! event channel closes, which is how the owner learns that Chromium exited.

use std::collections::HashMap;
#[cfg(unix)]
use std::fs::File;
#[cfg(unix)]
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

#[cfg(windows)]
use futures_util::{SinkExt, StreamExt};
use parking_lot::Mutex;
use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot};
#[cfg(windows)]
use tokio_tungstenite::tungstenite::{protocol::WebSocketConfig, Message};

use super::launch::CdpEndpoint;
use super::super::cdp::CdpMethod;
use super::super::{EngineError, EngineErrorKind};
use crate::browser_automation::budgets::CDP_RESULT;

/// The largest message the host reads. A screenshot of a large viewport is
/// a few MB of base64; anything far past that is a broken peer.
const MAX_MESSAGE: u64 = 64 * 1024 * 1024;

/// One CDP event. `session` is the attached tab it came from, `None` for
/// the browser target itself.
#[derive(Debug, Clone)]
pub struct CdpEvent {
    pub session: Option<String>,
    pub method: String,
    pub params: Value,
}

type Reply = Result<Value, EngineErrorKind>;

/// `None` once the transport closed: later calls fail at once.
type Pending = Arc<Mutex<Option<HashMap<u64, oneshot::Sender<Reply>>>>>;

enum Writer {
    #[cfg(unix)]
    Pipe(std::sync::mpsc::Sender<Vec<u8>>),
    #[cfg(windows)]
    WebSocket(mpsc::UnboundedSender<Vec<u8>>),
}

impl Writer {
    fn send(&self, bytes: Vec<u8>) -> bool {
        match self {
            #[cfg(unix)]
            Self::Pipe(tx) => tx.send(bytes).is_ok(),
            #[cfg(windows)]
            Self::WebSocket(tx) => tx.send(bytes).is_ok(),
        }
    }
}

pub struct Connection {
    writer: Writer,
    pending: Pending,
    next_id: AtomicU64,
}

impl Connection {
    /// Start the CDP transport loops for `endpoint`.
    /// Events go to `events` until the connection closes.
    pub async fn start(
        endpoint: CdpEndpoint,
        events: mpsc::UnboundedSender<CdpEvent>,
    ) -> std::io::Result<Self> {
        let pending: Pending = Arc::new(Mutex::new(Some(HashMap::new())));
        match endpoint {
            #[cfg(unix)]
            CdpEndpoint::Pipe { read, write } => {
                let (writer, outgoing) = std::sync::mpsc::channel::<Vec<u8>>();
                std::thread::Builder::new()
                    .name("chromium-cdp-write".into())
                    .spawn(move || write_loop(write, &outgoing))?;
                let reader_pending = pending.clone();
                std::thread::Builder::new()
                    .name("chromium-cdp-read".into())
                    .spawn(move || read_loop(read, &reader_pending, &events))?;
                Ok(Self {
                    writer: Writer::Pipe(writer),
                    pending,
                    next_id: AtomicU64::new(1),
                })
            }
            #[cfg(windows)]
            CdpEndpoint::WebSocket { url } => {
                let cap = usize::try_from(MAX_MESSAGE).unwrap_or(usize::MAX);
                let config = WebSocketConfig::default()
                    .max_message_size(Some(cap))
                    .max_frame_size(Some(cap));
                let (stream, _) =
                    tokio_tungstenite::connect_async_with_config(url, Some(config), true)
                        .await
                        .map_err(std::io::Error::other)?;
                let (writer, outgoing) = mpsc::unbounded_channel::<Vec<u8>>();
                let reader_pending = pending.clone();
                tokio::spawn(ws_loop(stream, outgoing, reader_pending, events));
                Ok(Self {
                    writer: Writer::WebSocket(writer),
                    pending,
                    next_id: AtomicU64::new(1),
                })
            }
        }
    }

    /// Issue `method` on `session` (`None`: the browser) and wait for its
    /// reply. A protocol error is `Protocol`; it never carries the
    /// engine's message, which can quote page content.
    pub async fn call(
        &self,
        session: Option<&str>,
        method: CdpMethod,
        params: Value,
    ) -> Result<Value, EngineError> {
        self.call_within(session, method, params, CDP_RESULT).await
    }

    /// [`Connection::call`] with its own reply budget.
    pub async fn call_within(
        &self,
        session: Option<&str>,
        method: CdpMethod,
        params: Value,
        budget: Duration,
    ) -> Result<Value, EngineError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        match self.pending.lock().as_mut() {
            Some(map) => map.insert(id, tx),
            None => return Err(EngineError::new(EngineErrorKind::Dispatch)),
        };
        let mut message = json!({ "id": id, "method": method.as_str(), "params": params });
        if let Some(session) = session {
            message["sessionId"] = Value::String(session.to_string());
        }
        let sent = serde_json::to_vec(&message)
            .ok()
            .is_some_and(|bytes| self.writer.send(bytes));
        if !sent {
            self.forget(id);
            return Err(EngineError::new(EngineErrorKind::Dispatch));
        }
        match tokio::time::timeout(budget, rx).await {
            Err(_) => {
                self.forget(id);
                Err(EngineError::new(EngineErrorKind::Timeout))
            }
            Ok(Err(_)) => Err(EngineError::new(EngineErrorKind::NoReply)),
            Ok(Ok(reply)) => reply.map_err(EngineError::new),
        }
    }

    /// Whether the connection is still open.
    pub fn is_open(&self) -> bool {
        self.pending.lock().is_some()
    }

    fn forget(&self, id: u64) {
        if let Some(map) = self.pending.lock().as_mut() {
            map.remove(&id);
        }
    }
}

#[cfg(unix)]
fn write_loop(mut pipe: File, outgoing: &std::sync::mpsc::Receiver<Vec<u8>>) {
    while let Ok(mut message) = outgoing.recv() {
        message.push(0);
        if pipe
            .write_all(&message)
            .and_then(|()| pipe.flush())
            .is_err()
        {
            log::warn!("[chromium] CDP pipe write failed; the browser is gone");
            return;
        }
    }
}

#[cfg(unix)]
fn read_loop(pipe: File, pending: &Pending, events: &mpsc::UnboundedSender<CdpEvent>) {
    let mut reader = BufReader::new(pipe);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        let read = reader.by_ref().take(MAX_MESSAGE).read_until(0, &mut buf);
        match read {
            Ok(0) => break,
            Ok(_) if buf.last() != Some(&0) => {
                log::warn!("[chromium] CDP message over {MAX_MESSAGE} bytes or truncated; closing the pipe");
                break;
            }
            Ok(_) => {
                buf.pop();
                route(&buf, pending, events);
            }
            Err(_) => break,
        }
    }
    // Dropping every sender fails each waiting call with `NoReply`.
    pending.lock().take();
}

#[cfg(windows)]
async fn ws_loop(
    mut stream: tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
    mut outgoing: mpsc::UnboundedReceiver<Vec<u8>>,
    pending: Pending,
    events: mpsc::UnboundedSender<CdpEvent>,
) {
    loop {
        tokio::select! {
            outgoing_msg = outgoing.recv() => {
                let Some(bytes) = outgoing_msg else {
                    let _ = stream.close(None).await;
                    break;
                };
                let Ok(text) = String::from_utf8(bytes) else {
                    log::warn!("[chromium] non-UTF-8 CDP message dropped");
                    continue;
                };
                if stream.send(Message::text(text)).await.is_err() {
                    log::warn!("[chromium] CDP WebSocket write failed; the browser is gone");
                    break;
                }
            }
            incoming = stream.next() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => route(text.as_bytes(), &pending, &events),
                    Some(Ok(Message::Ping(_))) => {
                        // tungstenite queues the Pong on Ping receipt; flush writes it out.
                        if stream.flush().await.is_err() {
                            log::warn!("[chromium] CDP WebSocket flush failed; the browser is gone");
                            break;
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(Message::Pong(_) | Message::Binary(_) | Message::Frame(_))) => {}
                    Some(Err(e)) => {
                        log::warn!("[chromium] CDP WebSocket read failed: {e}");
                        break;
                    }
                }
            }
        }
    }
    // Dropping every sender fails each waiting call with `NoReply`.
    pending.lock().take();
}

fn route(message: &[u8], pending: &Pending, events: &mpsc::UnboundedSender<CdpEvent>) {
    let Ok(mut value) = serde_json::from_slice::<Value>(message) else {
        log::warn!("[chromium] unparseable CDP message dropped");
        return;
    };
    if let Some(id) = value.get("id").and_then(Value::as_u64) {
        let reply = if value.get("result").is_some() {
            Ok(value["result"].take())
        } else if value.get("error").is_some() {
            Err(EngineErrorKind::Protocol)
        } else {
            Err(EngineErrorKind::Malformed)
        };
        let waiter = pending.lock().as_mut().and_then(|map| map.remove(&id));
        if let Some(waiter) = waiter {
            let _ = waiter.send(reply);
        }
        return;
    }
    let Some(method) = value
        .get("method")
        .and_then(Value::as_str)
        .map(str::to_string)
    else {
        return;
    };
    let session = value
        .get("sessionId")
        .and_then(Value::as_str)
        .map(str::to_string);
    let params = value
        .get_mut("params")
        .map(Value::take)
        .unwrap_or(Value::Null);
    let _ = events.send(CdpEvent {
        session,
        method,
        params,
    });
}
