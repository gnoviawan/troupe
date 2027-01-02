//! Hand-offs in the transcripts: their limits, who still has to hear how they
//! ended, and requests that reached a limit.
//!
//! A hand-off is a turn that another turn, its asker, led to. It is finished
//! when its whole chain is: its own turn, everything that turn handed on, and
//! the replies turns that follow from it. Then it is reported once, by the
//! turn in its `reported_to`: a replies turn of the asker, or the turn that
//! tells the user about a reached limit. What is reported is the last answer
//! of the member that was asked.
//!
//! Every turn has one asker, so chains are trees and no two turns wait for
//! each other.

use rusqlite::{params, Connection, OptionalExtension, Transaction};

use super::ending::ended_at;
use super::{
    change_turn, insert_turn, prune, read_turn, read_turn_row, word, works, Result, RoomStore,
    Scope,
};
use crate::automation::model::wire_name;
use crate::crew::rooms::model::{
    Cause, HandedOff, NewTurn, Refused, Target, Turn, REQUEST_HAND_OFFS, TURN_HAND_OFFS,
};

/// Refused hand-offs of one turn that are kept as rows.
const KEPT_REFUSALS: u32 = 5;
/// The turn `?1` and every turn it led to.
const BELOW: &str = "WITH RECURSIVE below(id) AS (
     SELECT ?1
     UNION SELECT entry.id FROM entry JOIN below ON entry.from_turn_id = below.id)";
/// Hand-offs whose own turn ended and that nobody was told about yet.
pub(super) const UNREPORTED: &str =
    "cause = 'handoff' AND reported_to IS NULL AND state IN ('done', 'failed', 'stopped')";

/// What a member asks another one to do.
#[derive(Debug, Clone)]
pub struct Ask<'a> {
    pub target: Target,
    pub title: &'a str,
    pub message: &'a str,
    /// The id of the asking turn in its chat.
    pub chat_turn: &'a str,
    /// Why this asker may not ask this member at all.
    pub barred: Option<Refused>,
}

/// The limits of a request and how much of them a turn may still use.
struct Limits {
    hop_cap: u32,
    hand_off_cap: u32,
    capped: Option<Refused>,
    by_turn: u32,
    by_request: u32,
}

impl Limits {
    /// Those of the request of `asker`. A request with no hand-off yet gets
    /// `hop_cap`.
    fn read(db: &Connection, asker: &Turn, hop_cap: u32) -> Result<Self> {
        let stored = db
            .query_row(
                "SELECT hop_cap, hand_off_cap, capped FROM request WHERE id = ?1",
                params![asker.request_id],
                |row| Ok((row.get(0)?, row.get(1)?, word(row, "capped")?)),
            )
            .optional()?;
        let (hop_cap, hand_off_cap, capped) = stored.unwrap_or((hop_cap, REQUEST_HAND_OFFS, None));
        // What a person tries again does not count.
        let (by_turn, by_request) = db.query_row(
            "SELECT COALESCE(SUM(from_turn_id = ?1), 0), COUNT(*) FROM entry
             WHERE request_id = ?2 AND cause = 'handoff' AND state <> 'refused'
             AND retry_of IS NULL",
            params![asker.id, asker.request_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok(Self {
            hop_cap,
            hand_off_cap,
            capped,
            by_turn,
            by_request,
        })
    }

    /// Why `asker` may not hand off again.
    fn refusal(&self, asker: &Turn) -> Option<Refused> {
        if self.by_turn >= TURN_HAND_OFFS {
            Some(Refused::TurnCap)
        } else if asker.cause == Cause::Cap {
            Some(self.capped.unwrap_or(Refused::HopCap))
        } else if self.capped.is_some() {
            self.capped
        } else if asker.hop >= self.hop_cap {
            Some(Refused::HopCap)
        } else if self.by_request >= self.hand_off_cap {
            Some(Refused::RequestCap)
        } else {
            None
        }
    }

    fn left(&self, asker: &Turn) -> u32 {
        if self.refusal(asker).is_some() {
            return 0;
        }
        (TURN_HAND_OFFS - self.by_turn).min(self.hand_off_cap - self.by_request)
    }
}

impl RoomStore {
    /// Queues what `asker` asks for, or stores why it may not. The checks and
    /// the row are one transaction, so two calls never take the last place.
    /// `hop_cap` is for a request that has no hand-off yet.
    pub fn hand_off(
        &self,
        asker: &Turn,
        ask: Ask<'_>,
        hop_cap: u32,
        now: i64,
    ) -> Result<HandedOff> {
        let db = self.db.lock();
        let tx = db.unchecked_transaction()?;
        tx.execute(
            "INSERT OR IGNORE INTO request (id, group_id, hop_cap, hand_off_cap)
             VALUES (?1, ?2, ?3, ?4)",
            params![asker.request_id, asker.group_id, hop_cap, REQUEST_HAND_OFFS],
        )?;
        let limits = Limits::read(&tx, asker, hop_cap)?;
        let refused = ask.barred.or_else(|| limits.refusal(asker));
        let mut dropped = Vec::new();
        if let Some(limit) = refused.filter(|refused| refused.is_limit()) {
            if limits.capped.is_none() && asker.cause != Cause::Cap {
                dropped = cap(&tx, &asker.request_id, limit, now)?;
            }
        }
        let kept: u32 = tx.query_row(
            "SELECT COUNT(*) FROM entry WHERE from_turn_id = ?1 AND state = 'refused'",
            params![asker.id],
            |row| row.get(0),
        )?;
        let mut turn = None;
        if refused.is_none() || kept < KEPT_REFUSALS {
            let new = NewTurn {
                group_id: asker.group_id.clone(),
                request_id: asker.request_id.clone(),
                target: ask.target,
                from_turn_id: Some(asker.id.clone()),
                from_member_id: Some(asker.member_id.clone()),
                from_member_name: Some(asker.member_name.clone()),
                from_chat_turn_id: Some(ask.chat_turn.to_string()),
                cause: Cause::Handoff,
                hop: asker.hop + 1,
                hop_cap: limits.hop_cap,
                title: Some(ask.title.to_string()),
                ask: Some(ask.message.to_string()),
                retry_of: None,
                work_id: None,
                command_id: None,
                routine: None,
                may_pass: false,
            };
            let id = insert_turn(&tx, &new, now)?;
            if let Some(refused) = refused {
                // The asker hears it at once.
                change_turn(
                    &tx,
                    &id,
                    &format!(
                        "state = 'refused', reason = ?3, finished_at = {},
                         reported_to = from_turn_id",
                        ended_at("entry.group_id", "?4")
                    ),
                    "state = 'queued'",
                    &[&wire_name(&refused), &now],
                )?;
            }
            prune(&tx, asker.group_id.as_deref())?;
            turn = read_turn(&tx, &id)?;
        }
        let left = Limits::read(&tx, asker, hop_cap)?.left(asker);
        tx.commit()?;
        Ok(HandedOff {
            turn,
            refused,
            left,
            dropped,
        })
    }

    /// How many more hand-offs `turn` may make. `hop_cap` is for a request
    /// that has no hand-off yet.
    pub fn hand_offs_left(&self, turn: &Turn, hop_cap: u32) -> Result<u32> {
        Ok(Limits::read(&self.db.lock(), turn, hop_cap)?.left(turn))
    }

    /// The id of the member that waits for what `turn` answers: who handed over
    /// the work it is on. `None` when no member does, or was told already, and
    /// when the request reached its limit: the user is told then.
    pub fn waits_for(&self, turn: &Turn) -> Result<Option<String>> {
        let asker = self
            .db
            .lock()
            .query_row(
                "WITH RECURSIVE up(id) AS (
                     SELECT ?1
                     UNION SELECT entry.from_turn_id FROM entry JOIN up ON entry.id = up.id
                         WHERE entry.cause = 'replies')
                 SELECT from_member_id FROM entry WHERE id IN (SELECT id FROM up)
                 AND cause = 'handoff' AND reported_to IS NULL
                 AND request_id NOT IN (SELECT id FROM request WHERE capped IS NOT NULL)",
                params![turn.id],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?;
        Ok(asker.flatten())
    }

    /// The row of the turn `chat_turn` that someone else than the engine
    /// started in the member chat `chat`, when it handed work off.
    pub fn own_turn(&self, chat: &str, chat_turn: &str) -> Result<Option<Turn>> {
        self.db
            .lock()
            .query_row(
                "SELECT * FROM entry WHERE chat_turn_id = ?1 AND chat_id = ?2
                 AND cause = 'message' AND group_id IS NULL",
                params![chat_turn, chat],
                read_turn_row,
            )
            .optional()
    }

    /// Stores the row of [`Self::own_turn`], as running.
    pub fn open_own_turn(
        &self,
        member: Target,
        chat: &str,
        chat_turn: &str,
        hop_cap: u32,
        now: i64,
    ) -> Result<Turn> {
        let db = self.db.lock();
        let tx = db.unchecked_transaction()?;
        let new = NewTurn {
            group_id: None,
            hop_cap,
            ..NewTurn::on_message("", "", member)
        };
        let id = insert_turn(&tx, &new, now)?;
        let turn = change_turn(
            &tx,
            &id,
            "request_id = id, state = 'running', chat_id = ?3, chat_turn_id = ?4, started_at = ?5",
            "state = 'queued'",
            &[&chat, &chat_turn, &now],
        )?;
        tx.commit()?;
        turn.ok_or(rusqlite::Error::QueryReturnedNoRows)
    }

    /// The turns that ended, whose hand-offs are all finished, and that were
    /// not told about all of them. A turn that was stopped, or whose request
    /// reached a limit, is told nothing.
    pub fn to_tell(&self) -> Result<Vec<Turn>> {
        askers_to_tell(&self.db.lock(), None)
    }

    /// Queues the turn that tells `asker`, as `target`, how its hand-offs
    /// ended. It is the next round when `asker` works at a job that goes on.
    /// `None` when there is nothing to tell any more.
    pub fn queue_replies(&self, asker: &Turn, target: Target, now: i64) -> Result<Option<Turn>> {
        let db = self.db.lock();
        let tx = db.unchecked_transaction()?;
        if askers_to_tell(&tx, Some(&asker.id))?.is_empty() {
            return Ok(None);
        }
        let work = works::next_round_of(&tx, asker)?;
        let (hop, hop_cap) = hops_after(&tx, asker)?;
        let new = NewTurn {
            work_id: work.as_ref().map(|work| work.id.clone()),
            ..NewTurn::after(asker, target, hop, hop_cap)
        };
        let id = insert_turn(&tx, &new, now)?;
        if let Some(work) = work {
            works::begin_round(&tx, work, &id, now)?;
        }
        prune(&tx, asker.group_id.as_deref())?;
        let queued = read_turn(&tx, &id)?;
        tx.commit()?;
        Ok(queued)
    }

    /// Nobody is told how the hand-offs of `asker` ended.
    pub fn tell_nobody(&self, asker: &str) -> Result<()> {
        self.db.lock().execute(
            "UPDATE entry SET reported_to = ''
             WHERE from_turn_id = ?1 AND cause = 'handoff' AND reported_to IS NULL",
            params![asker],
        )?;
        Ok(())
    }

    /// Nobody is told how the hand-offs in `scope` end. For a turn those are
    /// the hand-offs below it: its own asker still hears about it.
    pub fn forget(&self, scope: Scope<'_>) -> Result<()> {
        // The second one: with nothing left that runs or waits, the user is
        // not told about a reached limit either.
        let (hand_offs, limit, key) = match scope {
            Scope::Turn(id) => (
                format!(
                    "{BELOW} UPDATE entry SET reported_to = ''
                     WHERE cause = 'handoff' AND reported_to IS NULL
                     AND from_turn_id IN (SELECT id FROM below)"
                ),
                format!(
                    "{BELOW} UPDATE request SET cap_turn = ''
                     WHERE id = (SELECT request_id FROM entry WHERE id = ?1)
                     AND capped IS NOT NULL AND cap_turn IS NULL
                     AND NOT EXISTS (
                         SELECT 1 FROM entry WHERE request_id = request.id
                         AND state IN ('queued', 'running') AND id NOT IN (SELECT id FROM below))"
                ),
                id,
            ),
            Scope::Request(id) => (
                "UPDATE entry SET reported_to = ''
                 WHERE cause = 'handoff' AND reported_to IS NULL AND request_id = ?1"
                    .to_string(),
                "UPDATE request SET cap_turn = ''
                 WHERE id = ?1 AND capped IS NOT NULL AND cap_turn IS NULL"
                    .to_string(),
                id,
            ),
            Scope::Job { work, .. } => return self.forget_job(work),
            // Their rows go, or their members do.
            Scope::Group(_) | Scope::All => return Ok(()),
        };
        let db = self.db.lock();
        let tx = db.unchecked_transaction()?;
        tx.execute(&hand_offs, params![key])?;
        tx.execute(&limit, params![key])?;
        tx.commit()
    }

    /// Whether `scope` covers `turn`, open or not.
    pub fn is_in(&self, scope: Scope<'_>, turn: &Turn) -> Result<bool> {
        match scope {
            Scope::Turn(id) => self.db.lock().query_row(
                &format!("{BELOW} SELECT EXISTS (SELECT 1 FROM below WHERE id = ?2)"),
                params![id, turn.id],
                |row| row.get(0),
            ),
            Scope::Request(id) => Ok(turn.request_id == id),
            Scope::Group(id) => Ok(turn.group_id.as_deref() == Some(id)),
            Scope::Job { work, .. } => {
                let turns = self.turns_of_job(work)?;
                Ok(turns.iter().any(|its| its.id == turn.id))
            }
            Scope::All => Ok(true),
        }
    }

    /// Whether `request` reached a limit and nobody let it go on yet.
    pub fn is_capped(&self, request: &str) -> Result<bool> {
        is_capped(&self.db.lock(), request)
    }

    /// The first turn of every request that reached a limit, once none of its
    /// turns runs, until the user is told.
    pub fn caps_due(&self) -> Result<Vec<Turn>> {
        let db = self.db.lock();
        let mut query = db.prepare_cached(
            "SELECT first.* FROM request JOIN entry AS first ON first.seq = (
                 SELECT MIN(seq) FROM entry WHERE request_id = request.id AND kind = 'turn')
             WHERE request.capped IS NOT NULL AND request.cap_turn IS NULL
             AND NOT EXISTS (
                 SELECT 1 FROM entry WHERE request_id = request.id AND state = 'running')",
        )?;
        let turns = query.query_map([], read_turn_row)?.collect();
        turns
    }

    /// Queues the turn in which `target` tells the user that the request of
    /// `first` reached its limit. With no target nobody tells it. `None` when
    /// none was queued.
    pub fn queue_cap(
        &self,
        first: &Turn,
        target: Option<Target>,
        now: i64,
    ) -> Result<Option<Turn>> {
        let db = self.db.lock();
        let tx = db.unchecked_transaction()?;
        let due = tx.execute(
            "UPDATE request SET cap_turn = ''
             WHERE id = ?1 AND capped IS NOT NULL AND cap_turn IS NULL",
            params![first.request_id],
        )?;
        let Some(target) = target.filter(|_| due == 1) else {
            tx.commit()?;
            return Ok(None);
        };
        let (hop, hop_cap) = tx.query_row(
            "SELECT COALESCE(MAX(hop), 0), (SELECT hop_cap FROM request WHERE id = ?1) FROM entry
             WHERE request_id = ?1 AND state <> 'refused'",
            params![first.request_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let new = NewTurn {
            group_id: first.group_id.clone(),
            cause: Cause::Cap,
            hop,
            hop_cap,
            ..NewTurn::on_message("", &first.request_id, target)
        };
        let id = insert_turn(&tx, &new, now)?;
        tx.execute(
            "UPDATE request SET cap_turn = ?2 WHERE id = ?1",
            params![first.request_id, id],
        )?;
        prune(&tx, first.group_id.as_deref())?;
        let queued = read_turn(&tx, &id)?;
        tx.commit()?;
        Ok(queued)
    }

    /// Lets the request of `cap` go on: `more` hand-offs in a row and as many
    /// in all as at the start, from one new turn of `target`. Answers that
    /// turn, then those that can no longer be continued. `None` when `cap`
    /// was continued before.
    pub fn go_on(
        &self,
        cap: &Turn,
        target: Target,
        more: u32,
        command: Option<&str>,
        now: i64,
    ) -> Result<Option<Vec<Turn>>> {
        let db = self.db.lock();
        let tx = db.unchecked_transaction()?;
        let hop_cap: Option<u32> = tx
            .query_row(
                "SELECT hop_cap FROM request WHERE id = ?1 AND capped IS NOT NULL
                 AND EXISTS (SELECT 1 FROM entry WHERE id = ?2 AND can_continue)",
                params![cap.request_id, cap.id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(hop_cap) = hop_cap else {
            return Ok(None);
        };
        tx.execute(
            "UPDATE request SET hop_cap = hop_cap + ?2, hand_off_cap = hand_off_cap + ?3,
                 capped = NULL, cap_turn = NULL
             WHERE id = ?1",
            params![cap.request_id, more, REQUEST_HAND_OFFS],
        )?;
        let new = NewTurn {
            group_id: cap.group_id.clone(),
            from_turn_id: Some(cap.id.clone()),
            from_chat_turn_id: cap.chat_turn_id.clone(),
            cause: Cause::Continue,
            // Everything up to the limit is used, however it was reached.
            hop: hop_cap,
            hop_cap: hop_cap + more,
            command_id: command.map(str::to_string),
            ..NewTurn::on_message("", &cap.request_id, target)
        };
        let id = insert_turn(&tx, &new, now)?;
        let mut changed: Vec<Turn> = read_turn(&tx, &id)?.into_iter().collect();
        let ended_at = ended_at("entry.group_id", "?3");
        // One that has not started has nothing to tell any more.
        for id in ids(
            &tx,
            "SELECT id FROM entry WHERE request_id = ?1 AND can_continue",
            &cap.request_id,
        )? {
            changed.extend(change_turn(
                &tx,
                &id,
                &format!(
                    "can_continue = 0, waiting = NULL, waits_for = NULL,
                     finished_at = CASE state WHEN 'queued' THEN {ended_at} ELSE finished_at END,
                     state = CASE state WHEN 'queued' THEN 'stopped' ELSE state END"
                ),
                "can_continue",
                &[&now],
            )?);
        }
        prune(&tx, cap.group_id.as_deref())?;
        tx.commit()?;
        Ok(Some(changed))
    }

    /// The turn that `command` queued to go on after `cap`.
    pub fn went_on(&self, cap: &str, command: &str) -> Result<Option<Turn>> {
        self.db
            .lock()
            .query_row(
                "SELECT * FROM entry WHERE command_id = ?1 AND cause = 'continue'
                 AND from_turn_id = ?2",
                params![command, cap],
                read_turn_row,
            )
            .optional()
    }

    /// The hand-offs that `turn` tells about, oldest first, each with the
    /// last answer of its member: what it said once the answers to its own
    /// hand-offs were in, or else in the hand-off's own turn. When that last
    /// turn failed, `text` is what the member said before.
    pub fn reported_by(&self, turn: &Turn) -> Result<Vec<Turn>> {
        let mut told = self.turns_of(
            "SELECT * FROM entry WHERE request_id = ?1 AND reported_to = ?2
             AND state <> 'refused' ORDER BY seq",
            params![turn.request_id, turn.id],
        )?;
        let db = self.db.lock();
        for hand_off in &mut told {
            let Some(last) = last_replies(&db, &hand_off.id)? else {
                continue;
            };
            hand_off.state = last.state;
            hand_off.reason = last.reason;
            hand_off.times = last.times;
            hand_off.started_at = last.started_at;
            if last.text.is_some() {
                hand_off.text = last.text;
                hand_off.truncated = last.truncated;
            }
        }
        Ok(told)
    }

    /// Every hand-off of `request`, refused ones too, oldest first.
    pub fn asked_in(&self, request: &str) -> Result<Vec<Turn>> {
        self.turns_of(
            "SELECT * FROM entry WHERE request_id = ?1 AND cause = 'handoff' ORDER BY seq",
            params![request],
        )
    }

    /// The newest hand-offs and reached limits before `before`, of everyone
    /// or of those `member` asked for or worked on. A page is a little longer
    /// than `limit` when its last ones were made in the same millisecond.
    pub fn hand_offs(
        &self,
        member: Option<&str>,
        before: Option<i64>,
        limit: usize,
    ) -> Result<Vec<Turn>> {
        const WANTED: &str = "cause IN ('handoff', 'cap') AND created_at < ?1
             AND (?2 IS NULL OR member_id = ?2 OR from_member_id = ?2)";
        self.turns_of(
            &format!(
                "SELECT * FROM entry WHERE {WANTED} AND created_at >= COALESCE(
                     (SELECT created_at FROM entry WHERE {WANTED}
                      ORDER BY created_at DESC LIMIT 1 OFFSET ?3), 0)
                 ORDER BY created_at DESC, seq DESC"
            ),
            params![
                before.unwrap_or(i64::MAX),
                member,
                i64::try_from(limit.saturating_sub(1)).unwrap_or(i64::MAX)
            ],
        )
    }

    /// A number that is another one after a hand-off was stored or ended.
    pub fn hand_offs_rev(&self) -> Result<i64> {
        self.db.lock().query_row(
            "SELECT COALESCE(MAX(rev), 0) FROM entry WHERE cause IN ('handoff', 'cap')",
            [],
            |row| row.get(0),
        )
    }

    fn turns_of(&self, sql: &str, params: impl rusqlite::Params) -> Result<Vec<Turn>> {
        let db = self.db.lock();
        let mut query = db.prepare_cached(sql)?;
        let turns = query.query_map(params, read_turn_row)?.collect();
        turns
    }
}

/// `turn` was claimed: what it tells about is decided, and with it its hop.
/// A replies turn that has nothing to tell is stopped, unless it is a round.
pub(super) fn begin_report(tx: &Transaction<'_>, turn: &Turn, now: i64) -> Result<()> {
    let taken = take(tx, turn)?;
    if turn.cause != Cause::Replies {
        return Ok(());
    }
    if taken == 0 {
        if turn.work_id.is_some() {
            return Ok(());
        }
        tx.execute(
            &format!(
                "UPDATE entry SET state = 'stopped', finished_at = {} WHERE id = ?1",
                ended_at("entry.group_id", "?2")
            ),
            params![turn.id, now],
        )?;
        return Ok(());
    }
    tx.execute(
        "WITH RECURSIVE below(id) AS (
             SELECT id FROM entry WHERE request_id = ?2 AND reported_to = ?1
             UNION SELECT entry.id FROM entry JOIN below ON entry.from_turn_id = below.id)
         UPDATE entry SET hop = (
             SELECT MAX(hop) FROM entry WHERE id IN (SELECT id FROM below) AND state <> 'refused')
         WHERE id = ?1",
        params![turn.id, turn.request_id],
    )?;
    Ok(())
}

/// The hops of a turn that goes on with `turn` and all it led to: how many
/// there were, and how many there may be.
pub(super) fn hops_after(db: &Connection, turn: &Turn) -> Result<(u32, u32)> {
    let (hop, hop_cap) = db.query_row(
        &format!(
            "{BELOW} SELECT MAX(hop), (SELECT hop_cap FROM request WHERE id = ?2) FROM entry
             WHERE id IN (SELECT id FROM below) AND state <> 'refused'"
        ),
        params![turn.id, turn.request_id],
        |row| Ok((row.get(0)?, row.get::<_, Option<u32>>(1)?)),
    )?;
    Ok((hop, hop_cap.unwrap_or(turn.hop_cap)))
}

/// Has `turn` tell about every hand-off that is its to tell and that is
/// finished: those nobody told about, and those of the turn it tries again.
/// Answers how many.
pub(super) fn take(tx: &Transaction<'_>, turn: &Turn) -> Result<usize> {
    let mut taken = match (turn.cause, &turn.retry_of) {
        (Cause::Replies | Cause::Cap, Some(tried)) => tx.execute(
            "UPDATE entry SET reported_to = ?1
             WHERE request_id = ?2 AND cause = 'handoff' AND reported_to = ?3",
            params![turn.id, turn.request_id, tried],
        )?,
        _ => 0,
    };
    match (turn.cause, &turn.from_turn_id) {
        // Nothing of the request runs any more, and nothing more comes.
        (Cause::Cap, _) => {
            taken += tx.execute(
                &format!(
                    "UPDATE entry SET reported_to = ?1 WHERE request_id = ?2 AND {UNREPORTED}"
                ),
                params![turn.id, turn.request_id],
            )?;
        }
        (Cause::Replies, Some(asker)) => {
            for hand_off in untold(tx, asker)? {
                if !is_open(tx, &hand_off)? {
                    taken += tx.execute(
                        "UPDATE entry SET reported_to = ?1 WHERE id = ?2",
                        params![turn.id, hand_off],
                    )?;
                }
            }
        }
        _ => {}
    }
    Ok(taken)
}

/// The hand-offs of `asker` that nobody was told about.
fn untold(db: &Connection, asker: &str) -> Result<Vec<String>> {
    ids(
        db,
        "SELECT id FROM entry WHERE from_turn_id = ?1 AND cause = 'handoff'
         AND reported_to IS NULL ORDER BY seq",
        asker,
    )
}

/// Whether the chain of `hand_off` goes on: a turn of it runs or waits, or
/// one is still to be told how its own hand-offs ended.
fn is_open(db: &Connection, hand_off: &str) -> Result<bool> {
    db.prepare_cached(&format!(
        "{BELOW} SELECT EXISTS (
             SELECT 1 FROM entry WHERE id IN (SELECT id FROM below) AND (
                 state IN ('queued', 'running')
                 OR (id <> ?1 AND cause = 'handoff' AND reported_to IS NULL AND EXISTS (
                     SELECT 1 FROM entry AS asker WHERE asker.id = entry.from_turn_id
                     AND asker.state IN ('done', 'failed')))))"
    ))?
    .query_row(params![hand_off], |row| row.get(0))
}

/// The newest turn in which the member of `hand_off` got the answers to what
/// it had handed on. One that was dropped before it began does not count.
fn last_replies(db: &Connection, hand_off: &str) -> Result<Option<Turn>> {
    db.prepare_cached(
        "WITH RECURSIVE line(id) AS (
             SELECT ?1
             UNION SELECT entry.id FROM entry JOIN line ON entry.from_turn_id = line.id
                 WHERE entry.cause = 'replies')
         SELECT * FROM entry WHERE id IN (SELECT id FROM line) AND id <> ?1
         AND (state IN ('done', 'failed') OR (state = 'stopped' AND chat_turn_id IS NOT NULL))
         ORDER BY seq DESC LIMIT 1",
    )?
    .query_row(params![hand_off], read_turn_row)
    .optional()
}

fn is_capped(db: &Connection, request: &str) -> Result<bool> {
    db.query_row(
        "SELECT EXISTS (SELECT 1 FROM request WHERE id = ?1 AND capped IS NOT NULL)",
        params![request],
        |row| row.get(0),
    )
}

/// `turn` never reached its chat: what it was to tell is still untold. Like
/// the queued ones, it does not run once its request reached a limit.
pub(super) fn give_back(tx: &Transaction<'_>, turn: &Turn, now: i64) -> Result<()> {
    if matches!(turn.cause, Cause::Replies | Cause::Cap) {
        tx.execute(
            "UPDATE entry SET reported_to = NULL WHERE request_id = ?1 AND reported_to = ?2",
            params![turn.request_id, turn.id],
        )?;
    }
    if matches!(turn.cause, Cause::Handoff | Cause::Replies) && is_capped(tx, &turn.request_id)? {
        tx.execute(
            &format!(
                "UPDATE entry SET state = 'stopped', waiting = NULL, waits_for = NULL,
                     finished_at = {}
                 WHERE id = ?1",
                ended_at("entry.group_id", "?2")
            ),
            params![turn.id, now],
        )?;
    }
    Ok(())
}

/// Marks `request` as over its `limit` and ends its hand-offs and replies
/// that have not started.
fn cap(tx: &Transaction<'_>, request: &str, limit: Refused, now: i64) -> Result<Vec<Turn>> {
    tx.execute(
        "UPDATE request SET capped = ?2 WHERE id = ?1",
        params![request, wire_name(&limit)],
    )?;
    let queued = ids(
        tx,
        "SELECT id FROM entry WHERE request_id = ?1 AND state = 'queued'
         AND cause IN ('handoff', 'replies') ORDER BY seq",
        request,
    )?;
    let ended_at = ended_at("entry.group_id", "?3");
    let mut dropped = Vec::with_capacity(queued.len());
    for id in queued {
        dropped.extend(change_turn(
            tx,
            &id,
            &format!(
                "state = 'stopped', waiting = NULL, waits_for = NULL, finished_at = {ended_at}"
            ),
            "state = 'queued'",
            &[&now],
        )?);
    }
    Ok(dropped)
}

fn ids(db: &Connection, sql: &str, key: &str) -> Result<Vec<String>> {
    let mut query = db.prepare_cached(sql)?;
    let ids = query.query_map(params![key], |row| row.get(0))?.collect();
    ids
}

/// See [`RoomStore::to_tell`]; `only` limits it to one asker. A replies turn
/// that has not reached its chat yet tells about what ends meanwhile.
fn askers_to_tell(db: &Connection, only: Option<&str>) -> Result<Vec<Turn>> {
    let mut query = db.prepare_cached(&format!(
        "SELECT * FROM entry AS asker
         WHERE id IN (SELECT from_turn_id FROM entry WHERE {UNREPORTED})
         AND (?1 IS NULL OR id = ?1)
         AND state IN ('done', 'failed')
         AND NOT EXISTS (
             SELECT 1 FROM entry AS open WHERE open.from_turn_id = asker.id
             AND open.cause = 'replies' AND (open.state = 'queued'
                 OR (open.state = 'running' AND open.chat_turn_id IS NULL)))
         AND NOT EXISTS (
             SELECT 1 FROM request WHERE request.id = asker.request_id AND capped IS NOT NULL)
         ORDER BY seq"
    ))?;
    let ended = query
        .query_map(params![only], read_turn_row)?
        .collect::<Result<Vec<_>>>()?;
    let mut askers = Vec::new();
    for asker in ended {
        let mut waits = false;
        for hand_off in untold(db, &asker.id)? {
            waits = waits || is_open(db, &hand_off)?;
        }
        if !waits {
            askers.push(asker);
        }
    }
    Ok(askers)
}

#[cfg(test)]
#[path = "hand_offs_tests.rs"]
mod tests;
