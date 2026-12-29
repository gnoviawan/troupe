//! Crew Settings → Your phone: writing with the crew from a messenger. Before it is connected the page
//! has the three steps of `phone_steps`, and then one card with who is connected, the two ways to end
//! it and one switch. Today's line about a connection that stopped is here too.

use model::crew_messenger::{self as messenger, Trouble};
use model::crew_rules::Support;
use rune::{El, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use troupe_protocol::ws::{CrewMessenger, CrewMessengerState};
use ui::ThinBar as _;
use ui::overlay::{ConfirmDialog, ConfirmVariant};
use ui::settings::{Tone, card, toned_notice_with, touch_notice};
use ui::type_::sans;
use ui::{ButtonVariant, Switch, SwitchSize};

use super::approval_settings_view::{line, retry, section};
use super::apps_view::{button, quiet, words};
use super::form_rows::{error, note, pressed};
use super::local_time::clock;
use super::page::Page;
use super::phone::PhoneCall;
use super::phone_steps;
use crate::State;

const OLDER: &str = "Update Troupe on your computer to write with your crew from Telegram.";
const LEAVES: &str = "What you and your crew write there is kept by Telegram too, not only on your computer. Groups that keep to themselves stay out of it. Don't send passwords there.";
/// Stands before the key is given, and under the switch for the news.
const WHOLE: &str = "When somebody needs you, the whole request goes there: the mail, the command or the question. Of a changed file only its name and how many lines go. What a job or a routine brings goes there too, and so do files that your crew makes or an answer links.";
const GOES_ON: &str = "What was begun from there goes on. Stop it in the chat.";
const TELLS: &str = "Tell me there when somebody needs me or a routine is done";
const LOST: &str = "Lost your phone? Press Disconnect here. Then look through your chats and skills.";
const LOOKS: &str = "This device can only look.";
const ENDS: &str = "Your crew stops reading and answering what you write in Telegram, and your computer forgets the key.";

pub(super) fn pane(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> Page {
    let ui = &s.crew_ui.phone;
    let mut page = col().w_full().max_w(900.0);
    let mut head = col().key("crew-your-phone-head").w_full().gap(4.0).pt(if phone { 16.0 } else { 0.0 }).pb(16.0);
    let title = text("Write with your crew from your phone");
    let title = if phone { title.font(sans(18.0, 500.0, 24.0)) } else { title.font(sans(22.0, 500.0, 28.0).tracking(-0.2)) };
    head = head.child(title.color(t.colors.foreground).wrap().role("heading"));
    if ui.support != Support::No {
        let name = s.crew.members.first().map_or("Mia", |member| member.name.as_str());
        head = head.child(note(t, &format!("Ask {name} something in Telegram, and {name} answers there. Your computer has to be on."), phone));
    }
    page = page.child(head);
    if ui.goes_on {
        let row = line(t, phone, "words", GOES_ON).role("status");
        page = page.child(col().key("crew-your-phone-goes-on").w_full().pb(16.0).child(card(t, "card", vec![row])));
    }
    page = match (&ui.now, ui.support) {
        (_, Support::No) => page.child(card(t, "crew-your-phone-older", vec![line(t, phone, "words", OLDER)])),
        (Some(now), _) => page.children(stands(s, t, now, phone)),
        (None, _) => {
            let row = match ui.unread {
                Some(why) => retry(t, phone, "crew-your-phone-unread", why.words(), State::phone_read_again),
                None => line(t, phone, "words", "Asking your computer…").role("status"),
            };
            page.child(card(t, "crew-your-phone-reading", vec![row]))
        }
    };
    if ui.asking {
        question(t, phone, layer);
    }
    let scroller = col()
        .key("crew-your-phone-scroll")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .px(if phone { 16.0 } else { 56.0 })
        .pt(if phone { 0.0 } else { 24.0 })
        .pb(40.0)
        .child(page)
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .thin_bar(t);
    let page = Page::new("crew-your-phone-page").child(scroller);
    if phone { page } else { page.bar(super::settings_rail::top_bar(t)) }
}

/// How it stands, once the computer told.
fn stands(s: &State, t: &'static Tokens, now: &CrewMessenger, phone: bool) -> Vec<El> {
    let ui = &s.crew_ui.phone;
    // Nobody can go through the steps here. Who can end what there is, still can.
    if now.state == CrewMessengerState::TurnedOff || now.person.is_none() && !s.phone_may_connect() {
        let why = if now.state == CrewMessengerState::TurnedOff { Trouble::TurnedOff } else { Trouble::MayNot };
        let mut rows = vec![line(t, phone, "words", why.words())];
        if now.contact.is_some() {
            rows.push(ends(s, t, now, phone));
        }
        return vec![card(t, "crew-your-phone-closed", rows)];
    }
    let mut out = Vec::new();
    let steps = now.person.is_none() || ui.just_done;
    if steps {
        let leaves = [note(t, LEAVES, phone).key("kept"), note(t, WHOLE, phone).key("whole")];
        out.push(col().key("crew-your-phone-leaves").w_full().pb(16.0).gap(8.0).children(leaves));
        out.push(phone_steps::make(s, t, phone));
        out.push(phone_steps::paste(s, t, now, phone));
    }
    if now.person.is_none() {
        out.push(phone_steps::hello(s, t, now, phone));
        return out;
    }
    out.push(connected(s, t, now, phone));
    if !steps && ui.wants_key() && s.phone_may_connect() {
        let field = phone_steps::field(s, t, now, phone, false).padding(14.0);
        out.push(section(t, phone, "Paste a new key", None, "Send BotFather /token and it gives you one.", card(t, "crew-your-phone-new-key", vec![field])));
    }
    out
}

/// Who is connected or what is wrong, the buttons, and the one switch.
fn connected(s: &State, t: &'static Tokens, now: &CrewMessenger, phone: bool) -> El {
    let c = &t.colors;
    let ui = &s.crew_ui.phone;
    let since = now.since.map(|since| clock(since as i64));
    let (glyph, ink, says) = match messenger::broken(now, since.as_deref()) {
        Some(why) => (&i::ALERT_TRIANGLE, c.warning, why),
        None => (&i::CIRCLE_CHECK, c.success, format!("Connected with {}", now.person.as_ref().map(messenger::who).unwrap_or_default())),
    };
    let off = ui.asked().is_some() || !s.phone_may_connect();
    let action = match now.state {
        CrewMessengerState::Elsewhere => Some(phone_steps::use_it_here(s, t, phone)),
        CrewMessengerState::Blocked | CrewMessengerState::Unknown => {
            let again = button(t, "crew-your-phone-again", "Try again", ButtonVariant::Secondary, off, phone);
            Some(pressed(again, off, State::phone_connect_again))
        }
        _ => None,
    };
    let says = text(says).key("crew-your-phone-state").role("status").font(words(phone, 500.0)).color(c.foreground).wrap();
    let head = row()
        .key("head")
        .w_full()
        .min_h(52.0)
        .px(14.0)
        .py(10.0)
        .gap(10.0)
        .items_center()
        .child(icon(glyph, 16.0).color(ink).shrink_by(0.0).a11y_hidden())
        .child(says.grow(1.0).min_w(0.0))
        .children(action);
    let rows = vec![head, ends(s, t, now, phone), switch(s, t, phone)];
    let name = s.crew.members.first().map_or("Mia", |member| member.name.as_str());
    let how = format!("In Telegram, write to {}. Begin with a name, like this: {name}, what came in today?", messenger::contact(now));
    let title = if ui.just_done { "3. Say hello" } else { "Telegram" };
    let key = if ui.just_done { phone_steps::HELLO } else { "crew-your-phone-telegram" };
    section(t, phone, title, None, &how, card(t, "crew-your-phone-connected", rows)).key(key)
}

/// **That's not me** and **Disconnect**. What came of a press stands in the place of the line under
/// them, unless the field for a key is there to say it.
fn ends(s: &State, t: &'static Tokens, now: &CrewMessenger, phone: bool) -> El {
    let ui = &s.crew_ui.phone;
    let off = ui.asked().is_some() || !s.phone_may_end();
    let not_me = now.person.is_some().then(|| {
        let out = button(t, "crew-your-phone-not-me", "That's not me", ButtonVariant::Secondary, off, phone);
        pressed(out, off, |s| s.phone_disconnect(PhoneCall::NotMe))
    });
    let end = button(t, "crew-your-phone-disconnect", "Disconnect", ButtonVariant::Outline, off, phone);
    let end = pressed(end, off, |s| s.crew_ui.phone.asking = true);
    // The page asks for something that this device may not do.
    let stuck = !matches!(now.state, CrewMessengerState::On | CrewMessengerState::NoLine | CrewMessengerState::TurnedOff)
        && now.person.is_some()
        && !s.phone_may_connect();
    let under = match ui.trouble.filter(|_| !ui.wants_key()) {
        Some(why) => error(t, why.words(), phone),
        None if !s.phone_may_end() => quiet(t, phone, LOOKS).wrap(),
        None if stuck => quiet(t, phone, Trouble::MayNot.words()).wrap(),
        None => quiet(t, phone, LOST).wrap(),
    };
    col()
        .key("ends")
        .w_full()
        .px(14.0)
        .py(12.0)
        .gap(8.0)
        .items_start()
        .child(row().key("buttons").gap(8.0).flex_wrap().children(not_me).child(end))
        .child(under.w_full())
}

/// The one switch, and what goes there while it is on.
fn switch(s: &State, t: &'static Tokens, phone: bool) -> El {
    let ui = &s.crew_ui.phone;
    let on = ui.tells();
    // A device that may not approve can make it quiet, and not more.
    let off = ui.asked().is_some() || !s.phone_may_end() || !on && !s.phone_may_connect();
    let toggle = Switch::new(on)
        .size(if phone { SwitchSize::Default } else { SwitchSize::Sm })
        .label(TELLS)
        .disabled(off)
        .build(t)
        .key("crew-your-phone-tells")
        .shrink_by(0.0);
    let says = text(TELLS).font(words(phone, 400.0)).color(t.colors.foreground).wrap().grow(1.0).min_w(0.0);
    let line = row()
        .key("line")
        .w_full()
        .min_h(if phone { 52.0 } else { 44.0 })
        .px(14.0)
        .py(10.0)
        .gap(12.0)
        .items_center()
        .child(says)
        .child(pressed(toggle, off, move |s| s.phone_set_tells(!on)));
    let whole = quiet(t, phone, WHOLE).wrap().w_full();
    col().key("tells").w_full().child(line).child(col().key("whole").w_full().px(14.0).pb(12.0).child(whole))
}

fn question(t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    ConfirmDialog::new("crew-your-phone-ask", "Disconnect Telegram?", ENDS)
        .variant(ConfirmVariant::Danger)
        .confirm_label("Disconnect")
        .phone(phone)
        .open(true)
        .on_cancel(|s: &mut State| s.crew_ui.phone.asking = false)
        .on_confirm(|s: &mut State| s.phone_disconnect(PhoneCall::Disconnect))
        .build(t, layer);
}

/// Today's line about a connection that stopped, with the way to this page.
pub(super) fn today_line(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let says = s.phone_line_today().filter(|_| !super::computers::is_off(s))?;
    let fix = button(t, "crew-today-phone-fix", "Fix", ButtonVariant::Secondary, false, phone).on_press(|s: &mut State| s.open_crew_phone());
    let hide = button(t, "crew-today-phone-hide", "Hide", ButtonVariant::Ghost, false, phone).on_press(|s: &mut State| s.put_phone_line_away());
    let action = Some(row().key("answers").gap(8.0).items_center().child(fix).child(hide));
    let key = "crew-today-phone";
    Some(if phone { touch_notice(t, key, Tone::Warning, says, action) } else { toned_notice_with(t, key, Tone::Warning, says, action) })
}
