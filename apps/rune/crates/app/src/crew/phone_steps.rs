//! The three steps of Settings → Your phone: make a contact, paste its key, say hello. All three stand
//! on the page. Each keeps its height while it is worked on, and the next one opens under it.

use model::crew_messenger::{self as messenger, Trouble};
use rune::{El, Pixels, Tx, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use troupe_protocol::ws::{CrewMessenger, CrewMessengerState};
use ui::overlay::FieldMenu as _;
use ui::settings::card;
use ui::type_::sans;
use ui::{ButtonVariant, Textarea};

use super::approval_settings_view::section;
use super::apps_view::{button, quiet, words};
use super::form_rows::{error, pressed, ringed};
use super::local_time::clock;
use super::phone::{After, BOT_FATHER, PhoneCall};
use crate::State;

/// The key of the third step.
pub(super) const HELLO: &str = "crew-your-phone-hello";
const QR_SIDE: f32 = 128.0;
/// The white edge a camera needs around the code.
const QR_EDGE: f32 = 8.0;

const FREE: &str = "Telegram has a helper for this, called BotFather. It is free.";
const MAKE: [&str; 4] = [
    "Send it: /newbot",
    "It asks for a name, for example Kopi Arunika crew.",
    "Then for a username that ends in bot, for example kopi_arunika_crew_bot.",
    "It answers with a key: a long line with a colon in it. Copy that line.",
];
const NEW_KEY: &str = "Make a new key: send BotFather /token, then paste the new one.";
const KEY_LEFT: &str = "Your computer couldn't throw the old key away. Send BotFather /token for a new one, and the old one ends.";
const ASKING: &str = "Asking Telegram...";
const FIRST: &str = "The first one to say hello is the one your crew listens to.";

/// Words that tell what to do.
fn say(t: &Tokens, phone: bool, line: impl Into<String>) -> El {
    let line: String = line.into();
    text(line).font(words(phone, 400.0)).color(t.colors.foreground).wrap()
}

/// The inside of a step's card.
fn body(parts: impl IntoIterator<Item = El>) -> El {
    col().key("body").w_full().padding(14.0).gap(12.0).items_start().children(parts)
}

/// A code for the camera of a phone. Its place is there before it is drawn.
fn qr(t: &Tokens, key: &str, name: &str, pixels: Option<&Pixels>) -> El {
    let side = QR_SIDE + 2.0 * QR_EDGE;
    let frame = row().size(side, side).shrink_by(0.0).padding(QR_EDGE).radius(12.0);
    match pixels {
        Some(pixels) => frame
            .fill(rune::Color::WHITE)
            .child(el().key(key.to_owned()).role("img").label(name.to_owned()).w(QR_SIDE).h(QR_SIDE).pixels(pixels)),
        None => frame.fill(t.colors.secondary),
    }
}

/// A code with the words that belong to it.
fn scan(code: El, under: impl IntoIterator<Item = El>) -> El {
    let side = QR_SIDE + 2.0 * QR_EDGE;
    col().key("scan").w(side).shrink_by(0.0).gap(6.0).child(code).children(under.into_iter().map(|line| line.wrap().w_full()))
}

/// Words at the left, and on a wide window a code for the phone at the right.
fn beside(left: El, code: Option<El>) -> El {
    row().key("beside").w_full().gap(20.0).items_start().child(left.grow(1.0).flex_basis(0.0).min_w(0.0)).children(code)
}

fn open_bot_father(tx: &mut Tx) {
    if tx.open_url(BOT_FATHER).is_err() {
        log::warn!("[crew.phone] could not open the helper's page");
    }
}

/// "1. Make a contact for your crew".
pub(super) fn make(s: &State, t: &'static Tokens, phone: bool) -> El {
    let open = button(t, "crew-your-phone-helper", "Open BotFather", ButtonVariant::Secondary, false, phone)
        .on_press(|_: &mut State, tx: &mut Tx| open_bot_father(tx));
    let lines = MAKE.iter().map(|line| say(t, phone, *line).w_full());
    let left = col().key("lines").gap(8.0).items_start().child(open).children(lines);
    let code = (!phone).then(|| {
        let code = qr(t, "crew-your-phone-helper-qr", "QR code that opens BotFather", s.crew_ui.phone.helper_qr.as_ref());
        scan(code, [quiet(t, phone, "Or scan it with your phone.")])
    });
    let card = card(t, "crew-your-phone-make", vec![body([beside(left, code)])]);
    section(t, phone, "1. Make a contact for your crew", None, FREE, card)
}

/// "2. Paste the key", or what stands there once the computer has it.
pub(super) fn paste(s: &State, t: &'static Tokens, now: &CrewMessenger, phone: bool) -> El {
    let ui = &s.crew_ui.phone;
    let left = if ui.wants_key() {
        field(s, t, now, phone, true)
    } else {
        let done = icon(&i::CIRCLE_CHECK, 16.0).color(t.colors.success).a11y_hidden();
        let words = say(t, phone, format!("Telegram takes the key. Your contact there is {}.", messenger::contact(now)));
        // As high as the field, so the step under it stays where it is.
        let out = row().key("done").role("status").gap(8.0).items_center().child(done).child(words.grow(1.0).min_w(0.0));
        out.min_h(if phone { 204.0 } else { 164.0 })
    };
    let inside = body([beside(left, (!phone).then(|| on_the_phone(s, t)))]);
    section(t, phone, "2. Paste the key", None, "Your computer keeps it, and gives it to nobody but Telegram.", card(t, "crew-your-phone-paste", vec![inside]))
}

/// The field, its button, and what was said about the last key. `why`: whether the reason a key is
/// asked for stands here too, and not already over it.
pub(super) fn field(s: &State, t: &'static Tokens, now: &CrewMessenger, phone: bool, why: bool) -> El {
    let ui = &s.crew_ui.phone;
    let asked = ui.asked();
    let key = Textarea::new(&ui.key).label("Key").placeholder("Paste it here").coarse(phone).build(t);
    let key = ringed(t, key)
        .key("crew-your-phone-key")
        .w_full()
        .max_h(160.0)
        .max_len(4096)
        .on_edit_menu(|s: &mut State| &mut s.crew_ui.phone.key)
        .on_submit(|s: &mut State, _tx: &mut Tx| s.phone_connect());
    // Words about what is no longer in the field help nobody.
    let trouble = ui.trouble.filter(|trouble| *trouble != Trouble::NotAKey || messenger::find_key(&ui.key.text).is_none());
    let label = if trouble.is_some_and(Trouble::passes) { "Try again" } else { "Connect" };
    let off = asked.is_some() || !ui.typed();
    let connect = pressed(button(t, "crew-your-phone-connect", label, ButtonVariant::Default, off, phone), off, State::phone_connect);
    let here = why && now.state == CrewMessengerState::Elsewhere;
    let buttons = row().key("buttons").gap(8.0).flex_wrap().child(connect).children(here.then(|| use_it_here(s, t, phone)));
    let said = if asked == Some(PhoneCall::Connect) {
        Some(quiet(t, phone, ASKING).role("status"))
    } else if let Some(trouble) = trouble {
        Some(error(t, trouble.words(), phone))
    } else if let Some(after) = ui.after {
        let line = match after {
            After::NewKey => NEW_KEY,
            After::KeyLeft => KEY_LEFT,
        };
        Some(say(t, phone, line).role("status"))
    } else {
        let why = why.then(|| messenger::broken(now, None)).flatten();
        why.map(|why| say(t, phone, why).role("status").color(t.colors.warning))
    };
    // Room for the longest of these, so what is under it does not move.
    let said = col().key("said").w_full().min_h(if phone { 60.0 } else { 36.0 }).children(said.map(|line| line.w_full()));
    col().key("field").w_full().gap(10.0).items_start().child(key).child(buttons).child(said)
}

/// "Use it here", for a contact that another computer reads.
pub(super) fn use_it_here(s: &State, t: &'static Tokens, phone: bool) -> El {
    let off = s.crew_ui.phone.asked().is_some() || !s.phone_may_connect();
    pressed(button(t, "crew-your-phone-here", "Use it here", ButtonVariant::Secondary, off, phone), off, State::phone_connect_again)
}

/// The way to this page on the phone, for a key that is only there.
fn on_the_phone(s: &State, t: &'static Tokens) -> El {
    let only = say(t, false, "Telegram is only on your phone? Open this page there.");
    if let Some((_, pixels)) = &s.crew_ui.phone.page_qr {
        let code = qr(t, "crew-your-phone-page-qr", "QR code that opens Troupe", pixels.as_ref());
        return scan(code, [only, quiet(t, false, "Then go to Crew settings, Your phone.")]);
    }
    let set_up = button(t, "crew-your-phone-remote", "Remote access", ButtonVariant::Secondary, false, false)
        .on_press(|s: &mut State| s.open_settings(Some(crate::settings_remote_access::PAGE)));
    scan(only, [quiet(t, false, "Your phone has to reach this computer first.")]).child(row().child(set_up))
}

/// "3. Say hello".
pub(super) fn hello(s: &State, t: &'static Tokens, now: &CrewMessenger, phone: bool) -> El {
    let title = "3. Say hello";
    if now.state != CrewMessengerState::Hello {
        // The computer has the key and still nobody can say hello: the line is gone, for one.
        let why = messenger::broken(now, now.since.map(|since| clock(since as i64)).as_deref()).filter(|_| !messenger::needs_key(now));
        let why = why.unwrap_or_else(|| "This opens when Telegram takes the key.".to_owned());
        let later = body([quiet(t, phone, why).wrap()]);
        return section(t, phone, title, None, FIRST, card(t, "crew-your-phone-hello-later", vec![later])).key(HELLO);
    }
    let ui = &s.crew_ui.phone;
    let asked = ui.asked();
    let trouble = ui.trouble.map(|trouble| error(t, trouble.words(), phone).w_full());
    let inside = if let Some(code) = &ui.code {
        let link = code.link.clone();
        let look = if phone { ButtonVariant::Default } else { ButtonVariant::Secondary };
        let open = button(t, "crew-your-phone-open", "Open Telegram", look, false, phone).on_press(move |_: &mut State, tx: &mut Tx| {
            // The code is in the link, so the link stays out of the log.
            if tx.open_url_redacted_then(&link, |_: &mut State, _, _| {}).is_err() {
                log::warn!("[crew.phone] could not open Telegram");
            }
        });
        let how = if phone { "Open Telegram and press Start there." } else { "Scan this with your phone and press Start." };
        let write = col()
            .key("write")
            .gap(2.0)
            .child(quiet(t, phone, format!("Or write this to {}:", messenger::contact(now))).wrap())
            .child(text(code.typed.clone()).key("crew-your-phone-code").font(sans(20.0, 500.0, 28.0).tracking(1.0)).color(t.colors.foreground).selectable(true));
        let left = col()
            .key("lines")
            .gap(10.0)
            .items_start()
            .child(say(t, phone, how).w_full())
            .child(open)
            .child(write.w_full())
            .child(quiet(t, phone, format!("The code works until {}.", clock(code.ends as i64))).wrap().w_full())
            .child(say(t, phone, "Waiting for your hello...").role("status").w_full());
        let code = (!phone).then(|| qr(t, "crew-your-phone-hello-qr", "QR code that opens your contact in Telegram", code.qr.as_ref()));
        body([beside(left, code)])
    } else if asked == Some(PhoneCall::Connect) {
        body([quiet(t, phone, ASKING).role("status")])
    } else {
        let why = if ui.too_old { "The code is too old." } else { "To say hello you need a new code." };
        let new = pressed(button(t, "crew-your-phone-new-code", "New code", ButtonVariant::Default, asked.is_some(), phone), asked.is_some(), State::phone_connect_again);
        body([say(t, phone, why).role("status"), new])
    };
    let off = asked.is_some();
    let over = button(t, "crew-your-phone-start-over", "Start over", ButtonVariant::Ghost, off, phone).ml(if phone { -16.0 } else { -8.0 });
    let over = pressed(over, off, |s| s.phone_disconnect(PhoneCall::Disconnect));
    // The new code comes into the place of the old one.
    let inside = inside.children(trouble).min_h(if phone { 252.0 } else { 214.0 });
    let foot = row().key("foot").w_full().px(14.0).py(if phone { 4.0 } else { 8.0 }).child(over);
    section(t, phone, title, None, FIRST, card(t, "crew-your-phone-hello-card", vec![inside, foot])).key(HELLO)
}
