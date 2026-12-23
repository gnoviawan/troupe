//! Which tools of a crew member's apps a routine can check, and the limits on
//! how often a person's dialog may start those apps.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use futures::future::{BoxFuture, FutureExt, Shared, WeakShared};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::Value;
use tokio::sync::OwnedMutexGuard;

use super::mcp::{ServerStatus, ServerTools, ToolSchema};
use super::scope::Scope;
use super::service::{AutomationService, ServiceError, ServiceResult};
use crate::crew::model::MemberId;

pub(super) const MAX_TOOLS: usize = 100;
const MAX_DESCRIPTION_CHARS: usize = 300;
const MAX_SCHEMA_BYTES: usize = 16 * 1024;
const SAMPLE_WAIT: Duration = Duration::from_secs(5);

/// One of a member's apps, for a person who picks what a routine watches.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckableApp {
    pub server_id: String,
    pub name: String,
    pub status: AppStatus,
    /// Only tools that say they only read, at most [`MAX_TOOLS`].
    pub tools: Vec<CheckableTool>,
    /// How many tools do not say so.
    pub not_checkable: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AppStatus {
    Ready,
    SignInNeeded,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckableTool {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Left out when it is over [`MAX_SCHEMA_BYTES`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_schema: Option<Value>,
}

type Listing = BoxFuture<'static, Vec<CheckableApp>>;

/// The calls to members' apps that are under way for a person.
#[derive(Default)]
pub(super) struct AppCalls {
    /// Weak: a listing that nobody waits for any more is not picked up again,
    /// its deadline would have passed meanwhile.
    listings: Mutex<HashMap<MemberId, WeakShared<Listing>>>,
    samples: Mutex<HashMap<MemberId, Arc<tokio::sync::Mutex<()>>>>,
}

impl AppCalls {
    fn listing(&self, member: &MemberId, start: impl FnOnce() -> Listing) -> Shared<Listing> {
        let mut listings = self.listings.lock();
        if let Some(running) = listings.get(member).and_then(WeakShared::upgrade) {
            return running;
        }
        let started = start().shared();
        if let Some(weak) = started.downgrade() {
            listings.insert(member.clone(), weak);
        }
        started
    }

    /// The member's turn to sample, held until it is dropped.
    pub(super) async fn sample_turn(
        &self,
        member: &MemberId,
    ) -> ServiceResult<OwnedMutexGuard<()>> {
        let turn = Arc::clone(self.samples.lock().entry(member.clone()).or_default());
        tokio::time::timeout(SAMPLE_WAIT, turn.lock_owned())
            .await
            .map_err(|_| {
                ServiceError::InvalidInput(
                    "one of this member's apps is still being asked; try again in a moment"
                        .to_string(),
                )
            })
    }
}

impl AutomationService {
    /// Lists `member`'s apps now. An app that fails says so and hides no
    /// other. Callers at the same time share one listing.
    pub async fn app_checks(&self, member: &MemberId) -> Vec<CheckableApp> {
        let listing = self.app_calls.listing(member, || {
            let mcp = Arc::clone(self.engine().mcp());
            let scope = Scope::member_key(member);
            async move {
                let servers = mcp.refresh(&scope).await;
                servers.into_iter().map(checkable).collect()
            }
            .boxed()
        });
        listing.await
    }
}

fn checkable(server: ServerTools) -> CheckableApp {
    let listed = server.tools.len();
    let mut tools: Vec<ToolSchema> = server.tools;
    tools.retain(|tool| tool.read_only);
    CheckableApp {
        server_id: server.server_id,
        name: server.name,
        status: match server.status {
            ServerStatus::Connected => AppStatus::Ready,
            ServerStatus::AuthRequired => AppStatus::SignInNeeded,
            ServerStatus::Unavailable => AppStatus::Unavailable,
        },
        not_checkable: listed - tools.len(),
        tools: tools
            .into_iter()
            .take(MAX_TOOLS)
            .map(checkable_tool)
            .collect(),
    }
}

fn checkable_tool(tool: ToolSchema) -> CheckableTool {
    let fits = tool.input_schema.to_string().len() <= MAX_SCHEMA_BYTES;
    CheckableTool {
        name: tool.name,
        description: tool
            .description
            .map(|text| clip(text.trim(), MAX_DESCRIPTION_CHARS))
            .filter(|text| !text.is_empty()),
        input_schema: fits.then_some(tool.input_schema),
    }
}

/// `text` in at most `max` characters, the last one `…` when it was cut.
pub(super) fn clip(text: &str, max: usize) -> String {
    if text.chars().nth(max).is_none() {
        return text.to_string();
    }
    let mut cut: String = text.chars().take(max - 1).collect();
    cut.push('…');
    cut
}
