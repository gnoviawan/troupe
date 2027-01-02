//! Grok's questions, plan review, MCP elicitations and folder trust.

use serde_json::{json, Map, Value};

use super::ask::{self, Action, Choice, Question, Questions, Verdict};
use super::*;

pub(super) fn ask_questions(
    core: &mut Core,
    out: &mut Out,
    id: Value,
    session: &str,
    params: &Value,
) {
    let questions = list(params, "questions")
        .iter()
        .filter_map(|q| {
            let prompt = text(q, "question")?.to_string();
            Some(Question {
                id: prompt.clone(),
                prompt,
                multi: q["multiSelect"] == json!(true) || q["multi_select"] == json!(true),
                choices: list(q, "options")
                    .iter()
                    .filter_map(|o| {
                        let label = text(o, "label")?.to_string();
                        Some(Choice {
                            id: label.clone(),
                            label,
                            description: text(o, "description").map(str::to_string),
                        })
                    })
                    .collect(),
            })
        })
        .collect();
    let Some(questions) = Questions::new(questions, true) else {
        log::warn!("[acp-vendor] grok sent no readable question");
        out.agent.push(reply(id, json!({ "outcome": "cancelled" })));
        return;
    };
    log::info!("[acp-vendor] grok asks questions");
    let form = questions.form(None, true);
    core.ask(
        out,
        id,
        session,
        form,
        Box::new(move |answered| {
            let picked = questions.picked(answered);
            if answered.action != Action::Accept || picked.is_empty() {
                return Ok(json!({ "outcome": "cancelled" }));
            }
            let (mut answers, mut notes) = (Map::new(), Map::new());
            for mut p in picked {
                if let Some(other) = p.other {
                    p.choices.push("Other".to_string());
                    notes.insert(p.id.clone(), json!({ "notes": other }));
                }
                answers.insert(p.id, json!(p.choices));
            }
            let mut result = json!({ "outcome": "accepted", "answers": answers });
            if !notes.is_empty() {
                result["annotations"] = Value::Object(notes);
            }
            Ok(result)
        }),
    );
}

pub(super) fn review_plan(
    core: &mut Core,
    out: &mut Out,
    id: Value,
    session: &str,
    params: &Value,
) {
    log::info!("[acp-vendor] grok asks for a plan review");
    let plan =
        text(params, "planContent").unwrap_or("Grok wants to leave plan mode. It wrote no plan.");
    let form = ask::plan_form("Review the plan", plan, true);
    core.ask(
        out,
        id,
        session,
        form,
        Box::new(|answered| match ask::verdict(answered) {
            Verdict::Approve => Ok(json!({ "outcome": "approved" })),
            Verdict::Revise(Some(feedback)) => {
                Ok(json!({ "outcome": "cancelled", "feedback": feedback }))
            }
            Verdict::Revise(None) => Ok(json!({ "outcome": "cancelled" })),
            Verdict::Reject(_) => Ok(json!({ "outcome": "abandoned" })),
            // An error ends the turn and keeps the plan for later.
            Verdict::None => Err(()),
        }),
    );
}

pub(super) fn elicit(core: &mut Core, out: &mut Out, id: Value, session: &str, params: &Value) {
    let message = text(params, "message").unwrap_or("An MCP server needs your input");
    let message = match text(params, "serverName") {
        Some(server) => format!("{server}: {message}"),
        None => message.to_string(),
    };
    let form = if text(params, "mode") == Some("url") {
        json!({ "mode": "url", "message": message, "url": params["url"],
            "elicitationId": params["elicitationId"] })
    } else {
        let mut schema = params["requestedSchema"].clone();
        object(&mut schema, "properties");
        schema["type"] = json!("object");
        json!({ "mode": "form", "message": message, "requestedSchema": schema })
    };
    log::info!("[acp-vendor] grok passes on an MCP elicitation");
    core.ask(
        out,
        id,
        session,
        form,
        Box::new(|answered| {
            Ok(match answered.action {
                Action::Accept => json!({ "outcome": "accept", "content": answered.content() }),
                Action::Decline => json!({ "outcome": "decline" }),
                Action::Cancel => json!({ "outcome": "cancel" }),
            })
        }),
    );
}

pub(super) fn ask_trust(core: &mut Core, out: &mut Out, id: Value, params: Value) {
    let session = text(&params, "sessionId").unwrap_or_default().to_string();
    let folder = text(&params, "workspace")
        .or_else(|| text(&params, "cwd"))
        .unwrap_or_default();
    let kinds: Vec<&str> = list(&params, "configKinds")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let what = if kinds.is_empty() {
        "project settings".to_string()
    } else {
        format!("project settings ({})", kinds.join(", "))
    };
    let message = format!(
        "This folder has {what} that can run code. Grok keeps them off until you trust the folder."
    );
    log::info!("[acp-vendor] grok asks for trust in a folder");
    let form = ask::trust_form(&message, folder);
    core.ask(
        out,
        id,
        &session,
        form,
        Box::new(|answered| {
            Ok(json!({ "outcome": if ask::trusts(answered) { "trust" } else { "reject" } }))
        }),
    );
    let key = json!(format!("troupe-vendor-{}", core.next)).to_string();
    if let Some(asked) = core.asked.get_mut(&key) {
        asked.again = Some(params);
    }
}
