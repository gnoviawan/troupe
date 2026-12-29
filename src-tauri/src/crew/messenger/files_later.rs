//! The files of answers that went out while the host still looked at what the
//! turn made. An answer waits for that only as long as the app does. Then it
//! goes, and its files come after it, as answers to the same message.
//!
//! This is kept in memory only: a host that is stopped within those moments
//! brings the answer without its files. They stand under it in Troupe.

use std::path::PathBuf;

use parking_lot::Mutex;

use super::files_out::Files;
use super::link::plain;
use super::news::NEWS;
use super::store::{self, About, MessengerStore, Parcel, Say};
use super::{installed, words, MessageRef, Out};
use crate::crew::made::TurnsOf;
use crate::crew::CrewStore;

/// What is not found out by then goes without the rest.
const WAITS_FOR_MS: i64 = 60 * 60 * 1000;
/// An answer that was not kept by then never will be.
const IS_KEPT_WITHIN_MS: i64 = 60 * 1000;

/// An answer without its files.
#[derive(Clone)]
pub(super) struct FilesLater {
    /// See [`Answer::id`](super::text::Answer::id).
    pub answer: String,
    /// The message on the phone that it answers.
    pub answers: Option<MessageRef>,
    pub about: About,
    /// What it links, and the home of the teammate, if it can be read.
    pub links: Vec<String>,
    pub home: Option<PathBuf>,
    pub said_in: TurnsOf,
    /// When it went (epoch ms).
    pub since: i64,
}

/// `later` is brought once it is known.
pub(super) fn expect(later: FilesLater) {
    if let Some(messenger) = installed() {
        messenger.queue.files_later.add(later);
        messenger.queue.look();
    }
}

#[derive(Default)]
pub(super) struct Expected(Mutex<Vec<FilesLater>>);

impl Expected {
    fn add(&self, later: FilesLater) {
        let mut all = self.0.lock();
        if all.iter().all(|one| one.answer != later.answer) {
            all.push(later);
        }
    }

    /// Posts the files that are known by now. Answers whether some are not.
    pub(super) fn bring(
        &self,
        store: &MessengerStore,
        crew: &CrewStore,
        now: i64,
    ) -> store::Result<bool> {
        let waiting = self.0.lock().clone();
        let mut is_open = false;
        for one in waiting {
            let waited = now - one.since;
            // News are in the outbox before they have their words.
            let is_kept = store.was_posted(&format!("answer:{}", one.answer))?
                || store.was_posted(&format!("{NEWS}:{}", one.answer))?;
            let files = Files::of(&crew.made, &one.said_in);
            if is_kept && (files.is_some() || waited > WAITS_FOR_MS) {
                let files = files.unwrap_or_else(|| Files::so_far(&crew.made, &one.said_in));
                store.post_all(&one.says(&files, crew), now)?;
            } else if is_kept || waited < IS_KEPT_WITHIN_MS {
                is_open = true;
                continue;
            }
            let mut all = self.0.lock();
            all.retain(|other| other.answer != one.answer);
        }
        Ok(is_open)
    }
}

impl FilesLater {
    fn says(&self, files: &Files<'_>, crew: &CrewStore) -> Vec<Say> {
        let sorted = files.sort(self.home.as_deref(), &self.links, &crew.state());
        let go = sorted.go.into_iter();
        let go = go.map(|file| file.say(&self.answer, self.answers.clone(), self.about.clone()));
        let stay = (sorted.stay > 0).then(|| Say {
            id: format!("files-stay:{}", self.answer),
            parcel: Parcel::Message(Out {
                answers: self.answers.clone(),
                silent: true,
                ..plain(&words::files_stay(sorted.stay))
            }),
            about: self.about.clone(),
        });
        go.chain(stay).collect()
    }
}
