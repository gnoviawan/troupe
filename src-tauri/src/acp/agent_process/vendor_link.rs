//! The connection to an agent with a vendor adapter (`acp::vendor`). Unlike
//! the plain connection it can start the process again under the same client.

use std::pin::Pin;
use std::time::Duration;

use agent_client_protocol::v1::schema::McpServer;
use agent_client_protocol::{Client, ConnectTo, LineDirection, Role};
use futures::channel::mpsc;
use futures::{FutureExt as _, SinkExt as _, StreamExt as _};
use serde_json::Value;
use tokio_util::task::AbortOnDropHandle;

use super::{
    bounded_lines, drain_stderr, finish_child_exit, internal_error, process, spare_null,
    write_line, DebugCallback, ExitedChild, SHUTDOWN_GRACE_PERIOD,
};
use crate::acp::vendor::{Adapter, Out, Restart, Setup};

const LAST_WORDS: Duration = Duration::from_millis(200);

type Lines = Pin<Box<dyn futures::Stream<Item = std::io::Result<String>> + Send>>;

struct Child {
    /// Lines for the agent's stdin. A task of its own writes them, so a full
    /// pipe does not stop the reading of its stdout.
    stdin: Option<mpsc::UnboundedSender<String>>,
    _writer: AbortOnDropHandle<()>,
    /// Why the writer stopped.
    broken: futures::channel::oneshot::Receiver<std::io::Error>,
    /// When a failed write ends the connection, and why.
    give_up: Option<(tokio::time::Instant, String)>,
    stdout: Lines,
    guard: process::TreeGuard,
    stderr: futures::channel::oneshot::Receiver<String>,
    _drain: AbortOnDropHandle<()>,
}

fn spawn(
    server: &McpServer,
    debug: Option<DebugCallback>,
) -> Result<Child, agent_client_protocol::Error> {
    let (mut pipe, stdout, stderr, guard) = process::spawn(server)?;
    let (stdin, mut lines) = mpsc::unbounded::<String>();
    let (fail, broken) = futures::channel::oneshot::channel();
    let writer = tokio::spawn(async move {
        while let Some(line) = lines.next().await {
            if let Err(error) = write_line(&mut pipe, line).await {
                log::debug!("[acp-vendor] write to the agent failed: {error}");
                let _ = fail.send(error);
                return;
            }
        }
    });
    let (tx, rx) = futures::channel::oneshot::channel();
    let drain = tokio::spawn(async move {
        let _ = tx.send(drain_stderr(stderr, debug).await);
    });
    Ok(Child {
        stdin: Some(stdin),
        _writer: AbortOnDropHandle::new(writer),
        broken,
        give_up: None,
        stdout: Box::pin(bounded_lines::bounded_lines(
            futures::io::BufReader::new(stdout),
            bounded_lines::MAX_AGENT_STDOUT_LINE_BYTES,
        )),
        guard,
        stderr: rx,
        _drain: AbortOnDropHandle::new(drain),
    })
}

async fn until(deadline: Option<tokio::time::Instant>) {
    match deadline {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

fn trace(debug: &Option<DebugCallback>, line: &str, direction: LineDirection) {
    if let Some(debug) = debug {
        debug(line, direction);
    }
}

struct Link {
    server: McpServer,
    debug: Option<DebugCallback>,
    adapter: Adapter,
    child: Child,
    to_host: mpsc::UnboundedSender<std::io::Result<String>>,
    inbox: Option<crate::acp::vendor::Inbox>,
}

async fn heard(inbox: &mut Option<crate::acp::vendor::Inbox>) -> crate::acp::vendor::Heard {
    if let Some(next) = match inbox.as_mut() {
        Some(inbox) => inbox.next().await,
        None => None,
    } {
        return next;
    }
    *inbox = None;
    std::future::pending().await
}

impl Link {
    fn write(&self, line: String) {
        trace(&self.debug, &line, LineDirection::Stdin);
        if let Some(stdin) = &self.child.stdin {
            let _ = stdin.unbounded_send(line);
        }
    }

    fn restart(&mut self, restart: Restart) -> Result<(), agent_client_protocol::Error> {
        let mut server = self.server.clone();
        if let McpServer::Stdio(stdio) = &mut server {
            stdio.args = restart.args;
            for (name, value) in restart.env {
                stdio.env.retain(|var| var.name != name);
                stdio
                    .env
                    .push(agent_client_protocol::v1::schema::EnvVariable::new(name, value));
            }
        }
        self.child.guard.terminate();
        self.child = spawn(&server, self.debug.clone())?;
        Ok(())
    }

    fn deliver(&mut self, out: Out) -> Result<(), agent_client_protocol::Error> {
        if let Some(restart) = out.restart {
            self.restart(restart).inspect_err(|error| {
                log::warn!("[acp-vendor] the agent did not start again: {error}");
            })?;
        }
        for frame in out.host {
            let _ = self.to_host.unbounded_send(Ok(frame.to_string()));
        }
        for frame in out.agent {
            self.write(frame.to_string());
        }
        Ok(())
    }

    async fn run(
        mut self,
        mut host_sent: mpsc::UnboundedReceiver<String>,
    ) -> Result<(), agent_client_protocol::Error> {
        loop {
            let deadline = self.child.give_up.as_ref().map(|(at, _)| *at);
            let due = self.adapter.deadline().map(tokio::time::Instant::from_std);
            tokio::select! {
                () = until(due) => {
                    let out = self.adapter.tick(tokio::time::Instant::now().into_std());
                    self.deliver(out)?;
                }
                // A write fails when the agent exits, and its exit says more.
                // An agent that lives on without reading gets this long.
                Ok(error) = &mut self.child.broken, if deadline.is_none() => {
                    let at = tokio::time::Instant::now() + SHUTDOWN_GRACE_PERIOD;
                    self.child.give_up = Some((at, error.to_string()));
                }
                () = until(deadline) => {
                    let why = self.child.give_up.take().map(|(_, why)| why).unwrap_or_default();
                    log::warn!("[acp-vendor] the agent takes no more input: {why}");
                    return Err(internal_error(format!("Failed to write to the agent: {why}")));
                }
                news = heard(&mut self.inbox) => {
                    let out = self.adapter.heard(news);
                    self.deliver(out)?;
                }
                line = host_sent.next() => match line {
                    Some(line) => match serde_json::from_str::<Value>(&line) {
                        Ok(frame) if frame.is_object() => {
                            let out = self.adapter.host_sent(frame);
                            self.deliver(out)?;
                        }
                        _ => self.write(line),
                    },
                    None => {
                        // The client is done: let the agent end by itself.
                        self.child.stdin = None;
                        let _ = tokio::time::timeout(SHUTDOWN_GRACE_PERIOD, self.child.guard.wait()).await;
                        return Ok(());
                    }
                },
                line = self.child.stdout.next() => match line {
                    Some(Ok(line)) => {
                        trace(&self.debug, &line, LineDirection::Stdout);
                        let line = spare_null::without_spare_null(line);
                        match serde_json::from_str::<Value>(&line) {
                            Ok(frame) if frame.is_object() => {
                                let out = self.adapter.agent_sent(frame);
                                self.deliver(out)?;
                            }
                            _ => {
                                let _ = self.to_host.unbounded_send(Ok(line));
                            }
                        }
                    }
                    Some(Err(error)) => {
                        let _ = self.to_host.unbounded_send(Err(error));
                        return Ok(());
                    }
                    None => return self.ended().await,
                },
                status = self.child.guard.wait() => {
                    let status = status.map_err(|e| internal_error(format!("Failed to wait for process: {e}")))?;
                    // What the agent wrote last still counts.
                    let _ = tokio::time::timeout(LAST_WORDS, async {
                        while let Some(line) = self.child.stdout.next().await {
                            let line = match line {
                                Ok(line) => line,
                                Err(error) => {
                                    let _ = self.to_host.unbounded_send(Err(error));
                                    break;
                                }
                            };
                            trace(&self.debug, &line, LineDirection::Stdout);
                            let line = spare_null::without_spare_null(line);
                            if let Ok(frame) = serde_json::from_str::<Value>(&line) {
                                for frame in self.adapter.agent_sent(frame).host {
                                    let _ = self.to_host.unbounded_send(Ok(frame.to_string()));
                                }
                            }
                        }
                    }).await;
                    return self.exited(status).await;
                }
            }
        }
    }

    async fn ended(mut self) -> Result<(), agent_client_protocol::Error> {
        match tokio::time::timeout(SHUTDOWN_GRACE_PERIOD, self.child.guard.wait()).await {
            Ok(Ok(status)) => self.exited(status).await,
            _ => Ok(()),
        }
    }

    async fn exited(
        self,
        status: std::process::ExitStatus,
    ) -> Result<(), agent_client_protocol::Error> {
        let Child {
            guard,
            stderr,
            _drain,
            ..
        } = self.child;
        let result = finish_child_exit(ExitedChild {
            guard,
            status,
            stderr_rx: stderr,
        })
        .await;
        drop(_drain);
        result
    }
}

pub(super) async fn connect(
    mut server: McpServer,
    debug: Option<DebugCallback>,
    setup: Setup,
    client: impl ConnectTo<<Client as Role>::Counterpart>,
) -> Result<(), agent_client_protocol::Error> {
    let mut adapter = setup.start(&mut server);
    let inbox = adapter.inbox();
    let child = spawn(&server, debug.clone())?;
    let (host_tx, host_rx) = mpsc::unbounded::<String>();
    let (to_host, agent_rx) = mpsc::unbounded();
    let link = Link {
        server,
        debug,
        adapter,
        child,
        to_host,
        inbox,
    };
    let sink = host_tx.sink_map_err(std::io::Error::other);
    let protocol =
        ConnectTo::<Client>::connect_to(agent_client_protocol::Lines::new(sink, agent_rx), client)
            .boxed();
    let pump = link.run(host_rx).boxed();
    match futures::future::select(protocol, pump).await {
        futures::future::Either::Left((result, pump)) => {
            result?;
            let _ = tokio::time::timeout(SHUTDOWN_GRACE_PERIOD * 2, pump).await;
            Ok(())
        }
        futures::future::Either::Right((result, protocol)) => {
            // The client still reads what the agent wrote last.
            let wait = if result.is_ok() {
                SHUTDOWN_GRACE_PERIOD
            } else {
                LAST_WORDS
            };
            let read = tokio::time::timeout(wait, protocol).await;
            result?;
            read.unwrap_or(Ok(()))
        }
    }
}
