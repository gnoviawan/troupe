//! Ideas a member starts by itself, and the level it falls back to when a
//! person keeps saying no.

use rusqlite::{params, Connection};

use super::initiative::{read_initiative, IdeaRefusal};
use super::{to_i64, AutomationStore, StoreResult};
use crate::automation::events::day_start;
use crate::automation::initiative::{
    Hire, Idea, IdeaState, Level, StartOutcome, REFUSALS_IN_A_ROW,
};

impl AutomationStore {
    /// Takes the waiting idea `id` for a start by its own member. `None` when
    /// the member may not start it now: it may not act, did so as often as it
    /// may today, or another of its ideas is being started.
    pub fn claim_act(&self, id: &str, now_ms: i64) -> Result<Option<Idea>, IdeaRefusal> {
        let mut claimed = false;
        let idea = self.change_idea(id, now_ms, |tx, idea| {
            claimed = idea.state == IdeaState::New
                && idea.body.maybe_sent.is_none()
                && may_act(tx, &idea.hire, now_ms)?;
            if claimed {
                idea.state = IdeaState::Starting;
                idea.answered_at = Some(now_ms);
                idea.body.by_member = true;
                set_acted(tx, id, Some(now_ms))?;
            }
            Ok(())
        })?;
        Ok(claimed.then_some(idea))
    }

    /// Makes the start of `id` the person's: the member's own, whose end
    /// nobody knew, never reached the chat.
    pub fn take_over_start(&self, id: &str, now_ms: i64) -> Result<Idea, IdeaRefusal> {
        self.change_idea(id, now_ms, |tx, idea| {
            if idea.state != IdeaState::Starting {
                return Err(IdeaRefusal::Closed(idea.state));
            }
            idea.body.maybe_sent = None;
            forget_act(tx, idea)?;
            Ok(())
        })
    }

    /// Notes how something that `hire` started by itself ended: whether a
    /// person stopped it or refused what it asked. After
    /// [`REFUSALS_IN_A_ROW`] the member only suggests, until a person sets its
    /// level again. Answers whether it fell back now.
    pub fn act_ended(&self, hire: &Hire, refused: bool, now_ms: i64) -> StoreResult<bool> {
        let db = self.conn()?;
        let tx = db.unchecked_transaction()?;
        let mut stored = read_initiative(&tx, hire)?;
        let refusals = if refused { stored.act_refusals + 1 } else { 0 };
        let falls_back = refusals >= REFUSALS_IN_A_ROW && stored.settings.level == Level::Act;
        if falls_back {
            stored.settings.level = Level::Suggest;
            tx.execute(
                "UPDATE crew_initiative SET revision = ?3, settings_json = ?4, act_refusals = 0,
                    dropped_back_at = ?5
                 WHERE member_id = ?1 AND hire = ?2",
                params![
                    hire.member.as_str(),
                    hire.at,
                    to_i64(stored.revision + 1),
                    serde_json::to_string(&stored.settings)?,
                    now_ms,
                ],
            )?;
        } else {
            tx.execute(
                "UPDATE crew_initiative SET act_refusals = ?3 WHERE member_id = ?1 AND hire = ?2",
                params![hire.member.as_str(), hire.at, refusals],
            )?;
        }
        tx.commit()?;
        Ok(falls_back)
    }
}

/// What a start by the member leaves behind when it ended with `outcome`. One
/// that did not reach the chat is not the member's any more, unless an earlier
/// one may have: the next start has to look for that turn.
pub(super) fn end_act(tx: &Connection, idea: &mut Idea, outcome: &StartOutcome) -> StoreResult<()> {
    match outcome {
        StartOutcome::Stopped => forget_act(tx, idea),
        StartOutcome::NotSent if idea.body.maybe_sent.is_none() => forget_act(tx, idea),
        _ => Ok(()),
    }
}

fn forget_act(tx: &Connection, idea: &mut Idea) -> StoreResult<()> {
    if std::mem::take(&mut idea.body.by_member) {
        set_acted(tx, &idea.id, None)?;
    }
    Ok(())
}

fn set_acted(tx: &Connection, id: &str, at: Option<i64>) -> StoreResult<()> {
    tx.execute(
        "UPDATE crew_idea SET acted_at = ?1 WHERE id = ?2",
        params![at, id],
    )?;
    Ok(())
}

fn may_act(tx: &Connection, hire: &Hire, now_ms: i64) -> StoreResult<bool> {
    let settings = read_initiative(tx, hire)?.settings;
    if settings.level != Level::Act {
        return Ok(false);
    }
    let day = day_start(settings.hours.tz(), now_ms);
    let (today, starting): (u32, bool) = tx.query_row(
        "SELECT COUNT(*) FILTER (WHERE acted_at >= ?3),
                COUNT(*) FILTER (WHERE state = 'starting') > 0
         FROM crew_idea WHERE member_id = ?1 AND hire = ?2",
        params![hire.member.as_str(), hire.at, day],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(today < settings.max_acts_per_day && !starting)
}
