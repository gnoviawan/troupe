//! What a crew member may do by itself, and the ideas it left. Every row
//! belongs to one hire. Settings and the looks that follow them change in one
//! write, and so do a look's ideas and the end of its run.

use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension, Row};

use super::acts::end_act;
use super::readable::{from_i64, from_wire, read_automation, Unreadable};
use super::runs::{get_run, settle_in, Cadence, CANCELLED_REASON};
use super::{
    create_in, events, get_live, save_approved_in, to_i64, AutomationStore, SettleOutcome,
    StoreError, StoreResult,
};
use crate::automation::events::{day_start, EventTrigger};
use crate::automation::initiative::{
    Answer, Draft, Hire, Idea, IdeaBody, IdeaState, KeptIdea, Level, Settings, SettingsChange,
    StartOutcome, IDEA_LIFETIME_MS, IDEA_RETRY_MS, MAX_IDEAS_PER_LOOK, MAX_LOOKS_PER_MEMBER,
    MAX_OPEN_IDEAS, REPEAT_WINDOW_MS, RESTORE_WINDOW_MS,
};
use crate::automation::model::{
    wire_name, Automation, AutomationId, RunId, RunStatus, SettledStatus, Trigger,
};
use crate::automation::scope::Scope;
use crate::crew::model::MemberId;

const IDEA_RETENTION_MS: i64 = 90 * 24 * 60 * 60 * 1000;

/// The looks of one hire: `?1` is the scope key, `?2` the hire.
const LOOKS: &str = "purpose = 'look' AND project_id = ?1 AND created_at >= ?2";

/// The settings of one hire, and how its looks go.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StoredInitiative {
    /// 0 when a person never set any.
    pub revision: u64,
    pub settings: Settings,
    /// Looks that failed in a row.
    pub failures: u32,
    pub failed_on: Option<i64>,
    /// What the member started by itself and a person stopped or refused, in
    /// a row.
    pub act_refusals: u32,
    /// When that made the member only suggest again.
    pub dropped_back_at: Option<i64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LookFacts {
    /// Looks that thought, or run, since the day began.
    pub looks_today: u32,
    pub open_ideas: usize,
}

/// A look that ended, newest first in a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndedLook {
    pub run_id: RunId,
    pub look_id: AutomationId,
    pub at: i64,
    pub status: RunStatus,
    pub reason: Option<String>,
    pub ideas: u32,
}

/// Why an idea did not change.
#[derive(Debug)]
pub enum IdeaRefusal {
    NotFound,
    /// It is in this state, which the change does not start from.
    Closed(IdeaState),
    Store(StoreError),
}

impl From<StoreError> for IdeaRefusal {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl From<rusqlite::Error> for IdeaRefusal {
    fn from(error: rusqlite::Error) -> Self {
        Self::Store(error.into())
    }
}

impl From<serde_json::Error> for IdeaRefusal {
    fn from(error: serde_json::Error) -> Self {
        Self::Store(error.into())
    }
}

impl AutomationStore {
    pub fn initiative(&self, hire: &Hire) -> StoreResult<StoredInitiative> {
        read_initiative(&*self.conn()?, hire)
    }

    /// Changes the settings of `hire` if they are still at `base_revision`. A
    /// new cadence moves the looks with it. Looks start over when the member
    /// stops being quiet: what is there by then is not new. A person's save
    /// also ends the wait after failed looks, and one of another level, or of
    /// any after the member fell back, what counted toward that. A look that cannot be read stays
    /// as it is: it must not keep a person from turning the member off.
    pub fn set_initiative(
        &self,
        hire: &Hire,
        base_revision: u64,
        change: SettingsChange,
        now_ms: i64,
    ) -> StoreResult<StoredInitiative> {
        let db = self.conn()?;
        let tx = db.unchecked_transaction()?;
        let before = read_initiative(&tx, hire)?;
        if before.revision != base_revision {
            return Err(StoreError::RevisionConflict {
                current: before.revision,
            });
        }
        let mut next = StoredInitiative {
            revision: before.revision + 1,
            settings: before.settings.clone(),
            failures: 0,
            failed_on: None,
            act_refusals: before.act_refusals,
            dropped_back_at: before.dropped_back_at,
        };
        // Saving the level it has already is no new choice.
        let is_new = change
            .level
            .is_some_and(|level| level != before.settings.level);
        if is_new || (change.level.is_some() && before.dropped_back_at.is_some()) {
            (next.act_refusals, next.dropped_back_at) = (0, None);
        }
        change.apply(&mut next.settings);
        tx.execute(
            "INSERT INTO crew_initiative
                (member_id, hire, revision, settings_json, failures, failed_on,
                 act_refusals, dropped_back_at)
             VALUES (?1, ?2, ?3, ?4, 0, NULL, ?5, ?6)
             ON CONFLICT(member_id, hire) DO UPDATE SET revision = excluded.revision,
                settings_json = excluded.settings_json, failures = 0, failed_on = NULL,
                act_refusals = excluded.act_refusals,
                dropped_back_at = excluded.dropped_back_at",
            params![
                hire.member.as_str(),
                hire.at,
                to_i64(next.revision),
                serde_json::to_string(&next.settings)?,
                next.act_refusals,
                next.dropped_back_at,
            ],
        )?;
        let wakes = before.settings.level == Level::Quiet && next.settings.level != Level::Quiet;
        for look in looks_in(&tx, &self.unreadable, hire)? {
            let mut moved = look.clone();
            set_cadence(&mut moved, next.settings.every_ms);
            // Without the look it was, it starts over.
            let current = (!wakes).then_some(&look);
            moved.next_run_at = events::next_slot(&tx, current, &moved, now_ms)?;
            tx.execute(
                "UPDATE automation SET trigger_json = ?1, next_run_at = ?2 WHERE id = ?3",
                params![
                    serde_json::to_string(&moved.trigger)?,
                    moved.next_run_at,
                    moved.id.as_str()
                ],
            )?;
        }
        tx.commit()?;
        Ok(next)
    }

    /// The looks of `hire` that are not deleted, oldest first.
    pub fn looks(&self, hire: &Hire) -> StoreResult<Vec<Automation>> {
        looks_in(&*self.conn()?, &self.unreadable, hire)
    }

    /// The ids of [`Self::looks`] and of looks that cannot be read.
    pub fn look_ids(&self, hire: &Hire) -> StoreResult<Vec<AutomationId>> {
        let db = self.conn()?;
        let mut stmt = db.prepare(&format!(
            "SELECT id FROM automation WHERE deleted_at IS NULL AND {LOOKS}"
        ))?;
        let rows = stmt.query_map(params![Scope::member_key(&hire.member), hire.at], |r| {
            r.get::<_, String>(0)
        })?;
        let ids = rows.collect::<Result<Vec<_>, _>>()?;
        Ok(ids.into_iter().map(AutomationId::from).collect())
    }

    /// Notes that the look `run` begins to think: from now on it counts
    /// toward the day.
    pub fn mark_thought(&self, run: &RunId, now_ms: i64) -> StoreResult<()> {
        self.conn()?.execute(
            "UPDATE automation_run SET thought_at = ?1 WHERE id = ?2",
            params![now_ms, run.as_str()],
        )?;
        Ok(())
    }

    /// Stores a look of `hire`: a new one without `base_revision`. It checks
    /// as often as the member's settings say when this writes. `None` when
    /// the member has as many looks as it can, with those that cannot be read.
    pub fn save_look(
        &self,
        hire: &Hire,
        look: &Automation,
        base_revision: Option<u64>,
        enabled: Option<bool>,
        now_ms: i64,
    ) -> StoreResult<Option<Automation>> {
        let db = self.conn()?;
        let tx = db.unchecked_transaction()?;
        let mut look = look.clone();
        set_cadence(&mut look, read_initiative(&tx, hire)?.settings.every_ms);
        let saved = if let Some(base) = base_revision {
            save_approved_in(&tx, &look, base, enabled, now_ms)?
        } else {
            if count_looks(&tx, hire)? >= MAX_LOOKS_PER_MEMBER {
                return Ok(None);
            }
            look.enabled = enabled.unwrap_or(true);
            create_in(&tx, &look, now_ms)?
        };
        tx.commit()?;
        Ok(Some(saved))
    }

    /// What the gate counts, `run` left out.
    pub fn look_facts(
        &self,
        hire: &Hire,
        day_start: i64,
        run: Option<&RunId>,
        now_ms: i64,
    ) -> StoreResult<LookFacts> {
        let db = self.conn()?;
        let looks_today = db.query_row(
            &format!(
                "SELECT COUNT(*) FROM automation_run
                 WHERE (status = 'running' OR thought_at IS NOT NULL) AND started_at >= ?3
                   AND (?4 IS NULL OR id != ?4)
                   AND automation_id IN (SELECT id FROM automation WHERE {LOOKS})"
            ),
            params![
                Scope::member_key(&hire.member),
                hire.at,
                day_start,
                run.map(RunId::as_str)
            ],
            |r| r.get(0),
        )?;
        Ok(LookFacts {
            looks_today,
            open_ideas: open_ideas(&db, hire, now_ms)?,
        })
    }

    /// The looks of `hire` that ended last, deleted ones included.
    pub fn ended_looks(&self, hire: &Hire, limit: usize) -> StoreResult<Vec<EndedLook>> {
        let db = self.conn()?;
        let mut stmt = db.prepare(&format!(
            "SELECT r.id, r.automation_id, r.started_at, r.status, r.stop_reason,
                (SELECT COUNT(*) FROM crew_idea i WHERE i.run_id = r.id)
             FROM automation_run r
             WHERE r.status != 'running'
               AND r.automation_id IN (SELECT id FROM automation WHERE {LOOKS})
             ORDER BY r.started_at DESC, r.rowid DESC LIMIT ?3"
        ))?;
        self.unreadable.collect(
            &mut stmt,
            params![
                Scope::member_key(&hire.member),
                hire.at,
                i64::try_from(limit).unwrap_or(i64::MAX)
            ],
            read_ended_look,
        )
    }

    /// When the last check of `look` that worked was.
    pub fn last_check(&self, look: &AutomationId) -> StoreResult<Option<i64>> {
        Ok(self
            .conn()?
            .query_row(
                "SELECT last_ok_at FROM automation_event_state WHERE automation_id = ?1",
                params![look.as_str()],
                |r| r.get(0),
            )
            .optional()?
            .flatten())
    }

    /// Ends the look `run` with what it thought of: keeps the ideas that pass
    /// the rules and settles the run, in one write. Answers what it kept.
    /// Nothing is kept once the look is off, deleted or was changed since the
    /// run began, or its member is quiet.
    pub fn finish_look(
        &self,
        hire: &Hire,
        look: &AutomationId,
        run: &RunId,
        drafts: Vec<Draft>,
        now_ms: i64,
    ) -> StoreResult<Vec<KeptIdea>> {
        let db = self.conn()?;
        let tx = db.unchecked_transaction()?;
        let quiet = read_initiative(&tx, hire)?.settings.level == Level::Quiet;
        let began_at = get_run(&tx, run)?.map(|run| run.revision);
        let live = get_live(&tx, look)?
            .filter(|look| !quiet && look.armed() && Some(look.revision) == began_at);
        let (status, reason) = match live {
            Some(_) => (SettledStatus::Succeeded, None),
            None => (SettledStatus::Cancelled, Some(CANCELLED_REASON)),
        };
        let settled = settle_in(&tx, run, status, reason, None, now_ms, Cadence::Follow)?;
        let mut kept = Vec::new();
        if let (Some(live), SettleOutcome::Settled(_)) = (live, settled) {
            kept = keep_ideas(&tx, hire, &live, run, drafts, now_ms)?;
            tx.execute(
                "UPDATE crew_initiative SET failures = 0, failed_on = NULL
                 WHERE member_id = ?1 AND hire = ?2",
                params![hire.member.as_str(), hire.at],
            )?;
        }
        tx.commit()?;
        Ok(kept)
    }

    /// Ends the look `run` as failed, which gives its items back, and counts
    /// the failure. The first of a day begins a new count.
    pub fn fail_look(
        &self,
        hire: &Hire,
        run: &RunId,
        reason: &str,
        now_ms: i64,
    ) -> StoreResult<()> {
        let db = self.conn()?;
        let tx = db.unchecked_transaction()?;
        let settled = settle_in(
            &tx,
            run,
            SettledStatus::Failed,
            Some(reason),
            None,
            now_ms,
            Cadence::Follow,
        )?;
        if matches!(settled, SettleOutcome::Settled(_)) {
            let day = day_start(read_initiative(&tx, hire)?.settings.hours.tz(), now_ms);
            tx.execute(
                "UPDATE crew_initiative
                 SET failures = CASE WHEN failed_on >= ?4 THEN failures + 1 ELSE 1 END,
                     failed_on = ?3
                 WHERE member_id = ?1 AND hire = ?2",
                params![hire.member.as_str(), hire.at, now_ms, day],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn idea(&self, id: &str) -> StoreResult<Option<Idea>> {
        get_idea(&*self.conn()?, id)
    }

    /// The ideas of `hire` made or answered after `since` and every open one,
    /// newest first.
    pub fn ideas(&self, hire: &Hire, since: i64, limit: usize) -> StoreResult<Vec<Idea>> {
        let db = self.conn()?;
        let mut stmt = db.prepare(
            "SELECT * FROM crew_idea WHERE member_id = ?1 AND hire = ?2
               AND (state IN ('new', 'starting') OR MAX(created_at, COALESCE(answered_at, 0)) >= ?3)
             ORDER BY state IN ('new', 'starting') DESC, created_at DESC, rowid DESC LIMIT ?4",
        )?;
        let mut ideas = self.unreadable.collect(
            &mut stmt,
            params![
                hire.member.as_str(),
                hire.at,
                since,
                i64::try_from(limit).unwrap_or(i64::MAX)
            ],
            read_idea,
        )?;
        // The open ones had to be inside the limit; this is their place.
        ideas.sort_by_key(|idea| std::cmp::Reverse(idea.created_at));
        Ok(ideas)
    }

    pub fn muted_topics(&self, hire: &Hire) -> StoreResult<Vec<String>> {
        let db = self.conn()?;
        let mut stmt = db.prepare(
            "SELECT topic FROM crew_topic_muted WHERE member_id = ?1 AND hire = ?2 ORDER BY topic",
        )?;
        let rows = stmt.query_map(params![hire.member.as_str(), hire.at], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Whether `topic` was muted until now.
    pub fn unmute_topic(&self, hire: &Hire, topic: &str) -> StoreResult<bool> {
        Ok(unmute(&*self.conn()?, hire, topic)? > 0)
    }

    /// Takes a waiting idea for a start with the text it will send. Only one
    /// caller gets it.
    pub fn claim_idea(
        &self,
        id: &str,
        text: Option<String>,
        now_ms: i64,
    ) -> Result<Idea, IdeaRefusal> {
        self.change_idea(id, now_ms, |_, idea| {
            if idea.state != IdeaState::New {
                return Err(IdeaRefusal::Closed(idea.state));
            }
            // With `maybe_sent` the member may have started it by itself, so
            // that turn is looked for first.
            idea.state = IdeaState::Starting;
            idea.answered_at = Some(now_ms);
            if let Some(text) = text.filter(|text| *text != idea.body.text) {
                idea.body.text = text;
                idea.body.edited = true;
            }
            Ok(())
        })
    }

    /// Ends a start: `started` in the chat it went to, or back to waiting,
    /// with its text and time for another start. A turn that ran before shows
    /// the text it ran with, not a later edit.
    pub fn end_start(
        &self,
        id: &str,
        outcome: StartOutcome,
        now_ms: i64,
    ) -> Result<Idea, IdeaRefusal> {
        self.change_idea(id, now_ms, |tx, idea| {
            // A host that restarted meanwhile set it back to waiting.
            if !matches!(idea.state, IdeaState::Starting | IdeaState::New) {
                return Err(IdeaRefusal::Closed(idea.state));
            }
            (idea.state, idea.answered_at) = (IdeaState::New, None);
            idea.expires_at = idea.expires_at.max(now_ms + IDEA_RETRY_MS);
            end_act(tx, idea, &outcome)?;
            let body = &mut idea.body;
            match outcome {
                StartOutcome::Sent(chat) => body.chat_id = Some(chat),
                StartOutcome::Found(chat) => {
                    body.chat_id = Some(chat);
                    if let Some((text, edited)) = body.maybe_sent.take() {
                        (body.text, body.edited) = (text, edited);
                    }
                }
                StartOutcome::NotSent => return Ok(()),
                StartOutcome::Stopped => {
                    // The next start has another turn id, so it finds nothing
                    // of an earlier one.
                    body.stopped_starts += 1;
                    body.maybe_sent = None;
                    return Ok(());
                }
                StartOutcome::Unknown => {
                    body.maybe_sent
                        .get_or_insert_with(|| (body.text.clone(), body.edited));
                    return Ok(());
                }
            }
            (idea.state, idea.answered_at) = (IdeaState::Started, Some(now_ms));
            body.maybe_sent = None;
            Ok(())
        })
    }

    /// A person's answer. The same answer again changes nothing.
    pub fn answer_idea(&self, id: &str, answer: Answer, now_ms: i64) -> Result<Idea, IdeaRefusal> {
        self.change_idea(id, now_ms, |tx, idea| {
            match (answer, idea.state) {
                (Answer::Dismiss, IdeaState::New) => idea.state = IdeaState::Dismissed,
                (Answer::Mute, IdeaState::New) => {
                    idea.state = IdeaState::Muted;
                    idea.body.muted_topic = tx.execute(
                        "INSERT OR IGNORE INTO crew_topic_muted (member_id, hire, topic)
                         VALUES (?1, ?2, ?3)",
                        params![idea.hire.member.as_str(), idea.hire.at, idea.topic],
                    )? > 0;
                }
                (Answer::Restore, IdeaState::Dismissed | IdeaState::Muted)
                    if idea
                        .answered_at
                        .is_some_and(|at| now_ms - at <= RESTORE_WINDOW_MS)
                        && now_ms < idea.expires_at =>
                {
                    if idea.body.muted_topic {
                        unmute(tx, &idea.hire, &idea.topic)?;
                        idea.body.muted_topic = false;
                    }
                    idea.state = IdeaState::New;
                    idea.answered_at = None;
                    return Ok(());
                }
                (Answer::Dismiss, IdeaState::Dismissed)
                | (Answer::Mute, IdeaState::Muted)
                | (Answer::Restore, IdeaState::New) => return Ok(()),
                (_, state) => return Err(IdeaRefusal::Closed(state)),
            }
            idea.answered_at = Some(now_ms);
            Ok(())
        })
    }

    /// Reads `id`, lets `change` edit it, and stores it, in one write.
    pub(super) fn change_idea(
        &self,
        id: &str,
        now_ms: i64,
        change: impl FnOnce(&Connection, &mut Idea) -> Result<(), IdeaRefusal>,
    ) -> Result<Idea, IdeaRefusal> {
        let db = self.conn()?;
        let tx = db.unchecked_transaction()?;
        let mut idea = get_idea(&tx, id)?.ok_or(IdeaRefusal::NotFound)?;
        if idea.state == IdeaState::New && idea.expires_at <= now_ms {
            idea.state = IdeaState::Expired;
        }
        change(&tx, &mut idea)?;
        tx.execute(
            "UPDATE crew_idea SET state = ?1, answered_at = ?2, expires_at = ?3, idea_json = ?4
             WHERE id = ?5",
            params![
                wire_name(&idea.state),
                idea.answered_at,
                idea.expires_at,
                serde_json::to_string(&idea.body)?,
                idea.id
            ],
        )?;
        tx.commit()?;
        Ok(idea)
    }

    /// Every idea whose start has not ended.
    pub fn starting_ideas(&self) -> StoreResult<Vec<Idea>> {
        let db = self.conn()?;
        let mut stmt = db.prepare("SELECT * FROM crew_idea WHERE state = 'starting'")?;
        self.unreadable.collect(&mut stmt, [], read_idea)
    }

    /// Closes waiting ideas that are too old; answers whose they were.
    pub fn expire_ideas(&self, now_ms: i64) -> StoreResult<HashSet<String>> {
        let db = self.conn()?;
        let mut stmt = db.prepare(
            "UPDATE crew_idea SET state = 'expired' WHERE state = 'new' AND expires_at <= ?1
             RETURNING member_id",
        )?;
        let rows = stmt.query_map(params![now_ms], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Forgets old ideas that ended. One in a state this build does not know
    /// stays.
    pub fn prune_ideas(&self, now_ms: i64) -> StoreResult<usize> {
        Ok(self.conn()?.execute(
            "DELETE FROM crew_idea WHERE created_at < ?1
               AND state IN ('started', 'dismissed', 'muted', 'expired')",
            params![now_ms - IDEA_RETENTION_MS],
        )?)
    }

    /// Members any of this is kept for, on the crew or not.
    pub fn initiative_members(&self) -> StoreResult<Vec<MemberId>> {
        let db = self.conn()?;
        let mut stmt = db.prepare(
            "SELECT member_id FROM crew_initiative UNION SELECT member_id FROM crew_idea
             UNION SELECT member_id FROM crew_topic_muted",
        )?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let ids = rows.collect::<Result<Vec<_>, _>>()?;
        Ok(ids
            .iter()
            .filter_map(|id| MemberId::parse(id).ok())
            .collect())
    }

    /// Forgets the settings, ideas and muted topics of every hire of `member`
    /// from before `made_before` (epoch ms).
    pub fn delete_initiative(&self, member: &MemberId, made_before: u64) -> StoreResult<()> {
        let db = self.conn()?;
        let tx = db.unchecked_transaction()?;
        for table in ["crew_initiative", "crew_idea", "crew_topic_muted"] {
            tx.execute(
                &format!("DELETE FROM {table} WHERE member_id = ?1 AND hire < ?2"),
                params![member.as_str(), to_i64(made_before)],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}

/// Stores the drafts that pass the rules, in the order they came.
fn keep_ideas(
    tx: &Connection,
    hire: &Hire,
    look: &Automation,
    run: &RunId,
    drafts: Vec<Draft>,
    now_ms: i64,
) -> StoreResult<Vec<KeptIdea>> {
    let room = MAX_OPEN_IDEAS
        .saturating_sub(open_ideas(tx, hire, now_ms)?)
        .min(MAX_IDEAS_PER_LOOK);
    let mut kept = Vec::new();
    for draft in drafts.into_iter().filter_map(Draft::checked) {
        if kept.len() == room {
            break;
        }
        let title_hash = draft.title_hash();
        let known: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM crew_idea
                    WHERE member_id = ?1 AND hire = ?2 AND title_hash = ?3 AND created_at > ?4)
                OR EXISTS(SELECT 1 FROM crew_topic_muted
                    WHERE member_id = ?1 AND hire = ?2 AND topic = ?5)",
            params![
                hire.member.as_str(),
                hire.at,
                title_hash,
                now_ms - REPEAT_WINDOW_MS,
                draft.topic
            ],
            |r| r.get(0),
        )?;
        if known {
            continue;
        }
        let body = IdeaBody {
            title: draft.title,
            text: draft.text,
            why: draft.why,
            source: look.name.clone(),
            edited: false,
            chat_id: None,
            muted_topic: false,
            maybe_sent: None,
            stopped_starts: 0,
            by_member: false,
        };
        let id = uuid::Uuid::new_v4().to_string();
        tx.execute(
            "INSERT INTO crew_idea (id, member_id, hire, look_id, run_id, topic, title_hash,
                state, created_at, expires_at, answered_at, idea_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'new', ?8, ?9, NULL, ?10)",
            params![
                id,
                hire.member.as_str(),
                hire.at,
                look.id.as_str(),
                run.as_str(),
                draft.topic,
                title_hash,
                now_ms,
                now_ms + IDEA_LIFETIME_MS,
                serde_json::to_string(&body)?,
            ],
        )?;
        kept.push(KeptIdea {
            id,
            rules: draft.rules,
        });
    }
    Ok(kept)
}

fn open_ideas(db: &Connection, hire: &Hire, now_ms: i64) -> StoreResult<usize> {
    let open: i64 = db.query_row(
        "SELECT COUNT(*) FROM crew_idea WHERE member_id = ?1 AND hire = ?2
           AND (state = 'starting' OR (state = 'new' AND expires_at > ?3))",
        params![hire.member.as_str(), hire.at, now_ms],
        |r| r.get(0),
    )?;
    Ok(usize::try_from(open).unwrap_or(0))
}

fn unmute(db: &Connection, hire: &Hire, topic: &str) -> StoreResult<usize> {
    Ok(db.execute(
        "DELETE FROM crew_topic_muted WHERE member_id = ?1 AND hire = ?2 AND topic = ?3",
        params![hire.member.as_str(), hire.at, topic],
    )?)
}

fn count_looks(db: &Connection, hire: &Hire) -> StoreResult<usize> {
    let looks: i64 = db.query_row(
        &format!("SELECT COUNT(*) FROM automation WHERE deleted_at IS NULL AND {LOOKS}"),
        params![Scope::member_key(&hire.member), hire.at],
        |r| r.get(0),
    )?;
    Ok(usize::try_from(looks).unwrap_or(0))
}

/// The looks of `hire` that this build can read.
fn looks_in(db: &Connection, unreadable: &Unreadable, hire: &Hire) -> StoreResult<Vec<Automation>> {
    let mut stmt = db.prepare(&format!(
        "SELECT * FROM automation WHERE deleted_at IS NULL AND {LOOKS} ORDER BY created_at, id"
    ))?;
    unreadable.collect(
        &mut stmt,
        params![Scope::member_key(&hire.member), hire.at],
        read_automation,
    )
}

fn set_cadence(look: &mut Automation, every_ms: u64) {
    if let Trigger::Event {
        event: EventTrigger::AppItems(source),
    } = &mut look.trigger
    {
        source.every_ms = every_ms;
    }
}

pub(super) fn read_initiative(db: &Connection, hire: &Hire) -> StoreResult<StoredInitiative> {
    let row = db
        .query_row(
            "SELECT revision, settings_json, failures, failed_on, act_refusals, dropped_back_at
             FROM crew_initiative WHERE member_id = ?1 AND hire = ?2",
            params![hire.member.as_str(), hire.at],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            },
        )
        .optional()?;
    let Some((revision, settings, failures, failed_on, act_refusals, dropped_back_at)) = row else {
        return Ok(StoredInitiative::default());
    };
    Ok(StoredInitiative {
        revision: from_i64(revision),
        // Quiet, until a person sets it again.
        settings: serde_json::from_str(&settings).unwrap_or_else(|_| {
            log::warn!(
                "[Automation] the initiative of {} cannot be read; it is quiet",
                hire.member
            );
            Settings::default()
        }),
        failures,
        failed_on,
        act_refusals,
        dropped_back_at,
    })
}

fn get_idea(db: &Connection, id: &str) -> StoreResult<Option<Idea>> {
    db.query_row(
        "SELECT * FROM crew_idea WHERE id = ?1",
        params![id],
        read_idea,
    )
    .optional()?
    .transpose()
}

fn read_ended_look(row: &Row<'_>) -> rusqlite::Result<StoreResult<EndedLook>> {
    let run_id: String = row.get(0)?;
    let look_id: String = row.get(1)?;
    let at = row.get(2)?;
    let status: String = row.get(3)?;
    let reason = row.get(4)?;
    let ideas = row.get(5)?;
    Ok(from_wire(status).map(|status| EndedLook {
        run_id: run_id.into(),
        look_id: look_id.into(),
        at,
        status,
        reason,
        ideas,
    }))
}

fn read_idea(row: &Row<'_>) -> rusqlite::Result<StoreResult<Idea>> {
    let id: String = row.get("id")?;
    let member: String = row.get("member_id")?;
    let at: i64 = row.get("hire")?;
    let topic: String = row.get("topic")?;
    let state: String = row.get("state")?;
    let created_at: i64 = row.get("created_at")?;
    let expires_at: i64 = row.get("expires_at")?;
    let answered_at: Option<i64> = row.get("answered_at")?;
    let body: String = row.get("idea_json")?;
    Ok((|| {
        let member = MemberId::parse(&member).map_err(|e| StoreError::Corrupt(e.to_string()))?;
        Ok(Idea {
            id,
            hire: Hire { member, at },
            topic,
            created_at,
            expires_at,
            state: from_wire(state)?,
            answered_at,
            body: serde_json::from_str(&body)?,
        })
    })())
}
