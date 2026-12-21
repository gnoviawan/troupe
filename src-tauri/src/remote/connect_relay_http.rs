//! Relayed HTTP requests: the per-request gate and the forward to the local
//! listener.

use std::collections::HashMap;
use std::path::Path;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};

use super::{ControlFrame, RELAY_FORWARDED_IP};
use crate::web::auth::connect_grant::ConnectConfigFile;

#[derive(Clone, Copy)]
pub(super) enum HttpGate {
    Allow,
    E2eeOnly,
    Unavailable,
}

pub(super) fn evaluate_http_gate(state_dir: &Path, path: &str) -> HttpGate {
    if path == "/health" {
        return HttpGate::Allow;
    }
    match ConnectConfigFile::load(state_dir) {
        Ok(Some(c)) if c.linked && !c.e2ee_only => HttpGate::Allow,
        Ok(Some(c)) if c.e2ee_only => HttpGate::E2eeOnly,
        _ => HttpGate::Unavailable,
    }
}

fn json_http_res(req_id: String, status: u16, body: &[u8]) -> ControlFrame {
    let mut headers = HashMap::new();
    headers.insert("content-type".into(), "application/json".into());
    ControlFrame::HttpRes {
        req_id,
        status,
        headers,
        body_b64: B64.encode(body),
    }
}

fn empty_http_res(req_id: String, status: u16) -> ControlFrame {
    ControlFrame::HttpRes {
        req_id,
        status,
        headers: HashMap::new(),
        body_b64: String::new(),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn forward_local_http(
    client: &reqwest::Client,
    local_port: u16,
    gate: HttpGate,
    req_id: String,
    method: &str,
    path: &str,
    headers: HashMap<String, String>,
    body_b64: &str,
) -> ControlFrame {
    match gate {
        HttpGate::Allow => {}
        HttpGate::E2eeOnly => {
            return json_http_res(
                req_id,
                403,
                br#"{"success":false,"code":"E2EE_ONLY","error":"End-to-end encrypted relay mode is enabled on this host"}"#,
            );
        }
        HttpGate::Unavailable => {
            return json_http_res(
                req_id,
                503,
                br#"{"success":false,"code":"E2EE_GATE_UNAVAILABLE","error":"Host Troupe Connect configuration is unavailable or unlinked"}"#,
            );
        }
    }

    let safe_path = if path.starts_with('/') { path.to_string() } else { format!("/{path}") };
    let target_url = format!("http://127.0.0.1:{local_port}{safe_path}");
    let Ok(http_method) = reqwest::Method::from_bytes(method.as_bytes()) else {
        return empty_http_res(req_id, 400);
    };
    let body_bytes = if body_b64.is_empty() {
        Vec::new()
    } else {
        let Ok(decoded) = B64.decode(body_b64.as_bytes()) else {
            return empty_http_res(req_id, 400);
        };
        decoded
    };

    let mut builder = client.request(http_method, &target_url);
    for (k, v) in headers {
        let lower = k.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "host" | "origin" | "connection" | "content-length" | "accept-encoding"
                | "x-forwarded-for" | "x-real-ip" | "cf-connecting-ip"
        ) {
            continue;
        }
        builder = builder.header(k, v);
    }
    builder = builder.header("x-forwarded-for", RELAY_FORWARDED_IP);
    if !body_bytes.is_empty() {
        builder = builder.body(body_bytes);
    }

    match builder.send().await {
        Ok(resp) => {
            let status = resp.status().as_u16();
            let mut out_headers = HashMap::new();
            for (k, v) in resp.headers() {
                let lower = k.as_str().to_ascii_lowercase();
                if matches!(lower.as_str(), "transfer-encoding" | "connection" | "content-length") {
                    continue;
                }
                if let Ok(val) = v.to_str() {
                    out_headers.insert(k.as_str().to_string(), val.to_string());
                }
            }
            let Ok(bytes) = resp.bytes().await else {
                return empty_http_res(req_id, 502);
            };
            ControlFrame::HttpRes {
                req_id,
                status,
                headers: out_headers,
                body_b64: B64.encode(&bytes),
            }
        }
        Err(_) => empty_http_res(req_id, 502),
    }
}
