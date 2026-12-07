//! The desktop's own Troupe MCP listener: `/mcp` alone on `127.0.0.1`, on a
//! port that stays the same across restarts, so an AI tool on this computer
//! keeps one saved address. It runs whenever Troupe MCP is on, independent of
//! shared-live, and always asks for the desktop's access token (the same
//! `web-auth-token` file shared-live uses, created on first use).

use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::Arc;

use parking_lot::Mutex;
use tokio::sync::oneshot;

use super::{router, Exposure};
use crate::web::auth::{self, WebAuthResolution};
use crate::web::config::BindMode;

/// Ports tried after the preferred one when it is taken.
pub const PORT_FALLBACKS: u16 = 9;

/// Where the listener serves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Listening {
    pub port: u16,
    /// `true` when the preferred port was taken and a fallback was used.
    pub fell_back: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalError {
    /// The access token could not be read or created.
    Token(String),
    /// Every port from the preferred one through its fallbacks is taken.
    PortsTaken { first: u16, last: u16 },
    /// The discovery file the helper reads could not be written.
    Discovery(String),
}

impl LocalError {
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::Token(reason) => format!("The access token could not be read or created: {reason}"),
            Self::PortsTaken { first, last } => format!(
                "Ports {first} to {last} are all in use. Pick another port or close the app using it."
            ),
            Self::Discovery(reason) => format!(
                "Troupe MCP could not save where it listens, so the troupe helper can't connect: {reason}"
            ),
        }
    }
}

struct Running {
    /// The port asked for, which a fallback may differ from.
    preferred: u16,
    /// Where the discovery file lives.
    state_dir: std::path::PathBuf,
    listening: Listening,
    shutdown: oneshot::Sender<()>,
}

/// The desktop's listener, started and stopped as Troupe MCP turns on and off.
#[derive(Default)]
pub struct LocalListener {
    running: Mutex<Option<Running>>,
}

impl LocalListener {
    /// Where it serves now, if running.
    #[must_use]
    pub fn listening(&self) -> Option<Listening> {
        self.running
            .lock()
            .as_ref()
            .map(|running| running.listening)
    }

    /// Serve `/mcp` on `preferred` or the first free fallback after it, with
    /// the token in `state_dir`. A running listener on the same preferred
    /// port is kept; one on another port is replaced.
    ///
    /// # Errors
    /// The token could not be resolved, or every port is taken.
    pub async fn start(&self, state_dir: &Path, preferred: u16) -> Result<Listening, LocalError> {
        let kept = self
            .running
            .lock()
            .as_ref()
            .filter(|running| running.preferred == preferred)
            .map(|running| running.listening);
        if let Some(listening) = kept {
            return Ok(listening);
        }
        self.stop();
        let auth = match auth::resolve(Some(BindMode::All), None, state_dir) {
            Ok(WebAuthResolution::Gated { auth, .. }) => auth,
            Ok(WebAuthResolution::Ungated) => {
                return Err(LocalError::Token("no token was resolved".to_string()))
            }
            Err(reason) => {
                log::warn!("[troupe-mcp] the local listener has no token: {reason}");
                return Err(LocalError::Token(reason));
            }
        };
        let last = preferred.saturating_add(PORT_FALLBACKS);
        let mut bound = None;
        for port in preferred..=last {
            match tokio::net::TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port))).await
            {
                Ok(listener) => {
                    bound = Some((listener, port));
                    break;
                }
                Err(error) => log::info!("[troupe-mcp] port {port} is not free: {error}"),
            }
        }
        let Some((listener, port)) = bound else {
            log::warn!(
                "[troupe-mcp] the local listener did not start: ports {preferred}-{last} are taken"
            );
            return Err(LocalError::PortsTaken {
                first: preferred,
                last,
            });
        };
        let listening = Listening {
            port,
            fell_back: port != preferred,
        };
        let (shutdown, stopped) = oneshot::channel::<()>();
        let app = router::<()>(Some(Arc::clone(&auth)), Exposure::LocalOnly);
        tokio::spawn(async move {
            let served = axum::serve(listener, app)
                .with_graceful_shutdown(async {
                    let _ = stopped.await;
                })
                .await;
            match served {
                Ok(()) => log::info!("[troupe-mcp] the local listener on port {port} stopped"),
                Err(error) => {
                    log::warn!("[troupe-mcp] the local listener on port {port} failed: {error}")
                }
            }
        });
        if listening.fell_back {
            log::warn!("[troupe-mcp] port {preferred} was taken; listening on 127.0.0.1:{port}");
        } else {
            log::info!("[troupe-mcp] listening on 127.0.0.1:{port}");
        }
        let endpoint = super::discovery::Endpoint {
            port,
            token: auth.token().as_str().to_string(),
            pid: std::process::id(),
        };
        if let Err(error) = super::discovery::write(state_dir, &endpoint) {
            log::warn!("[troupe-mcp] the helper will not find this listener: {error}");
            let _ = shutdown.send(());
            return Err(LocalError::Discovery(error));
        }
        *self.running.lock() = Some(Running {
            preferred,
            state_dir: state_dir.to_path_buf(),
            listening,
            shutdown,
        });
        Ok(listening)
    }

    /// Stop serving. New connections are refused at once; open ones finish.
    pub fn stop(&self) {
        if let Some(running) = self.running.lock().take() {
            super::discovery::remove(&running.state_dir);
            let _ = running.shutdown.send(());
            log::info!(
                "[troupe-mcp] stopping the local listener on port {}",
                running.listening.port
            );
        }
    }
}

static LOCAL: std::sync::OnceLock<LocalListener> = std::sync::OnceLock::new();

/// The desktop's listener.
pub fn listener() -> &'static LocalListener {
    LOCAL.get_or_init(LocalListener::default)
}
