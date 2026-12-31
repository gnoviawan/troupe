use std::io::{BufRead, BufReader};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use client::DeviceAuth;
use client::device::{MemoryDeviceStore, generate_device_key};
use client::host_pin::{Pin, pin};
use client::http::HttpRequest;
use client::link::Status;
use client::ws::Output;
use troupe_protocol::ws::{AuthHost, Route, RouteKind, RouteSource};

use super::*;
use crate::host::{Fetch, Host};
use crate::host_plaintext::PlaintextHttp;
use crate::relay_auth::RELAY_CONNECT_AUTH_HEADER;
use crate::settings_troupe_connect_tests::with_remote_fleet_target;
use crate::tests::loaded;

const HOST: &str = "host-remote-3";
const LAN: &str = "http://192.168.1.20:8080";
const TUNNEL: &str = "https://box.example.com";
const RELAY: &str = "https://connect.usetroupe.dev/v1/relay/host-remote-3";

/// A config for [`HOST`] at [`LAN`], on a device enrolled there.
fn session_config() -> Config {
    let store = Arc::new(MemoryDeviceStore::new());
    let mut record = generate_device_key().unwrap();
    record.host_public_spki = Some("host-key".into());
    record.credential = Some("cred-1".into());
    record.device_id = Some("dev-1".into());
    store.install(HOST, record);
    Config {
        base_url: LAN.into(),
        token: None,
        device_id: "install".into(),
        client_instance_id: "win".into(),
        seed: 1,
        expected_host_id: Some(HOST.into()),
        host_local: None,
        device: Some(DeviceAuth::new(store)),
    }
}

fn token_config() -> Config {
    let mut config = session_config();
    config.token = Some("shared".into());
    config
}

/// The app connected through a link that races `routes` routes, starting from `config`'s address.
fn racing(config: Config, routes: usize) -> (State, Sender<Output>) {
    let mut s = loaded();
    s.session.server = config.base_url.clone();
    let (host, link) = Host::quiet_racing(config, routes);
    s.connect(host);
    (s, link)
}

fn ask(s: &mut State, path: &str) {
    let host = s.session.host.as_mut().expect("host");
    host.request(HttpRequest::get(path), Fetch::FolderEmpty(path.into()));
}

fn sent_to<'a>(s: &'a State, path: &str) -> Vec<&'a str> {
    s.session.host.as_ref().expect("host").asked(path)
}

/// The link goes live at `base_url`, where it reached [`HOST`].
fn go_live_at(s: &mut State, link: &Sender<Output>, base_url: &str) {
    link.send(Output::Route { host_id: HOST.into(), base_url: base_url.into() }).unwrap();
    link.send(Output::Status(Status::Live)).unwrap();
    s.pump(1.0);
}

#[test]
fn only_a_raced_device_session_off_its_own_page_follows_the_race() {
    let session = session_config();
    assert!(follows_race(&session, true, None));
    assert!(follows_race(&session, true, Some(TUNNEL)));
    assert!(!follows_race(&session, false, None), "one fixed address");
    assert!(!follows_race(&token_config(), true, None), "a shared token stays on its address");
    assert!(!follows_race(&session, true, Some(LAN)), "the computer serves this page");
    let mut slash = session_config();
    slash.base_url = format!("{LAN}/");
    assert!(!follows_race(&slash, true, Some(LAN)));
}

#[test]
fn requests_asked_before_the_race_is_won_go_to_the_winner() {
    let (mut s, link) = racing(session_config(), 2);
    ask(&mut s, "/early");
    link.send(Output::Status(Status::Connecting)).unwrap();
    s.pump(0.5);
    assert!(sent_to(&s, "/early").is_empty(), "no address is known to work yet");

    go_live_at(&mut s, &link, TUNNEL);

    assert_eq!(sent_to(&s, "/early"), [TUNNEL]);
    assert_eq!(s.session.server, TUNNEL);
}

#[test]
fn a_later_route_moves_later_requests() {
    let (mut s, link) = racing(session_config(), 2);
    go_live_at(&mut s, &link, TUNNEL);
    ask(&mut s, "/files");

    go_live_at(&mut s, &link, LAN);
    ask(&mut s, "/files");

    assert_eq!(sent_to(&s, "/files"), [TUNNEL, LAN]);
}

/// A page opened on a saved computer knows its address only, and an address can come to belong to
/// another computer this device is enrolled with.
#[test]
fn http_signs_for_the_computer_the_link_found_and_for_no_other() {
    for opened_at in [RELAY, LAN] {
        let mut config = session_config();
        config.expected_host_id = None;
        config.base_url = opened_at.into();
        let (mut s, link) = racing(config, 2);

        go_live_at(&mut s, &link, LAN);

        let host = s.session.host.as_ref().expect("host");
        assert_eq!(pin(host.http()), Pin::Host(HOST.into()), "opened at {opened_at}");
    }
}

/// A program at a saved address that takes connections and never answers.
struct Silent {
    listener: TcpListener,
    held: Vec<TcpStream>,
}

impl Silent {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        Self { listener, held: Vec::new() }
    }

    fn url(&self) -> String {
        format!("http://{}", self.listener.local_addr().unwrap())
    }

    /// The paths asked for here, from the first one on until none came for a while.
    fn asked(&mut self) -> Vec<String> {
        let mut paths = Vec::new();
        let start = Instant::now();
        let mut last = start;
        while start.elapsed() < Duration::from_secs(10)
            && (paths.is_empty() || last.elapsed() < Duration::from_millis(400))
        {
            let Ok((stream, _)) = self.listener.accept() else {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            };
            stream.set_nonblocking(false).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut request = String::new();
            BufReader::new(&stream).read_line(&mut request).unwrap();
            paths.push(request.split(' ').nth(1).unwrap_or_default().to_owned());
            self.held.push(stream);
            last = Instant::now();
        }
        paths
    }
}

/// Another program can answer at the address the race tries first.
#[test]
fn the_terminal_link_dials_nothing_before_the_race_has_an_address() {
    let mut program = Silent::new();
    let mut s = loaded();
    let host = AuthHost {
        id: HOST.into(),
        display_name: "Cloud Box".into(),
        public_spki: "host-key".into(),
        generation: 1,
    };
    let route = |url: &str, kind| Route { url: url.into(), kind, source: RouteSource::Advertised };
    let routes = [route(&program.url(), RouteKind::Lan), route("http://127.0.0.1:9", RouteKind::Tunnel)];
    s.remote_hosts.upsert_host(&host, &routes, crate::ids::now_ms() as u64).unwrap();
    let mut config = session_config();
    config.base_url = program.url();

    crate::setup_host(&mut s, Arc::new(|| {}), config, Some(HOST), true);
    let before = program.asked();
    assert!(!before.is_empty() && before.iter().all(|path| path == "/ws"), "{before:?}");

    s.route_adopted(HOST, &program.url());
    let after = program.asked();
    assert!(after.iter().any(|path| path == "/terminal/ws"), "{after:?}");
}

#[test]
fn a_computer_with_one_route_is_asked_at_once() {
    let (mut s, _link) = racing(session_config(), 1);
    ask(&mut s, "/early");
    assert_eq!(sent_to(&s, "/early"), [LAN]);
}

#[test]
fn a_link_with_a_shared_token_keeps_its_address() {
    let (mut s, link) = racing(token_config(), 2);
    go_live_at(&mut s, &link, TUNNEL);
    ask(&mut s, "/files");

    assert_eq!(sent_to(&s, "/files"), [LAN]);
    assert_eq!(s.session.server, LAN);
}

#[test]
fn a_relay_route_gets_the_connect_header_and_is_asked_first_and_a_direct_one_neither() {
    let (mut s, link) = racing(session_config(), 2);
    with_remote_fleet_target(&mut s);
    s.troupe_connect.model.fleet_hosts[0].e2ee_only = false;

    go_live_at(&mut s, &link, RELAY);
    let host = s.session.host.as_ref().expect("host");
    assert_eq!(
        host.relay_auth(),
        Some(&(RELAY_CONNECT_AUTH_HEADER.to_owned(), "Bearer tok_1".to_owned()))
    );
    assert_eq!(host.plaintext_http(), PlaintextHttp::Unknown);

    go_live_at(&mut s, &link, TUNNEL);
    let host = s.session.host.as_ref().expect("host");
    assert_eq!(host.relay_auth(), None);
    assert_eq!(host.plaintext_http(), PlaintextHttp::Allowed);
}

/// The SSH workspace needs the credential of the launch; without it the app says SSH is off.
#[test]
fn a_native_start_keeps_the_credential_that_ssh_needs() {
    let mut s = loaded();
    let mut config = session_config();
    config.host_local = Some(client::HostLocalCredential::new(|| None));
    assert!(!s.ssh_available());
    crate::setup_host(&mut s, Arc::new(|| {}), config, Some(HOST), false);
    assert!(s.ssh_available());
}
