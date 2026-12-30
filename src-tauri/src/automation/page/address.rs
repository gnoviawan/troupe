//! Which addresses a routine may look at: a public https page without a name,
//! a password or a key in it, and never this computer or its own network, also
//! not when that has a public address.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, UdpSocket};

use troupe_crew_words::secrets::{contains_secret, names_secret};
use troupe_protocol::ws::CrewPageProblem;
use url::{Host, Url};

use crate::link_preview;
use crate::mcp_catalog::icon::{embedded_v4, is_public};
use crate::mcp_server_icon::registrable_domain;

/// Longer than any page a person copies.
const MAX_ADDRESS_BYTES: usize = 2_000;
/// What a search or an advert adds to a link to tell who came from it. It looks
/// like a key, and the page is the same without it.
const FROM_WHERE: [&str; 11] = [
    "srsltid", "gclid", "gbraid", "wbraid", "dclid", "fbclid", "msclkid", "ttclid", "twclid",
    "yclid", "igshid",
];
/// Parts of an address where a site asks who is there.
const SIGN_IN: [&str; 12] = [
    "login", "log-in", "log_in", "logon", "signin", "sign-in", "sign_in", "masuk", "sso",
    "accounts", "auth", "oauth",
];

/// The address a person wrote, or a member suggested. Nothing is fetched here.
pub(in crate::automation) fn read(text: &str) -> Result<Url, CrewPageProblem> {
    let text = text.trim();
    let url = (text.len() <= MAX_ADDRESS_BYTES)
        .then(|| Url::parse(text).ok())
        .flatten()
        .ok_or(CrewPageProblem::AddressRefused)?;
    let url = without_from_where(url);
    check(&url)?;
    Ok(url)
}

/// `url` without what only says who came from where.
pub(super) fn without_from_where(mut url: Url) -> Url {
    let is_added = |part: &str| {
        let name = part.split('=').next().unwrap_or_default();
        FROM_WHERE.contains(&name)
    };
    let Some(query) = url.query().filter(|query| query.split('&').any(is_added)) else {
        return url;
    };
    let kept: Vec<&str> = query.split('&').filter(|part| !is_added(part)).collect();
    let kept = kept.join("&");
    url.set_query(Some(kept.as_str()).filter(|kept| !kept.is_empty()));
    url
}

/// Whether `url` may be asked for at all. The addresses behind its name are
/// checked at every lookup, by [`is_open`].
pub(super) fn check(url: &Url) -> Result<(), CrewPageProblem> {
    let is_plain = url.as_str().len() <= MAX_ADDRESS_BYTES
        && url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none();
    let is_outside = link_preview::allowed(url)
        && match url.host() {
            // Without a dot the system may add the name of its own network.
            Some(Host::Domain(name)) => name.trim_end_matches('.').contains('.'),
            Some(Host::Ipv4(ip)) => is_open(IpAddr::V4(ip)),
            Some(Host::Ipv6(ip)) => is_open(IpAddr::V6(ip)),
            None => false,
        };
    if is_plain && is_outside && !has_key(url) {
        Ok(())
    } else {
        Err(CrewPageProblem::AddressRefused)
    }
}

/// Whether what looks like a password or a key stands in `url`.
fn has_key(url: &Url) -> bool {
    let decoded = percent_encoding::percent_decode_str(url.as_str()).decode_utf8_lossy();
    contains_secret(url.as_str())
        || contains_secret(&decoded)
        || url
            .query_pairs()
            .any(|(name, value)| !value.is_empty() && names_secret(&name))
}

/// Whether a page may be fetched from `ip`: a public address that is neither
/// this computer's nor in its own network.
pub(super) fn is_open(ip: IpAddr) -> bool {
    is_open_beside(ip, source_for)
}

fn is_open_beside(ip: IpAddr, source_for: impl Fn(IpAddr) -> Option<IpAddr>) -> bool {
    is_public(ip) && !is_own(ip, source_for)
}

/// What a test may reach: its own server. For any other address this computer
/// has [`TEST_OWN_V4`] and [`TEST_OWN_V6`].
#[cfg(test)]
pub(super) fn is_open_in_tests(ip: IpAddr) -> bool {
    let own = |ip: IpAddr| {
        Some(match ip {
            IpAddr::V4(_) => IpAddr::V4(TEST_OWN_V4),
            IpAddr::V6(_) => IpAddr::V6(TEST_OWN_V6),
        })
    };
    ip == IpAddr::V4(Ipv4Addr::LOCALHOST) || is_open_beside(ip, own)
}

/// Public addresses that no test reaches: each is refused before.
#[cfg(test)]
pub(super) const TEST_OWN_V4: Ipv4Addr = Ipv4Addr::new(203, 0, 114, 4);
#[cfg(test)]
pub(super) const TEST_OWN_V6: Ipv6Addr = Ipv6Addr::new(0x2a0f, 0xff00, 1, 2, 0, 0, 0, 1);

/// Whether `ip` is this computer, or stands in the IPv6 network it is in.
/// `source_for` says which of its addresses this computer would use to reach
/// one: to reach itself, that very address.
fn is_own(ip: IpAddr, source_for: impl Fn(IpAddr) -> Option<IpAddr>) -> bool {
    let ip = match ip {
        IpAddr::V6(v6) => embedded_v4(v6).map_or(ip, IpAddr::V4),
        IpAddr::V4(_) => ip,
    };
    match (ip, source_for(ip)) {
        (IpAddr::V4(ip), Some(IpAddr::V4(own))) => ip == own,
        (IpAddr::V6(ip), Some(IpAddr::V6(own))) => ip.segments()[..4] == own.segments()[..4],
        _ => false,
    }
}

/// The address this computer would send from. It asks the system's own table;
/// connecting a UDP socket sends nothing.
fn source_for(ip: IpAddr) -> Option<IpAddr> {
    let any = match ip {
        IpAddr::V4(_) => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
    };
    let socket = UdpSocket::bind((any, 0)).ok()?;
    socket.connect((ip, 443)).ok()?;
    socket.local_addr().ok().map(|own| own.ip())
}

/// The site `url` belongs to: `toko.example` for `www.toko.example`.
pub(super) fn site_of(url: &Url) -> String {
    let host = url.host_str().unwrap_or_default();
    registrable_domain(host).unwrap_or_else(|| host.to_ascii_lowercase())
}

/// The host as a person reads it.
pub(super) fn shown_host(url: &Url) -> &str {
    let host = url.host_str().unwrap_or_default();
    host.strip_prefix("www.").unwrap_or(host)
}

/// Whether `url` looks like the page where a site asks who is there.
pub(super) fn is_sign_in(url: &Url) -> bool {
    let host = url.host_str().unwrap_or_default();
    let first = host.split('.').next().unwrap_or_default();
    let mut parts = url.path_segments().into_iter().flatten();
    SIGN_IN.contains(&first)
        || parts.any(|part| {
            let part = part.to_ascii_lowercase();
            let part = part.split('.').next().unwrap_or_default();
            SIGN_IN.contains(&part)
        })
}

#[cfg(test)]
#[path = "address_tests.rs"]
mod tests;
