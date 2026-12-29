//! "Learned: “Monthly invoices”", with Undo: what a teammate wrote down during a turn of how the
//! person wants something done, under what they said. The words are `model::crew_learned`'s.

use std::collections::{BTreeMap, BTreeSet};

use model::crew_learned::{self as learned, More};
use model::crew_rooms::Turn;
use rune::{El, col, row, text};
use serde_json::json;
use theme::icons as i;
use troupe_protocol::ws::{CrewSkill, CrewSkillChange, CrewSkillChangeKind as Kind, CrewSkillRefusal, CrewSkillUndoPayload, WsError};
use ui::{Button, ButtonSize, ButtonVariant};

use super::form_rows::pressed;
use super::remembered::{INDENT, arrow, kept_words, mark, side, with, words};
use super::skill_calls::{SkillCall, refused};
use super::skill_form::Over;
use super::talk::Look;
use crate::{Route, State};

#[derive(Default)]
pub(crate) struct LearnedUi {
    /// The changes the host was asked to turn round, until it answers.
    asked: BTreeSet<String>,
    /// The changes it could not turn round because the skill is another one since, by the `rev` they
    /// had then.
    since: BTreeMap<String, u64>,
    /// Those that were taken back here, and put in place again.
    again: BTreeSet<String>,
}

impl LearnedUi {
    /// The link was replaced. What was asked settles as `closed`.
    pub fn relink(&mut self) {
        self.asked.clear();
    }
}

impl State {
    /// Whether a turn of a group taught somebody something: then it has a place of its own there.
    pub(super) fn turn_learned(&self, turn: &Turn) -> bool {
        let chat = turn.chat_id.as_deref().zip(turn.chat_turn_id.as_deref());
        chat.is_some_and(|(chat, own)| self.crew_ui.skills.list.changes_of(chat, own, |_| true).into_iter().any(learned::is_told))
    }

    /// Undo, and Undo of that.
    fn turn_skill_round(&mut self, id: &str) {
        let ui = &mut self.crew_ui.skills;
        let Some(undone) = ui.list.change(id).map(|change| !change.undone) else { return };
        if !ui.learned.asked.insert(id.to_owned()) {
            return;
        }
        let payload = json!(CrewSkillUndoPayload { change_id: id.to_owned(), undone });
        self.send_skill("crew_skill_undo", payload, crate::ids::uuid(), SkillCall::TurnRound(id.to_owned()));
    }

    pub(super) fn skill_turned_round(&mut self, id: String, result: Result<CrewSkillChange, WsError>) {
        let ui = &mut self.crew_ui.skills;
        ui.learned.asked.remove(&id);
        let known = ui.list.change(&id).map(|change| (change.rev, change.member_id.clone()));
        match result {
            // The skill itself comes with the next list.
            Ok(change) => {
                if change.undone {
                    ui.learned.again.remove(&id);
                } else {
                    ui.learned.again.insert(id);
                }
                ui.list.put_change(change);
            }
            Err(error) => {
                log::warn!("[crew.skills] change {id} refused: {}", error.code);
                let (rev, member) = known.unwrap_or_default();
                if refused(&error).is_some_and(|refused| refused.reason == CrewSkillRefusal::ChangedSince) {
                    ui.learned.since.insert(id, rev);
                    return;
                }
                let why = self.skill_fault(&member, "", &error).words;
                self.toast_error("Could not undo it", &why);
            }
        }
    }
}

/// What the turn with the chat's own id `turn` taught the teammate, a line for each. None when it
/// taught nothing.
pub(super) fn under(s: &State, look: Look, chat: &str, turn: &str, placed: impl Fn(&str) -> bool) -> Option<El> {
    let changes = s.crew_ui.skills.list.changes_of(chat, turn, placed);
    let lines: Vec<El> = changes.into_iter().filter(|change| learned::is_told(change)).map(|change| line(s, look, chat, change)).collect();
    (!lines.is_empty()).then(|| col().key(format!("crew-learned-{chat}-{turn}")).w_full().children(lines))
}

fn line(s: &State, look: Look, chat: &str, change: &CrewSkillChange) -> El {
    let ui = &s.crew_ui.skills;
    let skill = ui.list.skill(&change.member_id, &change.skill_id);
    let key = format!("crew-learned-one-{}", change.id);
    let out = col().key(key.clone()).w_full();
    let line = row().w_full().gap(2.0).items_start().child(mark(look, &i::SPARKLES));
    let open = || open(s, look, chat, change, skill);
    // The answer to a press on Undo that came too late. A skill that is gone was not changed.
    if skill.is_some() && ui.learned.since.get(&change.id) == Some(&change.rev) {
        let said = format!("\u{201c}{}\u{201d} was changed since.", change.name);
        return out.child(line.child(words(look, said)).children(open()));
    }
    let since = skill.is_some() && ui.list.changed_since(change);
    let said = learned::line_words(change, ui.learned.again.contains(&change.id));
    // A new skill that was taken back counts nowhere.
    let kept = skill.filter(|_| !change.undone || change.kind == Kind::Changed).and_then(|skill| skill.only_in.as_ref());
    let kept = kept.and_then(|group| kept_words(s, std::slice::from_ref(group)));
    let said = with(with(said, kept.as_deref()), since.then_some("changed since"));
    let line = line.child(words(look, said)).children(if since { open() } else { undo(s, look, change) });
    let more = learned::more(change);
    if more.is_empty() {
        let open = if change.undone || since { None } else { open() };
        return out.child(line.children(open));
    }
    let opened = s.session.chat.reader.is_tool_open(&key);
    let line = line.child(arrow(look, "What it says", key, opened));
    out.child(line).children(opened.then(|| all_of(look, more, if since { None } else { open() })))
}

fn undo(s: &State, look: Look, change: &CrewSkillChange) -> Option<El> {
    if !change.can_undo || s.skills_locked() {
        return None;
    }
    let waits = s.crew_ui.skills.learned.asked.contains(&change.id);
    let id = change.id.clone();
    let button = button(look, "Undo").disabled(waits).build(look.t).label(format!("Undo. {}", learned::line_words(change, false)));
    let button = button.min_h(side(look)).shrink_by(0.0).key(format!("crew-learned-undo-{id}"));
    Some(pressed(button, waits, move |s| s.turn_skill_round(&id)))
}

fn button(look: Look, words: &str) -> Button {
    Button::new(words).variant(ButtonVariant::Ghost).size(if look.phone { ButtonSize::Touch } else { ButtonSize::Xs })
}

/// The way to the skill. None once it is gone, and in a chat's own window, which has no sheets of the
/// crew.
fn open(s: &State, look: Look, chat: &str, change: &CrewSkillChange, skill: Option<&CrewSkill>) -> Option<El> {
    let skill = skill.filter(|_| !matches!(s.route, Route::ThreadWindow(_)))?;
    let (chat, member, id) = (chat.to_owned(), change.member_id.clone(), skill.id.clone());
    let button = button(look, "Open").build(look.t).label(format!("Open: {}", skill.name));
    let button = button.min_h(side(look)).shrink_by(0.0).key(format!("crew-learned-open-{}", change.id));
    Some(button.on_press(move |s: &mut State| s.open_skill_over(Over::Chat(chat.clone()), &member, &id)))
}

/// What the line leaves out, and the way to all of the skill.
fn all_of(look: Look, more: More, open: Option<El>) -> El {
    let c = &look.t.colors;
    let quiet = |words: String| text(words).font(look.small(400.0)).color(c.muted_foreground).wrap_anywhere();
    let step = |line: String| {
        let words = text(line).font(look.small(400.0)).color(c.secondary_foreground).wrap_anywhere().grow(1.0).min_w(0.0);
        row().role("listitem").w_full().gap(8.0).items_start().child(quiet("\u{2022}".to_owned()).shrink_by(0.0).a11y_hidden()).child(words)
    };
    let steps = (!more.lines.is_empty()).then(|| {
        col().key("lines").role("list").label("What it says").w_full().gap(4.0).children(more.lines.into_iter().map(step).collect::<Vec<_>>())
    });
    col()
        .key("more")
        .w_full()
        .pl(INDENT)
        .pb(4.0)
        .gap(6.0)
        .children(steps)
        .children(more.went.into_iter().map(quiet).collect::<Vec<_>>())
        .children(more.because.map(quiet))
        .children(open.map(|open| row().w_full().child(super::talk::flush(open, look.phone))))
}
