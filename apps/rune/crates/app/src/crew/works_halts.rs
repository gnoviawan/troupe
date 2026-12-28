//! The foot of a job's card: why it stands still or waits, what a yes to the offer costs, why a press
//! did nothing, and the buttons. Each reason to stand still has buttons of its own, because the
//! person does something else there (`model::crew_works::presses`). The first one goes on.

use model::crew_works::{self as works, Press};
use rune::{El, col, row, text};
use troupe_protocol::ws::{CrewWorkAnswer as Answer, CrewWorkState as Is};
use ui::ButtonVariant;

use super::form_rows::{error, picker};
use super::talk;
use super::works as state;
use super::works_card::{Card, GAP, SIDE};
use crate::{Route, State};

impl Card<'_> {
    /// None when there is nothing to say and nothing to press.
    pub fn foot(&self, why: Option<String>) -> Option<El> {
        let main: Vec<&Press> = self.presses.iter().filter(|press| Some(*press) != self.stop()).collect();
        let trouble = self.trouble.as_deref().map(|words| error(self.look.t, words, self.look.phone).key("trouble"));
        if main.is_empty() && trouble.is_none() && why.is_none() {
            return None;
        }
        let phone = self.look.phone;
        let why = why.map(|why| {
            let words = text(why).key("why").font(self.look.body(400.0)).color(self.look.t.colors.foreground).wrap_anywhere();
            words.role("status")
        });
        let over = works::is_over(self.work);
        let offered = self.work.state == Is::Offered && main.iter().any(|press| press.answer == Answer::GoOn);
        let buttons = main.into_iter().map(|press| {
            let main = matches!(press.answer, Answer::GoOn | Answer::LookNow) && !over;
            self.button(press, if main { ButtonVariant::Secondary } else { ButtonVariant::Ghost })
        });
        let buttons: Vec<El> = if over {
            buttons.map(|button| talk::flush(button, phone)).collect()
        } else if phone {
            buttons.map(|button| button.w_full()).collect()
        } else {
            buttons.collect()
        };
        let stacked = phone && !over;
        let buttons = (!buttons.is_empty()).then(|| {
            let line = if stacked { col().gap(8.0) } else { row().gap(8.0).items_center().flex_wrap() };
            line.key("presses").w_full().children(buttons)
        });
        Some(
            col()
                .key("foot")
                .w_full()
                .px(SIDE)
                .py(if phone { 12.0 } else { 10.0 })
                .gap(GAP)
                .children(why)
                .children(offered.then(|| self.limit()))
                .children(trouble)
                .children(buttons),
        )
    }

    /// "Up to 10 rounds", whose number is a picker, and what a round costs.
    fn limit(&self) -> El {
        let c = &self.look.t.colors;
        let words = |words: String| text(words).font(self.look.small(400.0)).color(c.muted_foreground);
        let rounds = works::rounds(self.s.crew_ui.works.picked(&self.work.id));
        let cost = "Each one uses your plan like a message you send.";
        // A chat's own window has no menus of the crew.
        if matches!(self.s.route, Route::ThreadWindow(_)) {
            return words(format!("Up to {rounds}. {cost}")).key("limit").wrap_anywhere();
        }
        let locked = !self.live || self.s.crew_ui.works.asked(&self.work.id).is_some();
        let open = !locked && self.s.overlays.is_open(state::ROUNDS_MENU);
        let id = self.work.id.clone();
        let key = state::rounds_key(&id);
        let number =
            picker(self.look.t, &key, "How many rounds at most", &rounds, open, locked, self.look.phone, move |s| s.open_work_rounds(&id));
        let number = row().gap(6.0).shrink_by(0.0).items_center().child(words("Up to".to_owned()).single_line()).child(number.shrink_by(0.0));
        let cost = words(cost.to_owned()).wrap_anywhere();
        if self.look.phone {
            col().key("limit").w_full().gap(6.0).child(number).child(cost)
        } else {
            row().key("limit").w_full().gap(GAP).items_center().child(number).child(cost.grow(1.0).min_w(0.0))
        }
    }
}
