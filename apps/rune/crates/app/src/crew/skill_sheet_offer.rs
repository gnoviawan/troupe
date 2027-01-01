//! What the sheet of a skill says about a suggestion: why the teammate wants it, what would be another
//! line than now, and which of its lines has an address that the person never wrote.

use rune::{El, row, text};
use troupe_protocol::ws::{CrewSkillOffer, CrewSkillOfferState};
use ui::ButtonVariant;

use super::super::skill_form::{Doing, Field, Of};
use super::super::skill_words;
use super::{Page, words_of};

impl Page<'_> {
    /// What a teammate wants to keep: why, and what would be another line than now.
    pub(super) fn offered(&self, offer: &CrewSkillOffer) -> El {
        let mut out = self.part("crew-skill-offer").children(self.origin(&offer.id, &offer.from));
        out = out.children(self.because(offer.because.as_deref()));
        let why = skill_words::why_asked(self.s, &self.m.id, offer).into_iter().enumerate();
        out = out.children(why.map(|(n, why)| self.quiet(why).key(format!("crew-skill-why-{n}"))).collect::<Vec<_>>());
        if offer.skill_id.is_some() {
            let said = |words: String| text(words).font(words_of(self.touch)).color(self.t.colors.foreground).wrap_anywhere();
            out = match (offer.removed.as_slice(), offer.added.as_slice()) {
                ([old], [new]) => out.child(said(format!("\u{201c}{old}\u{201d} becomes \u{201c}{new}\u{201d}"))),
                (old, new) => out
                    .children(old.iter().map(|line| said(format!("Goes: \u{201c}{line}\u{201d}"))))
                    .children(new.iter().map(|line| said(format!("New: \u{201c}{line}\u{201d}")))),
            };
        }
        out
    }

    /// Under a line of a suggestion, for as long as it has an address or a number that the person never
    /// wrote. `line` is what stands in `field`.
    pub(super) fn stranger(&self, field: Field, line: &str) -> Option<El> {
        // Who may only look cannot keep it.
        let words = if self.locked { "This address or number is not from you." } else { "This address or number is not from you. Check it before you keep it." };
        let out = || self.quiet(words).color(self.t.colors.warning).role("status").key(format!("{}-stranger", field.key()));
        self.sheet.strangers.stand_in(line).then(out)
    }

    /// The sheet says that one has to be switched off before this suggestion can be kept.
    pub(super) fn full(&self) -> bool {
        let Of::Offer(id) = &self.sheet.of else { return false };
        let offer = self.s.crew_ui.skills.list.offer(&self.m.id, id);
        offer.is_some_and(|offer| skill_words::cannot_keep(self.s, &self.m.id, offer))
    }

    /// The buttons under the suggestion `id`. `keep` is made of the label it has while nothing is asked.
    pub(super) fn answers(&self, id: &str, keep: impl FnOnce(&'static str) -> El) -> Vec<El> {
        let line = row().w_full().gap(8.0).items_center();
        let offer = self.s.crew_ui.skills.list.offer(&self.m.id, id);
        if !self.sheet.busy() && offer.is_none_or(|offer| offer.state != CrewSkillOfferState::Open) {
            // A refused answer has said it already.
            let said = self.sheet.fault.is_none().then(|| self.quiet("This suggestion isn't open any more.").role("status"));
            return vec![line.children(said)];
        }
        let no = self.button("crew-skill-refuse", "No thanks", ButtonVariant::Ghost, |s| s.answer_skill_offer(false));
        let keep = keep(if self.sheet.doing == Some(Doing::Keep) { "Saving\u{2026}" } else { "Keep it" });
        if self.touch { vec![line.child(keep), no.w_full()] } else { vec![line.justify_end().child(no).child(keep)] }
    }
}
