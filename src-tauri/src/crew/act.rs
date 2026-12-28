//! Act: a member starts one of its own ideas. Only a member a person let act,
//! only an idea that names rules of the member, and only while each of them is
//! on and counts in such work. What a rule does not cover asks as ever: the turn's id
//! ([`is_begun_alone`](crate::automation::initiative::is_begun_alone)) tells
//! the approvals that nobody asked for the work. Logs carry ids and reasons,
//! never what an idea says.

use super::initiative::{hire, send_idea, IdeaHost};
use super::model::CrewState;
use super::place::Place;
use super::post::{is_paused, StartError};
use super::rooms::{self, Taken};
use crate::automation::engine::LookRule;
use crate::automation::initiative::{Hire, Idea, KeptIdea, StartOutcome};
use crate::web::prompt_turn::{complete_prompt_turn, RunningPrompt, TurnOrigin};

/// The rules an idea of `whose` can name: those that are on and count in work
/// it begins by itself. One for a tool the host does not know as harmless does
/// not: it would ask anyway. Nor does one for a hub such as `run_tool`, as its
/// calls may ask.
pub(super) fn rules(crew: &CrewState, whose: &Hire) -> Vec<LookRule> {
    let on = crew
        .member(whose.member.as_str())
        .filter(|member| hire(member).as_ref() == Some(whose));
    let Some(member) = on else {
        return Vec::new();
    };
    let its = crew
        .rules
        .iter()
        .filter(|rule| rule.enabled && rule.member_id == member.id && rule.counts_alone());
    its.map(|rule| LookRule {
        id: rule.id.clone(),
        label: rule.label.split_whitespace().collect::<Vec<_>>().join(" "),
    })
    .collect()
}

/// Has `whose` start the first of `ideas` that its rules cover. An idea the
/// chat cannot take now stays a suggestion: nothing tries it again. So does one
/// that would take the last place from what a person asks for. Answers
/// once the member's agent has the turn.
pub(super) async fn start_one(host: IdeaHost, whose: Hire, ideas: Vec<KeptIdea>) {
    let crew = host.crew.state();
    let known = rules(&crew, &whose);
    let covered = |idea: &KeptIdea| {
        !idea.rules.is_empty()
            && idea
                .rules
                .iter()
                .all(|named| known.iter().any(|rule| rule.id == *named))
    };
    let Some(idea) = ideas.into_iter().find(covered) else {
        return;
    };
    let id = &idea.id;
    let member = crew.member(whose.member.as_str());
    let chat = member.and_then(|member| crew.chat_in(member, &Place::Initiative));
    let moves = chat.is_some_and(|chat| host.acp.is_host_moving(chat));
    if moves || is_paused(&crew, whose.member.as_str()) {
        log::info!("[crew-act] idea {id} stays a suggestion: the member is held");
        return;
    }
    // Before the claim: an idea that finds no place stays what it was.
    let Ok(taken) = rooms::place_for(&whose.member, &Place::Initiative) else {
        log::info!("[crew-act] idea {id} stays a suggestion: others are at work");
        return;
    };
    match host.service.claim_act(id) {
        Ok(Some(claimed)) => begin(host, claimed, taken).await,
        Ok(None) => log::info!("[crew-act] idea {id} stays a suggestion: not allowed now"),
        Err(error) => log::warn!("[crew-act] idea {id} not claimed: {error:?}"),
    }
}

/// Goes on when the caller stops waiting. Holds the place `taken` until the
/// member's chat has the turn.
async fn begin(host: IdeaHost, idea: Idea, taken: Option<Taken>) {
    let (service, id) = (host.service.clone(), idea.id.clone());
    let started = tokio::spawn(async move {
        let (whose, turn) = (idea.hire.clone(), idea.turn_id());
        let sent = send_idea(&host, idea, TurnOrigin::Host).await;
        drop(taken);
        match sent {
            Ok((chat, Some(running))) => {
                tokio::spawn(follow(host, whose, chat, turn, running));
            }
            Ok((_, None)) => {}
            // A person stopped it before the agent had it.
            Err(StartError::Cancelled) => ended(&host, &whose, true),
            Err(error) => {
                let why = match error {
                    StartError::Unavailable(reason) => reason,
                    StartError::Busy | StartError::KeepsApp | StartError::NoRoom => "busy",
                    StartError::Paused => "paused",
                    StartError::CannotAsk(_) => "cannot_ask_first",
                    StartError::MemberGone | StartError::Cancelled => "gone",
                };
                log::info!("[crew-act] a turn of {} did not start: {why}", whose.member);
            }
        }
    });
    if started.await.is_err() {
        // It panicked, and nothing else would end the start before a restart.
        if let Err(error) = service.end_start(&id, StartOutcome::Unknown) {
            log::error!("[crew-act] the start of idea {id} not ended: {error:?}");
        }
    }
}

/// Waits for the end of the work `turn` began, and notes whether a person
/// stopped it or refused what it asked. The host may cut the turn off and go
/// on with it on another account; that is no end.
async fn follow(host: IdeaHost, whose: Hire, chat: String, turn: String, running: RunningPrompt) {
    let stopped = rooms::own_work_in(&chat, &turn);
    if complete_prompt_turn(&host.acp, running).await.is_err() {
        log::warn!("[crew-act] a turn of {} failed", whose.member);
    }
    let stopped = stopped.await;
    let refused = host.crew.requests.refused_in(&turn);
    match stopped {
        _ if refused => ended(&host, &whose, true),
        Some(stopped) => ended(&host, &whose, stopped),
        // It failed, which says nothing about what the person wants.
        None => {}
    }
}

fn ended(host: &IdeaHost, whose: &Hire, refused: bool) {
    if let Err(error) = host.service.act_ended(whose, refused) {
        log::error!(
            "[crew-act] the end of a turn of {} not stored: {error}",
            whose.member
        );
    }
}
