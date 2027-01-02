//! The answer to an async question of an idle chat.
//!
//! Codex starts a turn of its own when such an answer reaches it between
//! turns. Nobody owns that turn: it has no end event, its errors are lost,
//! the answer is not in the transcript, and a crew member's chat is not put
//! in the mode it must ask in. So the host sends the answer as an ordinary
//! prompt instead (`web::prompt_turn`) and closes the agent's form empty.
//! While a turn runs, the agent takes the answer into that turn itself.

use std::sync::Arc;

use agent_client_protocol::v1::schema::{ContentBlock, TextContent};
use serde_json::{Map, Value};

use crate::acp::{AcpManager, AgentId, SessionId};
use crate::web::prompt_turn::{
    accept_prompt_turn, complete_prompt_turn, PromptAdmission, PromptTurnRequest, TurnOrigin,
};
use crate::web::WsRelaySink;

/// The option Codex adds for an own answer. It is no answer by itself.
const OWN_ANSWER_OPTION: &str = "None of the above";
/// What the field for an own answer is called after its question's name.
const OWN_ANSWER_SUFFIXES: [&str; 2] = ["_custom", "_note"];

/// Whether an `elicitation_request` payload is an async question.
pub(crate) fn is_async(request: &Value) -> bool {
    request.get("asyncDelivery") == Some(&Value::Bool(true))
}

/// Deliver an accepted answer to the async question `request_id`. `None`
/// when this is no such answer, and the caller forwards it as any other.
pub(crate) async fn deliver(
    acp: &Arc<AcpManager>,
    relay: &Arc<WsRelaySink>,
    agent: &AgentId,
    request_id: &str,
    action: &str,
    content: Option<&Map<String, Value>>,
) -> Option<Result<(), String>> {
    let content = content.filter(|_| action == "accept")?;
    let request = relay.elicitations().claim_async(request_id, agent)?;
    let session = SessionId::new(request["sessionId"].as_str().unwrap_or_default());
    let forward = |content: Map<String, Value>| {
        acp.respond_elicitation(
            agent,
            request_id.to_string(),
            action.to_string(),
            Some(content),
        )
    };
    let delivered = async {
        let Some(text) = render(&request, content) else {
            return forward(content.clone()).await;
        };
        if acp.is_turn_active(agent, session.clone()).await? {
            return forward(content.clone()).await;
        }
        match start_turn(acp, relay, agent, &session, text).await {
            Ok(()) => {}
            // A turn began meanwhile: the answer joins it.
            Err(error) if crate::acp::chat_turn::is_busy(&error) => {
                return forward(content.clone()).await;
            }
            Err(error) => {
                log::warn!(
                    "[acp] the answer to async question {request_id} started no turn ({})",
                    error.kind()
                );
                return Err(error.into_message());
            }
        }
        log::info!("[acp] the answer to async question {request_id} started a turn");
        // An empty answer closes the agent's form and sends nothing.
        if forward(Map::new()).await.is_err() {
            log::debug!("[acp] async question {request_id} was closed already");
        }
        Ok(())
    }
    .await;
    match delivered {
        Ok(()) => Some(Ok(())),
        Err(error) if error.starts_with("unknown elicitation request") => Some(Ok(())),
        Err(error) => {
            // The user can answer again.
            relay.elicitations().register_event(&request);
            Some(Err(error))
        }
    }
}

async fn start_turn(
    acp: &Arc<AcpManager>,
    relay: &Arc<WsRelaySink>,
    agent: &AgentId,
    session: &SessionId,
    text: String,
) -> Result<(), crate::web::prompt_turn::PromptTurnError> {
    let blocks = vec![ContentBlock::Text(TextContent::new(text))];
    let request = PromptTurnRequest {
        agent_id: agent.clone(),
        session_id: session.clone(),
        content: blocks.clone(),
        record_content: blocks,
        turn_id: Some(format!("async-answer-{}", uuid::Uuid::new_v4())),
        origin: TurnOrigin::User,
    };
    if let PromptAdmission::Running(running) = accept_prompt_turn(acp, relay, request).await? {
        let acp = Arc::clone(acp);
        tokio::spawn(async move {
            if complete_prompt_turn(&acp, running).await.is_err() {
                log::warn!("[acp] the turn an async answer started failed");
            }
        });
    }
    Ok(())
}

fn text_of<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

/// The question a companion field belongs to.
fn owner_of<'a>(name: &'a str, fields: &[Value]) -> Option<&'a str> {
    let owner = OWN_ANSWER_SUFFIXES
        .iter()
        .find_map(|suffix| name.strip_suffix(suffix))?;
    fields
        .iter()
        .any(|field| field["name"] == owner && is_choice(field))
        .then_some(owner)
}

fn is_choice(field: &Value) -> bool {
    matches!(field["kind"].as_str(), Some("enum" | "multi-enum"))
}

fn values(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::String(text)) if !text.trim().is_empty() => vec![text.trim().to_string()],
        Some(Value::Array(items)) => items.iter().flat_map(|item| values(Some(item))).collect(),
        Some(value @ (Value::Number(_) | Value::Bool(_))) => vec![value.to_string()],
        _ => Vec::new(),
    }
}

/// `question_10` after `question_2`: the host lists optional fields by name.
fn order(name: &str) -> (&str, u64) {
    let stem = name.trim_end_matches(|c: char| c.is_ascii_digit());
    (stem, name[stem.len()..].parse().unwrap_or(0))
}

/// The answers as the user reads them, each question quoted above its
/// answer, which is how Codex shows them too. `None` when nothing is
/// answered.
fn render(request: &Value, content: &Map<String, Value>) -> Option<String> {
    let fields = request["fields"].as_array().map_or(&[][..], Vec::as_slice);
    let mut questions: Vec<&Value> = fields
        .iter()
        .filter(|field| owner_of(field["name"].as_str().unwrap_or_default(), fields).is_none())
        .collect();
    questions.sort_by_key(|field| order(field["name"].as_str().unwrap_or_default()));
    let single = questions.len() == 1;
    let replies: Vec<String> = questions
        .into_iter()
        .filter_map(|field| {
            let name = field["name"].as_str()?;
            let companion = fields
                .iter()
                .filter_map(|other| other["name"].as_str())
                .find(|other| owner_of(other, fields) == Some(name));
            let mut answer: Vec<String> = values(content.get(name))
                .into_iter()
                .filter(|value| !(companion.is_some() && value == OWN_ANSWER_OPTION))
                .map(|value| label(field, value))
                .collect();
            answer.extend(values(companion.and_then(|own| content.get(own))));
            if answer.is_empty() {
                return None;
            }
            let question = [text_of(field, "title"), text_of(field, "description")]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ");
            let question = match (question.is_empty(), single) {
                (false, _) => question,
                (true, true) => text_of(request, "message").unwrap_or(name).to_string(),
                (true, false) => name.to_string(),
            };
            let quoted: Vec<String> = question.lines().map(|line| format!("> {line}")).collect();
            Some(format!("{}\n\n{}", quoted.join("\n"), answer.join("\n\n")))
        })
        .collect();
    (!replies.is_empty()).then(|| replies.join("\n\n"))
}

fn label(field: &Value, value: String) -> String {
    field["options"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|option| option["value"] == value.as_str())
        .and_then(|option| text_of(option, "label"))
        .map_or(value, str::to_string)
}

#[cfg(test)]
#[path = "async_answer_tests.rs"]
mod tests;
