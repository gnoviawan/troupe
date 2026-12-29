//! The skills of a teammate in Abilities: each with its switch, what waits for the person's yes, and
//! the way to teach one. A row opens the sheet of its skill (`skill_sheet`).

use model::crew::{CrewMemberView, WorkspaceMode};
use model::crew_skills::Status;
use rune::{El, col, icon, row};
use theme::Tokens;
use theme::icons as i;
use troupe_protocol::ws::{CrewSkill, CrewSkillOffer};
use ui::settings::card;
use ui::{Switch, SwitchSize};

use super::rows::{button, detail, leads, part, says, shell, title, words};
use crate::State;
use crate::crew::form_rows::pressed;
use crate::crew::skill_words;

/// Why something waits is never cut short.
const REASON: usize = 10;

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
                .child(
                    col()
                        .key("words")
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        // Beside the button a phone has no room for it on one line.
                        .child(title(t, "Your computer has an older Troupe", phone).max_lines(3))
                        .child(detail(t, &format!("Update it to teach {} skills.", m.name), phone)),
                )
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
            rows.extend(new.map(|offer| offer_row(s, t, m, offer, locked, phone)));
            if rows.is_empty() {
                let none = if locked {
                    "No skills yet.".to_owned()
                } else {
                    format!("No skills yet. Correct {} in a chat, or teach a skill here.", m.name)
                };
                rows.push(says(t, "crew-about-skills-empty", &none, phone));
            }
            rows.extend((!locked).then(|| teach_row(s, t, m, phone)));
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

/// The name of a skill over when it is used. Beside a button a phone has room for half of a name, and
/// two can begin with the same words.
fn named(t: &Tokens, name: &str, when: &str, phone: bool) -> El {
    let name = title(t, name, phone);
    let name = if phone { name.max_lines(2) } else { name };
    col().key("words").grow(1.0).min_w(0.0).gap(2.0).child(name).child(detail(t, &when_line(when), phone))
}

fn skill_row(s: &State, t: &'static Tokens, m: &CrewMemberView, skill: &CrewSkill, locked: bool, phone: bool) -> El {
    let work = &s.crew_ui.skill_work;
    let of = (m.id.clone(), Some(skill.id.clone()));
    // Code has the line of Detailed: who works there wants to know where it comes from.
    let whole = s.crew.detailed || s.crew.mode == WorkspaceMode::Code;
    let offer = s.crew_ui.skills.list.waiting(&m.id).find(|offer| offer.skill_id.as_deref() == Some(skill.id.as_str()));
    let waits = skill_words::waits(s, &m.id, skill, offer).into_iter().enumerate();
    let waits = waits.map(|(n, why)| detail(t, &why, phone).max_lines(REASON).key(format!("waits-{n}")));
    let meta = skill_words::under(s, skill, whole, crate::ids::now_ms() as i64);
    let fault = work.fault(&of).map(|why| detail(t, why, phone).role("alert").color(t.colors.destructive).max_lines(4));
    let said = named(t, &skill.name, &skill.when, phone)
        .children(waits.collect::<Vec<_>>())
        .children((!meta.is_empty()).then(|| detail(t, &meta, phone).key("meta")))
        .children(fault);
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
fn offer_row(s: &State, t: &'static Tokens, m: &CrewMemberView, offer: &CrewSkillOffer, locked: bool, phone: bool) -> El {
    let open = {
        let (member, id) = (m.id.clone(), offer.id.clone());
        move |s: &mut State| s.open_skill_offer(&member, &id)
    };
    let said = named(t, &offer.text.name, &offer.text.when, phone).child(detail(t, &skill_words::offered(s, &m.id, offer), phone).max_lines(REASON).key("meta"));
    let out = shell(format!("crew-skill-offer-{}", offer.id), phone).child(glyph(t)).child(said);
    let check = (!locked).then(|| button(t, format!("crew-skill-offer-check-{}", offer.id), "Check it", phone, false, open.clone()));
    opens(t, out.children(check), &format!("Open {}", offer.text.name), open)
}

fn teach_row(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> El {
    let label = format!("Teach {} a skill in your own words", m.name);
    let member = m.id.clone();
    // Said here, and not after somebody wrote it all.
    let full = skill_words::no_room(s, &m.id).map(|why| s.skill_refusal(&m.id, why));
    let waits = s.crew_ui.skill_work.waits_for_room(&m.id);
    let here = waits.then(|| "What you wrote is still here.".to_owned());
    // The words can be read and emptied while there is no room for them.
    let shut = full.is_some() && !waits;
    let under: Vec<String> = full.into_iter().chain(here).collect();
    let said = words(t, &label, &under.join(" "), phone);
    let out = shell("crew-skill-teach", phone).child(icon(&i::PLUS, 16.0).color(t.colors.muted_foreground).a11y_hidden()).child(said);
    if shut {
        return out.role("button").label(label).disabled(true);
    }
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
