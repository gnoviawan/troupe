//! How much of a transcript is kept.

use rusqlite::{params, Transaction};

use super::hand_offs::UNREPORTED;
use super::Result;

/// Entries of one group that a person sees; past it the oldest finished ones go.
pub(super) const MAX_ENTRIES: i64 = 5000;
/// Its turns that leave nothing in the talk. They take no room from the others.
pub(super) const MAX_QUIET: i64 = 1000;
/// Such a turn. One with a reaction is seen on its message.
const UNSEEN: &str = "quiet = 1 AND reaction IS NULL";

/// Drops the oldest entries of a group, or of the hand-offs outside one, past
/// the cap, and the quiet ones past theirs. What belongs to a request with a turn
/// that is not over, with a job that is not, or with something that is still to be
/// told, stays. A message goes with the last of its turns, which need it to be
/// tried again, and not before a person saw it when it came from their phone, so a
/// few entries more than the cap may be left. Its quiet turns go with it.
pub(super) fn prune(tx: &Transaction<'_>, group: Option<&str>) -> Result<()> {
    let count = |and: &str| -> Result<i64> {
        let sql = format!("SELECT COUNT(*) FROM entry WHERE group_id IS ?1 {and}");
        tx.query_row(&sql, params![group], |row| row.get(0))
    };
    let quiet = count(&format!("AND {UNSEEN}"))?;
    let past = (count("")? - quiet - MAX_ENTRIES).max(0);
    let quiet_past = (quiet - MAX_QUIET).max(0);
    if past == 0 && quiet_past == 0 {
        return Ok(());
    }
    let dropped = tx.execute(
        &format!(
            "WITH kept(request_id) AS (
                 SELECT request_id FROM entry
                     WHERE state IN ('queued', 'running') AND group_id IS ?1
                 UNION SELECT request_id FROM entry AS told
                     WHERE group_id IS ?1 AND {UNREPORTED}
                     AND EXISTS (SELECT 1 FROM entry AS asker WHERE asker.id = told.from_turn_id
                                 AND asker.state IN ('done', 'failed'))
                     AND NOT EXISTS (SELECT 1 FROM request WHERE request.id = told.request_id
                                     AND capped IS NOT NULL)
                 UNION SELECT request_id FROM entry
                     WHERE group_id IS ?1 AND work_id IN (
                         SELECT id FROM work WHERE state <> 'ended')
                 UNION SELECT id FROM request
                     WHERE group_id IS ?1 AND capped IS NOT NULL AND cap_turn IS NULL
                 UNION SELECT id FROM entry WHERE group_id IS ?1 AND answer_due = 1),
             old AS (
                 SELECT seq FROM (SELECT seq FROM entry WHERE group_id IS ?1 AND NOT ({UNSEEN})
                     AND request_id NOT IN (SELECT request_id FROM kept)
                     ORDER BY seq LIMIT ?2)
                 UNION SELECT seq FROM (SELECT seq FROM entry WHERE group_id IS ?1 AND {UNSEEN}
                     AND request_id NOT IN (SELECT request_id FROM kept)
                     ORDER BY seq LIMIT ?3))
             DELETE FROM entry WHERE seq IN (SELECT seq FROM old)
             AND NOT (kind = 'message' AND EXISTS (
                 SELECT 1 FROM entry AS turn WHERE turn.request_id = entry.id
                 AND turn.kind = 'turn' AND NOT turn.quiet
                 AND turn.seq NOT IN (SELECT seq FROM old)))
             AND id NOT IN (SELECT message FROM unseen_words)"
        ),
        params![group, past, quiet_past],
    )?;
    tx.execute(
        "DELETE FROM entry WHERE group_id IS ?1 AND quiet = 1 AND may_pass
         AND NOT EXISTS (SELECT 1 FROM entry AS message WHERE message.id = entry.request_id)",
        params![group],
    )?;
    tx.execute(
        "DELETE FROM request WHERE group_id IS ?1
         AND NOT EXISTS (SELECT 1 FROM entry WHERE entry.request_id = request.id)",
        params![group],
    )?;
    log::info!(
        "[crew-rooms] dropped the {dropped} oldest entries of {}",
        group.unwrap_or("no group")
    );
    Ok(())
}
