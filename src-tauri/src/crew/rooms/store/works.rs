//! The jobs that go on until they are done, each a row that holds the whole
//! [`Work`] as JSON.

use rusqlite::{params, Connection, OptionalExtension, Row, Transaction};
use troupe_protocol::ws::{CrewWorkState, CrewWorkWhy};

use super::ending::ends_at;
use super::hand_offs::hops_after;
use super::{
    insert_turn, next_rev, parse, prune, read_turn, read_turn_row, wire_name, Result, RoomStore,
};
use crate::crew::rooms::model::{
    chat_turn_id, NewTurn, Target, Turn, TurnState, REQUEST_HAND_OFFS,
};
use crate::crew::rooms::works::Work;

/// Jobs that are over and that the store keeps, and how many of them a client
/// is told of.
const KEPT: i64 = 200;
const SHOWN: i64 = 50;

/// The turns of the job `?2` that the chat turn `?1` told of: that one, its
/// rounds, and all that they led to, what a chat did late for one of them too.
/// Another job that a person let begin there is not of it.
const JOB: &str = "WITH RECURSIVE job(id, request_id) AS (
     SELECT id, request_id FROM entry
         WHERE (chat_turn_id = ?1 AND follows IS NULL) OR work_id = ?2
     UNION SELECT entry.id, entry.request_id FROM job JOIN entry
         ON entry.request_id = job.request_id
         AND (entry.from_turn_id = job.id OR entry.follows = job.id)
         WHERE entry.work_id IS NULL OR entry.work_id = ?2)";

/// Which jobs a change is about.
#[derive(Debug, Clone, Copy)]
pub enum Works<'a> {
    /// All of the chat that are not over.
    Chat(&'a str),
    /// The same, and those that ended at this time (epoch ms) or later.
    ChatSince(&'a str, u64),
    /// The job itself, and all of its chat that are not over.
    OfWork(&'a str),
}

impl RoomStore {
    pub fn work(&self, id: &str) -> Result<Option<Work>> {
        let db = self.db.lock();
        db.query_row(
            "SELECT work_json FROM work WHERE id = ?1",
            params![id],
            read,
        )
        .optional()
    }

    /// What a client sees: every job that is not over and the newest that are,
    /// the oldest first.
    pub fn works(&self) -> Result<Vec<Work>> {
        let mut works = read_all(
            &self.db.lock(),
            "state <> 'ended' OR seq IN (
                 SELECT seq FROM work WHERE state = 'ended' ORDER BY rev DESC LIMIT ?1)",
            &SHOWN,
        )?;
        works.retain(|work| !work.group_id.as_ref().is_some_and(|id| self.is_hidden(id)));
        Ok(works)
    }

    /// Every job that is not over, the oldest first.
    pub fn open_works(&self) -> Result<Vec<Work>> {
        read_all(&self.db.lock(), "state <> ?1", &"ended")
    }

    /// Lets `change` change the jobs `which`, or add one, and saves those that
    /// differ after it, all or none. Answers the job at the place that `change`
    /// answers, and every one that was saved.
    pub fn change_works<E: From<rusqlite::Error>>(
        &self,
        which: Works<'_>,
        now: u64,
        change: impl FnOnce(&mut Vec<Work>) -> std::result::Result<Option<usize>, E>,
    ) -> std::result::Result<(Option<Work>, Vec<Work>), E> {
        let db = self.db.lock();
        let tx = db.unchecked_transaction()?;
        let mut works = match which {
            Works::Chat(chat) => read_all(&tx, "state <> 'ended' AND chat_id = ?1", &chat)?,
            Works::ChatSince(chat, since) => {
                let mut works = read_all(&tx, "chat_id = ?1", &chat)?;
                works.retain(|work| work.ended_at.is_none_or(|at| at >= since));
                works
            }
            Works::OfWork(id) => read_all(
                &tx,
                "id = ?1 OR (state <> 'ended' AND chat_id = (
                     SELECT chat_id FROM work WHERE id = ?1))",
                &id,
            )?,
        };
        let before = works.clone();
        let named = change(&mut works)?;
        let mut changed = Vec::new();
        // The one that goes on last: a chat has only one at any time.
        for is_running in [false, true] {
            for (at, work) in works.iter_mut().enumerate() {
                if work.is_running() == is_running && before.get(at) != Some(&*work) {
                    work.changed_at = now;
                    save(&tx, work)?;
                    changed.push(work.clone());
                }
            }
        }
        tx.commit()?;
        Ok((named.map(|at| works[at].clone()), changed))
    }

    /// Queues the next round of the job `id` for `target` and counts it, both or
    /// neither. It goes on with the turn `before`, or does that again when it is
    /// the round that just failed. `None` when the job does not go on, or is in a
    /// round already.
    pub fn queue_round(
        &self,
        id: &str,
        before: &Turn,
        target: Target,
        now: i64,
    ) -> Result<Option<Turn>> {
        let db = self.db.lock();
        let tx = db.unchecked_transaction()?;
        let works = read_all(&tx, "id = ?1", &id)?;
        let Some(work) = works.into_iter().find(is_between_rounds) else {
            return Ok(None);
        };
        let failed = before.work_id.is_some() && before.state == TurnState::Failed;
        let mut new = if failed && work.counts.failed > 0 {
            NewTurn::again(before, target, None)
        } else {
            let (hop, hop_cap) = hops_after(&tx, before)?;
            NewTurn::after(before, target, hop, hop_cap)
        };
        new.work_id = Some(work.id.clone());
        let turn = insert_turn(&tx, &new, now)?;
        begin_round(&tx, work, &turn, now)?;
        prune(&tx, before.group_id.as_deref())?;
        let queued = read_turn(&tx, &turn)?;
        tx.commit()?;
        Ok(queued)
    }

    /// Takes the round of the job `id` back that waits in the queue, as if it
    /// was never begun. Answers its turn as stopped, for clients that only know
    /// changed turns.
    pub fn take_round_back(&self, id: &str, now: i64) -> Result<Option<Turn>> {
        let db = self.db.lock();
        let tx = db.unchecked_transaction()?;
        let Some(mut work) = read_all(&tx, "id = ?1", &id)?.pop() else {
            return Ok(None);
        };
        let round = tx
            .query_row(
                "DELETE FROM entry WHERE work_id = ?1 AND state = 'queued' RETURNING *",
                params![id],
                read_turn_row,
            )
            .optional()?;
        let Some(mut round) = round else {
            return Ok(None);
        };
        work.take_round_back();
        work.changed_at = u64::try_from(now).unwrap_or_default();
        save(&tx, &mut work)?;
        round.rev = next_rev(&tx)?;
        let ended_at = ends_at(&tx, round.group_id.as_deref(), now)?;
        (round.state, round.finished_at) = (TurnState::Stopped, Some(ended_at));
        (round.waiting, round.waits_for, round.working) = (None, None, None);
        round.apps_wait = false;
        tx.commit()?;
        Ok(Some(round))
    }

    /// The newest turn that `chat` took.
    pub fn newest_in(&self, chat: &str) -> Result<Option<Turn>> {
        self.db
            .lock()
            .query_row(
                "SELECT * FROM entry WHERE chat_id = ?1 AND kind = 'turn'
                 ORDER BY seq DESC LIMIT 1",
                params![chat],
                read_turn_row,
            )
            .optional()
    }

    /// Lets `request` go on past its hand-off limit when nobody is told of that,
    /// so no turn of it can be continued: `more` in a row, and as many in all as
    /// at the start. Answers whether there was such a limit.
    pub fn lift_untold_cap(&self, request: &str, more: u32) -> Result<bool> {
        let lifted = self.db.lock().execute(
            "UPDATE request SET hop_cap = hop_cap + ?2, hand_off_cap = hand_off_cap + ?3,
                 capped = NULL, cap_turn = NULL
             WHERE id = ?1 AND capped IS NOT NULL AND cap_turn = ''",
            params![request, more, REQUEST_HAND_OFFS],
        )?;
        Ok(lifted > 0)
    }

    /// Every turn that `work` led to so far, also those that ended: its own and
    /// those of the teammates it handed work to, at any depth.
    pub fn turns_of_job(&self, work: &Work) -> Result<Vec<Turn>> {
        let db = self.db.lock();
        let mut query = db.prepare_cached(&format!(
            "{JOB} SELECT * FROM entry WHERE id IN (SELECT id FROM job) ORDER BY seq"
        ))?;
        let turns = query
            .query_map(params![work.turn_id, work.id], read_turn_row)?
            .collect();
        turns
    }

    /// The queued and running ones of [`Self::turns_of_job`], but not what its
    /// own chat runs while that `answers_on`.
    pub(super) fn open_turns_of_job(&self, work: &Work, answers_on: bool) -> Result<Vec<Turn>> {
        let mut turns = self.turns_of_job(work)?;
        turns.retain(|turn| {
            let is_open = matches!(turn.state, TurnState::Queued | TurnState::Running);
            is_open && !(answers_on && turn.chat_id.as_ref() == Some(&work.chat_id))
        });
        Ok(turns)
    }

    /// Nobody is told how the hand-offs of `work` end, nor of a limit that only
    /// it still waits at.
    pub(super) fn forget_job(&self, work: &Work) -> Result<()> {
        let db = self.db.lock();
        let tx = db.unchecked_transaction()?;
        for sql in [
            "UPDATE entry SET reported_to = ''
             WHERE cause = 'handoff' AND reported_to IS NULL
             AND from_turn_id IN (SELECT id FROM job)",
            "UPDATE request SET cap_turn = ''
             WHERE id IN (SELECT request_id FROM job)
             AND capped IS NOT NULL AND cap_turn IS NULL
             AND NOT EXISTS (
                 SELECT 1 FROM entry WHERE request_id = request.id
                 AND state IN ('queued', 'running') AND id NOT IN (SELECT id FROM job))",
        ] {
            tx.execute(&format!("{JOB} {sql}"), params![work.turn_id, work.id])?;
        }
        tx.commit()
    }

    /// `group` is gone. Answers the jobs that went with it.
    pub fn forget_works(&self, group: &str) -> Result<Vec<String>> {
        let db = self.db.lock();
        let mut query = db.prepare_cached("DELETE FROM work WHERE group_id = ?1 RETURNING id")?;
        let ids = query.query_map(params![group], |row| row.get(0))?.collect();
        ids
    }

    /// A screen that draws the card is connected.
    pub fn works_are_shown(&self, now: u64) -> Result<()> {
        self.db.lock().execute(
            "INSERT OR IGNORE INTO work_shown (id, at) VALUES (0, ?1)",
            params![i64::try_from(now).unwrap_or(i64::MAX)],
        )?;
        Ok(())
    }

    /// Whether a person ever had a screen that draws the card. Until then an
    /// offer would be seen by nobody.
    pub fn were_works_shown(&self) -> Result<bool> {
        self.db
            .lock()
            .query_row("SELECT EXISTS (SELECT 1 FROM work_shown)", [], |row| {
                row.get(0)
            })
    }
}

/// Whether the next round of `work` may begin.
fn is_between_rounds(work: &Work) -> bool {
    work.is_running() && work.open_round.is_none()
}

/// The job whose next round brings the answers to what `turn` handed off:
/// `turn` is a round of it, or the turn that told of it.
pub(super) fn next_round_of(db: &Connection, turn: &Turn) -> Result<Option<Work>> {
    let is_its = |work: &Work| {
        turn.work_id.as_ref() == Some(&work.id) || turn.chat_turn_id.as_ref() == Some(&work.turn_id)
    };
    // Not by the chat: a group's may be a new one since.
    let works = read_all(db, "state <> 'ended' AND group_id IS ?1", &turn.group_id)?;
    Ok(works
        .into_iter()
        .find(|work| is_between_rounds(work) && is_its(work)))
}

/// The queued turn `turn` is the next round of `work`.
pub(super) fn begin_round(
    tx: &Transaction<'_>,
    mut work: Work,
    turn: &str,
    now: i64,
) -> Result<()> {
    work.begin_round(&chat_turn_id(turn));
    work.changed_at = u64::try_from(now).unwrap_or_default();
    save(tx, &mut work)
}

/// Saves `work` under a new `rev`, and drops the oldest of those that are over.
fn save(tx: &Transaction<'_>, work: &mut Work) -> Result<()> {
    let rev = next_rev(tx)?;
    work.rev = u64::try_from(rev).unwrap_or_default();
    let json = serde_json::to_string(work)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
    tx.execute(
        "INSERT INTO work (id, rev, chat_id, group_id, state, work_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (id) DO UPDATE SET rev = excluded.rev, chat_id = excluded.chat_id,
             state = excluded.state, work_json = excluded.work_json",
        params![
            work.id,
            rev,
            work.chat_id,
            work.group_id,
            wire_name(&work.state),
            json
        ],
    )?;
    if work.state == CrewWorkState::Ended {
        tx.execute(
            "DELETE FROM work WHERE state = 'ended' AND seq NOT IN (
                 SELECT seq FROM work WHERE state = 'ended' ORDER BY rev DESC LIMIT ?1)",
            params![KEPT],
        )?;
    }
    Ok(())
}

/// Nobody is at work after a start of the host. The time it was off is not
/// counted, and neither is that of the round it stopped in. Which round that
/// was stays, for [`RoomsEngine::work_turn_over`](crate::crew::rooms::RoomsEngine::work_turn_over).
pub(super) fn host_started(db: &Connection) -> Result<()> {
    // Once, not with each look at the queue.
    for id in unread(db)? {
        log::warn!("[crew-rooms] work {id} of another version is left out");
    }
    let tx = db.unchecked_transaction()?;
    for mut work in read_all(&tx, "state = ?1", &"working")? {
        if work.phase.is_some() {
            work.phase = None;
            work.working_since = None;
            save(&tx, &mut work)?;
        }
    }
    tx.commit()
}

/// The jobs `which`, without those that cannot be read: a newer host may have
/// left one, and the others and the groups do not go with it.
fn read_all(db: &Connection, which: &str, key: &dyn rusqlite::ToSql) -> Result<Vec<Work>> {
    let mut query = db.prepare_cached(&format!(
        "SELECT id, work_json FROM work WHERE {which} ORDER BY seq"
    ))?;
    let mut rows = query.query(params![key])?;
    let mut works = Vec::new();
    while let Some(row) = rows.next()? {
        works.extend(read(row));
    }
    Ok(works)
}

/// The ids of the jobs that [`read_all`] leaves out. Without the errors, which
/// may quote a job.
fn unread(db: &Connection) -> Result<Vec<String>> {
    let mut query = db.prepare("SELECT id, work_json FROM work ORDER BY seq")?;
    let mut rows = query.query([])?;
    let mut ids = Vec::new();
    while let Some(row) = rows.next()? {
        if read(row).is_err() {
            ids.push(row.get("id")?);
        }
    }
    Ok(ids)
}

/// A job a newer host left in a state this one does not know stands still.
fn read(row: &Row<'_>) -> Result<Work> {
    let mut work: Work = parse(row, "work_json")?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
    if work.state == CrewWorkState::Unknown {
        work.state = CrewWorkState::Halted;
        work.why.get_or_insert(CrewWorkWhy::Unknown);
    }
    Ok(work)
}

#[cfg(test)]
#[path = "works_tests.rs"]
mod tests;
