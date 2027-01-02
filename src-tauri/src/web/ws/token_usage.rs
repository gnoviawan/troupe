//! `list_token_usage`: tokens per day, agent and model from the transcripts of
//! this host.

use std::sync::LazyLock;

use super::*;
use crate::acp::token_usage::{pi_sessions_dir, TokenUsageReader, TranscriptAgent, TranscriptRoot};

/// Shared by every client: it remembers the transcripts it has read.
static READER: LazyLock<TokenUsageReader> = LazyLock::new(TokenUsageReader::default);

const DEFAULT_DAYS: u32 = 30;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ListTokenUsagePayload {
    #[serde(default)]
    days: Option<u32>,
    /// Minutes east of UTC of the client's clock.
    #[serde(default)]
    utc_offset_minutes: i32,
}

pub(super) async fn handle_list_token_usage(
    id: String,
    payload: &Value,
    acp: &Arc<AcpManager>,
) -> WsReply {
    let refused = |message: String| WsReply::err(id.clone(), WsErrorCode::Unsupported, message);
    let parsed: ListTokenUsagePayload = match serde_json::from_value(payload.clone()) {
        Ok(parsed) => parsed,
        Err(error) => {
            return refused(format!(
                "malformed list_token_usage payload (want days?, utcOffsetMinutes?): {error}"
            ))
        }
    };
    let Some(offset) = parsed
        .utc_offset_minutes
        .checked_mul(60)
        .and_then(chrono::FixedOffset::east_opt)
    else {
        return refused("list_token_usage: utcOffsetMinutes is not a time zone".to_string());
    };
    let days = parsed.days.unwrap_or(DEFAULT_DAYS);
    let mut roots = match transcript_roots(acp) {
        Ok(roots) => roots,
        Err(error) => {
            warn!(error = %error, "list_token_usage could not list the accounts");
            return refused(error);
        }
    };
    // Like the others, a manager without host state reads no Pi sessions.
    let hosted = acp.codex_agent().state_dir().is_some();
    let read = tokio::task::spawn_blocking(move || {
        if let Some(dir) = hosted.then(pi_sessions_dir).flatten() {
            roots.push(TranscriptRoot {
                agent: TranscriptAgent::Pi,
                dir,
            });
        }
        READER.read(&roots, days, offset, chrono::Utc::now())
    })
    .await;
    match read {
        Ok(history) => ok_with_payload(id.clone(), &history),
        Err(error) => {
            warn!(error = %error, "list_token_usage failed");
            refused("The transcripts on this host could not be read".to_string())
        }
    }
}

fn transcript_roots(acp: &AcpManager) -> Result<Vec<TranscriptRoot>, String> {
    let claude = acp.claude_agent().config_dirs()?;
    let codex = acp.codex_agent().config_dirs()?;
    let below = |agent, dirs: Vec<std::path::PathBuf>, names: &'static [&'static str]| {
        dirs.into_iter().flat_map(move |dir| {
            names.iter().map(move |name| TranscriptRoot {
                agent,
                dir: dir.join(name),
            })
        })
    };
    Ok(below(TranscriptAgent::Claude, claude, &["projects"])
        .chain(below(
            TranscriptAgent::Codex,
            codex,
            &["sessions", "archived_sessions"],
        ))
        .collect())
}

#[cfg(test)]
#[path = "token_usage_tests.rs"]
mod tests;
