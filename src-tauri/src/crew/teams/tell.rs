//! Who suggested a team hears what became of it: in a hidden block of the next
//! turn in the place where it was suggested, and after a yes in a turn that
//! begins at once, so that it can go on with the new people.

use std::sync::Arc;
use std::time::Duration;

use tokio_util::sync::CancellationToken;
use troupe_protocol::ws::{CrewTeamProposal, CrewTeamSeat, CrewTeamState};

use super::Kept;
use crate::acp::AcpManager;
use crate::crew::chat::AgentResolver;
use crate::crew::model::{CrewState, MemberId};
use crate::crew::post::{paused, start, StartError, Turn};
use crate::crew::rooms::model::Wrote;
use crate::crew::turns::{escape_troupe_tags, AdmittedTurn};
use crate::crew::CrewStore;
use crate::web::prompt_turn::{complete_prompt_turn, TurnOrigin};
use crate::web::WsRelaySink;

/// What the transcript shows for the press. It holds no word of an AI.
const PRESSED: &str = "I set up the team you suggested.";
/// How long the turn after a yes waits for a chat that is busy. What became of
/// the team is told with the next turn then.
const BUSY_WAIT: Duration = Duration::from_secs(10 * 60);

/// The block of a turn, and the proposals that it tells of.
pub(in crate::crew) struct TeamNews {
    pub(in crate::crew) text: String,
    pub(in crate::crew) teams: Vec<String>,
}

impl CrewStore {
    /// What the turn `admitted` tells its member of the teams it suggested there.
    /// A user who wrote for the turn may be asking for another one.
    pub(in crate::crew) fn team_news(&self, admitted: &AdmittedTurn) -> Option<TeamNews> {
        let said = self.said_in(&admitted.chat);
        if said.is_some_and(|said| said.is_of_user()) {
            self.user_writes_in(&admitted.chat);
        }
        let place = self.place_of(&admitted.chat)?;
        let crew = self.state();
        let file = self.teams.file.lock();
        let news = file.teams.iter().filter(|kept| {
            let state = kept.proposal.state;
            let is_answered = matches!(state, CrewTeamState::Made | CrewTeamState::Refused);
            is_answered
                && !kept.heard
                && kept.is_of(admitted.member.as_str(), admitted.hire)
                && kept.place() == place
        });
        let (mut teams, mut texts) = (Vec::new(), Vec::new());
        for kept in news {
            teams.push(kept.proposal.id.clone());
            texts.push(block(kept, &crew));
        }
        (!teams.is_empty()).then(|| TeamNews {
            text: texts.join("\n"),
            teams,
        })
    }

    /// The turn that told of `teams` ended well.
    pub(in crate::crew) fn team_news_heard(&self, teams: &[String]) {
        if teams.is_empty() {
            return;
        }
        let noted = self.teams.change(|file| {
            for kept in &mut file.teams {
                kept.heard |= teams.contains(&kept.proposal.id);
            }
        });
        if let Err(error) = noted {
            log::warn!(
                "[crew] what was told of a team was not saved ({})",
                error.code()
            );
        }
    }

    fn still_to_hear(&self, team: &str) -> bool {
        self.teams.find(team).is_some_and(|kept| !kept.heard)
    }
}

fn quoted(name: &str) -> String {
    format!("\"{}\"", escape_troupe_tags(name))
}

fn block(kept: &Kept, crew: &CrewState) -> String {
    let inner = if kept.proposal.state == CrewTeamState::Made {
        made(kept, crew)
    } else {
        let names: Vec<String> = kept.names.iter().map(|name| quoted(name)).collect();
        let team = match &kept.proposal.group {
            _ if !names.is_empty() => names.join(", "),
            Some(group) => format!("the group {}", quoted(&group.name)),
            None => String::new(),
        };
        format!(
            "The user said no to the team you suggested ({team}). Nobody was hired and no group \
             was made. Do not suggest a team again unless the user asks for one, and do not ask \
             why."
        )
    };
    format!("<troupe-team>\n{inner}\n</troupe-team>")
}

/// What is there now, by the name and id that `crew` has.
fn made(kept: &Kept, crew: &CrewState) -> String {
    let proposal = &kept.proposal;
    let mut lines =
        vec!["The user set up the team you suggested. This is what was made:".to_string()];
    let mut left_out = Vec::new();
    for (one, suggested) in proposal.people.iter().zip(&kept.names) {
        let Some(id) = &one.member_id else {
            left_out.push(quoted(suggested));
            continue;
        };
        let was = if one.name == *suggested {
            String::new()
        } else {
            format!(", whom you called {}", quoted(suggested))
        };
        let title = escape_troupe_tags(&one.title);
        lines.push(format!("- {} ({id}), {title}{was}", quoted(&one.name)));
    }
    if let Some(group) = &proposal.group {
        let name = quoted(&group.name);
        match &group.group_id {
            Some(id) => {
                let members: Vec<String> = group
                    .members
                    .iter()
                    .map(|seat| seated(seat, proposal, crew))
                    .collect();
                let lead = group.lead.as_ref();
                let lead = lead.map_or_else(String::new, |lead| {
                    format!(", led by {}", seated(lead, proposal, crew))
                });
                let members = members.join(", ");
                lines.push(format!("- the group {name} ({id}) with {members}{lead}"));
            }
            None => left_out.push(format!("the group {name}")),
        }
    }
    if !left_out.is_empty() {
        let left_out = left_out.join(", ");
        lines.push(format!("The user left out {left_out}. Leave it at that."));
    }
    lines.push(
        "The new teammates have their role and nothing else: no apps, folders or projects, and \
         they ask first. The user gives them those. You can hand work to one with crew_hand_off \
         in a group you are both in, and outside of it only when the user lets you ask them. Now \
         go on with what the team is for, or tell the user in a sentence what comes next."
            .to_string(),
    );
    lines.join("\n")
}

/// Somebody in the group: the id that the member hands work to.
fn seated(seat: &CrewTeamSeat, proposal: &CrewTeamProposal, crew: &CrewState) -> String {
    match seat {
        CrewTeamSeat::Person { key } => {
            let mut people = proposal.people.iter();
            let one = people.find(|one| one.key == *key);
            one.map_or_else(String::new, |one| quoted(&one.name))
        }
        CrewTeamSeat::Member { id } if *id == proposal.member_id => "you".to_string(),
        CrewTeamSeat::Member { id } => {
            let member = crew.member(id);
            member.map_or_else(|| id.clone(), |member| quoted(&member.name))
        }
    }
}

/// After a yes to `proposal`: a turn of who suggested it begins in the chat where
/// it was suggested, once. The person pressed for it, so it is the person's turn.
pub async fn go_on(
    acp: Arc<AcpManager>,
    relay: Arc<WsRelaySink>,
    store: Arc<CrewStore>,
    resolve: AgentResolver<'_>,
    proposal: CrewTeamProposal,
) {
    let team = proposal.id.as_str();
    let Ok(member) = MemberId::parse(&proposal.member_id) else {
        return;
    };
    if paused(&store, &member) {
        log::info!("[crew] {member} is paused and hears of team {team} later");
        return;
    }
    let turn_id = format!("team-{team}");
    let place = proposal.from.place.clone().unwrap_or_default();
    if let Some(group) = place.group() {
        let Some(rooms) = crate::crew::rooms::installed() else {
            return;
        };
        let posted = rooms.send_message(Wrote {
            group,
            text: PRESSED,
            mentions: &[member.to_string()],
            command: Some(&turn_id),
            ..Wrote::default()
        });
        if let Err(error) = posted {
            log::warn!(
                "[crew] the group of team {team} got no message ({})",
                error.code()
            );
        }
        return;
    }
    let (hears, of) = (Arc::clone(&store), proposal.id.clone());
    let turn = Turn {
        content: PRESSED.to_string(),
        pictures: Vec::new(),
        record: PRESSED.to_string(),
        turn_id,
        origin: TurnOrigin::User,
        sent_for: None,
        // The person pressed and wrote nothing, so this proves nothing.
        said: None,
        max_wait: BUSY_WAIT,
        // Another turn may tell it while this one waits.
        still_wanted: Some(Arc::new(move || hears.still_to_hear(&of))),
        from_phone: None,
        on_taken: None,
    };
    let never = CancellationToken::new();
    match start(&acp, &relay, &store, &member, resolve, turn, &never).await {
        Ok(started) => {
            if let Some(running) = started.running {
                if complete_prompt_turn(&acp, running).await.is_err() {
                    log::warn!("[crew] the turn after team {team} failed");
                }
            }
        }
        Err(StartError::Unavailable("not_wanted_any_more")) => {}
        Err(error) => log::warn!("[crew] no turn began after team {team}: {error:?}"),
    }
}
