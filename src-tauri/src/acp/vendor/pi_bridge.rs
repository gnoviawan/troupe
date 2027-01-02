//! The launcher that stands in for `pi` under pi-acp, and the loopback socket
//! it reports to the adapter over. pi-acp starts one `pi` per session with
//! fixed arguments, so what a session needs travels this way.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures::channel::mpsc;
use parking_lot::Mutex;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc as queue;
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;

const LAUNCHER: &str = include_str!("../../../resources/pi-bridge/launcher.mjs");
const EXTENSION: &str = include_str!("../../../resources/pi-bridge/extension.mjs");
const MAX_LINE: u64 = 32 * 1024 * 1024;

/// A message of one launcher. `gone` is the last of a connection.
pub(crate) struct Heard {
    pub conn: u64,
    pub body: Value,
}

pub(crate) type Inbox = mpsc::UnboundedReceiver<Heard>;
#[cfg(test)]
pub(super) type Sent = Arc<Mutex<Vec<(u64, Value)>>>;
type Conns = Arc<Mutex<HashMap<u64, queue::UnboundedSender<String>>>>;

pub(super) struct Bridge {
    conns: Conns,
    inbox: Option<Inbox>,
    /// The program pi-acp runs as `pi`.
    pub command: PathBuf,
    _live: Option<Live>,
    #[cfg(test)]
    pub(super) sent: Option<Sent>,
}

struct Live {
    dir: PathBuf,
    closed: CancellationToken,
    _accept: AbortOnDropHandle<()>,
}

impl Drop for Live {
    fn drop(&mut self) {
        self.closed.cancel();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn private_dir() -> io::Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("troupe-pi-{}", uuid::Uuid::new_v4().simple()));
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&dir)?;
    Ok(dir)
}

fn write_command(dir: &Path, node: &Path) -> io::Result<PathBuf> {
    let script = dir.join("launcher.mjs");
    let (node, script) = (node.to_string_lossy(), script.to_string_lossy());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let quote = |s: &str| format!("'{}'", s.replace('\'', "'\\''"));
        let command = dir.join("pi");
        let body = format!(
            "#!/bin/sh\nexec {} {} \"$@\"\n",
            quote(&node),
            quote(&script)
        );
        std::fs::write(&command, body)?;
        std::fs::set_permissions(&command, std::fs::Permissions::from_mode(0o700))?;
        Ok(command)
    }
    #[cfg(not(unix))]
    {
        // pi-acp runs a `.cmd` through a shell.
        let command = dir.join("pi.cmd");
        std::fs::write(&command, format!("@\"{node}\" \"{script}\" %*\r\n"))?;
        Ok(command)
    }
}

/// The script a Windows batch shim of `pi` runs with Node.js: npm's
/// `"%_prog%" "%dp0%\node_modules\...\cli.js" %*`, pnpm's
/// `node "%~dp0\global\...\cli.js" %*` or the installer's
/// `"%node%" "%~dp0pi-launcher.js" %*`.
fn shim_script(shim: &Path) -> Option<PathBuf> {
    let dir = shim.parent()?;
    let body = std::fs::read_to_string(shim).ok()?;
    body.lines()
        .rev()
        .filter_map(|line| line.trim().strip_suffix("%*"))
        .find_map(|line| {
            let quoted: Vec<&str> = line.split('"').skip(1).step_by(2).collect();
            let target = match quoted[..] {
                [_, target] => target,
                [target] if line.trim_start_matches('@').split_whitespace().next() == Some("node") => target,
                _ => return None,
            };
            let rest = target
                .strip_prefix("%dp0%")
                .or_else(|| target.strip_prefix("%~dp0"))?;
            let script = rest
                .split(['\\', '/'])
                .filter(|part| !part.is_empty())
                .fold(dir.to_path_buf(), |at, part| at.join(part));
            script.is_file().then_some(script)
        })
}

/// The program and leading arguments that start `pi` without a shell.
pub(super) fn direct(node: &Path, pi: &Path) -> io::Result<(String, Vec<String>)> {
    let show = |p: &Path| p.to_string_lossy().into_owned();
    let batch = pi
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    if !batch {
        return Ok((show(pi), Vec::new()));
    }
    let script = shim_script(pi)
        .ok_or_else(|| io::Error::other("the batch file of pi names no script to run"))?;
    // The Node.js the shim itself prefers: Pi's installer may bring one, and
    // npm and pnpm take one beside the shim.
    let body = std::fs::read_to_string(pi)?.to_ascii_lowercase();
    let own = if body.contains("pi-node") {
        std::env::var_os("LOCALAPPDATA")
            .map(|data| Path::new(&data).join("pi-node").join("current").join("node.exe"))
    } else if body.contains("%dp0%\\node.exe") || body.contains("%~dp0\\node.exe") {
        pi.parent().map(|dir| dir.join("node.exe"))
    } else {
        None
    }
    .filter(|own| own.is_file());
    Ok((show(own.as_deref().unwrap_or(node)), vec![show(&script)]))
}

impl Bridge {
    /// Needs a tokio runtime.
    pub(super) fn start(node: &Path, pi: &Path) -> io::Result<Self> {
        let (program, lead) = direct(node, pi)?;
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let listener = TcpListener::from_std(listener)?;
        let key = uuid::Uuid::new_v4().simple().to_string();
        let dir = private_dir()?;
        let written = (|| {
            std::fs::write(dir.join("launcher.mjs"), LAUNCHER)?;
            std::fs::write(dir.join("extension.mjs"), EXTENSION)?;
            let about = json!({ "pi": program, "piArgs": lead, "port": port, "key": key });
            std::fs::write(dir.join("bridge.json"), about.to_string())?;
            write_command(&dir, node)
        })();
        let command = written.inspect_err(|_| {
            let _ = std::fs::remove_dir_all(&dir);
        })?;
        let conns = Conns::default();
        let (tx, inbox) = mpsc::unbounded();
        let closed = CancellationToken::new();
        let accept = tokio::spawn(accept(listener, key, conns.clone(), tx, closed.clone()));
        Ok(Self {
            conns,
            inbox: Some(inbox),
            command,
            _live: Some(Live {
                dir,
                closed,
                _accept: AbortOnDropHandle::new(accept),
            }),
            #[cfg(test)]
            sent: None,
        })
    }

    #[cfg(test)]
    pub(super) fn fake() -> (Self, Sent) {
        let sent = Arc::default();
        let bridge = Self {
            conns: Conns::default(),
            inbox: None,
            command: PathBuf::from("pi"),
            _live: None,
            sent: Some(Arc::clone(&sent)),
        };
        (bridge, sent)
    }

    pub(super) fn inbox(&mut self) -> Option<Inbox> {
        self.inbox.take()
    }

    pub(super) fn send(&self, conn: u64, body: Value) {
        #[cfg(test)]
        if let Some(sent) = &self.sent {
            sent.lock().push((conn, body));
            return;
        }
        if let Some(tx) = self.conns.lock().get(&conn) {
            let _ = tx.send(format!("{body}\n"));
        }
    }
}

async fn accept(
    listener: TcpListener,
    key: String,
    conns: Conns,
    heard: mpsc::UnboundedSender<Heard>,
    closed: CancellationToken,
) {
    let mut next = 0;
    while let Ok((stream, _)) = listener.accept().await {
        next += 1;
        let served = serve(next, stream, key.clone(), conns.clone(), heard.clone());
        tokio::spawn(closed.clone().run_until_cancelled_owned(served));
    }
}

async fn line<R: tokio::io::AsyncBufRead + Unpin>(reader: &mut R) -> Option<Value> {
    let mut buf = Vec::new();
    let read = reader
        .take(MAX_LINE)
        .read_until(b'\n', &mut buf)
        .await
        .ok()?;
    if read == 0 || buf.last() != Some(&b'\n') {
        return None;
    }
    serde_json::from_slice(&buf).ok()
}

async fn serve(
    conn: u64,
    stream: TcpStream,
    key: String,
    conns: Conns,
    heard: mpsc::UnboundedSender<Heard>,
) {
    let _ = stream.set_nodelay(true);
    let (read, mut write) = stream.into_split();
    let mut reader = BufReader::new(read);
    let hello = tokio::time::timeout(std::time::Duration::from_secs(10), line(&mut reader)).await;
    let Ok(Some(mut hello)) = hello else {
        return;
    };
    if hello["t"] != "hello" || hello["key"] != key.as_str() {
        log::warn!("[acp-pi] refused a connection without the bridge key");
        return;
    }
    if let Some(map) = hello.as_object_mut() {
        map.remove("key");
    }
    let (tx, mut rx) = queue::unbounded_channel::<String>();
    conns.lock().insert(conn, tx);
    let _writer = AbortOnDropHandle::new(tokio::spawn(async move {
        while let Some(text) = rx.recv().await {
            if write.write_all(text.as_bytes()).await.is_err() {
                break;
            }
        }
    }));
    let mut body = Some(hello);
    while let Some(now) = body {
        if heard.unbounded_send(Heard { conn, body: now }).is_err() {
            break;
        }
        body = line(&mut reader).await;
    }
    conns.lock().remove(&conn);
    let _ = heard.unbounded_send(Heard {
        conn,
        body: json!({ "t": "gone" }),
    });
}
