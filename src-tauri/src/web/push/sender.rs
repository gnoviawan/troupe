use std::{net::{IpAddr, SocketAddr}, time::Duration};
use super::{crypto, vapid::VapidKey, Error};

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Delivered,
    Gone,
    RetryAfter(Duration),
    Rejected(u16),
}

pub fn validate_endpoint(endpoint: &str) -> Result<reqwest::Url, Error> {
    let url = reqwest::Url::parse(endpoint)?;
    if url.scheme() != "https" || url.port_or_known_default() != Some(443)
        || !url.username().is_empty() || url.password().is_some() || url.fragment().is_some() {
        return Err("invalid push endpoint".into());
    }
    let host = url.host_str().ok_or("missing push host")?;
    if let Ok(ip) = host.trim_matches(['[', ']']).parse::<IpAddr>() {
        if !public_address(ip) { return Err("non-public push endpoint".into()); }
    }
    Ok(url)
}

fn public_address(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let value = u32::from(ip);
            const SPECIAL: &[(u32, u32)] = &[
                (0x00000000, 8), (0x0a000000, 8), (0x64400000, 10),
                (0x7f000000, 8), (0xa9fe0000, 16), (0xac100000, 12),
                (0xc0000000, 24), (0xc0000200, 24), (0xc0586300, 24),
                (0xc0a80000, 16), (0xc6120000, 15), (0xc6336400, 24),
                (0xcb007100, 24), (0xe0000000, 4), (0xf0000000, 4),
                (0xffffffff, 32),
            ];
            !SPECIAL.iter().any(|&(base, bits)| value >> (32 - bits) == base >> (32 - bits))
        }
        IpAddr::V6(ip) => {
            let value = u128::from(ip);
            // Translation prefixes carry an IPv4 destination in the low 32 bits.
            if value >> 32 == 0xffff || value >> 32 == 0x0064ff9b0000000000000000
                || value >> 80 == 0x0064ff9b0001 {
                return public_address(IpAddr::V4(std::net::Ipv4Addr::from(value as u32)));
            }
            const SPECIAL: &[(u128, u32)] = &[
                (0, 128), (1, 128),
                (0x01000000000000000000000000000000, 64),
                (0x20010000000000000000000000000000, 23),
                (0x20010db8000000000000000000000000, 32),
                (0x20020000000000000000000000000000, 16),
                (0x3fff0000000000000000000000000000, 20),
                (0xfc000000000000000000000000000000, 7),
                (0xfe800000000000000000000000000000, 10),
                (0xff000000000000000000000000000000, 8),
            ];
            !SPECIAL.iter().any(|&(base, bits)| value >> (128 - bits) == base >> (128 - bits))
                && value >> 125 == 1
        }
    }
}

fn parse_http_date(raw: &str) -> Option<i64> {
    if let Ok(date) = chrono::DateTime::parse_from_rfc2822(raw) {
        return Some(date.timestamp());
    }
    // RFC 9110 §5.6.7 obsolete HTTP-date formats: RFC 850 and asctime.
    if let Ok(naive) = chrono::NaiveDateTime::parse_from_str(raw, "%A, %d-%b-%y %H:%M:%S GMT") {
        return Some(naive.and_utc().timestamp());
    }
    if let Ok(naive) = chrono::NaiveDateTime::parse_from_str(raw, "%a %b %e %H:%M:%S %Y") {
        return Some(naive.and_utc().timestamp());
    }
    None
}

fn parse_retry_after(retry_after: Option<&str>) -> Option<Duration> {
    let raw = retry_after?.trim();
    let secs = raw.parse::<u64>().ok().or_else(|| {
        parse_http_date(raw).map(|ts| (ts - chrono::Utc::now().timestamp()).max(0) as u64)
    })?;
    Some(Duration::from_secs(secs))
}

pub fn classify(status: u16, retry_after: Option<&str>) -> Outcome {
    match status {
        200..=299 => Outcome::Delivered,
        404 | 410 => Outcome::Gone,
        429 => Outcome::RetryAfter(parse_retry_after(retry_after).unwrap_or(Duration::from_secs(60))),
        503 => match parse_retry_after(retry_after) {
            Some(delay) => Outcome::RetryAfter(delay),
            None => Outcome::Rejected(503),
        },
        code => Outcome::Rejected(code),
    }
}

pub fn build_request(client: &reqwest::Client, url: &reqwest::Url, public_key: &[u8], auth: &[u8],
    payload: &[u8], vapid: &VapidKey, ttl: u32) -> Result<reqwest::Request, Error> {
    let body = crypto::encrypt(payload, public_key, auth)?;
    Ok(client.post(url.clone()).header("TTL", ttl.min(300).to_string())
        // Without it a phone in deep sleep gets the message only when it wakes (RFC 8030 §5.3).
        .header("Urgency", "high")
        .header("Content-Encoding", "aes128gcm")
        .header("Content-Type", "application/octet-stream")
        .header("Authorization", vapid.authorization(url)?).body(body).build()?)
}

pub async fn send(endpoint: &str, public_key: &[u8], auth: &[u8], payload: &[u8],
    vapid: &VapidKey, ttl: u32) -> Result<Outcome, Error> {
    let url = validate_endpoint(endpoint)?;
    let host = url.host_str().ok_or("missing push host")?;
    let addresses: Vec<SocketAddr> = tokio::time::timeout(Duration::from_secs(10),
        tokio::net::lookup_host((host.trim_matches(['[', ']']), 443))).await??.collect();
    if addresses.is_empty() || addresses.iter().any(|a| !public_address(a.ip())) {
        tracing::warn!("push DNS rejected non-public destination");
        return Err("non-public push DNS result".into());
    }
    // Pin the checked DNS answers and disable proxies to prevent rebinding or bypass.
    let client = reqwest::Client::builder().no_proxy()
        .redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(20))
        .resolve_to_addrs(host, &addresses).build()?;
    let response = client.execute(build_request(&client, &url, public_key, auth, payload, vapid, ttl)?).await?;
    let status = response.status().as_u16();
    tracing::info!(status, "push service response");
    Ok(classify(status, response.headers().get("retry-after").and_then(|v| v.to_str().ok())))
}
