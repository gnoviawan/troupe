//! Saved composer drafts (`use-composer-draft.ts`, `AgentLauncher`'s launch draft): an unsent
//! chat draft lives under `chat-draft/<project>/<session>` and a launcher's under
//! `last-launch-draft/<project>` in this device's store, so it survives a reload.
//!
//! The draft in memory stays the source of truth; the stored copy is a recovery fallback. A
//! composer on screen reads its key once; after the read, a change is written 400 ms after
//! typing stops, and an emptied draft (cleared or sent) deletes the key at once. A message
//! Edit (`seedComposer`) turns saving off for that chat, as React's `seedNonce` does, so the
//! edited message never comes back as the chat's draft.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::composer::field;

use crate::State;
use crate::composer::Host;
use crate::sync::Pending;

/// The pause after the last change before the draft is written (`setTimeout(…, 400)`).
pub(crate) const DEBOUNCE: f64 = 0.4;

/// The pause before a failed draft read is asked again.
pub(crate) const READ_RETRY: f64 = 2.0;

/// How a saved draft ends that answers a message of a teammate, so that a quote which the person
/// typed themselves comes back as they typed it. An older app puts the text with it into the box and
/// sends it: at the end the quote still begins its line, and every host reads it as one.
const ANSWERS: char = '\u{f8f0}';

/// How the words of a saved draft end that begins a new topic. [`ANSWERS`] stands after it.
const NEW_TOPIC: char = '\u{f8f1}';

/// How a saved draft ends in which something is left that an AI wrote (`composer_from_ai`). It
/// stands after the other two.
const OF_AI: char = '\u{f8f2}';

/// The project id React files quick chats and the quick launcher under.
const UNASSIGNED: &str = model::chats::UNASSIGNED_PROJECT;

/// One composer's saved draft.
#[derive(Debug, Default)]
pub(crate) struct Saved {
    /// The store key before `device_key`; `None` when the composer has no key to save under.
    pub(crate) key: Option<String>,
    /// The read is out: nothing is written until it lands.
    pub(crate) reading: bool,
    /// Monotonic sequence number of the active `StoreRead`, so stale replies from an earlier mount are ignored.
    pub(crate) read_seq: u64,
    /// A message Edit seeded this chat's composer: its draft is not saved.
    pub(crate) seeded: bool,
    /// The seeded message was sent and came back from a failed switch: closing the chat keeps
    /// it until it is sent or cleared.
    pub(crate) returned: bool,
    /// The read failed: it is asked again at `retry_at` (keeping `seeded` and `touched`).
    pub(crate) unread: bool,
    pub(crate) retry_at: f64,
    /// The user edited the composer before the read landed (typed, cleared or sent):
    /// the stored copy is never restored over that.
    pub(crate) touched: bool,
    /// What the store holds, as far as this client knows ("" for nothing); `None` after a
    /// failed write or delete, so the next poll saves the draft again.
    pub(crate) stored: Option<String>,
    /// A write or delete is out: no other is sent until its reply lands.
    pub(crate) in_flight: bool,
    /// The text waiting for its write, and when the write is due (`State::now` seconds).
    pub(crate) waiting: Option<(String, f64)>,
    /// Text the read brought back while the chat was starting again elsewhere: it goes to the
    /// replacement's composer, or back here once the restart ends without one.
    pub(crate) held: Option<String>,
    /// Words that go under the draft once it is read, so that they are never written over it.
    pub(crate) add: Option<String>,
    /// It is read without its composer on screen, because its words go on elsewhere (`crew::left_words`).
    pub(crate) wanted: bool,
    /// Its words are in this composer now. The copy here stays until they are saved there.
    pub(crate) follows: Option<Host>,
}

impl Saved {
    /// Hold `words` until the draft is read, after any that are held already.
    pub(crate) fn hold(&mut self, words: &str) {
        self.add = Some(self.add.take().map_or_else(|| words.to_owned(), |held| format!("{held}\n\n{words}")));
    }
}

/// `words` under what a field already has, with the caret at their end.
pub(crate) fn add_below(edit: &mut rune::TextEdit, words: &str) {
    let gap = if edit.text.trim().is_empty() { "" } else { "\n\n" };
    let end = edit.text.len();
    edit.set_caret(end);
    edit.insert(&format!("{gap}{words}"));
}

/// Every composer's saved draft, by composer.
#[derive(Debug, Default)]
pub(crate) struct SavedDrafts {
    pub(crate) by_host: BTreeMap<Host, Saved>,
    pub(crate) mounted: std::collections::BTreeSet<Host>,
    pub(crate) next_read_seq: u64,
}

/// `PersistenceKeys.chatDraft`.
pub(crate) fn chat_draft_key(project_id: &str, session_id: &str) -> String {
    format!("chat-draft/{project_id}/{session_id}")
}

/// `PersistenceKeys.lastLaunchDraft`; the quick launcher's place files it under `__unassigned__`.
pub(crate) fn launch_draft_key(project_id: &str) -> String {
    let project = if project_id == crate::new_chat::QUICK { UNASSIGNED } else { project_id };
    format!("last-launch-draft/{project}")
}

/// Restarts the debounce for `text` while a write is out, so the reply only has to wait
/// for what is left of the pause.
pub(crate) fn track(saved: &mut Saved, text: &str, now: f64) {
    if saved.waiting.as_ref().is_none_or(|(w, _)| w != text) {
        saved.waiting = Some((text.to_owned(), now + DEBOUNCE));
    }
}

/// What one saved draft does this poll.
#[derive(Debug, PartialEq)]
pub(crate) enum Step {
    Nothing,
    Write(String),
    Delete,
}

/// The write rule for `text` against what the store holds: an emptied draft deletes at once, a
/// changed one waits `DEBOUNCE` after its last change. After a failed write (store state
/// unknown) the retry also waits `DEBOUNCE`, so a dropped link is not hammered every poll.
pub(crate) fn step(saved: &mut Saved, text: &str, now: f64) -> Step {
    if saved.stored.as_deref() == Some(text) {
        saved.waiting = None;
        return Step::Nothing;
    }
    if text.is_empty() && saved.stored.is_some() {
        saved.waiting = None;
        saved.stored = Some(String::new());
        return Step::Delete;
    }
    match &saved.waiting {
        Some((waiting, due)) if waiting == text => {
            if *due > now {
                return Step::Nothing;
            }
            saved.waiting = None;
            saved.stored = Some(text.to_owned());
            if text.is_empty() { Step::Delete } else { Step::Write(text.to_owned()) }
        }
        _ => {
            saved.waiting = Some((text.to_owned(), now + DEBOUNCE));
            Step::Nothing
        }
    }
}

impl State {
    /// The store key of `host`'s draft: `None` while a chat's project is not known yet,
    /// `Some(None)` when it has no key at all.
    fn draft_store_key(&self, host: &Host) -> Option<Option<String>> {
        match host {
            Host::Launcher(project) => Some(Some(launch_draft_key(project))),
            // Its words are saved with the group (`crew::group_drafts`).
            Host::Group(_) | Host::Today => None,
            Host::Chat(session) => {
                // A quick chat is filed under `__unassigned__` from its first frame, as
                // React's launch placeholder is, before the host's chat list names it.
                let project = self
                    .project_of(host)
                    .filter(|p| !p.is_empty())
                    .or_else(|| self.is_quick_chat(session).then(|| UNASSIGNED.to_owned()))?;
                Some(Some(chat_draft_key(&project, session)))
            }
        }
    }

    /// The host's list, else the session index (a launched chat's own row), says `session`
    /// is a quick chat.
    pub(crate) fn is_quick_chat(&self, session: &str) -> bool {
        self.session.chats.get(session).is_some_and(model::chats::Chat::is_quick)
            || self
                .session.chat
                .acp
                .session_index
                .iter()
                .find(|e| e.get("id").and_then(Value::as_str) == Some(session))
                .and_then(|e| e.get("kind"))
                .and_then(Value::as_str)
                == Some("quick")
    }

    /// The draft's text as React's composer value holds it: typed text, each pill as its token. With
    /// [`ANSWERS`] what it answers is in it too, [`NEW_TOPIC`] says that it begins a topic, and
    /// [`OF_AI`] that not all of it was typed.
    pub(crate) fn draft_text(&self, host: &Host) -> Option<String> {
        self.draft(host).map(|d| {
            let mut typed = field::doc_of(&d.edit).display_text();
            if d.new_topic {
                typed.push(NEW_TOPIC);
            }
            let mut text = d.reply.as_ref().map_or_else(|| typed.clone(), |reply| format!("{}{ANSWERS}", reply.over(&typed)));
            if d.is_of_ai() {
                text.push(OF_AI);
            }
            text
        })
    }

    /// Writes each changed draft now rather than after its pause (the app is quitting).
    pub(crate) fn flush_composer_drafts(&mut self) {
        let hosts: Vec<Host> = self.session.composer.saved.by_host.keys().cloned().collect();
        for host in hosts {
            // A read that failed goes again without its pause: the text is written after it.
            let now = self.now;
            if let Some(saved) = self.session.composer.saved.by_host.get_mut(&host).filter(|saved| saved.unread) {
                saved.retry_at = now;
            }
            self.end_draft_pause(&host);
        }
        self.composer_drafts_tick();
    }

    /// Writes what is in `host`'s composer now, before something is asked for that can end it here.
    pub(crate) fn save_composer_draft(&mut self, host: &Host) {
        self.end_draft_pause(host);
        if let Some(saved) = self.session.composer.saved.by_host.get_mut(host) {
            // The answer to an older write is not waited for.
            saved.in_flight = false;
        }
        self.composer_draft_tick(host);
    }

    fn end_draft_pause(&mut self, host: &Host) {
        let Some(text) = self.draft_text(host) else { return };
        let now = self.now;
        if let Some(saved) = self.session.composer.saved.by_host.get_mut(host)
            && saved.key.is_some()
            // The text of a message that is edited is never saved.
            && !saved.seeded
            && saved.stored.as_deref() != Some(&text)
        {
            saved.waiting = Some((text, now));
        }
    }

    /// Whether the store has what is in `host`'s composer.
    fn draft_is_saved(&self, host: &Host) -> bool {
        let saved = self.session.composer.saved.by_host.get(host);
        let text = self.draft_text(host).unwrap_or_default();
        saved.is_some_and(|saved| saved.seeded || !saved.reading && !saved.unread && !saved.in_flight && saved.stored.as_deref() == Some(&text))
    }

    /// How many drafts still wait to be written: for their turn, or for the read of the stored copy,
    /// which goes first.
    pub(crate) fn composer_drafts_unsaved(&self) -> usize {
        let saved = self.session.composer.saved.by_host.values();
        saved.filter(|saved| saved.key.is_some() && saved.waiting.is_some()).count()
    }

    /// Reads the saved draft of every composer on screen once, then writes each change.
    /// Returns when the next write is due.
    pub(crate) fn composer_drafts_tick(&mut self) -> Option<f64> {
        let shown: Vec<Host> = self.session.composer.attach.shown.borrow().clone();
        let mut mounted_now: std::collections::BTreeSet<Host> = self
            .chats_open_anywhere()
            .into_iter()
            .map(Host::Chat)
            .collect();
        for host in &shown {
            if matches!(host, Host::Chat(_)) {
                mounted_now.insert(host.clone());
            }
        }
        let prev_mounted = std::mem::replace(&mut self.session.composer.saved.mounted, mounted_now);
        let unmounted: Vec<Host> = prev_mounted
            .difference(&self.session.composer.saved.mounted)
            .cloned()
            .collect();
        for host in &unmounted {
            self.invalidate_pending_attach_reads(host);
            self.composer_unmount_seeded(host);
        }
        let now = self.now;
        let mut next: Option<f64> = None;
        // An edited draft whose read failed can't be saved before a read works, so that is
        // asked again even after its composer left the screen. So is one that words wait for.
        let mut to_read = shown;
        for (host, saved) in &self.session.composer.saved.by_host {
            if saved.unread && (saved.touched || saved.wanted || saved.add.is_some()) && !saved.seeded && !to_read.contains(host) {
                to_read.push(host.clone());
            }
        }
        for host in to_read {
            match self.session.composer.saved.by_host.get(&host) {
                Some(s) if !s.unread => continue,
                Some(s) if s.retry_at > now => {
                    next = Some(next.map_or(s.retry_at, |n| n.min(s.retry_at)));
                    continue;
                }
                _ => {}
            }
            let known = self.session.composer.saved.by_host.get(&host).and_then(|saved| saved.key.clone());
            let Some(key) = known.map(Some).or_else(|| self.draft_store_key(&host)) else { continue };
            self.read_saved_draft(host, key);
        }
        let hosts: Vec<Host> = self.session.composer.saved.by_host.keys().cloned().collect();
        for host in hosts {
            if let Some(due) = self.composer_draft_tick(&host) {
                next = Some(next.map_or(due, |n| n.min(due)));
            }
        }
        next
    }

    /// The same for one composer whose stored copy was asked for.
    fn composer_draft_tick(&mut self, host: &Host) -> Option<f64> {
        let now = self.now;
        if self.session.composer.saved.by_host.get(host).is_some_and(|s| s.held.is_some()) {
            // Held text waits for the restart; a restart that ended here gives it back.
            if !self.restart_locked(host)
                && let Some(text) = self.session.composer.saved.by_host.get_mut(host).and_then(|s| s.held.take())
            {
                self.restore_saved_text(host, &text);
            }
            return None;
        }
        // A composer with no draft in memory has nothing to save; never delete for it.
        let text = self.draft_text(host)?;
        let follows = self.session.composer.saved.by_host.get(host).and_then(|saved| saved.follows.as_ref());
        if text.is_empty() && follows.is_some_and(|next| !self.draft_is_saved(next)) {
            return None;
        }
        let saved = self.session.composer.saved.by_host.get_mut(host)?;
        saved.follows = None;
        if saved.reading || saved.unread || saved.seeded {
            return None;
        }
        if saved.in_flight {
            track(saved, &text, now);
            // A deadline already past waits for the reply (which wakes the poll itself);
            // waking for it would poll every frame while a slow write is out.
            return saved.waiting.as_ref().map(|(_, due)| *due).filter(|due| *due > now);
        }
        let key = saved.key.clone()?;
        let action = step(saved, &text, now);
        let due = saved.waiting.as_ref().map(|(_, due)| *due);
        if action != Step::Nothing {
            saved.in_flight = true;
        }
        let device_key = self.device_key(&key);
        match action {
            Step::Nothing => {}
            Step::Write(text) => {
                log::debug!("[composer] saving a draft ({} chars)", text.chars().count());
                self.call(WsRequestType::StoreWrite, json!({ "key": device_key, "value": model::persistence::stored(Value::from(text)) }), Pending::WriteDraft(host.clone()));
            }
            Step::Delete => {
                log::debug!("[composer] deleting an emptied draft");
                self.call(WsRequestType::StoreDelete, json!({ "key": device_key }), Pending::WriteDraft(host.clone()));
            }
        }
        due
    }

    pub(crate) fn read_saved_draft(&mut self, host: Host, key: Option<String>) {
        let reading = key.is_some();
        let mut seq = 0;
        if let Some(key) = &key {
            self.session.composer.saved.next_read_seq += 1;
            seq = self.session.composer.saved.next_read_seq;
            let device_key = self.device_key(key);
            self.call(WsRequestType::StoreRead, json!({ "key": device_key }), Pending::ReadDraft(host.clone(), seq));
        }
        // A retried read keeps what the first one learnt: a message Edit's `seeded`, and an
        // edit made before it, so a clear or send in between still counts.
        let saved = self.session.composer.saved.by_host.entry(host).or_default();
        saved.key = key;
        saved.reading = reading;
        saved.read_seq = seq;
        saved.unread = false;
    }

    /// A draft's write or delete came back. A failure leaves the stored copy unknown, so the
    /// next poll saves the composer's text again (once the link is back, for a dropped one).
    pub(crate) fn saved_draft_written(&mut self, host: Host, result: Result<Option<Value>, WsError>) {
        let Some(saved) = self.session.composer.saved.by_host.get_mut(&host) else { return };
        saved.in_flight = false;
        if let Err(e) = result {
            log::warn!("[composer] saving a draft failed: {}", e.code);
            saved.stored = None;
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn saved_draft_read(&mut self, host: Host, result: Result<Option<Value>, WsError>) {
        self.saved_draft_read_seq(host, None, result);
    }

    /// Put `words` in `host`'s composer, under what is typed or saved there.
    pub(crate) fn composer_words_add(&mut self, host: &Host, words: &str) {
        let typed = self.draft(host).is_some_and(|d| !d.edit.text.is_empty());
        let saved = self.session.composer.saved.by_host.get(host);
        if typed || saved.is_some_and(|s| !s.reading && !s.unread) {
            add_below(&mut self.draft_mut(host).edit, words);
            self.composer_changed(host);
            return;
        }
        let saved = self.session.composer.saved.by_host.entry(host.clone()).or_default();
        saved.unread |= !saved.reading;
        saved.hold(words);
    }

    /// The saved draft came back, and the words that waited for it go under it.
    pub(crate) fn saved_draft_read_seq(&mut self, host: Host, seq: Option<u64>, result: Result<Option<Value>, WsError>) {
        self.saved_draft_fill(host.clone(), seq, result);
        let saved = self.session.composer.saved.by_host.get_mut(&host);
        if let Some(words) = saved.filter(|s| !s.reading && !s.unread).and_then(|s| s.add.take()) {
            add_below(&mut self.draft_mut(&host).edit, &words);
            self.composer_changed(&host);
        }
    }

    /// The saved draft came back: it fills a composer that is still empty and untouched. Text
    /// typed while the read was out stays and is written over the stored copy; a draft
    /// cleared or sent meanwhile is not brought back, and the stored copy is deleted.
    fn saved_draft_fill(&mut self, host: Host, seq: Option<u64>, result: Result<Option<Value>, WsError>) {
        let locked = self.restart_locked(&host);
        let Some(saved) = self
            .session
            .composer
            .saved
            .by_host
            .get_mut(&host)
            .filter(|s| s.reading && seq.is_none_or(|seq| s.read_seq == seq))
        else {
            return;
        };
        let value = match result {
            Ok(reply) => crate::sync::stored_value(reply).and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default(),
            Err(e) => {
                // Unknown store state: never write over it; read again while the composer shows.
                log::warn!("[composer] reading a saved draft failed: {}", e.code);
                saved.reading = false;
                saved.unread = true;
                saved.retry_at = self.now + READ_RETRY;
                return;
            }
        };
        saved.reading = false;
        saved.stored = Some(value.clone());
        if value.is_empty() || saved.seeded {
            return;
        }
        let touched = saved.touched;
        let empty = self.draft(&host).is_none_or(|d| field::doc_of(&d.edit).is_blank() && d.edit.text.is_empty());
        if touched || !empty {
            // Typed text stays and is written over the stored copy; a draft cleared or sent
            // meanwhile deletes it (the next poll sees "" against the stored text).
            log::info!("[composer] kept the composer changed while the saved draft was read");
            return;
        }
        if locked {
            // The chat's Send already went to its restart: the text is not part of it, and the
            // old chat's draft is cleared once the replacement opens. Hold it for that one.
            log::info!("[composer] held a saved draft read while the chat starts again");
            if let Some(saved) = self.session.composer.saved.by_host.get_mut(&host) {
                saved.held = Some(value);
            }
            return;
        }
        self.restore_saved_text(&host, &value);
    }

    /// Whether `host` is a chat starting again elsewhere, so its composer is locked.
    fn restart_locked(&self, host: &Host) -> bool {
        matches!(host, Host::Chat(session) if self.restart_pending(session))
    }

    /// Fills `host`'s composer with saved text, if it is still empty.
    /// Returns false when the composer already had text, which is kept instead.
    pub(crate) fn restore_saved_text(&mut self, host: &Host, value: &str) -> bool {
        if self.draft(host).is_some_and(|d| !field::doc_of(&d.edit).is_blank() || !d.edit.text.is_empty()) {
            log::info!("[composer] kept a composer that has text over a saved draft");
            return false;
        }
        log::info!("[composer] restored a saved draft ({} chars)", value.chars().count());
        let (is_of_ai, value) = value.strip_suffix(OF_AI).map_or((false, value), |value| (true, value));
        let (reply, value) = value.strip_suffix(ANSWERS).map_or((None, value), model::crew_via::split);
        let (begins_topic, value) = value.strip_suffix(NEW_TOPIC).map_or((false, value), |value| (true, value));
        let draft = self.draft_mut(host);
        draft.reply = draft.reply.take().or(reply);
        draft.from_ai.extend(is_of_ai.then(|| value.to_owned()));
        draft.new_topic |= begins_topic;
        field::set_doc(&mut draft.edit, &ui::composer::parse_display(value));
        self.composer_changed(host);
        // A skill pill's path comes from the project's skills list, which is otherwise only
        // listed when `/` is typed: list it now so the restored draft can be sent.
        if value.contains(ui::composer::doc::SKILL_START) {
            self.fetch_skills_for(self.skills_root(host));
        }
        true
    }

    /// The user edited `host`'s composer (`composer_changed`): before its saved draft is
    /// read, that edit wins over the stored copy.
    pub(crate) fn composer_draft_edited(&mut self, host: &Host) {
        // Emptied by hand: what is written next isn't the message that came back.
        let empty = self.draft(host).is_none_or(|d| d.edit.text.is_empty() && d.attachments.is_empty());
        if empty && let Some(saved) = self.session.composer.saved.by_host.get_mut(host) {
            saved.returned = false;
        }
        if let Some(saved) = self.session.composer.saved.by_host.get_mut(host).filter(|s| s.reading || s.unread) {
            saved.touched = true;
        }
    }

    /// A message Edit seeded `host`: its draft is no longer saved (`seedNonce` set) for the
    /// lifetime of this chat mount.
    pub(crate) fn composer_draft_seeded(&mut self, host: &Host) {
        let saved = self.session.composer.saved.by_host.entry(host.clone()).or_default();
        saved.seeded = true;
        saved.returned = false;
        saved.waiting = None;
        if matches!(host, Host::Chat(_)) {
            self.session.composer.saved.mounted.insert(host.clone());
        }
    }

    /// Unmounting a chat panel (`AgentChatPanel` in React) drops its per-mount `seedNonce`
    /// suppression and any unsent edit seed in memory so reopening the chat saves new drafts
    /// again without leaking the edited message into storage.
    pub(crate) fn composer_unmount_seeded(&mut self, host: &Host) {
        // The message in it can come back: `switch_send_arrived` comes here again if it doesn't.
        if matches!(host, Host::Chat(session) if self.session.composer.switch_sends.contains_key(session)) {
            return;
        }
        let holds_message = self.draft(host).is_some_and(|d| !d.edit.text.is_empty() || !d.attachments.is_empty());
        if holds_message && self.session.composer.saved.by_host.get(host).is_some_and(|s| s.returned) {
            log::info!("[composer] {} closes with a message that came back", host.log_key());
            return;
        }
        if self
            .session.composer
            .saved
            .by_host
            .get(host)
            .is_some_and(|s| s.seeded)
        {
            log::debug!(
                "[composer] seeded chat unmounted; resetting draft suppression for {}",
                host.log_key()
            );
            self.invalidate_pending_attach_reads(host);
            self.cleanup_draft_attachments(host);
            self.session.composer.saved.by_host.remove(host);
            self.session.composer.drafts.remove(host);
        }
    }

    /// A send with a skill pill whose path is unknown (a restored draft keeps only the name)
    /// waits for the project's skills list, as a send with note pills waits for the notes:
    /// the draft stays and a toast says so. A failed or never-asked list is asked again.
    pub(crate) fn skills_ready_for(&mut self, host: &Host, token_text: &str) -> bool {
        if !token_text.contains(ui::composer::doc::SKILL_START) {
            return true;
        }
        let root = self.skills_root(host);
        let listed = self.session.composer.skills.contains_key(&root) && !self.session.composer.skills_loading.contains(&root);
        if listed {
            return true;
        }
        let known = self.skill_paths(host);
        let unresolved = self.draft(host).is_some_and(|d| {
            field::doc_of(&d.edit).pills().any(|p| match p {
                ui::composer::Pill::Skill { name, path } => path.is_empty() && !known.iter().any(|(n, p)| n == name && !p.is_empty()),
                _ => false,
            })
        });
        if !unresolved {
            return true;
        }
        self.fetch_skills_for(root);
        self.skills_still_loading();
        false
    }

    pub(crate) fn skills_still_loading(&mut self) {
        log::info!("[composer] send waits for the skills list");
        self.toasts.push(self.now, ui::overlay::ToastKind::Message, "Skills are still loading", Some("Try again in a moment"));
    }
}
