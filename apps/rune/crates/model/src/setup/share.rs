//! Settings → About → Connect another device (`ServerQrPanel`, `server-qr-url.ts`): the
//! phone-scannable URL of a standalone server, the write admission that URL carries, and the QR
//! code's module grid. Pure: the app reads the page origin and token and draws.

use super::Answers;

/// What the panel shows (`ServerShareUrlResult`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Share {
    /// The URL the QR encodes and Copy link copies (with `#token=` when there is one), and the
    /// bare origin that is safe to show.
    Ready { share_url: String, display_origin: String, has_token: bool },
    /// Why there is no scannable URL.
    Unavailable(&'static str),
}

pub const LOOPBACK_ONLY: &str = "This server is bound to localhost only (127.0.0.1), so other devices cannot reach it. Switch to all interfaces (0.0.0.0) in Server settings to connect from a phone.";
pub const NO_LAN_ADDRESS: &str = "Could not detect a LAN IP address for this server. Open Troupe using its network address or run `troupe-server qr --host <ip>` on the host.";
pub const NO_CONFIG: &str = "Open Troupe using this server’s network address or run `troupe-server qr` on the host to generate a phone-scannable QR code.";

/// The panel's trust warning when the link carries a token.
#[must_use]
pub fn token_warning(allow_writes: bool) -> &'static str {
    if allow_writes {
        "This link carries your access token (after the #). Anyone who has it can prompt agents, run commands, and edit files on this server. Share it only with devices you trust."
    } else {
        "This link carries your access token (after the #). Anyone who has it can view sessions on this server. Share it only with devices you trust."
    }
}

/// `isIpv4Loopback`: all of 127.0.0.0/8.
fn is_ipv4_loopback(host: &str) -> bool {
    let parts: Vec<&str> = host.split('.').collect();
    if parts.len() != 4 {
        return false;
    }
    let octets: Option<Vec<u16>> = parts
        .iter()
        .map(|p| (!p.is_empty() && p.len() <= 3 && p.bytes().all(|b| b.is_ascii_digit())).then(|| p.parse::<u16>().ok()).flatten())
        .collect();
    matches!(octets, Some(o) if o.iter().all(|n| *n <= 255) && o[0] == 127)
}

/// `isLoopbackHostname`, one trailing DNS dot dropped.
#[must_use]
pub fn is_loopback_hostname(hostname: &str) -> bool {
    let h = crate::js_trim(hostname).to_lowercase();
    let h = h.strip_suffix('.').unwrap_or(&h);
    h == "localhost" || is_ipv4_loopback(h) || h == "::1" || h == "[::1]" || h.ends_with(".localhost")
}

fn keeps_page_origin(origin: &str, hostname: &str) -> bool {
    !hostname.is_empty() && !is_loopback_hostname(hostname) && !origin.trim_end_matches('/').is_empty()
}

/// `shareLinkAllowsWrites`: a kept page origin admits what this page admits; a substituted LAN
/// host admits what the server config says.
#[must_use]
pub fn link_allows_writes(origin: &str, hostname: &str, admits_writes: bool, allow_remote_writes: bool) -> bool {
    if keeps_page_origin(origin, hostname) { admits_writes } else { allow_remote_writes }
}

fn is_wildcard_bind(host: &str) -> bool {
    matches!(crate::js_trim(host).to_lowercase().as_str(), "0.0.0.0" | "::" | "[::]" | "all" | "any")
}

/// `buildServerShareUrl`: the page origin when it is not loopback; otherwise the LAN host the
/// server detected on a wildcard bind. A token rides on the `#token=` fragment.
#[must_use]
pub fn share_url(origin: &str, hostname: &str, config: Option<&Answers>, lan_host: Option<&str>, token: Option<&str>) -> Share {
    let clean_origin = origin.trim_end_matches('/');
    let display_origin = if keeps_page_origin(origin, hostname) {
        clean_origin.to_owned()
    } else {
        match config {
            Some(config) if is_wildcard_bind(&config.host) => {
                let Some(detected) = lan_host.map(crate::js_trim).filter(|h| !h.is_empty()) else {
                    return Share::Unavailable(NO_LAN_ADDRESS);
                };
                let host = if detected.contains(':') && !detected.starts_with('[') { format!("[{detected}]") } else { detected.to_owned() };
                let port = config.port.map_or(String::new(), |p| format!("{p}"));
                format!("http://{host}:{port}")
            }
            Some(_) => return Share::Unavailable(LOOPBACK_ONLY),
            None => return Share::Unavailable(NO_CONFIG),
        }
    };
    let token = token.map(crate::js_trim).filter(|t| !t.is_empty());
    let share_url = match token {
        Some(token) => format!("{display_origin}/#token={}", super::encode_uri_component(token)),
        None => format!("{display_origin}/"),
    };
    Share::Ready { share_url, display_origin, has_token: token.is_some() }
}

/// The QR modules quiet zone on every side (`marginSize={4}`).
pub const QUIET: usize = 4;

/// The QR code of `text` at error correction level M (`level="M"`), with its quiet zone: the
/// side in modules and the dark modules row by row. `None` when the text does not fit a code.
#[must_use]
pub fn qr_modules(text: &str) -> Option<(usize, Vec<bool>)> {
    let code = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M).ok()?;
    let inner = code.width();
    let side = inner + 2 * QUIET;
    let colors = code.to_colors();
    let mut dark = vec![false; side * side];
    for y in 0..inner {
        for x in 0..inner {
            dark[(y + QUIET) * side + x + QUIET] = colors[y * inner + x] == qrcode::Color::Dark;
        }
    }
    Some((side, dark))
}

/// The modules as an RGBA bitmap, `scale` pixels a module: black on white.
#[must_use]
pub fn qr_rgba(side: usize, dark: &[bool], scale: usize) -> Vec<u8> {
    let px = side * scale;
    let mut out = vec![255u8; px * px * 4];
    for y in 0..px {
        for x in 0..px {
            if dark[(y / scale) * side + x / scale] {
                let i = (y * px + x) * 4;
                out[i..i + 3].fill(0);
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "share_tests.rs"]
mod tests;
