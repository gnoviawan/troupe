//! Secret values never cross this process. Only metadata and masked results do.
use super::TermulPlanServer;
use crate::acp::host_mcp::{
    secrets::{ExecInput, RequestInput},
    FrameKind, FrameRequest,
};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::{tool, tool_router};
#[tool_router(router = secrets_tool_router, vis = "pub(super)")]
impl TermulPlanServer {
    #[tool(
        name = "secret_request",
        description = "Ask the user for a credential on a secure password card. Supply only its name and purpose. Never ask for the value in chat. Returns stored NAME or cancelled; values stay on the host."
    )]
    async fn secret_request(
        &self,
        Parameters(input): Parameters<RequestInput>,
        cancelled: tokio_util::sync::CancellationToken,
    ) -> String {
        let req = FrameRequest {
            secret_request: Some(input),
            ..self.frame(FrameKind::SecretRequest)
        };
        tokio::select! { reply = super::exchange_frame(&self.config, req) => secret_reply(reply), () = cancelled.cancelled() => "cancelled".into() }
    }
    #[tool(
        name = "secret_exec",
        description = "Run a shell command on the host with named credentials in environment variables. Refer to secrets as $NAME in the command. Never try to print or exfiltrate them. Output is masked. Missing credential returns secret_missing:NAME; call secret_request. Default timeout 120 seconds, max 600."
    )]
    async fn secret_exec(
        &self,
        Parameters(input): Parameters<ExecInput>,
        cancelled: tokio_util::sync::CancellationToken,
    ) -> String {
        let req = FrameRequest {
            secret_exec: Some(input),
            ..self.frame(FrameKind::SecretExec)
        };
        tokio::select! { reply = super::exchange_frame(&self.config, req) => secret_reply(reply), () = cancelled.cancelled() => "cancelled".into() }
    }
    #[tool(
        name = "secret_list",
        description = "List credential names available in this chat's project. Never returns values."
    )]
    async fn secret_list(&self) -> String {
        secret_reply(super::exchange_frame(&self.config, self.frame(FrameKind::SecretList)).await)
    }
}
fn secret_reply(reply: Result<crate::acp::host_mcp::FrameReply, String>) -> String {
    match reply {
        Ok(r) if r.ok => match r.result {
            Some(serde_json::Value::String(s)) => s,
            Some(v) => v.to_string(),
            None => String::new(),
        },
        Ok(r) => r
            .error
            .unwrap_or_else(|| "credential operation failed".into()),
        Err(_) => "credential transport failed".into(),
    }
}
