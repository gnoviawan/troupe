//! Offers v2 to an agent process, and puts a [`Bridge`] on its lines.

use std::pin::Pin;
use std::sync::Arc;
use std::task::Poll;
use std::time::Duration;

use futures::{Sink, SinkExt as _, Stream, StreamExt as _};
use parking_lot::Mutex;
use serde_json::{json, Value};

use super::Bridge;
use crate::acp::config::{resolve_runtime_executable, runtime_resolution_path};

pub(crate) type Lines = Pin<Box<dyn Stream<Item = std::io::Result<String>> + Send>>;
pub(crate) type LineSink = Pin<Box<dyn Sink<String, Error = std::io::Error> + Send>>;

const OFFER_ID: &str = "troupe-acp-v2-offer";

/// Try v2 before the host's own `initialize` goes out.
pub(crate) struct Offer {
    /// The v1 `initialize` params of the host.
    pub(crate) initialize: Value,
    /// How long the agent may take to answer.
    pub(crate) limit: Duration,
}

/// An agent that took v2, and what it sent before it answered.
pub(crate) struct Taken {
    bridge: Bridge,
    early: Vec<Value>,
}

/// Send the offer and read the answer. An error says why the agent stays on
/// v1: it must then start again, as it may have taken the offer half.
pub(crate) async fn offer(
    offer: &Offer,
    outgoing: &mut LineSink,
    incoming: &mut Lines,
) -> Result<Taken, String> {
    let request = json!({
        "jsonrpc": "2.0",
        "id": OFFER_ID,
        "method": "initialize",
        "params": Bridge::offer(&offer.initialize),
    });
    let talk = async {
        outgoing
            .send(request.to_string())
            .await
            .map_err(|error| format!("its input is closed: {}", error.kind()))?;
        let mut early = Vec::new();
        while let Some(line) = incoming.next().await {
            let line = line.map_err(|error| format!("its output broke: {}", error.kind()))?;
            let Ok(message) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if message["id"] != OFFER_ID || message["method"].is_string() {
                early.push(message);
                continue;
            }
            if let Some(error) = message.get("error").filter(|error| !error.is_null()) {
                return Err(format!("it answered error {}", error["code"]));
            }
            let bridge = Bridge::for_agent(&message["result"], find_program).ok_or_else(|| {
                format!(
                    "it answered protocol {}",
                    message["result"]["protocolVersion"]
                )
            })?;
            return Ok(Taken { bridge, early });
        }
        Err("it closed its output".to_owned())
    };
    tokio::time::timeout(offer.limit, talk)
        .await
        .unwrap_or_else(|_| Err(format!("no answer in {:?}", offer.limit)))
}

fn find_program(name: &str) -> Option<std::path::PathBuf> {
    resolve_runtime_executable(name, &runtime_resolution_path())
}

/// The agent's lines as a v1 connection reads and writes them.
pub(crate) fn bridged(taken: Taken, outgoing: LineSink, mut incoming: Lines) -> (LineSink, Lines) {
    let Taken { mut bridge, early } = taken;
    let (to_host, mut ready) = futures::channel::mpsc::unbounded::<String>();
    for message in early {
        pass_on(&to_host, bridge.agent_says(message));
    }
    let bridge = Arc::new(Mutex::new(bridge));

    let (sink_bridge, sink_to_host) = (bridge.clone(), to_host.clone());
    let outgoing = futures::sink::unfold(outgoing, move |mut outgoing, line: String| {
        let lines = match serde_json::from_str(&line) {
            Ok(message) => {
                let out = sink_bridge.lock().host_says(message);
                pass_on(&sink_to_host, out.to_host);
                out.to_agent.iter().map(Value::to_string).collect()
            }
            Err(_) => vec![line],
        };
        async move {
            for line in lines {
                outgoing.send(line).await?;
            }
            Ok::<_, std::io::Error>(outgoing)
        }
    });

    let incoming = futures::stream::poll_fn(move |cx| loop {
        if let Poll::Ready(Some(line)) = ready.poll_next_unpin(cx) {
            return Poll::Ready(Some(Ok(line)));
        }
        match incoming.poll_next_unpin(cx) {
            Poll::Ready(Some(Ok(line))) => match serde_json::from_str(&line) {
                Ok(message) => pass_on(&to_host, bridge.lock().agent_says(message)),
                Err(_) => return Poll::Ready(Some(Ok(line))),
            },
            other => return other,
        }
    });
    (Box::pin(outgoing), Box::pin(incoming))
}

fn pass_on(to_host: &futures::channel::mpsc::UnboundedSender<String>, messages: Vec<Value>) {
    for message in messages {
        // The host stopped reading: the connection is on its way out.
        drop(to_host.unbounded_send(message.to_string()));
    }
}
