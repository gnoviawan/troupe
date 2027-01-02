//! A vendor adapter (`acp::vendor`) on the lines of the plain connection, in
//! front of the ACP v2 bridge. Only for an adapter that rewrites each frame in
//! place (`Vendor::takes_v2`).

use std::sync::Arc;

use futures::{SinkExt as _, StreamExt as _};
use parking_lot::Mutex;
use serde_json::Value;

use crate::acp::v2_bridge::wire::{LineSink, Lines};
use crate::acp::vendor::{Adapter, Out};

pub(super) fn layered(adapter: Adapter, outgoing: LineSink, incoming: Lines) -> (LineSink, Lines) {
    let adapter = Arc::new(Mutex::new(adapter));
    let sending = adapter.clone();
    let outgoing = outgoing.with(move |line: String| {
        let line = rewrite(
            line,
            |frame| sending.lock().host_sent(frame),
            |out| out.agent,
        );
        std::future::ready(Ok::<_, std::io::Error>(line))
    });
    let incoming = incoming.map(move |line| {
        line.map(|line| {
            rewrite(
                line,
                |frame| adapter.lock().agent_sent(frame),
                |out| out.host,
            )
        })
    });
    (Box::pin(outgoing), Box::pin(incoming))
}

fn rewrite(
    line: String,
    adapt: impl FnOnce(Value) -> Out,
    frames: impl FnOnce(Out) -> Vec<Value>,
) -> String {
    match serde_json::from_str::<Value>(&line) {
        Ok(frame) if frame.is_object() => {
            frames(adapt(frame)).first().map_or(line, Value::to_string)
        }
        _ => line,
    }
}
