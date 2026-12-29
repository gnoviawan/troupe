//! A skill, or a change of one, that a teammate suggests: a card under their answer in every kind of
//! chat, and a row on Today. "Check it" opens the sheet, where it is kept or not. Once it is answered
//! the row says so in its place for as long as the page is open. The next time only what was kept has
//! a quiet line.

use model::crew_learned::offered_words;
use model::crew_rooms::Turn;
use model::crew_skills::Skills;
use rune::{El, col, icon, row};
use theme::Tokens;
use theme::icons as i;
use troupe_protocol::ws::{CrewSkillOffer, CrewSkillOfferState as Is};

use super::about::when_line;
use super::member_view;
use super::offer_rows::{self, Offered};
use super::remembered::{mark, with, words};
use super::skill_form::Over;
use super::skill_words;
use super::talk::Look;
use crate::{Route, State};

/// A suggestion that waited while a page was open.
struct Waited {
    id: String,
    /// It changes a skill. One that was kept has a skill in any case.
    changes: bool,
    /// How high its row was.
    height: f32,
}

/// In the order they came to the page.
#[derive(Default)]
struct Kept(Vec<Waited>);

impl Kept {
    /// Take in what waits `here`, and let go of what is not here any more.
    fn follow(&mut self, list: &Skills, here: impl Fn(&CrewSkillOffer) -> bool) {
        for (_, offer) in list.offers().filter(|(_, offer)| offer.state == Is::Open && here(offer)) {
            self.take_in(&offer.id, offer.skill_id.is_some());
        }
        self.0.retain(|kept| list.offers().any(|(_, offer)| offer.id == kept.id && here(offer)));
    }

    fn take_in(&mut self, id: &str, changes: bool) -> &mut Waited {
        let known = self.0.iter().position(|kept| kept.id == id);
        let at = known.unwrap_or_else(|| {
            self.0.push(Waited { id: id.to_owned(), changes, height: 0.0 });
            self.0.len() - 1
        });
        &mut self.0[at]
    }

    fn get(&self, id: &str) -> Option<&Waited> {
        self.0.iter().find(|kept| kept.id == id)
    }

    /// Whether there is something to say of it on this page.
    fn shows(&self, offer: &CrewSkillOffer) -> bool {
        offer.state == Is::Open || self.get(&offer.id).is_some()
    }

    /// Those that were here stay where they are, and new ones come after them.
    fn in_order(&self, offers: &mut [(&str, &CrewSkillOffer)]) {
        offers.sort_by_key(|(_, offer)| self.0.iter().position(|kept| kept.id == offer.id).unwrap_or(usize::MAX));
    }
}

#[derive(Default)]
pub(crate) struct OffersUi {
    talk: Kept,
    today: Kept,
}

fn chat_of(offer: &CrewSkillOffer) -> Option<&str> {
    offer.from.chat_id.as_deref()
}

impl State {
    pub(crate) fn crew_skill_offers_tick(&mut self) {
        let chats: Vec<String> = self.crew_ui.skills.list.offers().filter_map(|(_, offer)| chat_of(offer)).map(str::to_owned).collect();
        let shown: Vec<String> = chats.into_iter().filter(|chat| self.answers_on_screen(chat)).collect();
        let today = self.on_today();
        let ui = &mut self.crew_ui.skills;
        ui.offers.talk.follow(&ui.list, |offer| chat_of(offer).is_some_and(|chat| shown.iter().any(|shown| shown == chat)));
        ui.offers.today.follow(&ui.list, |_| today);
    }

    /// Whether a turn of a group has a suggestion to show: then it has a place of its own there.
    pub(super) fn turn_offers_skill(&self, turn: &Turn) -> bool {
        let chat = turn.chat_id.as_deref().zip(turn.chat_turn_id.as_deref());
        chat.is_some_and(|(chat, own)| !told(self, chat, own, |_| true).is_empty())
    }
}

/// What that turn suggested and there is something to say of.
fn told<'a>(s: &'a State, chat: &str, turn: &str, placed: impl Fn(&str) -> bool) -> Vec<(&'a str, &'a CrewSkillOffer)> {
    let ui = &s.crew_ui.skills;
    let mut offers = ui.list.offers_of(chat, turn, placed);
    offers.retain(|(_, offer)| offer.state == Is::Kept || ui.offers.talk.shows(offer));
    ui.offers.talk.in_order(&mut offers);
    offers
}

/// What a row says under its title.
fn said(s: &State, member: &str, offer: &CrewSkillOffer) -> String {
    // The group it came from can be gone by now, and then it is off from the start.
    let off = || offer.skill_id.as_deref().and_then(|id| s.crew_ui.skills.list.skill(member, id)).is_some_and(|skill| !skill.on);
    match offer.state {
        Is::Open => with(offered_words(offer).unwrap_or_else(|| when_line(&offer.text.when)), skill_words::only_there(s, offer).as_deref()),
        Is::Kept if off() => "You kept this skill. It is switched off.".to_owned(),
        Is::Kept => "You kept this skill.".to_owned(),
        Is::Refused => "You said no to this.".to_owned(),
        Is::Gone => "This suggestion isn't open any more.".to_owned(),
    }
}

/// To answer while it waits, then to see the skill. None on a device that may only look, and in a
/// chat's own window, which has no sheets of the crew.
fn button(s: &State, look: Look, over: &Over, member: &str, offer: &CrewSkillOffer) -> Option<El> {
    let waits = offer.state == Is::Open;
    if matches!(s.route, Route::ThreadWindow(_)) || waits && s.skills_locked() {
        return None;
    }
    let (over, member) = (over.clone(), member.to_owned());
    if waits {
        let id = offer.id.clone();
        let out = offer_rows::button(look, true, &offer.text.name, format!("crew-talk-skill-check-{id}"));
        return Some(out.on_press(move |s: &mut State| s.open_skill_offer_over(over.clone(), &member, &id)));
    }
    let skill = offer.skill_id.as_deref().filter(|_| offer.state == Is::Kept)?;
    let skill = s.crew_ui.skills.list.skill(&member, skill)?;
    let out = offer_rows::button(look, false, &skill.name, format!("crew-talk-skill-open-{}", offer.id));
    let id = skill.id.clone();
    Some(out.on_press(move |s: &mut State| s.open_skill_over(over.clone(), &member, &id)))
}

fn glyph(t: &Tokens) -> El {
    icon(&i::SPARKLES, 16.0).color(t.colors.muted_foreground).a11y_hidden()
}

/// What the turn with the chat's own id `turn` suggested, for under its answer.
pub(super) fn under(s: &State, look: Look, chat: &str, turn: &str, placed: impl Fn(&str) -> bool) -> Option<El> {
    let offers = told(s, chat, turn, placed);
    let ui = &s.crew_ui.skills.offers.talk;
    let key = format!("crew-talk-skills-{chat}-{turn}");
    let over = Over::Chat(chat.to_owned());
    if offers.is_empty() {
        return None;
    }
    if !offers.iter().any(|(_, offer)| ui.shows(offer)) {
        return Some(col().key(key).w_full().children(offers.iter().map(|(member, offer)| line(s, look, &over, member, offer)).collect::<Vec<_>>()));
    }
    let rows = offers.iter().map(|(member, offer)| {
        let offered = offered(s, look, &over, member, offer, ui, "crew-talk-skill");
        let out = offer_rows::in_card(look, glyph(look.t), offered);
        measured(out, offer, |ui| &mut ui.talk)
    });
    Some(offer_rows::card(look, key, "Suggested skills", rows.collect()))
}

fn offered(s: &State, look: Look, over: &Over, member: &str, offer: &CrewSkillOffer, kept: &Kept, key: &str) -> Offered {
    let waits = offer.state == Is::Open;
    let was = kept.get(&offer.id);
    let changes = was.map_or(offer.skill_id.is_some(), |was| was.changes);
    let name = s.crew_name(member);
    Offered {
        key: format!("{key}-{}", offer.id),
        title: if changes { format!("{name} wants to change a skill") } else { format!("{name} suggests a skill") },
        said: vec![offer.text.name.clone(), said(s, member, offer)],
        waits,
        height: was.filter(|_| !waits).map_or(0.0, |was| was.height),
        press: button(s, look, over, member, offer),
    }
}

/// A row that waits tells how high it is. It tells so once, at its first drawing, which can be before
/// the tick that takes it in.
fn measured(out: El, offer: &CrewSkillOffer, kept: fn(&mut OffersUi) -> &mut Kept) -> El {
    if offer.state != Is::Open {
        return out;
    }
    let (id, changes) = (offer.id.clone(), offer.skill_id.is_some());
    out.on_layout_tx(move |s: &mut State, [_, _, _, h], tx| {
        kept(&mut s.crew_ui.skills.offers).take_in(&id, changes).height = h;
        tx.live_only();
    })
}

/// A suggestion that was kept some time ago.
fn line(s: &State, look: Look, over: &Over, member: &str, offer: &CrewSkillOffer) -> El {
    let said = words(look, format!("You kept \u{201c}{}\u{201d}.", offer.text.name));
    let out = row().key(format!("crew-talk-skill-line-{}", offer.id)).w_full().gap(2.0).items_start();
    out.child(mark(look, &i::SPARKLES)).child(said).children(button(s, look, over, member, offer))
}

/// The suggestions on Today, after those of routines. None while there are none.
pub(super) fn section(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let look = Look::new(t, phone);
    let ui = &s.crew_ui.skills;
    let mut offers: Vec<_> = ui.list.offers().collect();
    offers.retain(|(_, offer)| ui.offers.today.shows(offer));
    ui.offers.today.in_order(&mut offers);
    let rows: Vec<El> = offers
        .into_iter()
        .filter_map(|(member, offer)| {
            let m = s.crew.members.iter().find(|m| m.id == member)?;
            let offered = offered(s, look, &Over::Today, member, offer, &ui.offers.today, "crew-today-skill");
            let face = member_view::avatar(s, m, if phone { 28.0 } else { 24.0 }, ui::crew_face::Motion::Still);
            Some(measured(offer_rows::on_today(look, face, offered), offer, |ui| &mut ui.today))
        })
        .collect();
    let out = col().key("crew-today-skills").role("region").label("Skills your crew suggests");
    (!rows.is_empty()).then(|| out.w_full().gap(8.0).children(rows))
}
