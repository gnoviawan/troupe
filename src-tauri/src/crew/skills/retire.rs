//! What is left in the skills of a group that is gone: see
//! [`crate::crew::private`].

use super::book::Book;
use crate::crew::model::{CrewError, MemberId};
use crate::crew::private::Retired;
use crate::crew::store::CrewStore;

impl Book {
    /// What comes from the group `gone` gets its new id. [`Book::judge`] says
    /// then where a skill counts. Answers whether there was anything.
    fn retire(&mut self, gone: &Retired) -> bool {
        let mut had = false;
        for skill in &mut self.skills {
            had |= gone.rename_origin(&mut skill.from);
        }
        for change in &mut self.changes {
            had |= gone.rename_origin(&mut change.from);
            if let Some(origin) = &mut change.origin {
                had |= gone.rename_origin(&mut origin.from);
            }
            let aside = change.words.as_mut().and_then(|words| words.aside.as_mut());
            had |= aside.is_some_and(|skill| gone.rename_origin(&mut skill.from));
        }
        for offer in &mut self.offers {
            had |= gone.rename_origin(&mut offer.from);
        }
        for used in &mut self.last_uses {
            had |= gone.rename_origin(&mut used.from);
        }
        had
    }
}

impl CrewStore {
    /// Does that for every member. Call it with the writer locked, after the
    /// notes: they say whether the group was open.
    pub(in crate::crew) fn retire_skills(&self, gone: &Retired) -> Result<(), CrewError> {
        let hires: Vec<(String, u64)> = {
            let books = self.skills.books.lock();
            let hires = books.iter();
            hires
                .map(|(member, kept)| (member.clone(), kept.book.hire))
                .collect()
        };
        for (member, hire) in hires {
            let before = self.skills.book(&member, hire);
            let mut book = before.clone();
            if book.retire(gone) {
                self.commit_skills(&MemberId::parse(&member)?, &before, &mut book)?;
            }
        }
        Ok(())
    }
}
