//! The emoji that teammates put on a message of the person instead of an answer: small pills over the
//! lower edge of its bubble, in the room that is there between two rows, so that nothing moves when one
//! comes. The same emoji of two is one pill with the count.

use model::crew_hearing::reacted_words;
use model::crew_rooms::{Message, Reaction};
use rune::{El, el, row, text};
use ui::base::diff_stat_counts::tabular;
use ui::base::emoji;
use ui::type_::sans;

use super::super::talk::{Look, Pills};
use super::Page;
use crate::State;

/// The height of a pill, the line around it in the colour of the page, and the space beside what is in
/// it.
const HIGH: f32 = 22.0;
const RING: f32 = 2.0;
const BESIDE: f32 = 7.0;
const GAP: f32 = 4.0;
/// How far the pills go out under the bubble, and how far in they stand from its right side.
const OUT: f32 = 12.0;
const IN: f32 = 10.0;
/// What a finger has of it.
const TOUCH: f32 = 44.0;

/// The pills on `message`. None when nobody reacted.
pub(super) fn on(p: &Page, message: &Message) -> Option<Pills> {
    let reactions = p.room.room.reactions(&message.id);
    if reactions.is_empty() {
        return None;
    }
    let key = format!("crew-reactions-{}", message.id);
    if !reactions.iter().all(|reaction| draws(p.s, &reaction.emoji)) {
        // An empty box says nothing. The message still says it to who hears it read.
        let words = reactions.iter().map(reacted_words).collect::<Vec<_>>().join(". ");
        return Some(Pills { drawn: el().key(key).size(1.0, 1.0).role("note").label(words).pin(None, None, Some(0.0), Some(0.0)), wide: 0.0 });
    }
    let look = p.look();
    let wide = reactions.iter().map(|reaction| wide(look, reaction)).sum::<f32>() + GAP * (reactions.len() - 1) as f32;
    let pills = reactions.iter().enumerate().map(|(nth, reaction)| pill(look, reaction).key(format!("{key}-{nth}")));
    let over = if look.phone { (TOUCH - HIGH) / 2.0 } else { RING };
    let drawn = row().key(key.clone()).items_center().children(pills).pin(None, None, Some(IN - RING), Some(-OUT - over));
    Some(Pills { drawn, wide: wide + IN })
}

/// Whether this computer draws `sign`. Reading a font takes long, so it is asked once.
fn draws(s: &State, sign: &str) -> bool {
    let mut known = s.crew_ui.talk.draws.borrow_mut();
    if let Some(draws) = known.get(sign) {
        return *draws;
    }
    *known.entry(sign.to_owned()).or_insert_with(|| emoji::can_draw(&[sign]))
}

fn sign_font() -> rune::TextStyle {
    sans(13.0, 400.0, 18.0)
}

fn count_font(look: Look) -> rune::TextStyle {
    tabular(sans(if look.phone { 13.0 } else { 12.0 }, 500.0, 18.0))
}

fn count(reaction: &Reaction<'_>) -> Option<String> {
    (reaction.names.len() > 1).then(|| reaction.names.len().to_string())
}

fn wide(look: Look, reaction: &Reaction<'_>) -> f32 {
    let count = count(reaction).map_or(0.0, |count| GAP + rune::text::advance(&count, count_font(look)));
    rune::text::advance(&reaction.emoji, sign_font()) + count + 2.0 * BESIDE
}

fn pill(look: Look, reaction: &Reaction<'_>) -> El {
    let c = &look.t.colors;
    let words = reacted_words(reaction);
    let sign = text(reaction.emoji.clone()).key("sign").font(sign_font()).color(c.foreground).single_line().shrink_by(0.0).a11y_hidden();
    let count = count(reaction).map(|count| text(count).key("count").font(count_font(look)).color(c.muted_foreground).single_line().a11y_hidden());
    let drawn = row()
        .h(HIGH + 2.0 * RING)
        .px(BESIDE + RING)
        .gap(GAP)
        .items_center()
        .shrink_by(0.0)
        .radius(HIGH / 2.0 + RING)
        .border(RING, c.background)
        .fill(c.muted)
        .child(sign)
        .children(count);
    if !look.phone {
        return drawn.role("note").label(words.clone()).help(words);
    }
    row().h(TOUCH).items_center().shrink_by(0.0).role("button").label(words.clone()).child(drawn).on_press(move |s: &mut State| {
        s.toasts.push(s.now, ui::overlay::ToastKind::Message, &words, None);
    })
}

#[cfg(test)]
#[path = "reactions_tests.rs"]
mod tests;
