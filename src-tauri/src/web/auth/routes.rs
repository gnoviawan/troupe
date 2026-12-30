//! Trusted host addresses. Request headers never participate in discovery.
use std::net::{IpAddr, SocketAddr};
use std::sync::OnceLock;
use tokio::sync::watch;
use troupe_protocol::ws::{Route, RouteKind, RouteSource};

use crate::web::origin::OriginPolicy;

use std::path::{Path, PathBuf};
#[derive(Default)]
struct Routes {
    channels: std::collections::BTreeMap<PathBuf, watch::Sender<Vec<Route>>>,
    sources: std::collections::BTreeMap<usize, (PathBuf, Vec<Route>)>,
    listeners: std::collections::BTreeMap<usize, (PathBuf, SocketAddr, OriginPolicy)>,
}
fn state() -> &'static std::sync::Mutex<Routes> {
    static STATE: OnceLock<std::sync::Mutex<Routes>> = OnceLock::new();
    STATE.get_or_init(Default::default)
}
fn channel(dir: &Path) -> watch::Sender<Vec<Route>> {
    let dir = super::principal::normalized_state_dir(dir);
    state().lock().unwrap().channels.entry(dir).or_insert_with(|| watch::channel(Vec::new()).0).clone()
}
pub fn current(dir: &Path) -> Vec<Route> { channel(dir).borrow().clone() }
/// Whether a page at `origin` is served by this host itself, so a relative
/// request from its service worker arrives here: an advertised address,
/// `localhost` on one of the listeners, or an origin the operator listed for a
/// reverse proxy. The hosted Troupe Connect app is never one, even when listed.
pub fn serves_origin(dir: &Path, origin: &str) -> bool {
    let Some(url) = url::Url::parse(origin).ok().filter(|url| matches!(url.scheme(), "http" | "https")) else {
        return false;
    };
    let canonical = url.origin().ascii_serialization();
    if super::connect_grant::is_hosted_app_origin(&canonical)
        || crate::remote::connect_service::is_linked_connect_app_origin(&canonical)
    {
        return false;
    }
    if current(dir).iter().any(|route| route.kind != RouteKind::Relay && route.url == canonical) {
        return true;
    }
    let localhost = url.scheme() == "http" && url.host_str() == Some("localhost");
    let dir = super::principal::normalized_state_dir(dir);
    let state = state().lock().unwrap();
    state.listeners.values().filter(|(path, _, _)| *path == dir).any(|(_, addr, allowed)| {
        allowed.contains(&canonical)
            || (localhost
                && url.port_or_known_default() == Some(addr.port())
                && (addr.ip().is_loopback() || addr.ip().is_unspecified()))
    })
}
pub fn subscribe(dir: &Path) -> watch::Receiver<Vec<Route>> { channel(dir).subscribe() }
pub fn clear_source(key: usize) {
    let dir = state().lock().unwrap().sources.get(&key).map(|(dir, _)| dir.clone());
    if let Some(dir) = dir { publish_source(&dir, key, Vec::new()); }
}
pub fn publish_source(dir: &Path, key: usize, routes: Vec<Route>) {
    let dir = super::principal::normalized_state_dir(dir);
    let channel = channel(&dir);
    let mut state = state().lock().unwrap();
    if routes.is_empty() { state.sources.remove(&key); } else { state.sources.insert(key, (dir.clone(), routes)); }
    let mut routes: Vec<Route> = state.sources.values().filter(|(path, _)| path == &dir).flat_map(|(_, routes)| routes.iter().cloned()).collect();
    routes.sort_by(|a, b| a.url.cmp(&b.url));
    routes.dedup();
    channel.send_if_modified(|old| {
        if *old == routes { false } else {
            log::info!("Remote advertised routes changed ({} addresses)", routes.len());
            *old = routes;
            true
        }
    });
}
pub fn normalized(raw: &str, kind: RouteKind) -> Option<Route> {
    let url = url::Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() { return None; }
    Some(Route { url: url.origin().ascii_serialization(), kind, source: RouteSource::Advertised })
}
pub fn lan(addr: SocketAddr, interfaces: impl IntoIterator<Item = IpAddr>) -> Vec<Route> {
    let ips = if addr.ip().is_unspecified() { interfaces.into_iter().collect() } else { vec![addr.ip()] };
    let mut routes = Vec::new();
    for ip in ips {
        if ip.is_ipv4() != addr.is_ipv4() { continue; }
        if ip.is_loopback() || ip.is_unspecified() || match ip {
            IpAddr::V4(v) => v.is_link_local(),
            IpAddr::V6(v) => (v.segments()[0] & 0xffc0) == 0xfe80,
        } { continue; }
        let tailnet = match ip {
            IpAddr::V4(v) => (u32::from(v) & 0xffc00000) == 0x64400000,
            IpAddr::V6(v) => v.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
        };
        let kind = if tailnet { RouteKind::Tailnet } else { RouteKind::Lan };
        if let Some(route) = normalized(&format!("http://{}", SocketAddr::new(ip, addr.port())), kind) {
            if !routes.contains(&route) { routes.push(route); }
        }
    }
    routes.sort_by(|a, b| a.url.cmp(&b.url));
    routes
}

#[cfg(test)]
thread_local! {
    static TEST_INTERFACES: std::cell::RefCell<Option<Vec<IpAddr>>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(crate) struct TestInterfacesOverride(Option<Vec<IpAddr>>);

#[cfg(test)]
pub(crate) fn override_interfaces_for_test(interfaces: Vec<IpAddr>) -> TestInterfacesOverride {
    let previous = TEST_INTERFACES.with(|current| current.replace(Some(interfaces)));
    TestInterfacesOverride(previous)
}

#[cfg(test)]
impl Drop for TestInterfacesOverride {
    fn drop(&mut self) {
        TEST_INTERFACES.with(|current| {
            let _ = current.replace(self.0.take());
        });
    }
}

pub fn interfaces() -> Vec<IpAddr> {
    #[cfg(test)]
    if let Some(interfaces) = TEST_INTERFACES.with(|current| current.borrow().clone()) {
        return interfaces;
    }
    let mut ips = Vec::new();
    #[cfg(unix)]
    if let Ok(interfaces) = nix::ifaddrs::getifaddrs() {
        for interface in interfaces {
            if !interface.flags.contains(nix::net::if_::InterfaceFlags::IFF_UP) {
                continue;
            }
            if let Some(address) = interface.address {
                if let Some(v4) = address.as_sockaddr_in() {
                    ips.push(IpAddr::V4(v4.ip()));
                } else if let Some(v6) = address.as_sockaddr_in6() {
                    ips.push(IpAddr::V6(v6.ip()));
                }
            }
        }
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::NetworkManagement::IpHelper::{GetAdaptersAddresses, IP_ADAPTER_ADDRESSES_LH};
        use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR_IN, SOCKADDR_IN6};
        let mut bytes = 15000u32;
        for _ in 0..3 {
            // u64 storage supplies the alignment required by the adapter list.
            let mut buffer = vec![0u64; (bytes as usize).div_ceil(8)];
            let head = buffer.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;
            let result = GetAdaptersAddresses(AF_UNSPEC as u32, 0, std::ptr::null(), head, &mut bytes);
            if result == 111 { continue; } // ERROR_BUFFER_OVERFLOW: interfaces changed.
            if result != 0 { break; }
            let mut adapter = head;
            while !adapter.is_null() {
                if (*adapter).OperStatus != windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp {
                    adapter = (*adapter).Next;
                    continue;
                }
                let mut unicast = (*adapter).FirstUnicastAddress;
                while !unicast.is_null() {
                    let addr = (*unicast).Address.lpSockaddr;
                    if !addr.is_null() {
                        match (*addr).sa_family {
                            AF_INET => {
                                let v = &*(addr as *const SOCKADDR_IN);
                                ips.push(IpAddr::V4(std::net::Ipv4Addr::from(v.sin_addr.S_un.S_addr.to_ne_bytes())));
                            }
                            AF_INET6 => {
                                let v = &*(addr as *const SOCKADDR_IN6);
                                ips.push(IpAddr::V6(std::net::Ipv6Addr::from(v.sin6_addr.u.Byte)));
                            }
                            _ => {}
                        }
                    }
                    unicast = (*unicast).Next;
                }
                adapter = (*adapter).Next;
            }
            break;
        }
    }
    ips
}

pub fn permitted(principal: Option<&super::principal::DevicePrincipal>, auth: Option<&super::principal::RemoteAuth>) -> bool {
    matches!((principal.and_then(|p| p.signed_device()), auth),
        (Some((id, _, super::registry::Approval::Approved)), Some(auth))
        if auth.live_state(id) == super::principal::LiveDeviceState::Approved)
}

pub fn source_key() -> usize {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}
pub struct ListenerRoutes(usize, tokio::task::JoinHandle<()>, std::sync::Arc<std::sync::Mutex<bool>>);
impl ListenerRoutes {
    pub fn new(dir: &Path, addr: SocketAddr, allowed_origins: OriginPolicy) -> Self {
        let key = source_key();
        state().lock().unwrap().listeners.insert(key, (super::principal::normalized_state_dir(dir), addr, allowed_origins));
        publish_source(dir, key, lan(addr, interfaces()));
        let dir = dir.to_path_buf();
        let live = std::sync::Arc::new(std::sync::Mutex::new(true));
        let active = live.clone();
        let refresh = tokio::spawn(async move {
            let mut tick = tokio::time::interval(std::time::Duration::from_secs(5));
            tick.tick().await;
            loop {
                tick.tick().await;
                let live = active.lock().unwrap();
                if !*live { break; }
                publish_source(&dir, key, lan(addr, interfaces()));
            }
        });
        Self(key, refresh, live)
    }
}
impl Drop for ListenerRoutes {
    fn drop(&mut self) {
        let mut live = self.2.lock().unwrap();
        *live = false;
        self.1.abort();
        clear_source(self.0);
        state().lock().unwrap().listeners.remove(&self.0);
    }
}
