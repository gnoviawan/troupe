//! A filter on the lines of the plain connection (`acp::vendor::claude`).
//! The connection itself stays as it is.

use std::collections::VecDeque;
use std::pin::Pin;
use std::sync::Arc;
use std::task::Poll;

use parking_lot::Mutex;

use crate::acp::vendor::claude::{Claude, Lines};

pub(super) type Filter = Arc<Mutex<Claude>>;
type Incoming = Pin<Box<dyn futures::Stream<Item = std::io::Result<String>> + Send>>;

/// Put `filter` on both directions of a connection.
pub(super) fn wrap(
    filter: Option<Filter>,
    sink: crate::acp::v2_bridge::wire::LineSink,
    lines: Incoming,
) -> (crate::acp::v2_bridge::wire::LineSink, Incoming) {
    use futures::SinkExt as _;
    let Some(filter) = filter else {
        return (sink, lines);
    };
    let out = filter.clone();
    let sink = sink.with(move |line: String| {
        std::future::ready(Ok::<_, std::io::Error>(outgoing(Some(&out), line)))
    });
    (Box::pin(sink), incoming(Some(filter), lines))
}

pub(super) fn outgoing(filter: Option<&Filter>, line: String) -> String {
    match filter {
        Some(filter) => filter.lock().host_sent(line),
        None => line,
    }
}

pub(super) fn incoming(filter: Option<Filter>, mut lines: Incoming) -> Incoming {
    let Some(filter) = filter else {
        return lines;
    };
    let mut ready: VecDeque<String> = VecDeque::new();
    Box::pin(futures::stream::poll_fn(move |cx| loop {
        if let Some(line) = ready.pop_front() {
            return Poll::Ready(Some(Ok(line)));
        }
        match lines.as_mut().poll_next(cx) {
            Poll::Ready(Some(Ok(line))) => match filter.lock().agent_sent(line) {
                Lines::Same(line) => return Poll::Ready(Some(Ok(line))),
                Lines::Changed(changed) => ready.extend(changed),
            },
            other => return other,
        }
    }))
}
