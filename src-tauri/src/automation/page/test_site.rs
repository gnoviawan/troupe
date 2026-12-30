//! A web server on this computer for tests, with made-up pages. It is every name
//! that is asked for, unless [`TestSite::stands_at`] says where one is. Nothing
//! outside is ever reached.

use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

use futures::future::BoxFuture;
use parking_lot::Mutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::Door;

#[derive(Clone)]
pub(crate) struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Reply {
    pub(crate) fn html(body: impl Into<Vec<u8>>) -> Self {
        Self::status(200).body("text/html; charset=utf-8", body)
    }

    pub(crate) fn text(body: &str) -> Self {
        Self::status(200).body("text/plain", body)
    }

    pub(crate) fn to(address: &str) -> Self {
        Self::status(302).with("Location", address)
    }

    pub(crate) fn status(status: u16) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    pub(crate) fn body(mut self, kind: &str, body: impl Into<Vec<u8>>) -> Self {
        self.body = body.into();
        self.with("Content-Type", kind)
    }

    /// With an `ETag`, a request that has it is answered with 304.
    pub(crate) fn with(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }
}

#[derive(Default)]
struct Shared {
    /// By address without `https://`: `toko.example/kopi`.
    pages: HashMap<String, Reply>,
    /// Where a name is: one answer after the other, the last one for good.
    at: HashMap<String, VecDeque<Vec<IpAddr>>>,
    asked: Vec<Asked>,
}

/// A request that came in.
#[derive(Clone, Debug)]
pub(crate) struct Asked {
    pub(crate) address: String,
    /// As they were sent, in lower case.
    pub(crate) headers: String,
}

pub(crate) struct TestSite {
    port: u16,
    shared: Arc<Mutex<Shared>>,
}

impl TestSite {
    pub(crate) async fn open() -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let shared = Arc::new(Mutex::new(Shared::default()));
        let pages = Arc::clone(&shared);
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(answer(stream, Arc::clone(&pages)));
            }
        });
        Self { port, shared }
    }

    pub(crate) fn door(&self) -> Door {
        let shared = Arc::clone(&self.shared);
        let lookup = move |name: String| -> BoxFuture<'static, std::io::Result<_>> {
            let mut shared = shared.lock();
            let found = match shared.at.get_mut(&name) {
                None => vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
                Some(answers) if answers.len() > 1 => answers.pop_front().unwrap(),
                Some(answers) => answers[0].clone(),
            };
            Box::pin(async move { Ok(found) })
        };
        Door::to_test_server(Arc::new(lookup), self.port)
    }

    /// What `address`, without `https://`, answers from now on.
    pub(crate) fn has(&self, address: &str, reply: Reply) {
        let mut shared = self.shared.lock();
        shared.pages.insert(address.to_string(), reply);
    }

    /// Where `name` is said to be, one lookup after the other.
    pub(crate) fn stands_at(&self, name: &str, lookups: &[&str]) {
        let answers = lookups.iter().map(|ip| vec![ip.parse().unwrap()]);
        let mut shared = self.shared.lock();
        shared.at.insert(name.to_string(), answers.collect());
    }

    pub(crate) fn asked(&self) -> Vec<Asked> {
        self.shared.lock().asked.clone()
    }

    /// The addresses that were asked for, without those of `robots.txt`.
    pub(crate) fn pages_asked(&self) -> Vec<String> {
        let asked = self.asked().into_iter().map(|asked| asked.address);
        asked
            .filter(|address| !address.ends_with("/robots.txt"))
            .collect()
    }
}

async fn answer(mut stream: TcpStream, shared: Arc<Mutex<Shared>>) {
    let mut request = Vec::new();
    while !request.windows(4).any(|end| end == b"\r\n\r\n") {
        let mut some = [0; 4096];
        match stream.read(&mut some).await {
            Ok(0) | Err(_) => return,
            Ok(read) => request.extend_from_slice(&some[..read]),
        }
    }
    let request = String::from_utf8_lossy(&request).into_owned();
    let (first, headers) = request.split_once("\r\n").unwrap();
    let path = first.split(' ').nth(1).unwrap();
    let headers = headers.to_ascii_lowercase();
    let sent = |name: &str| {
        let line = headers.lines().find_map(|line| line.strip_prefix(name));
        line.map(|value| value.trim_start_matches(':').trim().to_string())
    };
    let host = sent("host").unwrap();
    let address = format!("{}{path}", host.split(':').next().unwrap());
    let reply = {
        let mut shared = shared.lock();
        shared.asked.push(Asked {
            address: address.clone(),
            headers: headers.clone(),
        });
        let page = shared.pages.get(&address).cloned();
        page.unwrap_or_else(|| Reply::status(404))
    };
    let etag = reply.headers.iter().find(|(name, _)| name == "ETag");
    let known = sent("if-none-match");
    let is_known = etag.is_some_and(|(_, etag)| known.as_ref() == Some(&etag.to_ascii_lowercase()));
    let (status, body) = if is_known {
        (304, Vec::new())
    } else {
        (reply.status, reply.body)
    };
    let mut head = format!(
        "HTTP/1.1 {status} Test\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    for (name, value) in &reply.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    // The other side may have read enough.
    let _ = stream.write_all(head.as_bytes()).await;
    let _ = stream.write_all(&body).await;
    let _ = stream.shutdown().await;
}
