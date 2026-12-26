//! "You said yes 5 times to …" on Today (mockup 73), under the crew's ideas. The line over the
//! buttons says exactly what a yes covers, because the rule lets through more than those five.
//! State and commands are in `offers`.

use model::crew::CrewMemberView;
use rune::{El, col, row, text};
use theme::Tokens;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::member_view;
use super::offers::{Answer, OfferRow, Stand};
use crate::State;

/// The group, or None while nothing is offered.
pub(super) fn section(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let rows: Vec<El> = s
        .crew_ui
        .offers
        .rows
        .iter()
        .filter_map(|row| {
            let m = s.crew.members.iter().find(|m| m.id == row.offer.member_id)?;
            Some(offer_row(s, t, row, m, phone))
        })
        .collect();
    if rows.is_empty() {
        return None;
    }
    Some(
        col()
            .key("crew-offers")
            .role("region")
            .label("What your crew could do on its own")
            .w_full()
            .gap(8.0)
            .children(rows)
            .on_any_press(|s: &mut State, _, p, tx| {
                let inside = (0.0..=p.w).contains(&p.x) && (0.0..=p.h).contains(&p.y);
                s.crew_ui.offers.places.press(p.touch(), inside, tx.clock());
                tx.live_only();
            }),
    )
}

/// The question, or what became of it in the same place.
fn offer_row(s: &State, t: &'static Tokens, offered: &OfferRow, m: &CrewMemberView, phone: bool) -> El {
    let c = &t.colors;
    let (offer, name) = (&offered.offer, &m.name);
    let id = &offer.id;
    let open = matches!(offered.stand, Stand::Open { .. } | Stand::Sending(..));
    // Someone said yes elsewhere, or a yes the link lost arrived after all.
    let allowed = match offered.stand {
        Stand::Allowed => true,
        Stand::Gone => offer.is_allowed(&s.crew_ui.approval_settings.rules),
        _ => false,
    };
    let said = match &offered.stand {
        Stand::Open { .. } | Stand::Sending(..) => offer.question(name),
        Stand::Allowed => format!("Done. You can stop this in About {name}."),
        Stand::Asking if m.just_does_it() => {
            format!("With \"Just do it\" on, {name} asks only in groups that ask first.")
        }
        Stand::Asking => format!("{name} goes on asking."),
        Stand::Gone if allowed => {
            format!("{name} does this without asking now. You can stop it in About {name}.")
        }
        Stand::Gone => "This question isn't open any more.".to_owned(),
    };
    let small = |words: String| {
        text(words)
            .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, if phone { 20.0 } else { 16.0 }))
            .color(c.muted_foreground)
            .wrap_anywhere()
            .pt(2.0)
    };
    let title = text(said)
        .key(format!("crew-offer-title-{id}"))
        .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0))
        .color(if open { c.foreground } else { c.secondary_foreground })
        .wrap_anywhere();
    let mut words = col()
        .key("words")
        .grow(1.0)
        .min_w(0.0)
        .child(if open { title } else { title.role("status") });
    if open {
        words = words.child(small(offer.covers(name)).key(format!("crew-offer-covers-{id}")));
        let locked = s.may_not_approve();
        words = words.children(locked.map(|why| small(why.to_owned()).key(format!("crew-offer-readonly-{id}"))));
    }
    if let Stand::Open { error: Some(why), .. } = &offered.stand {
        words = words.child(
            text(why.clone())
                .key(format!("crew-offer-error-{id}"))
                .role("alert")
                .font(sans(if phone { 13.0 } else { 12.0 }, 400.0, 18.0))
                .color(c.destructive)
                .wrap_anywhere()
                .pt(4.0),
        );
    }
    let buttons = if open { answers(s, t, offered, phone) } else { allowed.then(|| about(t, id, m, phone)) };
    // An answered row is as high as the question was, so nothing under it moves.
    let height = s.crew_ui.offers.places.height(id).filter(|_| !open).unwrap_or(0.0).max(52.0);
    let row_id = id.clone();
    let out = if phone { col().px(12.0).py(12.0).gap(12.0) } else { row().pl(12.0).pr(10.0).py(10.0).gap(12.0).items_center() };
    let out = out
        .key(format!("crew-offer-{id}"))
        .role("group")
        .label(offer.question(name))
        .w_full()
        .min_h(height)
        .radius(10.0)
        .fill(c.card)
        // The design's stronger edge tells the question from the ideas over it.
        .border(1.0, c.field_border)
        .on_layout_tx(move |s: &mut State, [_, y, _, h], tx| {
            s.crew_ui.offers.places.row_at(&row_id, y, h, tx.clock());
            tx.live_only();
        });
    let face = member_view::avatar(s, m, if phone { 28.0 } else { 24.0 }, ui::crew_face::Motion::Still);
    if phone {
        let head = row().w_full().gap(12.0).items_start().child(face).child(words);
        return out.child(head).children(buttons);
    }
    out.child(face).child(words).children(buttons)
}

/// Yes and Keep asking. A device that may not approve has only the second.
fn answers(s: &State, t: &'static Tokens, offered: &OfferRow, phone: bool) -> Option<El> {
    if s.ideas_locked() {
        return None;
    }
    let id = &offered.offer.id;
    let sending = match offered.stand {
        Stand::Sending(answer, _) => Some(answer),
        _ => None,
    };
    let button = |answer: Answer, label: &'static str, slug: &str, variant: ButtonVariant| {
        let press = id.clone();
        let out = Button::new(if sending == Some(answer) { "Saving…" } else { label })
            .variant(variant)
            .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
            .disabled(sending.is_some())
            .build(t)
            .key(format!("crew-offer-{slug}-{id}"))
            .on_press(move |s: &mut State, tx: &mut rune::Tx| s.press_offer(&press, answer, tx));
        // A finger on a desktop window needs the same room as on a phone.
        if ui::pointer::coarse() { out.min_h(44.0) } else { out }
    };
    let yes = s.may_not_approve().is_none().then(|| button(Answer::Accept, "Yes, on its own", "yes", ButtonVariant::Secondary));
    let keep = button(Answer::KeepAsking, "Keep asking", "keep", ButtonVariant::Ghost);
    if phone {
        return Some(row().w_full().gap(8.0).items_center().children(yes.map(|yes| yes.grow(1.0))).child(keep));
    }
    Some(row().gap(8.0).items_center().shrink_by(0.0).children(yes).child(keep))
}

fn about(t: &'static Tokens, id: &str, m: &CrewMemberView, phone: bool) -> El {
    let member = m.id.clone();
    Button::new(format!("About {}", m.name))
        .variant(ButtonVariant::Ghost)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
        .build(t)
        .key(format!("crew-offer-about-{id}"))
        .on_press(move |s: &mut State| s.open_member_initiative(&member))
}
