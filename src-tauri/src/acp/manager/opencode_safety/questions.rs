//! Questions of an OpenCode sub-agent run, asked the way `ask_user` asks: the
//! parent agent hears of them and may answer.

use agent_client_protocol::v1::schema::{CreateElicitationRequest, CreateElicitationResponse};
use agent_client_protocol::Responder;
use serde_json::{json, Map, Value};

use super::super::*;
use crate::acp::host_mcp::parent::HostPlanServer;
use crate::acp::host_mcp::{TermulAskUserInput, TermulAskUserOption};
use crate::acp::vendor::opencode::safety::ASK_META;

const CUSTOM: &str = "_custom";
const RENAMED: &str = "troupe_oc_q";

#[derive(Debug, Clone)]
pub(in super::super) struct Question {
    key: String,
    many: bool,
    custom: bool,
    /// Label and value of each choice.
    choices: Vec<(String, String)>,
    pub(super) input: TermulAskUserInput,
}

fn words<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value[key].as_str().map(str::trim).filter(|w| !w.is_empty())
}

/// The questions of a form of OpenCode's `question` tool. `None` for any other
/// form: the choice of a web search provider stays the user's.
pub(super) fn read(form: &Value) -> Option<Vec<Question>> {
    let schema = &form["requestedSchema"];
    if form["mode"] != "form" || schema["required"].as_array().is_some_and(|r| !r.is_empty()) {
        return None;
    }
    let fields = schema["properties"].as_object()?;
    let mut questions = Vec::new();
    for (key, field) in fields {
        if let Some(base) = key.strip_suffix(CUSTOM) {
            fields.get(base)?;
            continue;
        }
        // The `asks` stage gives the fields names of its own.
        let number = key
            .strip_prefix(RENAMED)
            .or_else(|| key.strip_prefix('q'))?;
        let at: usize = number.parse().ok()?;
        let (many, options) = match field["type"].as_str()? {
            "string" => (false, field["oneOf"].as_array()?),
            "array" => (true, field["items"]["anyOf"].as_array()?),
            _ => return None,
        };
        let custom = fields.contains_key(&format!("{key}{CUSTOM}"));
        let mut choices = Vec::new();
        let mut offered = Vec::new();
        for option in options {
            let value = option["const"].as_str()?;
            let label = words(option, "title").unwrap_or(value).to_string();
            offered.push(TermulAskUserOption {
                label: label.clone(),
                description: words(option, "description").map(str::to_string),
            });
            choices.push((label, value.to_string()));
        }
        if choices.is_empty() && !custom {
            return None;
        }
        let (header, question) = match (words(field, "title"), words(field, "description")) {
            (header, Some(question)) => (header, question),
            (Some(question), None) => (None, question),
            (None, None) => return None,
        };
        let input = TermulAskUserInput {
            question: question.to_string(),
            options: offered,
            multi_select: many,
            allow_free_text: custom,
            header: header.map(str::to_string),
        };
        questions.push((
            at,
            Question {
                key: key.clone(),
                many,
                custom,
                choices,
                input,
            },
        ));
    }
    questions.sort_by_key(|(at, _)| *at);
    (!questions.is_empty()).then(|| questions.into_iter().map(|(_, q)| q).collect())
}

impl Question {
    /// Put the result of `ask_user` into the form's content.
    pub(super) fn fill(&self, result: &Value, content: &mut Map<String, Value>) {
        let mut picked: Vec<String> = result["answers"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|label| self.choices.iter().find(|(l, _)| l == label))
            .map(|(_, value)| value.clone())
            .collect();
        picked.dedup();
        let typed = words(result, "free_text").filter(|_| self.custom);
        if let Some(typed) = typed {
            content.insert(format!("{}{CUSTOM}", self.key), json!(typed));
        }
        if picked.is_empty() {
            return;
        }
        if self.many {
            content.insert(self.key.clone(), json!(picked));
        } else if typed.is_none() {
            content.insert(self.key.clone(), json!(picked[0]));
        }
    }
}

/// The questions to ask for this request, when the adapter marked it and its
/// run has a turn open.
pub(in super::super) fn bridged(
    state: &Mutex<DriverState>,
    request: &CreateElicitationRequest,
    asker: Option<&str>,
    chat: &str,
) -> Option<Vec<Question>> {
    request.meta.as_ref()?.get(ASK_META)?;
    let asker = asker?;
    {
        let state = state.lock();
        if !state.opencode().on() || asker == chat || !state.is_turn_steerable(asker) {
            return None;
        }
    }
    let questions = read(&serde_json::to_value(request).ok()?);
    if questions.is_none() {
        log::info!("[acp-opencode] this form of a sub-agent stays with the user");
    }
    questions
}

/// Ask one question after another and answer the form.
pub(in super::super) fn ask(
    server: Arc<HostPlanServer>,
    agent: String,
    session: String,
    chat: String,
    questions: Vec<Question>,
    responder: Responder<CreateElicitationResponse>,
) {
    log::info!(
        "[acp-opencode] {} question(s) of a sub-agent go the way of ask_user",
        questions.len()
    );
    tokio::spawn(async move {
        let mut content = Map::new();
        for question in questions {
            let reply = server
                .ask_user(
                    &agent,
                    &session,
                    &chat,
                    question.input.clone(),
                    std::future::pending(),
                )
                .await;
            let result = reply.result.unwrap_or_default();
            // A dismissed question stays unanswered and the run goes on, as
            // with `ask_user`.
            if result["cancelled"] != false {
                log::info!("[acp-opencode] a question of a sub-agent got no answer");
                break;
            }
            question.fill(&result, &mut content);
        }
        let answer = super::super::command_loop::elicitation_response("accept", Some(content));
        if responder.respond(answer).is_err() {
            log::warn!("[acp-opencode] the answer to a sub-agent's question was not delivered");
        }
    });
}
