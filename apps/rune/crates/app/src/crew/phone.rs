//! Crew Settings → Your phone: the connection with the messenger, the key while it is in its field,
//! and what the three buttons send. `phone_view` draws the page; the words are in
//! `model::crew_messenger`.
//!
//! The key lives in its field and in the one request that carries it. That request has no command id,
//! so nothing keeps it to send it again. A log has kinds and error codes, never a key, a code or a name.

use client::link::Status;
use model::crew::CrewPage;
use model::crew_messenger::{self as messenger, Trouble};
use model::crew_rules::Support;
use rune::{Pixels, TextEdit};
use serde_json::{Value, json};
use troupe_protocol::ws::{
    CrewMessenger, CrewMessengerCode, CrewMessengerConnectPayload, CrewMessengerSetPayload, CrewMessengerState, WsError, WsWatchName,
};

use super::apps::SettingsPage;
use super::members::Call;
use crate::State;
use crate::device_trust::build_qr_pixels;
use crate::sync::Pending;

/// Telegram's own helper that makes contacts.
pub(super) const BOT_FATHER: &str = "https://t.me/BotFather";

/// A request of this page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PhoneCall {
    Connect,
    /// Whether the crew tells there what nobody asked for there.
    Tells(bool),
    Disconnect,
    /// Somebody else said hello first.
    NotMe,
}

/// The one request on the wire.
struct Asked {
    tag: u64,
    call: PhoneCall,
}

/// How to say hello, while it works.
pub(super) struct Code {
    pub link: String,
    pub typed: String,
    /// Epoch ms, by the clock of this device.
    pub ends: u64,
    pub qr: Option<Pixels>,
}

impl Code {
    fn new(code: CrewMessengerCode, now: u64) -> Code {
        Code { qr: build_qr_pixels(&code.link), ends: messenger::code_ends(code.until, now), link: code.link, typed: code.typed }
    }
}

/// What a person has to know after an end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum After {
    /// The other one still has the key.
    NewKey,
    /// The computer could not throw the key away.
    KeyLeft,
}

#[derive(Default)]
pub(crate) struct PhoneUi {
    /// Whether the computer offers this at all. Nothing of it shows before it said so.
    pub(super) support: Support,
    pub(super) now: Option<CrewMessenger>,
    /// Why the computer could not tell how the connection stands.
    pub(super) unread: Option<Trouble>,
    pub(crate) key: TextEdit,
    pub(super) code: Option<Code>,
    /// The last code ran out while this page showed it.
    pub(super) too_old: bool,
    pub(super) trouble: Option<Trouble>,
    pub(super) after: Option<After>,
    /// The connection was ended, and work that was begun from there is not over. Said until the
    /// page is left, so nothing under it moves while the next key is pasted.
    pub(super) goes_on: bool,
    /// "Disconnect" was pressed and asks first.
    pub(crate) asking: bool,
    /// Somebody said hello while this page showed the steps, so they stay where they are.
    pub(super) just_done: bool,
    /// The QR code to BotFather, and the one that opens Troupe on a phone.
    pub(super) helper_qr: Option<Pixels>,
    pub(super) page_qr: Option<(String, Option<Pixels>)>,
    /// The third step opened under the second one, and is to be brought into view.
    show_hello: bool,
    asked: Option<Asked>,
    tags: u64,
    /// This link was asked for the scope.
    watched: bool,
}

impl PhoneUi {
    /// The link was replaced: watch again. What was asked on the old one may have been done, which
    /// the watch tells. What is typed stays.
    pub(crate) fn relink(&mut self) {
        self.watched = false;
        if self.asked.take().is_some() {
            self.trouble = Some(Trouble::Lost);
        }
    }

    /// The page is not on screen: the key, the code and what was said about them go with it.
    fn leave(&mut self) {
        self.key = TextEdit::default();
        self.code = None;
        self.too_old = false;
        self.trouble = None;
        self.after = None;
        self.goes_on = false;
        self.asking = false;
        self.just_done = false;
    }

    /// The computer has none of this: nothing leads to the page, and it has no field.
    fn not_offered(&mut self) {
        self.leave();
        self.support = Support::No;
        self.now = None;
    }

    /// The request that waits for its answer.
    pub(super) fn asked(&self) -> Option<PhoneCall> {
        self.asked.as_ref().map(|asked| asked.call)
    }

    pub(super) fn typed(&self) -> bool {
        !self.key.text.trim().is_empty()
    }

    /// Whether the crew tells there what nobody asked for there, as it was last pressed.
    pub(super) fn tells(&self) -> bool {
        match self.asked() {
            Some(PhoneCall::Tells(on)) => on,
            _ => self.now.as_ref().is_some_and(|now| now.tells),
        }
    }

    /// Whether the field for a key is what the person needs next.
    pub(super) fn wants_key(&self) -> bool {
        let refused = matches!(self.trouble, Some(Trouble::KeyGone | Trouble::KeyRefused | Trouble::InUse | Trouble::NotAKey));
        refused || self.typed() || self.now.as_ref().is_some_and(messenger::needs_key)
    }

    /// The third step has a code now.
    pub(super) fn waits_for_hello(&mut self, code: CrewMessengerCode) {
        self.code = Some(Code::new(code, crate::ids::now_ms() as u64));
        self.too_old = false;
        self.show_hello = true;
    }

    /// What the page shows, for `page_swap`: a step that opens or ends is there at once.
    pub(super) fn place(&self) -> String {
        let now = self.now.as_ref().map(|now| (now.state, now.person.is_some()));
        format!("{:?} {now:?} {} {:?} {} {}", self.support, self.code.is_some(), self.trouble, self.wants_key(), self.goes_on)
    }

    /// Takes what the computer tells of the connection, unless something newer is known. Whether it
    /// was taken.
    fn told(&mut self, now: CrewMessenger) -> bool {
        self.support = Support::Yes;
        self.unread = None;
        if let Some(known) = &self.now {
            if known.rev >= now.rev {
                return known.rev == now.rev;
            }
            if known.state != now.state || known.person != now.person || known.contact != now.contact {
                self.trouble = None;
            }
            self.just_done |= known.state == CrewMessengerState::Hello && now.person.is_some();
        }
        self.just_done &= now.person.is_some();
        // The computer has the key.
        if !messenger::needs_key(&now) {
            self.key = TextEdit::default();
            self.after = None;
        }
        if now.state != CrewMessengerState::Hello {
            self.code = None;
            self.too_old = false;
        }
        self.asking &= now.contact.is_some();
        self.now = Some(now);
        true
    }
}

impl State {
    pub(crate) fn crew_phone_open(&self) -> bool {
        self.in_crew() && self.crew.crew_page == CrewPage::Settings && self.crew_apps.page == SettingsPage::Phone
    }

    /// Whether Crew has a page for this: only when the computer offers it.
    pub(super) fn crew_phone_offered(&self) -> bool {
        self.crew_ui.phone.support == Support::Yes
    }

    /// Watches the connection while Settings or Today is on screen, never at boot. A code ends by
    /// itself, and nothing that was typed outlives the page. Whether something on screen changed.
    pub(crate) fn crew_phone_tick(&mut self, now: f64, tx: &mut rune::Tx) -> bool {
        let shown = self.in_crew() && matches!(self.crew.crew_page, CrewPage::Settings | CrewPage::Today);
        if shown && !self.crew_ui.phone.watched && self.session.status == Status::Live && self.crew.loaded {
            self.crew_ui.phone.watched = true;
            self.send(client::ws::Command::Watch { watch: WsWatchName::Crew, scope: messenger::SCOPE.to_owned() });
        }
        // It works again, so the next trouble is told also when it is the same one.
        let whole = self.crew_ui.phone.now.as_ref().is_some_and(|now| messenger::repaired(now.state));
        if whole && self.crew.messenger_put_away.take().is_some() {
            self.persist_crew();
        }
        if !self.crew_phone_open() {
            self.crew_ui.phone.leave();
            return false;
        }
        if std::mem::take(&mut self.crew_ui.phone.show_hello) {
            tx.scroll_into_view(super::phone_steps::HELLO);
        }
        let ended = self.phone_code_ends(now, tx);
        self.phone_pictures() || ended
    }

    /// Whether the code just ran out.
    fn phone_code_ends(&mut self, now: f64, tx: &mut rune::Tx) -> bool {
        let wall = crate::ids::now_ms() as u64;
        let ui = &mut self.crew_ui.phone;
        let Some(code) = &ui.code else { return false };
        if code.ends > wall {
            tx.wake_at(now + (code.ends - wall) as f64 / 1000.0);
            return false;
        }
        ui.code = None;
        ui.too_old = true;
        true
    }

    /// Draws the QR codes that are not there yet. Whether one is new.
    pub(super) fn phone_pictures(&mut self) -> bool {
        let link = self.remote_access_host_link().filter(|_| self.remote_access_setup_reachable());
        let ui = &mut self.crew_ui.phone;
        let mut new = false;
        if ui.helper_qr.is_none() {
            ui.helper_qr = build_qr_pixels(BOT_FATHER);
            new = ui.helper_qr.is_some();
        }
        if link.as_ref() != ui.page_qr.as_ref().map(|(link, _)| link) {
            ui.page_qr = link.map(|link| {
                let qr = build_qr_pixels(&link);
                (link, qr)
            });
            new = true;
        }
        new
    }

    /// A frame of the scope. An older computer answers with its Crew view, which has none of this.
    pub(crate) fn crew_phone_watched(&mut self, value: &Value, delta: bool) {
        let ui = &mut self.crew_ui.phone;
        let Some(now) = messenger::watched(value) else {
            if !delta {
                ui.not_offered();
            }
            return;
        };
        let newer = ui.now.as_ref().is_none_or(|known| known.rev < now.rev);
        ui.told(now);
        // Another device made a new code, or the computer was started again: either ends the one here.
        // One of our own comes in its answer.
        if newer {
            ui.code = None;
        }
    }

    pub(crate) fn crew_phone_refused(&mut self, error: &WsError) {
        log::info!("[crew.phone] the watch was refused: {}", error.code);
        let ui = &mut self.crew_ui.phone;
        if super::rooms::unknown(error) {
            ui.not_offered();
            return;
        }
        let why = Trouble::of(&error.code);
        if why == Trouble::Unreadable {
            ui.support = Support::Yes;
        }
        ui.unread = Some(why);
    }

    /// Try again, after the computer could not tell how the connection stands.
    pub(super) fn phone_read_again(&mut self) {
        self.crew_ui.phone.unread = None;
        self.crew_ui.phone.watched = false;
    }

    /// Whether this device may connect a phone. The others see how it stands, and may end it.
    pub(super) fn phone_may_connect(&self) -> bool {
        !self.crew_ui.approvals.view_only && self.phone_may_end()
    }

    pub(super) fn phone_may_end(&self) -> bool {
        self.crew_apps_view_only().is_none()
    }

    /// **Connect**, with what is in the field. Without a key in it nothing is sent. Of a whole
    /// message only the key stays, so the person sees what was tried.
    pub(super) fn phone_connect(&mut self) {
        let ui = &mut self.crew_ui.phone;
        if ui.asked.is_some() || !ui.typed() {
            return;
        }
        let Some(key) = messenger::find_key(&ui.key.text).map(str::to_owned) else {
            ui.trouble = Some(Trouble::NotAKey);
            return;
        };
        if ui.key.text != key {
            ui.key = TextEdit::new(&key);
        }
        self.phone_ask(PhoneCall::Connect, Some(key));
    }

    /// With the key the computer has: a new code, the contact back from another computer, or once more.
    pub(super) fn phone_connect_again(&mut self) {
        self.phone_ask(PhoneCall::Connect, None);
    }

    pub(super) fn phone_set_tells(&mut self, on: bool) {
        self.phone_ask(PhoneCall::Tells(on), None);
    }

    pub(super) fn phone_disconnect(&mut self, call: PhoneCall) {
        self.crew_ui.phone.asking = false;
        self.phone_ask(call, None);
    }

    /// One request at a time, so a second press sends nothing.
    fn phone_ask(&mut self, call: PhoneCall, key: Option<String>) {
        let may = match call {
            PhoneCall::Connect | PhoneCall::Tells(true) => self.phone_may_connect(),
            PhoneCall::Tells(false) | PhoneCall::Disconnect | PhoneCall::NotMe => self.phone_may_end(),
        };
        let ui = &mut self.crew_ui.phone;
        if !may || ui.asked.is_some() {
            return;
        }
        ui.tags += 1;
        let tag = ui.tags;
        ui.asked = Some(Asked { tag, call });
        ui.trouble = None;
        // Said also when the answer gets lost: the other one has the key until there is a new one.
        ui.after = (call == PhoneCall::NotMe).then_some(After::NewKey);
        log::info!("[crew.phone] sending {call:?}");
        let pending = move |_: u64| Pending::Crew(Call::Phone(call, tag));
        let id = crate::ids::uuid();
        match call {
            PhoneCall::Connect => {
                let payload = CrewMessengerConnectPayload { kind: messenger::TELEGRAM.to_owned(), key };
                self.raw_call_with("crew_messenger_connect", json!(payload), pending)
            }
            PhoneCall::Tells(tells) => self.raw_call_with_command_id("crew_messenger_set", json!(CrewMessengerSetPayload { tells }), id, pending),
            PhoneCall::Disconnect | PhoneCall::NotMe => self.raw_call_with_command_id("crew_messenger_disconnect", json!({}), id, pending),
        };
    }

    pub(super) fn crew_phone_reply(&mut self, call: PhoneCall, tag: u64, result: Result<Option<Value>, WsError>) {
        let ui = &mut self.crew_ui.phone;
        // Of a request on an old link the page already said that no answer came.
        if ui.asked.take_if(|asked| asked.tag == tag).is_none() {
            return;
        }
        let reply = match result {
            Ok(value) => value.and_then(messenger::reply),
            Err(error) => {
                log::warn!("[crew.phone] {call:?} was refused: {}", error.code);
                if super::rooms::unknown(&error) {
                    ui.not_offered();
                    return;
                }
                let why = Trouble::of(&error.code);
                ui.trouble = Some(why);
                ui.after = None;
                if why == Trouble::MayNot {
                    // The page has no field any more.
                    ui.key = TextEdit::default();
                    self.crew_ui.approvals.view_only = true;
                }
                return;
            }
        };
        let Some(reply) = reply else {
            log::warn!("[crew.phone] the answer to {call:?} could not be read");
            ui.trouble = Some(Trouble::Other);
            return;
        };
        let counts = ui.told(reply.messenger);
        match call {
            PhoneCall::Connect => {
                ui.key = TextEdit::default();
                let code = reply.code.filter(|_| counts && ui.now.as_ref().is_some_and(|now| now.state == CrewMessengerState::Hello));
                if let Some(code) = code {
                    ui.waits_for_hello(code);
                }
            }
            PhoneCall::Tells(_) => {}
            PhoneCall::NotMe => ui.goes_on = reply.goes_on,
            PhoneCall::Disconnect => {
                ui.after = reply.key_left.then_some(After::KeyLeft);
                ui.goes_on = reply.goes_on;
            }
        }
    }

    /// Today's line about a messenger that stopped, until it is put away.
    pub(super) fn phone_line_today(&self) -> Option<&'static str> {
        let (reason, words) = messenger::on_today(self.crew_ui.phone.now.as_ref()?.state)?;
        (self.crew.messenger_put_away.as_deref() != Some(reason)).then_some(words)
    }

    /// The line does not come back for the same reason, on this device.
    pub(super) fn put_phone_line_away(&mut self) {
        let Some((reason, _)) = self.crew_ui.phone.now.as_ref().and_then(|now| messenger::on_today(now.state)) else { return };
        self.crew.messenger_put_away = Some(reason.to_owned());
        self.persist_crew();
    }
}

#[cfg(test)]
#[path = "phone_tests.rs"]
mod tests;
