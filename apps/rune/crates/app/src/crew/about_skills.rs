//! The skills of a teammate in Abilities: each with its switch, what waits for the person's yes, and
//! the way to teach one. A row opens the sheet of its skill (`skill_sheet`).

use model::crew::{CrewMemberView, WorkspaceMode};
use model::crew_skills::Status;
use rune::{El, col, icon, row};
use theme::Tokens;
use theme::icons as i;
use troupe_protocol::ws::{CrewNoteBy, CrewNoteFrom, CrewPlace, CrewSkill, CrewSkillOffer};
use ui::settings::card;
use ui::{Switch, SwitchSize};

use super::rows::{button, detail, leads, part, says, shell, title, words};
use crate::State;
use crate::crew::form_rows::pressed;
use crate::crew::local_time;

/// A skill that was not used for so long says so.
const LONG_UNUSED: i64 = 90 * 86_400_000;

pub(super) fn section(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> El {
    let list = &s.crew_ui.skills.list;
    let work = &s.crew_ui.skill_work;
    let locked = s.skills_locked();
    let again = |label| button(t, "crew-about-skills-retry", label, phone, false, State::retry_skills);
    let shown: Vec<&CrewSkill> = list.list(&m.id).iter().filter(|skill| !work.leaves(&m.id, &skill.id)).collect();
    let mut rows = Vec::new();
    match list.status {
        Status::Loading => rows.push(says(t, "crew-about-skills-loading", "Loading the skills\u{2026}", phone)),
        Status::Failed => rows.push(
            shell("crew-about-skills-error", phone)
                .child(words(t, "Could not load the skills", "Your computer did not answer.", phone))
                .child(again("Try again")),
        ),
        Status::Unsupported => rows.push(
            shell("crew-about-skills-older", phone)
                .child(words(t, "Your computer has an older Troupe", &format!("Update it to teach {} skills.", m.name), phone))
                .child(again("Check again")),
        ),
        // They are there, so nothing here says that there are none.
        Status::Ready if list.unreadable(&m.id) => {
            let why = format!("{} has skills, but your computer can't read them. A newer Troupe on it may help.", m.name);
            rows.push(says(t, "crew-about-skills-unreadable", &why, phone));
        }
        Status::Ready => {
            // A change that a teammate suggests waits on the row of its skill.
            let new = list.waiting(&m.id).filter(|offer| offer.skill_id.as_deref().is_none_or(|id| shown.iter().all(|skill| skill.id != id)));
            rows.extend(shown.iter().map(|skill| skill_row(s, t, m, skill, locked, phone)));
            rows.extend(new.map(|offer| offer_row(t, m, offer, locked, phone)));
            if rows.is_empty() {
                let none = if locked {
                    "No skills yet.".to_owned()
                } else {
                    format!("No skills yet. Correct {} in a chat, or teach a skill here.", m.name)
                };
                rows.push(says(t, "crew-about-skills-empty", &none, phone));
            }
            rows.extend((!locked).then(|| teach_row(t, m, phone)));
            rows.push(learns_row(s, t, m, locked, phone));
        }
    }
    let count = if shown.is_empty() { String::new() } else { shown.len().to_string() };
    part(
        t,
        phone,
        "crew-about-skills",
        "Skills",
        &count,
        &format!("Step-by-step know-how {} follows when a job matches.", m.name),
        vec![card(t, "crew-about-skills-card", rows)],
    )
}

/// The row of a skill or a suggestion: the whole of it opens the sheet.
fn opens(t: &'static Tokens, out: El, label: &str, press: impl Fn(&mut State) + 'static) -> El {
    let c = &t.colors;
    out.role("button")
        .label(label.to_owned())
        .focusable(true)
        .focus_ring(2.0, -2.0, c.focus_ring)
        .hover(c.row_hover)
        .press(c.row_hover)
        .on_press(move |s: &mut State| press(s))
}

fn glyph(t: &Tokens) -> El {
    icon(&i::SPARKLES, 16.0).color(t.colors.muted_foreground).a11y_hidden()
}

fn skill_row(s: &State, t: &'static Tokens, m: &CrewMemberView, skill: &CrewSkill, locked: bool, phone: bool) -> El {
    let work = &s.crew_ui.skill_work;
    let of = (m.id.clone(), Some(skill.id.clone()));
    // Code has the line of Detailed: who works there wants to know where it comes from.
    let whole = s.crew.detailed || s.crew.mode == WorkspaceMode::Code;
    let meta = meta(s, skill, whole, crate::ids::now_ms() as i64);
    let fault = work.fault(&of).map(|why| detail(t, why, phone).role("alert").color(t.colors.destructive).max_lines(4));
    let said = col()
        .key("words")
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(title(t, &skill.name, phone))
        .child(detail(t, &when_line(&skill.when), phone))
        .children((!meta.is_empty()).then(|| detail(t, &meta, phone).key("meta")))
        .children(fault);
    let offer = s.crew_ui.skills.list.waiting(&m.id).find(|offer| offer.skill_id.as_deref() == Some(skill.id.as_str()));
    let (member, id) = (m.id.clone(), skill.id.clone());
    let check = |press: Box<dyn Fn(&mut State)>| button(t, format!("crew-skill-check-{}", skill.id), "Check it", phone, false, press);
    let end = match offer {
        Some(offer) if !locked => {
            let (member, offer) = (m.id.clone(), offer.id.clone());
            check(Box::new(move |s: &mut State| s.open_skill_offer(&member, &offer)))
        }
        None if skill.file_changed && !locked => {
            let (member, id) = (member.clone(), id.clone());
            check(Box::new(move |s: &mut State| s.open_skill(&member, &id)))
        }
        _ => toggle(t, format!("crew-skill-switch-{}", skill.id), &skill.name, skill.on, locked || work.switching(&of), phone, of),
    };
    let out = shell(format!("crew-skill-{}", skill.id), phone).child(glyph(t)).child(said).child(end);
    opens(t, out, &format!("Open {}", skill.name), move |s| s.open_skill(&member, &id))
}

fn toggle(t: &'static Tokens, key: String, label: &str, on: bool, locked: bool, phone: bool, of: crate::crew::skill_calls::Which) -> El {
    let size = if phone { SwitchSize::Default } else { SwitchSize::Sm };
    let out = Switch::new(on).size(size).label(label).disabled(locked).build(t).key(key).shrink_by(0.0);
    pressed(out, locked, move |s| s.set_skill(&of, !on))
}

/// A skill that a teammate would like to have.
fn offer_row(t: &'static Tokens, m: &CrewMemberView, offer: &CrewSkillOffer, locked: bool, phone: bool) -> El {
    let open = {
        let (member, id) = (m.id.clone(), offer.id.clone());
        move |s: &mut State| s.open_skill_offer(&member, &id)
    };
    let said = words(t, &offer.text.name, &when_line(&offer.text.when), phone).child(detail(t, &format!("{} suggests this skill", m.name), phone).key("meta"));
    let out = shell(format!("crew-skill-offer-{}", offer.id), phone).child(glyph(t)).child(said);
    let check = (!locked).then(|| button(t, format!("crew-skill-offer-check-{}", offer.id), "Check it", phone, false, open.clone()));
    opens(t, out.children(check), &format!("Open {}", offer.text.name), open)
}

fn teach_row(t: &'static Tokens, m: &CrewMemberView, phone: bool) -> El {
    let label = format!("Teach {} a skill in your own words", m.name);
    let member = m.id.clone();
    let out = shell("crew-skill-teach", phone)
        .child(icon(&i::PLUS, 16.0).color(t.colors.muted_foreground).a11y_hidden())
        .child(title(t, &label, phone).grow(1.0).min_w(0.0));
    leads(t, out, &label, false, move |s| s.teach_skill(&member))
}

fn learns_row(s: &State, t: &'static Tokens, m: &CrewMemberView, locked: bool, phone: bool) -> El {
    let label = "Learn from our work";
    let of = (m.id.clone(), None);
    let work = &s.crew_ui.skill_work;
    let on = s.crew_ui.skills.list.learns(&m.id).unwrap_or_default();
    let does = format!("{} writes down how you want things done, and shows you each time", m.name);
    let fault = work.fault(&of).map(|why| detail(t, why, phone).role("alert").color(t.colors.destructive).max_lines(4));
    let said = words(t, label, &does, phone).children(fault);
    let waits = locked || work.switching(&of);
    let toggle = toggle(t, "crew-skill-learns-switch".to_owned(), label, on, waits, phone, of);
    shell("crew-skill-learns", phone).child(row().w(16.0).shrink_by(0.0)).child(said).child(toggle)
}

/// "When the month ends and the invoices go out". The words are the person's, so only a beginning that
/// surely goes on after "When" gets it.
pub(in crate::crew) fn when_line(when: &str) -> String {
    const STARTS: [&str; 14] =
        ["The ", "A ", "An ", "My ", "Our ", "Someone ", "Somebody ", "You ", "We ", "It ", "There ", "They ", "This ", "One "];
    if when.starts_with("I ") {
        return format!("When {when}");
    }
    let Some(start) = STARTS.iter().find(|start| when.starts_with(**start)) else { return when.to_owned() };
    format!("When {}{}", start.to_lowercase(), &when[start.len()..])
}

/// What stands under a skill: what a person has to know of it always, and with `whole` where it was
/// learned, how often it was used and its folder too.
fn meta(s: &State, skill: &CrewSkill, whole: bool, now: i64) -> String {
    let at = |ms: u64| i64::try_from(ms).unwrap_or(i64::MAX);
    let day = |ms: u64| local_time::day_date(at(ms));
    let mut out = Vec::new();
    if skill.file_changed {
        out.push("Its file was changed on your computer".to_owned());
    }
    if let Some(giver) = &skill.given_by {
        out.push(format!("From {} \u{b7} {}", s.skill_giver(giver), day(skill.from.at)));
    } else if whole && skill.only_in.is_none() {
        out.extend(learned(s, &skill.from).map(|place| format!("{place} \u{b7} {}", day(skill.from.at))));
    }
    if let Some(group) = &skill.only_in {
        out.push(s.group_named(group).map_or_else(|| "Learned in a group that is gone".to_owned(), |group| format!("Only for {}", group.name)));
    }
    let last = skill.last_used_at.unwrap_or(skill.from.at);
    if skill.on && now - at(last) > LONG_UNUSED {
        out.push(format!("Not used since {}", local_time::ended(at(last), now)));
    }
    if whole {
        out.push(match skill.uses {
            0 => "not used yet".to_owned(),
            1 => "used once".to_owned(),
            n => format!("used {n} times"),
        });
        out.push(skill.path.clone());
    }
    out.join(" \u{b7} ")
}

/// Where a skill was learned. None when nobody knows.
fn learned(s: &State, from: &CrewNoteFrom) -> Option<String> {
    match from.by {
        CrewNoteBy::Unclear => return None,
        CrewNoteBy::User => return Some("Added by you".to_owned()),
        CrewNoteBy::Member => {}
    }
    let place = from.place.as_ref()?;
    Some(match place {
        CrewPlace::Personal => "Taught in chat".to_owned(),
        CrewPlace::Group { .. } => {
            let group = place.group().and_then(|id| s.group_named(id));
            group.map_or_else(|| "Learned in a group".to_owned(), |group| format!("Learned in {}", group.name))
        }
        CrewPlace::Teammates | CrewPlace::Initiative => "Learned at work".to_owned(),
    })
}
