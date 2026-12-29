//! Reads what comes in, one look after the other, as long as somebody may
//! write.
//!
//! What a look brought is saved before the next one tells the messenger that it
//! may forget it, so nothing is lost when this computer goes off in between.
//! Only what the connected person wrote is kept. Of anybody else there is no
//! answer, no row and no count.
//!
//! The messenger lets only one computer read. The one that was connected last
//! insists for a while, and the other one gives up when it was sent away twice
//! in a short time. It does not begin again by itself, or the two would send
//! each other away for ever.

use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;

use super::at_work::Shows;
use super::inbox::Inbox;
use super::link::{plain, Messenger, Trouble};
use super::outbox::Sender;
use super::rings;
use super::store::{self, About, Link, LinkState, Parcel};
use super::words::WasOff;
use super::{now, words, Address, Came, Courier, Failed, News, Reader as By, What};

/// So long the computer that was connected last goes on when it is sent away.
const INSISTS_FOR_MS: i64 = 5 * 60 * 1000;
/// Sent away twice within this time, another computer reads.
const TWICE_WITHIN_MS: i64 = 2 * 60 * 1000;
/// A lost connection is told after this time. Most come back before.
const LINE_IS_LOST_AFTER_MS: i64 = 10 * 60 * 1000;
/// When the messenger was not asked for so long, the person is told that this
/// computer was off.
pub(super) const OFF_FROM_MS: i64 = 10 * 60 * 1000;
const HOUR_MS: i64 = 60 * 60 * 1000;
const TIDY_EVERY_MS: i64 = HOUR_MS;
/// Between two tries, and the least between two looks that brought nothing.
const SHORT: Duration = Duration::from_secs(1);
/// The longest between two tries.
const LONG: Duration = Duration::from_secs(60);

pub(super) struct Reader {
    messenger: Arc<Messenger>,
    courier: Option<Arc<dyn Courier>>,
    /// Until then it does not give up when it is sent away.
    insists_until: i64,
    sent_away_at: Option<i64>,
    /// The contact has just been connected.
    is_new: bool,
    /// When the messenger answered last, since this began.
    heard_at: Option<i64>,
    /// The first try of those that failed since the last good one.
    line_lost_at: Option<i64>,
    failed_tries: u32,
    is_introduced: bool,
    tidied_at: Option<i64>,
}

impl Reader {
    /// With `courier` the contact has just been connected. Without one it uses
    /// the key that is kept.
    pub(super) fn new(
        messenger: Arc<Messenger>,
        courier: Option<Arc<dyn Courier>>,
        now: i64,
    ) -> Self {
        let is_new = courier.is_some();
        let insists_for = if is_new { INSISTS_FOR_MS } else { 0 };
        Self {
            messenger,
            courier,
            insists_until: now + insists_for,
            sent_away_at: None,
            heard_at: None,
            is_new,
            line_lost_at: None,
            failed_tries: 0,
            is_introduced: false,
            tidied_at: None,
        }
    }

    /// Reads, brings what came in to whom it is for, sends what they say to it
    /// and shows that they work. The last three go on when nothing more is read,
    /// until somebody ends all of it.
    pub(super) async fn run(self) {
        // Also while the key cannot be had.
        let rings = rings::run(Arc::clone(&self.messenger));
        tokio::join!(rings, self.works());
    }

    async fn works(mut self) {
        let Some(courier) = self.find_courier().await else {
            return;
        };
        let inbox = Inbox::new(Arc::clone(&self.messenger), Arc::clone(&courier));
        let sender = Sender::new(Arc::clone(&self.messenger), Arc::clone(&courier));
        let shows = Shows::new(Arc::clone(&self.messenger), Arc::clone(&courier));
        tokio::join!(self.read(&*courier), inbox.run(), sender.run(), shows.run());
    }

    /// Ends when nobody may write any more, or the messenger does not let it
    /// read.
    async fn read(&mut self, courier: &dyn Courier) {
        loop {
            let (after, wait) = match self.messenger.next_look(now()) {
                Ok(Some(look)) => look,
                Ok(None) => return,
                Err(error) => {
                    log::error!("[crew-messenger] the records cannot be read: {error:?}");
                    tokio::time::sleep(self.longer()).await;
                    continue;
                }
            };
            self.introduce(courier).await;
            let began = Instant::now();
            let pause = match courier.receive(after, wait).await {
                Ok(news) => match self.take(&news, now()) {
                    Ok(groups) => {
                        for group in &groups {
                            if let Err(failed) = courier.leave(group).await {
                                log::info!("[crew-messenger] still in a group: {failed}");
                            }
                        }
                        // One that answers at once with nothing is not asked
                        // without a pause.
                        let is_too_fast = news.came.is_empty() && began.elapsed() < SHORT;
                        is_too_fast.then_some(SHORT)
                    }
                    Err(error) => {
                        log::error!("[crew-messenger] what came in cannot be kept: {error:?}");
                        Some(self.longer())
                    }
                },
                Err(failed) => match self.pause_after(failed, now()) {
                    Some(pause) => Some(pause),
                    None => return,
                },
            };
            if let Some(pause) = pause {
                tokio::time::sleep(pause).await;
            }
        }
    }

    /// The courier, with the key that is kept if there is none yet. A keychain
    /// that does not answer is asked again: after a start it may be locked.
    async fn find_courier(&mut self) -> Option<Arc<dyn Courier>> {
        if let Some(courier) = self.courier.take() {
            return Some(courier);
        }
        loop {
            let link = self.messenger.store().ok()?.link().ok()??;
            match self.messenger.kept_key(&link.contact).await {
                Ok(Some(key)) => match (self.messenger.host.courier)(link.kind, key) {
                    Ok(courier) => {
                        self.messenger.set_trouble(None);
                        return Some(courier);
                    }
                    Err(failed) => log::error!("[crew-messenger] no connection: {failed}"),
                },
                Ok(None) => {
                    self.messenger.set_trouble(Some(Trouble::NoKey));
                    return None;
                }
                Err(_) => self.messenger.set_trouble(Some(Trouble::NoKey)),
            }
            tokio::time::sleep(LONG).await;
        }
    }

    /// Says who this is, in the talk that is still empty, once.
    async fn introduce(&mut self, courier: &dyn Courier) {
        if self.is_introduced {
            return;
        }
        let said = courier.introduce(words::ABOUT, words::MENU).await;
        self.is_introduced = !matches!(said, Err(Failed::NoLine { .. } | Failed::TooMany(_)));
        if let Err(failed) = said {
            log::info!("[crew-messenger] not introduced: {failed}");
        }
    }

    /// Saves what a look brought, and answers the groups that are to be left.
    fn take(&mut self, news: &News, now: i64) -> store::Result<Vec<Address>> {
        let messenger = Arc::clone(&self.messenger);
        let Ok(store) = messenger.store() else {
            return Ok(Vec::new());
        };
        let before = store.link()?;
        let had_person = before.as_ref().is_some_and(|link| link.person.is_some());
        let came = if had_person {
            &news.came[..]
        } else {
            self.after_hello(&news.came, now)?
        };
        let link = store.link()?;
        let person = link.as_ref().and_then(|link| link.person.as_ref());
        let is_theirs = |one: &&Came| person.is_some_and(|(person, _)| person.id == one.from.id);
        if let Some(last) = came.iter().rfind(is_theirs) {
            let state = match last.what {
                What::Blocked => LinkState::Blocked,
                _ => LinkState::On,
            };
            if store.set_state(state)? {
                messenger.publish();
            }
        }
        // The administrator allows only looking: then nothing from outside
        // reaches the crew.
        let may_write = !messenger.host.policy.forces_view_only();
        let is_for_the_crew = |one: &&Came| {
            matches!(
                one.what,
                What::Message(_) | What::Changed(_) | What::Command(..) | What::Pressed(_)
            )
        };
        let said: Vec<Came> = came
            .iter()
            .filter(|one| may_write && is_for_the_crew(one))
            .cloned()
            .collect();
        let kept = store.keep(&said, news.up_to, now)?;
        if kept != store::Kept::default() {
            log::info!(
                "[crew-messenger] {} came in, {} were too many",
                kept.new,
                kept.too_many
            );
        }
        let off = before.as_ref().filter(|_| had_person && may_write);
        let off = off.and_then(|link| self.was_off(link, now));
        if let Some(off) = off {
            messenger.queue.set_off(off);
        }
        if kept.new > 0 || off.is_some() {
            messenger.queue.look();
        }
        if kept.too_many > 0 {
            // Said once an hour, however many more come.
            let id = format!("many:{}", now / HOUR_MS);
            let words = Parcel::Message(plain(words::TOO_MANY));
            store.post(&id, &words, &About::default(), now)?;
        }
        store.heard(now)?;
        self.heard_at = Some(now);
        if self.tidied_at.is_none_or(|at| now - at >= TIDY_EVERY_MS) {
            store.tidy(now)?;
            self.tidied_at = Some(now);
        }
        self.failed_tries = 0;
        self.has_line();

        let in_groups = news.came.iter().filter(|one| one.what == What::InAGroup);
        let mut groups: Vec<Address> = Vec::new();
        for one in in_groups {
            if !groups.contains(&one.talk) {
                groups.push(one.talk.clone());
            }
        }
        Ok(groups)
    }

    /// How long the messenger was not asked, when that was long. The person may
    /// have written into nothing then.
    fn was_off(&self, before: &Link, now: i64) -> Option<WasOff> {
        let last = self.heard_at.or(before.heard_at.filter(|_| !self.is_new));
        let since = last.filter(|at| now - at >= OFF_FROM_MS)?;
        // It tried most of that time.
        let had_no_line = self
            .line_lost_at
            .is_some_and(|at| (now - at) * 2 > now - since);
        Some(WasOff {
            since,
            until: now,
            had_no_line,
        })
    }

    /// Looks for the hello with the code, and answers what came after it. The
    /// first one who says it is the person from then on, and is greeted. What
    /// anybody wrote before is not for the crew.
    fn after_hello<'a>(&self, came: &'a [Came], now: i64) -> store::Result<&'a [Came]> {
        let messenger = &self.messenger;
        let (Some(code), Ok(store)) = (messenger.code(now), messenger.store()) else {
            return Ok(&[]);
        };
        let Some(at) = came.iter().position(|one| is_hello(&one.what, &code)) else {
            return Ok(&[]);
        };
        let hello = &came[at];
        if !store.meet(&hello.from, &hello.talk, now)? {
            return Ok(&[]);
        }
        messenger.code_is_used();
        log::info!("[crew-messenger] a person said hello");
        messenger.publish();
        let greeting = words::greeting(&hello.from.name, &(messenger.host.crew)());
        let greeting = Parcel::Message(plain(&greeting));
        if let Err(error) = store.post(&format!("hello:{now}"), &greeting, &About::default(), now) {
            log::warn!("[crew-messenger] no greeting: {error:?}");
        }
        Ok(&came[at + 1..])
    }

    /// How long to wait before the next look, or `None` when there is none.
    fn pause_after(&mut self, failed: Failed, now: i64) -> Option<Duration> {
        match failed {
            Failed::KeyRefused => self.give_up(LinkState::KeyRefused),
            Failed::ReadElsewhere(By::Service) => self.give_up(LinkState::ReadElsewhere),
            Failed::ReadElsewhere(By::Computer) => {
                self.has_line();
                if now < self.insists_until {
                    return Some(SHORT);
                }
                let before = self.sent_away_at.replace(now);
                if before.is_some_and(|at| now - at <= TWICE_WITHIN_MS) {
                    self.give_up(LinkState::ReadElsewhere)
                } else {
                    Some(SHORT)
                }
            }
            Failed::TooMany(wait) => {
                self.has_line();
                Some(wait)
            }
            Failed::NoLine { .. } | Failed::Blocked | Failed::NotTaken(_) => {
                let since = *self.line_lost_at.get_or_insert(now);
                if now - since >= LINE_IS_LOST_AFTER_MS {
                    self.messenger.set_trouble(Some(Trouble::NoLine { since }));
                }
                Some(self.longer())
            }
        }
    }

    /// The messenger answered.
    fn has_line(&mut self) {
        self.line_lost_at = None;
        self.messenger.set_trouble(None);
    }

    /// Keeps `state`, in which nothing is read.
    fn give_up(&mut self, state: LinkState) -> Option<Duration> {
        let store = self.messenger.store().ok()?;
        match store.set_state(state) {
            Ok(_) => {
                log::warn!("[crew-messenger] stopped reading: {state:?}");
                self.messenger.publish();
                None
            }
            Err(error) => {
                log::error!("[crew-messenger] the records cannot be written: {error:?}");
                Some(self.longer())
            }
        }
    }

    /// One second, and twice as long each time up to a minute.
    fn longer(&mut self) -> Duration {
        let pause = SHORT * 2_u32.pow(self.failed_tries.min(6));
        self.failed_tries += 1;
        pause.min(LONG)
    }
}

/// Whether somebody says hello with `code`, by the link or typed. Typed it may
/// be in small letters, in parts, or with a letter that looks like a digit:
/// the code never has those.
fn is_hello(what: &What, code: &str) -> bool {
    let said = match what {
        What::Hello(Some(said)) => said,
        What::Message(written) if written.forwarded.is_none() => &written.text,
        _ => return false,
    };
    let letters = said.chars().filter(|c| !c.is_whitespace() && *c != '-');
    let typed = letters.map(|c| match c.to_ascii_uppercase() {
        'O' => '0',
        'I' | 'L' => '1',
        letter => letter,
    });
    typed.eq(code.chars())
}

#[cfg(test)]
#[path = "reader_tests.rs"]
mod tests;
