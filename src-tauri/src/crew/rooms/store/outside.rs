//! Work outside a group, by the turns it came through.

use rusqlite::params;

use super::{cut, Result, RoomStore};
use crate::crew::rooms::model::{Turn, MAX_REPLY_BYTES};

impl RoomStore {
    /// Every other member the work of `turn` came through, each as the id and
    /// the hire it had then: who handed it over, whom that one works for, and
    /// so on up to who began it. `None` when a turn on the way is gone.
    pub fn askers(&self, turn: &Turn) -> Result<Option<Vec<(String, i64)>>> {
        let db = self.db.lock();
        let mut query = db.prepare_cached(
            "WITH RECURSIVE up(id) AS (
                 SELECT ?1
                 UNION SELECT entry.from_turn_id FROM entry JOIN up ON entry.id = up.id
                     WHERE entry.from_turn_id IS NOT NULL)
             SELECT DISTINCT entry.member_id, entry.hire FROM up
             LEFT JOIN entry ON entry.id = up.id",
        )?;
        let members = query
            .query_map(params![turn.id], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<Vec<(Option<String>, Option<i64>)>>>()?;
        let known: Option<Vec<(String, i64)>> = members
            .into_iter()
            .map(|(member, hire)| member.zip(hire))
            .collect();
        Ok(known.map(|mut members| {
            members.retain(|(member, hire)| (member, *hire) != (&turn.member_id, turn.hire));
            members
        }))
    }

    /// What the member said in the turn `id`, which ended without its words.
    /// They are posted now, so a chat that was told of the turn in between is
    /// told of them too.
    pub fn add_text(&self, id: &str, text: &str) -> Result<Option<Turn>> {
        let kept = cut(text, MAX_REPLY_BYTES);
        self.change(
            id,
            "text = ?3, truncated = ?4, posted_rev = ?2",
            "state = 'done' AND text IS NULL",
            &[&kept, &(kept != text)],
        )
    }
}
