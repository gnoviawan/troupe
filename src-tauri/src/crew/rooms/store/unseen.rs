//! What the user wrote in a messenger on their phone and has not looked at in
//! Troupe: the talks it stands in, and which members have worked on it. It is
//! here until a person looks ([`RoomStore::talk_seen`]), so a restart forgets
//! nothing.

use rusqlite::{params, Connection, OptionalExtension, Transaction};
use troupe_crew_words::talks::{Talk, UnseenTalk};

use super::{next_rev, Result, RoomStore};
use crate::crew::rooms::model::Turn;

/// How a talk is written in the tables. An id has no colon.
fn key(talk: &Talk) -> String {
    match talk {
        Talk::Member(id) => format!("member:{id}"),
        Talk::Group(id) => format!("group:{id}"),
    }
}

fn talk(key: &str) -> Option<Talk> {
    let (kind, id) = key.split_once(':')?;
    match kind {
        "member" => Some(Talk::Member(id.to_string())),
        "group" => Some(Talk::Group(id.to_string())),
        _ => None,
    }
}

/// More from the phone stands in `talk`. Answers its new `rev`.
pub(super) fn wrote(tx: &Transaction<'_>, talk: &Talk) -> Result<i64> {
    let rev = next_rev(tx)?;
    tx.execute(
        "INSERT INTO unseen_talk (talk, rev) VALUES (?1, ?2)
         ON CONFLICT (talk) DO UPDATE SET rev = excluded.rev",
        params![key(talk), rev],
    )?;
    Ok(rev)
}

/// `talk` is gone, and nobody can look there any more.
pub(super) fn forget(db: &Connection, talk: &Talk) -> Result<()> {
    db.execute("DELETE FROM unseen_by WHERE talk = ?1", params![key(talk)])?;
    db.execute(
        "DELETE FROM unseen_talk WHERE talk = ?1",
        params![key(talk)],
    )?;
    Ok(())
}

fn rev_of(db: &Connection, talk: &Talk) -> Result<Option<i64>> {
    let rev = db.query_row(
        "SELECT rev FROM unseen_talk WHERE talk = ?1",
        params![key(talk)],
        |row| row.get(0),
    );
    rev.optional()
}

/// What a turn that is about to begin put here, to take it back when it never
/// does.
#[derive(Debug, Default)]
pub struct Noted {
    /// The talks its member had not worked on before.
    talks: Vec<Talk>,
    /// The talk the turn itself was written in, the `rev` that got, and the one
    /// it had.
    wrote: Option<(Talk, i64, Option<i64>)>,
}

impl RoomStore {
    /// Every talk with words from the phone that nobody looked at.
    pub fn unseen(&self) -> Result<Vec<UnseenTalk>> {
        let db = self.db.lock();
        let mut query = db.prepare_cached("SELECT talk, rev FROM unseen_talk ORDER BY rev")?;
        let rows = query
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })?
            .collect::<Result<Vec<_>>>()?;
        let shown = rows.into_iter().filter_map(|(key, rev)| {
            let talk = self.shown(&key)?;
            Some(UnseenTalk { talk, rev })
        });
        Ok(shown.collect())
    }

    /// The talk of `key`, unless its group is gone and only waits to be deleted.
    fn shown(&self, key: &str) -> Option<Talk> {
        talk(key).filter(|talk| !matches!(talk, Talk::Group(id) if self.is_hidden(id)))
    }

    /// The talks with unseen words that `member` has worked on, or gets to know
    /// with `turn`: those of its group, for it is told what was written there,
    /// and those that whoever handed the work over has worked on. The one that
    /// was written in last comes first.
    pub fn unseen_by(&self, member: &str, turn: Option<&Turn>) -> Result<Vec<Talk>> {
        let mut members = vec![member.to_string()];
        if let Some(turn) = turn {
            let askers = self.askers(turn)?.unwrap_or_default();
            members.extend(askers.into_iter().map(|(asker, _)| asker));
        }
        let group = turn.and_then(|turn| turn.group_id.clone());
        let group = group.map(|group| key(&Talk::Group(group)));
        let db = self.db.lock();
        let mut query = db.prepare_cached(
            "SELECT talk FROM unseen_talk
             WHERE talk = ?1 OR talk IN (SELECT talk FROM unseen_by
                 WHERE member_id IN (SELECT value FROM json_each(?2)))
             ORDER BY rev DESC",
        )?;
        let keys = query
            .query_map(
                params![group, serde_json::json!(members).to_string()],
                |row| row.get::<_, String>(0),
            )?
            .collect::<Result<Vec<_>>>()?;
        Ok(keys.iter().filter_map(|key| self.shown(key)).collect())
    }

    /// `member` begins `turn` now and knows of [`Self::unseen_by`] from here on.
    /// `written_in` is the talk when the turn itself comes from the phone.
    pub fn note_unseen(
        &self,
        member: &str,
        turn: Option<&Turn>,
        written_in: Option<&Talk>,
    ) -> Result<Noted> {
        let wrote_in = written_in.map(|talk| self.wrote_unseen(talk)).transpose()?;
        let mut noted = Noted {
            talks: Vec::new(),
            wrote: wrote_in
                .zip(written_in)
                .map(|((rev, was), talk)| (talk.clone(), rev, was)),
        };
        let talks = self.unseen_by(member, turn)?;
        let db = self.db.lock();
        for talk in talks.into_iter().chain(written_in.cloned()) {
            // Somebody may have looked in between.
            let added = db.execute(
                "INSERT OR IGNORE INTO unseen_by (member_id, talk)
                 SELECT ?1, talk FROM unseen_talk WHERE talk = ?2",
                params![member, key(&talk)],
            )?;
            if added > 0 {
                noted.talks.push(talk);
            }
        }
        Ok(noted)
    }

    /// More stands in `talk`, as if the user had written it on the phone.
    #[cfg(test)]
    pub(crate) fn wrote_for_test(&self, talk: &Talk) {
        self.wrote_unseen(talk).unwrap();
    }

    /// The new `rev` of `talk` and the one it had.
    fn wrote_unseen(&self, talk: &Talk) -> Result<(i64, Option<i64>)> {
        let db = self.db.lock();
        let tx = db.unchecked_transaction()?;
        let was = rev_of(&tx, talk)?;
        let rev = wrote(&tx, talk)?;
        tx.commit()?;
        Ok((rev, was))
    }

    /// The turn of `noted` began and its words stand in the talk. Nobody can
    /// have looked at them before, so the talk gets a `rev` that no look named.
    /// Answers whether the turn was written there.
    pub fn unseen_stands(&self, member: &str, noted: &Noted) -> Result<bool> {
        let Some((talk, ..)) = &noted.wrote else {
            return Ok(false);
        };
        let db = self.db.lock();
        let tx = db.unchecked_transaction()?;
        wrote(&tx, talk)?;
        tx.execute(
            "INSERT OR IGNORE INTO unseen_by (member_id, talk) VALUES (?1, ?2)",
            params![member, key(talk)],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// The turn of `noted` never began.
    pub fn take_back_unseen(&self, member: &str, noted: &Noted) -> Result<()> {
        let db = self.db.lock();
        let tx = db.unchecked_transaction()?;
        for talk in &noted.talks {
            tx.execute(
                "DELETE FROM unseen_by WHERE member_id = ?1 AND talk = ?2",
                params![member, key(talk)],
            )?;
        }
        if let Some((talk, rev, was)) = &noted.wrote {
            if rev_of(&tx, talk)? == Some(*rev) {
                match was {
                    Some(was) => {
                        tx.execute(
                            "UPDATE unseen_talk SET rev = ?2 WHERE talk = ?1",
                            params![key(talk), was],
                        )?;
                    }
                    None => forget(&tx, talk)?,
                }
            }
        }
        tx.commit()
    }

    /// A person looked at a talk, up to the words of this `rev`. Answers whether
    /// that was all there is.
    pub fn talk_seen(&self, at: &UnseenTalk) -> Result<bool> {
        let db = self.db.lock();
        let tx = db.unchecked_transaction()?;
        let has_seen = rev_of(&tx, &at.talk)?.is_some_and(|rev| rev <= at.rev);
        if has_seen {
            forget(&tx, &at.talk)?;
        }
        tx.commit()?;
        Ok(has_seen)
    }

    /// Forgets the members that are not there any more, and their own chats.
    /// Answers whether there was anything.
    pub fn forget_unseen_of(&self, is_there: impl Fn(&str) -> bool) -> Result<bool> {
        let talks = self.unseen()?;
        let db = self.db.lock();
        let mut query = db.prepare_cached("SELECT DISTINCT member_id FROM unseen_by")?;
        let mut gone: Vec<String> = query
            .query_map([], |row| row.get(0))?
            .collect::<Result<Vec<_>>>()?;
        gone.extend(talks.into_iter().filter_map(|unseen| match unseen.talk {
            Talk::Member(id) => Some(id),
            Talk::Group(_) => None,
        }));
        gone.retain(|member| !is_there(member));
        for member in &gone {
            db.execute(
                "DELETE FROM unseen_by WHERE member_id = ?1",
                params![member],
            )?;
            forget(&db, &Talk::Member(member.clone()))?;
        }
        Ok(!gone.is_empty())
    }
}

#[cfg(test)]
#[path = "unseen_tests.rs"]
mod tests;
