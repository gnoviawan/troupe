//! What the user wrote in a messenger on their phone and has not looked at in
//! Troupe: each message of it, and up to where a member was told those of a
//! talk. It is here until a person looks ([`RoomStore::talk_seen`]), so a
//! restart forgets nothing, and one look frees all whom the words came to.

use rusqlite::{params, Connection, OptionalExtension, Transaction};
use troupe_crew_words::talks::{Talk, UnseenTalk};

use super::{next_rev, Result, RoomStore};
use crate::crew::rooms::model::Turn;

/// So many messages of a talk are named at once. After a look at them come the
/// next ones.
const MOST_NAMED: usize = 50;
/// The unseen words that somebody was told who `knows` a talk up to a `rev`.
/// The talk that was written in last comes first.
const STILL_UNSEEN: &str = "SELECT unseen_words.talk, MAX(unseen_words.rev) AS last
     FROM knows JOIN unseen_words
         ON unseen_words.talk = knows.talk AND unseen_words.rev <= knows.rev
     GROUP BY unseen_words.talk ORDER BY last DESC";

/// A talk with unseen words, and up to where they were told.
pub type Told = (Talk, i64);

/// A message from the phone.
#[derive(Debug, Clone)]
pub struct Written {
    pub talk: Talk,
    /// The chat it stands in. `None` in a group.
    pub chat: Option<String>,
    /// Its id there.
    pub message: String,
}

/// What a look at a talk had to see.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seen {
    /// Nothing that was still unseen.
    Nothing,
    /// The first of the unseen words. More came after them.
    Part,
    All,
}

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

/// `words` stand in their talk. Answers their `rev`.
pub(super) fn wrote(tx: &Transaction<'_>, words: &Written) -> Result<i64> {
    let rev = next_rev(tx)?;
    tx.execute(
        "INSERT INTO unseen_words (rev, talk, chat, message) VALUES (?1, ?2, ?3, ?4)",
        params![rev, key(&words.talk), words.chat, words.message],
    )?;
    Ok(rev)
}

/// `talk` is gone, and nobody can look there any more.
pub(super) fn forget(db: &Connection, talk: &Talk) -> Result<()> {
    let key = key(talk);
    db.execute("DELETE FROM unseen_words WHERE talk = ?1", params![key])?;
    db.execute("DELETE FROM unseen_by WHERE talk = ?1", params![key])?;
    Ok(())
}

/// The message `id` of a group was taken back, and nobody had read it.
pub(super) fn taken_back(db: &Connection, id: &str) -> Result<()> {
    db.execute("DELETE FROM unseen_words WHERE message = ?1", params![id])?;
    Ok(())
}

impl RoomStore {
    /// Every talk with unseen words, with the messages that a person has to look
    /// at. One in a chat that `is_shown` turns down is not named: nobody can
    /// look at it, and it is seen with those after it.
    pub fn unseen(&self, is_shown: impl Fn(&Talk, &str) -> bool) -> Result<Vec<UnseenTalk>> {
        let db = self.db.lock();
        let mut query =
            db.prepare_cached("SELECT talk, rev, chat, message FROM unseen_words ORDER BY rev")?;
        let mut rows = query.query([])?;
        let mut talks: Vec<UnseenTalk> = Vec::new();
        while let Some(row) = rows.next()? {
            let Some(talk) = self.shown(&row.get::<_, String>(0)?) else {
                continue;
            };
            let at = talks.iter().position(|unseen| unseen.talk == talk);
            let at = at.unwrap_or_else(|| {
                talks.push(UnseenTalk {
                    talk: talk.clone(),
                    rev: 0,
                    messages: Vec::new(),
                });
                talks.len() - 1
            });
            let unseen = &mut talks[at];
            if unseen.messages.len() == MOST_NAMED {
                continue;
            }
            unseen.rev = row.get(1)?;
            let chat: Option<String> = row.get(2)?;
            if chat.is_none_or(|chat| is_shown(&talk, &chat)) {
                unseen.messages.push(row.get(3)?);
            }
        }
        Ok(talks)
    }

    /// The talk of `key`, unless its group is gone and only waits to be deleted.
    fn shown(&self, key: &str) -> Option<Talk> {
        talk(key).filter(|talk| !matches!(talk, Talk::Group(id) if self.is_hidden(id)))
    }

    /// The unseen words that `member` was told, or is told with `turn`, which was
    /// claimed: what was written in its group, what those know who handed the
    /// work over or whose answers it reports, and those who posted in the group
    /// since the words were there.
    pub fn unseen_by(&self, member: &str, turn: Option<&Turn>) -> Result<Vec<Told>> {
        let mut members = vec![member.to_string()];
        if let Some(turn) = turn {
            let askers = self.askers(turn)?.unwrap_or_default();
            members.extend(askers.into_iter().map(|(asker, _)| asker));
        }
        let group = turn.and_then(|turn| turn.group_id.clone());
        let words_there = group.clone().map(|group| key(&Talk::Group(group)));
        self.told(
            "SELECT talk, rev FROM unseen_by WHERE member_id IN (
                 SELECT value FROM json_each(?1)
                 UNION SELECT member_id FROM entry
                     WHERE reported_to = ?2 AND state <> 'refused')
             UNION ALL SELECT talk, rev FROM unseen_words WHERE talk = ?3
             UNION ALL SELECT talk, rev FROM unseen_by WHERE EXISTS (
                 SELECT 1 FROM entry WHERE entry.group_id = ?4
                 AND entry.member_id = unseen_by.member_id AND entry.kind = 'turn'
                 AND entry.posted_rev > (SELECT MIN(unseen_words.rev) FROM unseen_words
                     WHERE unseen_words.talk = unseen_by.talk))",
            params![
                serde_json::json!(members).to_string(),
                turn.map(|turn| &turn.id),
                words_there,
                group
            ],
        )
    }

    /// Those of `told` that nobody has looked at yet.
    pub fn still_unseen(&self, told: &[Told]) -> Result<Vec<Told>> {
        let told = told.iter().map(|(talk, rev)| (key(talk), rev));
        let told: Vec<_> = told.collect();
        self.told(
            "SELECT json_extract(value, '$[0]'), json_extract(value, '$[1]') FROM json_each(?1)",
            params![serde_json::json!(told).to_string()],
        )
    }

    /// What of the talks and `rev`s that `knows` selects is still unseen.
    fn told(&self, knows: &str, params: impl rusqlite::Params) -> Result<Vec<Told>> {
        let db = self.db.lock();
        let sql = format!("WITH knows(talk, rev) AS ({knows}) {STILL_UNSEEN}");
        let mut query = db.prepare_cached(&sql)?;
        let told = query
            .query_map(params, |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })?
            .collect::<Result<Vec<_>>>()?;
        let told = told.into_iter();
        Ok(told
            .filter_map(|(key, rev)| Some((self.shown(&key)?, rev)))
            .collect())
    }

    /// `member` begins `turn` now and knows of [`Self::unseen_by`] from here on,
    /// also when the turn never begins after all. `written` is what the user
    /// wrote on the phone for it. Answers the `rev` of that.
    pub fn note_unseen(
        &self,
        member: &str,
        turn: Option<&Turn>,
        written: Option<&Written>,
    ) -> Result<Option<i64>> {
        let told = self.unseen_by(member, turn)?;
        let db = self.db.lock();
        let tx = db.unchecked_transaction()?;
        let wrote = written.map(|words| wrote(&tx, words)).transpose()?;
        let its = written.map(|words| words.talk.clone()).zip(wrote);
        for (talk, rev) in told.into_iter().chain(its) {
            tx.execute(
                "INSERT INTO unseen_by (member_id, talk, rev) VALUES (?1, ?2, ?3)
                 ON CONFLICT (member_id, talk) DO UPDATE SET rev = MAX(rev, excluded.rev)",
                params![member, key(&talk), rev],
            )?;
        }
        tx.commit()?;
        Ok(wrote)
    }

    /// The user wrote `message` in `talk`, and nobody was told it yet.
    #[cfg(test)]
    pub(crate) fn wrote_for_test(&self, talk: &Talk, message: &str) -> i64 {
        let words = Written {
            talk: talk.clone(),
            chat: None,
            message: message.to_string(),
        };
        let db = self.db.lock();
        let tx = db.unchecked_transaction().unwrap();
        let rev = wrote(&tx, &words).unwrap();
        tx.commit().unwrap();
        rev
    }

    /// What got `rev` from [`Self::note_unseen`] does not stand in its talk
    /// after all.
    pub fn take_back_unseen(&self, rev: i64) -> Result<()> {
        let db = self.db.lock();
        db.execute("DELETE FROM unseen_words WHERE rev = ?1", params![rev])?;
        Ok(())
    }

    /// A person looked at the words of a talk up to this `rev`.
    pub fn talk_seen(&self, at: &UnseenTalk) -> Result<Seen> {
        let key = key(&at.talk);
        let db = self.db.lock();
        let tx = db.unchecked_transaction()?;
        let seen = tx.execute(
            "DELETE FROM unseen_words WHERE talk = ?1 AND rev <= ?2",
            params![key, at.rev],
        )?;
        let left = tx.query_row(
            "SELECT 1 FROM unseen_words WHERE talk = ?1 LIMIT 1",
            params![key],
            |_| Ok(()),
        );
        let is_all = left.optional()?.is_none();
        tx.execute(
            "DELETE FROM unseen_by WHERE NOT EXISTS (
                 SELECT 1 FROM unseen_words WHERE unseen_words.talk = unseen_by.talk
                 AND unseen_words.rev <= unseen_by.rev)",
            [],
        )?;
        tx.commit()?;
        Ok(match seen {
            0 => Seen::Nothing,
            _ if is_all => Seen::All,
            _ => Seen::Part,
        })
    }

    /// Forgets the members that are not there any more, and their own chats.
    /// Answers whether there was anything.
    pub fn forget_unseen_of(&self, is_there: impl Fn(&str) -> bool) -> Result<bool> {
        let db = self.db.lock();
        let mut query = db.prepare_cached(
            "SELECT member_id FROM unseen_by
             UNION SELECT substr(talk, 8) FROM unseen_words WHERE talk LIKE 'member:%'",
        )?;
        let mut gone: Vec<String> = query
            .query_map([], |row| row.get(0))?
            .collect::<Result<Vec<_>>>()?;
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
