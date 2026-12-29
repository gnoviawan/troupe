//! "Give to a teammate…": who else gets a copy of the skill in the sheet, and what came of it for
//! each. It stands in the place of that sheet, and the way back leads to it. The copy is made by the
//! host, so nobody has it here before the host says so.

use std::collections::{BTreeMap, BTreeSet};

use model::crew::CrewMemberView;
use rune::{El, col, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use troupe_protocol::ws::{
    CrewSkill, CrewSkillChange, CrewSkillGift, CrewSkillGiftState, CrewSkillGiven, CrewSkillGivePayload, CrewSkillOnSame, CrewSkillRefusal,
    CrewSkillUndoPayload, WsError,
};
use ui::overlay::{MenuItem, ToastKind};
use ui::{ButtonVariant, git::checkbox};

use super::apps_view::{button, quiet, words};
use super::form_rows::{error, pressed};
use super::initiative_settings::Request;
use super::skill_calls::{MENU, SkillCall, leave, read, refused};
use super::skill_form::{Of, SkillSheet};
use super::skill_sheet::{FOOT, Frame, part};
use crate::State;
use crate::sync::CLOSED;

const FACE: f32 = 28.0;

/// What came of it for one teammate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Came {
    /// They have it, and follow it when it is on. `told` says that a notice of its own named them.
    Has { on: bool, told: bool },
    /// They have another skill with this name, and the person picks.
    Same,
    /// Why they did not get it.
    Not(String),
    /// They are not in the crew any more, and neither is their row.
    Gone,
}

pub(crate) struct Giving {
    /// The sheet of the skill it is about.
    sheet: u64,
    /// Not any more once the page is left while the answer is on its way.
    open: bool,
    pub(super) picked: BTreeSet<String>,
    came: BTreeMap<String, Came>,
    sent: Option<Request>,
    busy: bool,
    fault: Option<String>,
}

/// What the answer is about, also when nobody looks at the page any more.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Gift {
    sheet: u64,
    member: String,
    skill: String,
}

/// A gift that took the place of a skill they had, and the way back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Replaced {
    sheet: u64,
    member: String,
    skill: String,
    on: bool,
    change: String,
    /// The same one after a lost link, so the host does it once.
    command: String,
}

impl Giving {
    fn new(sheet: u64) -> Giving {
        let (picked, came) = (BTreeSet::new(), BTreeMap::new());
        Giving { sheet, open: true, picked, came, sent: None, busy: false, fault: None }
    }

    pub fn busy(&self) -> bool {
        self.busy
    }
}

/// The row of the skill's menu.
pub(super) fn item(s: &State, sheet: &SkillSheet) -> MenuItem {
    let item = MenuItem::new("Give to a teammate\u{2026}");
    let item = if sheet.filled() {
        item.disabled(true).description("Save your changes first")
    } else if s.skill_of(sheet).is_some_and(|skill| skill.only_in.is_some()) {
        item.disabled(true).description("Press \u{201c}Use everywhere\u{201d} first")
    } else {
        item
    };
    item.on_select(|s: &mut State| {
        s.close(MENU);
        s.open_skill_giving();
    })
}

/// "Raka", "Raka and Mia", "Raka, Mia and Leo".
fn listed(names: &[String]) -> String {
    match names {
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
        [] => String::new(),
    }
}

/// Those who have it and were not named yet, and whether it is on.
fn who_has<'a>(came: impl IntoIterator<Item = (&'a String, &'a Came)>) -> Vec<(String, bool)> {
    let has = came.into_iter().filter_map(|(id, came)| match came {
        Came::Has { on, told: false } => Some((id.clone(), *on)),
        Came::Has { .. } | Came::Same | Came::Not(_) | Came::Gone => None,
    });
    has.collect()
}

impl State {
    /// The skill of a sheet, as the list has it.
    fn skill_of(&self, sheet: &SkillSheet) -> Option<&CrewSkill> {
        let Of::Skill(skill) = &sheet.of else { return None };
        self.crew_ui.skills.list.skill(&sheet.member, skill)
    }

    /// "Give to a teammate…" about the skill on screen.
    pub(super) fn open_skill_giving(&mut self) {
        let Some(sheet) = self.shown_skill_sheet().map(|sheet| sheet.id) else { return };
        match &mut self.crew_ui.skill_work.giving {
            Some(giving) if giving.busy && giving.sheet == sheet => giving.open = true,
            giving => *giving = Some(Giving::new(sheet)),
        }
    }

    /// Who the skill on screen is given to, while that is asked.
    fn shown_giving(&self) -> Option<(&SkillSheet, &Giving)> {
        let sheet = self.shown_skill_sheet().filter(|_| !self.skills_locked())?;
        let giving = self.crew_ui.skill_work.giving.as_ref()?;
        (giving.open && giving.sheet == sheet.id).then_some((sheet, giving))
    }

    /// Back to the skill. Whether there was a way back to go.
    pub(super) fn leave_skill_giving(&mut self) -> bool {
        if self.shown_giving().is_none() {
            return false;
        }
        let giving = &mut self.crew_ui.skill_work.giving;
        match giving {
            Some(waits) if waits.busy => waits.open = false,
            _ => *giving = None,
        }
        true
    }

    /// Drops the ticks and the answers of those who were let go while the page is open.
    pub(crate) fn skill_giving_tick(&mut self) {
        let members = &self.crew.members;
        let Some(giving) = self.crew_ui.skill_work.giving.as_mut().filter(|_| self.crew.loaded) else { return };
        let is_here = |id: &String| members.iter().any(|m| m.id == *id);
        giving.picked.retain(is_here);
        giving.came.retain(|id, _| is_here(id));
    }

    /// Gives it to everybody with a tick, or to `one` about whom the person picked.
    pub(super) fn give_skill(&mut self, one: Option<(String, CrewSkillOnSame)>) {
        let Some((sheet, giving)) = self.shown_giving().filter(|(_, giving)| !giving.busy) else { return };
        let Some(skill) = self.skill_of(sheet) else { return };
        let (to, on_same) = match one {
            Some((id, on_same)) => (vec![id], Some(on_same)),
            None => (giving.picked.iter().cloned().collect(), None),
        };
        let gift = Gift { sheet: sheet.id, member: sheet.member.clone(), skill: skill.name.clone() };
        let payload = json!(CrewSkillGivePayload { member_id: sheet.member.clone(), skill_id: skill.id.clone(), to, on_same });
        let Some(giving) = &mut self.crew_ui.skill_work.giving else { return };
        let request = Request::new(payload.clone(), giving.sent.take());
        let command = request.command.clone();
        (giving.sent, giving.busy, giving.fault) = (Some(request), true, None);
        self.send_skill("crew_skill_give", payload, command, SkillCall::Give(gift));
    }

    pub(super) fn skill_given(&mut self, gift: &Gift, result: Result<Option<Value>, WsError>) {
        let shown = self.shown_giving().is_some_and(|(sheet, _)| sheet.id == gift.sheet);
        let giving = &mut self.crew_ui.skill_work.giving;
        if !shown && giving.as_ref().is_some_and(|giving| giving.sheet == gift.sheet) {
            *giving = None;
        }
        match read::<CrewSkillGiven>(result) {
            Ok(CrewSkillGiven { gifts }) => {
                let mut replaced = Vec::new();
                let came: Vec<_> = gifts.into_iter().map(|one| self.what_came(gift, one, &mut replaced)).collect();
                if shown { self.show_given(came) } else { self.tell_given(gift, &came) }
                // The newest notice is the one that shows whole, and these have a button.
                for new in replaced {
                    self.offer_replaced(new);
                }
            }
            Err(error) => {
                log::warn!("[crew.skills] not given: {}", error.code);
                let why = if error.code == "not_implemented" {
                    "Your computer has an older Troupe. Update it to give skills.".to_owned()
                } else {
                    self.skill_fault(&gift.member, "Could not give it.", &error).words
                };
                let giving = self.crew_ui.skill_work.giving.as_mut().filter(|_| shown);
                let Some(giving) = giving else {
                    self.toast_error(&format!("\u{201c}{}\u{201d} was not given", gift.skill), &why);
                    return;
                };
                // The same request goes again under the same id only when nobody knows what became of it.
                let lost = error.code == CLOSED;
                giving.sent = giving.sent.take().filter(|_| lost).map(|sent| Request { lost, ..sent });
                (giving.busy, giving.fault) = (false, Some(why));
            }
        }
    }

    fn what_came(&self, gift: &Gift, came: CrewSkillGift, replaced: &mut Vec<Replaced>) -> (String, Came) {
        let CrewSkillGift { member_id: member, state, on, change_id, reason, .. } = came;
        let is_here = self.crew.members.iter().any(|m| m.id == member);
        if !is_here || reason == Some(CrewSkillRefusal::MemberIsGone) {
            return (member, Came::Gone);
        }
        let came = match state {
            CrewSkillGiftState::Given => {
                let (on, told) = (on.unwrap_or(true), change_id.is_some());
                if let Some(change) = change_id {
                    let (sheet, skill, command) = (gift.sheet, gift.skill.clone(), crate::ids::uuid());
                    replaced.push(Replaced { sheet, member: member.clone(), skill, on, change, command });
                }
                Came::Has { on, told }
            }
            CrewSkillGiftState::SameName => Came::Same,
            CrewSkillGiftState::Refused => Came::Not(self.skill_refusal(&member, reason.unwrap_or(CrewSkillRefusal::Unknown))),
        };
        (member, came)
    }

    /// Says that a skill of theirs gave way, and offers it back.
    pub(super) fn offer_replaced(&mut self, new: Replaced) {
        let title = format!("{} has \u{201c}{}\u{201d} too, in place of the old one.", self.crew_name(&new.member), new.skill);
        let toast = self.toasts.push(self.now, ToastKind::Message, title, (!new.on).then_some("It is switched off."));
        self.toasts.action(toast, "Undo");
        self.crew_ui.skill_work.replaced.push((toast, new));
    }

    /// A notice's button was pressed; it does something here when the notice is one of these.
    pub(crate) fn run_replaced_undo(&mut self, toast: u64) {
        let Some(at) = self.crew_ui.skill_work.replaced.iter().position(|(on, _)| *on == toast) else { return };
        let (_, new) = self.crew_ui.skill_work.replaced.remove(at);
        self.toasts.dismiss(toast);
        let payload = json!(CrewSkillUndoPayload { change_id: new.change.clone(), undone: true });
        self.send_skill("crew_skill_undo", payload, new.command.clone(), SkillCall::Unreplace(new));
    }

    pub(super) fn skill_unreplaced(&mut self, new: Replaced, result: Result<CrewSkillChange, WsError>) {
        let name = self.crew_name(&new.member);
        let title = format!("{name} has the old \u{201c}{}\u{201d} again.", new.skill);
        match result {
            // The skill itself comes with the next list.
            Ok(change) => {
                self.crew_ui.skills.list.put_change(change);
                if let Some(giving) = self.crew_ui.skill_work.giving.as_mut().filter(|giving| giving.sheet == new.sheet) {
                    giving.came.remove(&new.member);
                }
                self.toasts.push(self.now, ToastKind::Message, title, None);
            }
            Err(error) => {
                log::warn!("[crew.skills] a gift was not taken back: {}", error.code);
                let why = self.skill_fault(&new.member, "", &error).words;
                let title = format!("Could not bring {name}'s old \u{201c}{}\u{201d} back", new.skill);
                // One that is gone or was changed since cannot be turned round, now or later.
                if error.code == "not_found" || refused(&error).is_some() {
                    self.toast_error(&title, &why);
                    return;
                }
                let command = if error.code == CLOSED { new.command.clone() } else { crate::ids::uuid() };
                let toast = self.toast_try_again(&title, &why);
                self.crew_ui.skill_work.replaced.push((toast, Replaced { command, ..new }));
            }
        }
    }

    /// Another computer opens, and its teammates can have the same ids.
    pub(super) fn forget_replaced(&mut self) {
        for (toast, _) in std::mem::take(&mut self.crew_ui.skill_work.replaced) {
            self.toasts.dismiss(toast);
        }
    }

    pub(super) fn show_given(&mut self, came: Vec<(String, Came)>) {
        let is_one_gone = came.iter().any(|(_, came)| *came == Came::Gone);
        let gone = is_one_gone.then(|| self.skill_refusal("", CrewSkillRefusal::MemberIsGone));
        let Some(giving) = &mut self.crew_ui.skill_work.giving else { return };
        (giving.busy, giving.sent, giving.fault) = (false, None, gone);
        for (id, came) in came {
            if !matches!(came, Came::Not(_)) {
                giving.picked.remove(&id);
            }
            if came != Came::Gone {
                giving.came.insert(id, came);
            }
        }
        // Somebody still has a question, a reason or a tick, or is gone, which no row says.
        if giving.fault.is_some() || !giving.picked.is_empty() || giving.came.values().any(|came| !matches!(came, Came::Has { .. })) {
            return;
        }
        let have = who_has(&giving.came);
        self.crew_ui.skill_work.giving = None;
        self.say_who_has("it", &have);
    }

    /// The answer came after the page was left.
    fn tell_given(&mut self, gift: &Gift, came: &[(String, Came)]) {
        let skill = format!("\u{201c}{}\u{201d}", gift.skill);
        self.say_who_has(&skill, &who_has(came.iter().map(|(id, came)| (id, came))));
        let not = came.iter().filter_map(|(id, came)| match came {
            Came::Has { .. } => None,
            Came::Same => Some(self.skill_refusal(id, CrewSkillRefusal::NameTaken)),
            Came::Not(why) => Some(why.clone()),
            Came::Gone => Some(self.skill_refusal(id, CrewSkillRefusal::MemberIsGone)),
        });
        let not: Vec<String> = not.collect();
        if !not.is_empty() {
            self.toast_error(&format!("Not everyone got {skill}"), &not.join(" "));
        }
    }

    /// Who has it now, and with whom it is switched off.
    fn say_who_has(&mut self, what: &str, have: &[(String, bool)]) {
        if have.is_empty() {
            return;
        }
        let say = |names: Vec<String>, what: &str| format!("{} {} {what}.", listed(&names), if names.len() == 1 { "has" } else { "have" });
        let title = say(have.iter().map(|(id, _)| self.crew_name(id)).collect(), &format!("{what} too"));
        let off: Vec<String> = have.iter().filter(|(_, on)| !on).map(|(id, _)| self.crew_name(id)).collect();
        let off = (!off.is_empty()).then(|| say(off, "it switched off"));
        self.toasts.push(self.now, ToastKind::Message, title, off.as_deref());
    }
}

/// What stands in the sheet while it is asked who gets the skill. It is the same sheet, so nothing
/// slides.
pub(super) fn frame(s: &State, t: &'static Tokens, touch: bool) -> Option<Frame> {
    let (sheet, giving) = s.shown_giving()?;
    let skill = s.skill_of(sheet)?;
    let page = Page { s, t, giving, skill, giver: s.crew_name(&sheet.member), touch };
    let others: Vec<&CrewMemberView> = s.crew.members.iter().filter(|m| m.id != sheet.member).collect();
    let (body, can) = page.body(&others);
    Some(Frame { title: "Give to a teammate".to_owned(), body: vec![body], foot: Some(page.foot(can)), steady: true })
}

struct Page<'a> {
    s: &'a State,
    t: &'static Tokens,
    giving: &'a Giving,
    skill: &'a CrewSkill,
    giver: String,
    touch: bool,
}

impl Page<'_> {
    fn quiet(&self, line: impl Into<String>) -> El {
        quiet(self.t, self.touch, line).wrap_anywhere()
    }

    /// What is given and to whom, and whether it can be.
    fn body(&self, others: &[&CrewMemberView]) -> (El, bool) {
        let name = text(self.skill.name.clone()).font(words(self.touch, 500.0)).color(self.t.colors.foreground).wrap_anywhere();
        let out = part(self.t, self.touch, "crew-skill-give-who").child(name);
        // Another device can have changed the group while this was open.
        if let Some(group) = &self.skill.only_in {
            let giver = &self.giver;
            let why = match self.s.group_named(group) {
                Some(group) => format!("{giver} uses this only for {}, which keeps to itself, so nobody else can have it.", group.name),
                None => format!("It was learned in a group that is gone. Press \u{201c}Use everywhere\u{201d} in {giver}'s skill first."),
            };
            return (out.child(self.quiet(why).key("crew-skill-give-not").role("status")), false);
        }
        if others.is_empty() {
            return (out.child(self.quiet(format!("{} is the only one in your crew.", self.giver)).key("crew-skill-give-nobody")), false);
        }
        let about = self.quiet("Each gets a copy of their own. What changes in one later does not change the others.");
        let rows = col().w_full().role("list").children(others.iter().map(|m| self.person(m)).collect::<Vec<_>>());
        (out.child(about).child(rows), true)
    }

    /// The skill of theirs that has this name, as the host compares names.
    fn same_name(&self, m: &CrewMemberView) -> Option<&CrewSkill> {
        let name = self.skill.name.to_lowercase();
        self.s.crew_ui.skills.list.list(&m.id).iter().find(|skill| skill.name.to_lowercase() == name)
    }

    /// A teammate with a tick, and under it what came of the gift.
    fn person(&self, m: &CrewMemberView) -> El {
        let (t, touch) = (self.t, self.touch);
        let c = &t.colors;
        let came = self.giving.came.get(&m.id);
        let picked = self.giving.picked.contains(&m.id);
        let line = |line: El| line.single_line().truncate();
        // Before the press, so that the question after it is no surprise.
        let has_one = (came.is_none() && self.same_name(m).is_some()).then_some("Has one with this name");
        let who = col()
            .key("words")
            .grow(1.0)
            .min_w(0.0)
            .child(line(text(m.name.clone()).font(words(touch, 500.0)).color(c.foreground)))
            .children((!m.job.is_empty()).then(|| line(quiet(t, touch, m.job.clone()))))
            .children(has_one.map(|has_one| self.quiet(has_one)));
        let label = if m.job.is_empty() { m.name.clone() } else { format!("{}, {}", m.name, m.job) };
        let label = has_one.map_or(label.clone(), |has_one| format!("{label}. {has_one}"));
        let out = row()
            .key(format!("crew-skill-give-to-{}", m.id))
            .w_full()
            .min_h(if touch { 56.0 } else { 44.0 })
            .py(6.0)
            .gap(10.0)
            .items_center()
            .child(super::member_view::avatar_on_page(self.s, m, FACE, ui::crew_face::Motion::Still))
            .child(who);
        let out = match came {
            Some(Came::Has { on, .. }) => out.child(quiet(t, touch, if *on { "Has it too" } else { "Has it, switched off" }).shrink_by(0.0)),
            Some(Came::Same) => out,
            Some(Came::Not(_) | Came::Gone) | None => {
                let out = out.role("checkbox").label(label).checked(picked).child(checkbox(t, picked, self.giving.busy).a11y_hidden());
                let id = m.id.clone();
                let out = if self.giving.busy { out.disabled(true) } else { out.focusable(true).focus_ring(2.0, 2.0, c.focus_ring) };
                pressed(out, self.giving.busy, move |s| {
                    let Some(giving) = &mut s.crew_ui.skill_work.giving else { return };
                    if !giving.picked.remove(&id) {
                        giving.picked.insert(id.clone());
                    }
                })
            }
        };
        let under = match came {
            Some(Came::Same) => Some(self.question(m)),
            Some(Came::Not(why)) => Some(error(t, why, touch).key(format!("crew-skill-give-why-{}", m.id))),
            _ => None,
        };
        let under = under.map(|under| row().w_full().pl(FACE + 10.0).pb(10.0).child(under.w_full()));
        col().key(format!("crew-skill-give-row-{}", m.id)).role("listitem").w_full().child(out).children(under)
    }

    /// "Raka already has Monthly invoices. Replace it?"
    fn question(&self, m: &CrewMemberView) -> El {
        // One that counts in a single group stays that group's.
        let only = self.same_name(m).is_some_and(|skill| skill.only_in.is_some());
        let has = format!("{} already has {}", m.name, self.skill.name);
        let ask = if only { format!("{has}, only for one group.") } else { format!("{has}. Replace it?") };
        let answer = |key: &str, label: &str, on_same: CrewSkillOnSame| {
            let id = m.id.clone();
            let out = button(self.t, &format!("crew-skill-give-{key}-{id}"), label, ButtonVariant::Secondary, self.giving.busy, self.touch);
            pressed(out, self.giving.busy, move |s| s.give_skill(Some((id.clone(), on_same))))
        };
        let replace = (!only).then(|| answer("replace", "Replace", CrewSkillOnSame::Replace));
        let both = answer("both", "Keep both", CrewSkillOnSame::Both);
        col()
            .gap(8.0)
            .child(text(ask).font(words(self.touch, 400.0)).color(self.t.colors.foreground).wrap_anywhere().role("status"))
            .child(row().w_full().gap(8.0).flex_wrap().children(replace).child(both))
    }

    fn foot(&self, can: bool) -> El {
        let Giving { picked, busy, fault, .. } = self.giving;
        let give = can.then(|| {
            let off = *busy || picked.is_empty();
            let label = if *busy { "Giving\u{2026}" } else { "Give" };
            pressed(button(self.t, "crew-skill-give-go", label, ButtonVariant::Default, off, self.touch), off, |s| s.give_skill(None))
        });
        let back = pressed(button(self.t, "crew-skill-give-back", "Back to the skill", ButtonVariant::Ghost, false, self.touch), false, leave);
        let fault = fault.as_ref().map(|why| error(self.t, why, self.touch).key("crew-skill-give-fault"));
        let out = col().key(FOOT).w_full().gap(8.0).children(fault);
        // As the buttons of the skill are: on a phone each fills a row.
        if self.touch {
            return out.children(give.into_iter().chain([back]).map(|button| button.w_full()).collect::<Vec<_>>());
        }
        out.child(row().w_full().gap(8.0).items_center().justify_end().child(back).children(give))
    }
}
