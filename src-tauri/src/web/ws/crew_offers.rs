//! What the approval ledger tells about members, over `/ws`: rule offers and
//! their answers, and what was done without asking (`crate::crew::offers`).

use super::crew_approvals::{answer_what_waits, approval_device};
use super::crew_routines::{on_crew, Refusal};
use super::*;
use crate::crew::offers::{accept_offer, rule_offers};
use crate::crew::{CrewError, CrewStore};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OffersPayload {
    member_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum OfferAnswer {
    Accept,
    KeepAsking,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AnswerPayload {
    offer_id: String,
    answer: OfferAnswer,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DoneAlonePayload {
    member_id: Option<String>,
    since: u64,
}

fn parse<T: serde::de::DeserializeOwned>(payload: &Value) -> Result<T, Refusal> {
    // The error may quote what was sent, so it goes back and is not logged.
    serde_json::from_value(payload.clone())
        .map_err(|error| Refusal::invalid(format!("malformed offer request: {error}")))
}

pub(super) fn handle_crew_offers(
    id: String,
    request: &str,
    payload: &Value,
    env: &HandlerEnv,
) -> WsReply {
    let Some(crew) = crate::crew::installed() else {
        return WsReply::err(
            id,
            WsErrorCode::Unsupported,
            "Crew is not available on this host",
        );
    };
    if request == "crew_rule_offer_answer" && !keeps_asking(payload) {
        if let Some(refusal) = super::dispatch::approve_capability_refusal(&id, env) {
            return refusal;
        }
    }
    let answered = match request {
        "crew_rule_offers" => offers(payload, &crew),
        "crew_rule_offer_answer" => answer(payload, &crew, env),
        "crew_done_alone" => done_alone(payload, &crew),
        other => Err(Refusal::invalid(format!("unknown offer request {other}"))),
    };
    match answered {
        Ok(payload) => WsReply::ok(id, Some(payload)),
        Err(refused) => {
            info!("[crew-offers] {request} refused ({})", refused.code);
            refused.reply(id)
        }
    }
}

/// Whether the answer in `payload` makes no rule. Anything else needs the
/// approving right.
pub(super) fn keeps_asking(payload: &Value) -> bool {
    payload["answer"] == "keep_asking"
}

fn offers(payload: &Value, crew: &CrewStore) -> Result<Value, Refusal> {
    let OffersPayload { member_id } = parse(payload)?;
    if let Some(member) = &member_id {
        on_crew(crew, member)?;
    }
    Ok(json!({ "offers": rule_offers(crew, member_id.as_deref()) }))
}

fn answer(payload: &Value, crew: &CrewStore, env: &HandlerEnv) -> Result<Value, Refusal> {
    let asked: AnswerPayload = parse(payload)?;
    let id = asked.offer_id.as_str();
    let closed = || Refusal::new("not_found", "this offer is no longer open");
    let not_saved = |error: CrewError| Refusal::new(error.code(), error.to_string());
    match asked.answer {
        OfferAnswer::Accept => {
            let device = approval_device(env).map(|(id, _)| id);
            let made = accept_offer(crew, id, device).map_err(not_saved)?;
            let rule = made.ok_or_else(closed)?;
            info!(
                "[crew-offers] {} may use a tool by rule {}",
                rule.member_id, rule.id
            );
            answer_what_waits(env);
            Ok(json!({ "rule": rule }))
        }
        OfferAnswer::KeepAsking => {
            let offers = rule_offers(crew, None);
            let offer = offers.iter().find(|offer| offer.id == id);
            crew.keep_asking(offer.ok_or_else(closed)?)
                .map_err(not_saved)?;
            Ok(json!({}))
        }
    }
}

fn done_alone(payload: &Value, crew: &CrewStore) -> Result<Value, Refusal> {
    let DoneAlonePayload { member_id, since } = parse(payload)?;
    if let Some(member) = &member_id {
        on_crew(crew, member)?;
    }
    Ok(json!(crew.done_alone(member_id.as_deref(), since)))
}

#[cfg(test)]
#[path = "crew_offers_tests.rs"]
mod tests;
