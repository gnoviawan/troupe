//! "Ideas from your crew" on Today (mockups 73, 77), its menu and edit dialog, and "Looking
//! around". The words of an idea are a model's, so they are drawn whole and as plain text, with
//! a word longer than the line broken over lines: Start sends exactly what the row shows. State and
//! commands are in `initiative`.

use model::crew::CrewMemberView;
use model::crew_initiative::{CrewIdea, IdeaState, Looked, MAX_TEXT_BYTES, MemberInitiative, Status};
use rune::{El, TextEdit, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::overlay::{Dialog, FieldMenu, Menu, MenuItem, MobileSheet};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Textarea};

use super::initiative::{Answer, Doing, Edit, IDEAS, Said};
use super::routine_parts::time;
use super::today_routines::{self, button, under};
use super::{local_time, member_view};
use crate::State;

const MENU: &str = "crew-idea-menu";
const DIALOG: &str = "crew-idea-edit";
const DIALOG_TITLE: &str = "Edit before starting";
/// How many a phone shows before "Show more": they are not what a person came for.
const ON_A_PHONE: usize = 3;

fn member<'a>(s: &'a State, id: &str) -> Option<&'a CrewMemberView> {
    s.crew.members.iter().find(|m| m.id == id)
}

/// How many ideas wait for an answer, for Today's headline.
pub(super) fn waiting(s: &State) -> usize {
    let ui = &s.crew_ui.initiative;
    let open = ui.rows().into_iter().filter(|(id, _)| ui.note(id).is_none()).filter_map(|(_, idea)| idea);
    open.filter(|idea| idea.waits() && member(s, &idea.member_id).is_some()).count()
}

/// The words over the ideas, with how many are `new`. Today has them over an offer without ideas too.
pub(super) fn head(t: &Tokens, new: usize, phone: bool) -> El {
    let size = if phone { 15.0 } else { 14.0 };
    row()
        .w_full()
        .gap(8.0)
        .items_baseline()
        .child(text("Ideas from your crew").font(sans(size, 500.0, 20.0)).color(t.colors.foreground).role("heading"))
        .children((new > 0).then(|| time(t, format!("{new} new"), phone).key("crew-ideas-count")))
}

/// The group, or None while no idea waits.
pub(super) fn section(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let ui = &s.crew_ui.initiative;
    let (mut new, mut live, mut rows) = (0, false, Vec::new());
    for (id, idea) in ui.rows() {
        let shown = idea.and_then(|idea| Some((idea, member(s, &idea.member_id)?)));
        rows.push(match (ui.note(id), shown) {
            (None, Some((idea, m))) => {
                live = true;
                new += usize::from(idea.waits());
                idea_row(s, t, idea, m, phone)
            }
            (Some(said), Some((idea, m))) if said != Said::Gone => {
                live = true;
                note_row(s, t, idea, m, said, phone)
            }
            // Its member just left the crew, or it was here before and nobody can answer it.
            _ if ui.places.seen(id) => gone_row(s, t, id, idea, phone),
            _ => continue,
        });
    }
    // Nothing is left to keep in place.
    if !live {
        return None;
    }
    let more = if phone && !s.crew_ui.intro.all.ideas { rows.len().saturating_sub(ON_A_PHONE) } else { 0 };
    rows.truncate(rows.len() - more);
    let more = (more > 0).then(|| {
        let more = button(t, "crew-ideas-more", &format!("Show {more} more"), phone);
        under(more.on_press(|s: &mut State| s.crew_ui.intro.all.ideas = true), phone)
    });
    Some(
        col()
            .key(IDEAS)
            .role("region")
            .label("Ideas from your crew")
            .w_full()
            .gap(8.0)
            .child(head(t, new, phone))
            .children(rows)
            .children(more)
            .on_any_press(|s: &mut State, _, p, tx| {
                let inside = (0.0..=p.w).contains(&p.x) && (0.0..=p.h).contains(&p.y);
                s.crew_ui.initiative.places.press(p.touch(), inside, tx.clock());
                tx.live_only();
            })
            // The poll reads where the pointer and the focus are; these have one run when
            // either comes or goes.
            .on_hover_change(|_: &mut State, _, _| {})
            .on_focus_within_change(|_: &mut State, _, _| {}),
    )
}

/// The design's `sug`: a card with a face, words and what to do.
fn frame(t: &Tokens, phone: bool) -> El {
    let c = &t.colors;
    let out = if phone { col().px(12.0).py(12.0).gap(12.0) } else { row().pl(12.0).pr(10.0).py(8.0).gap(12.0).items_center() };
    out.w_full().min_h(52.0).radius(10.0).fill(c.card).border(0.5, c.border)
}

fn face(s: &State, m: &CrewMemberView, phone: bool) -> El {
    member_view::avatar(s, m, if phone { 28.0 } else { 24.0 }, ui::crew_face::Motion::Still)
}

/// "Leo, from Mail · 09:30".
fn from_line(idea: &CrewIdea, name: &str) -> String {
    let at = local_time::ended(idea.created_at, crate::ids::now_ms() as i64);
    match idea.app() {
        Some(app) => format!("{name}, from {app} · {at}"),
        None => format!("{name} · {at}"),
    }
}

/// Why an answer did not go through.
fn error_text(s: &State, t: &Tokens, id: &str, phone: bool) -> Option<El> {
    let why = s.crew_ui.initiative.errors.get(id)?;
    Some(
        text(why.clone())
            .key(format!("crew-idea-error-{id}"))
            .role("alert")
            .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, if phone { 20.0 } else { 18.0 }))
            .color(t.colors.destructive)
            .wrap_anywhere()
            .pt(4.0),
    )
}

fn idea_row(s: &State, t: &'static Tokens, idea: &CrewIdea, m: &CrewMemberView, phone: bool) -> El {
    let c = &t.colors;
    let id = &idea.id;
    let (title, more) = idea.lines();
    let mut words = col()
        .key("words")
        .grow(1.0)
        .min_w(0.0)
        .child(
            text(title.to_owned())
                .key(format!("crew-idea-title-{id}"))
                .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0))
                .color(c.foreground)
                .wrap_anywhere(),
        )
        .children(more.map(|more| {
            text(more.to_owned())
                .key(format!("crew-idea-text-{id}"))
                .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, if phone { 20.0 } else { 16.0 }))
                .color(c.secondary_foreground)
                .wrap_anywhere()
                .pt(2.0)
        }))
        .child(
            text(from_line(idea, &m.name))
                .key(format!("crew-idea-from-{id}"))
                .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, if phone { 20.0 } else { 16.0 }))
                .color(c.muted_foreground)
                .wrap_anywhere()
                .pt(if phone { 2.0 } else { 0.0 }),
        )
        .children(error_text(s, t, id, phone));
    if !idea.why.trim().is_empty() {
        words = words.help(idea.why.clone());
    }
    let row_id = id.clone();
    let out = frame(t, phone)
        .key(format!("crew-idea-{id}"))
        .role("group")
        .label(idea.title.clone())
        .hover_group()
        .on_layout_tx(move |s: &mut State, [_, y, _, h], tx| {
            s.crew_ui.initiative.places.row_at(&row_id, y, h, tx.clock());
            tx.live_only();
        });
    let actions = (!s.ideas_locked()).then(|| actions(s, t, idea, m, phone));
    if phone {
        let head = row().w_full().gap(12.0).items_start().child(face(s, m, phone)).child(words);
        return out.child(head).children(actions);
    }
    out.child(face(s, m, phone)).child(words).children(actions)
}

fn actions(s: &State, t: &'static Tokens, idea: &CrewIdea, m: &CrewMemberView, phone: bool) -> El {
    let doing = s.crew_ui.initiative.doing(&idea.id);
    let starting = idea.state == IdeaState::Starting || doing == Some(Doing::Start);
    let busy = starting || doing.is_some();
    // Exactly the words on screen: the host runs what this press names, whatever it has since.
    let (start_id, shown) = (idea.id.clone(), idea.text.clone());
    let start = Button::new(if starting { "Starting…" } else { "Start" })
        .variant(ButtonVariant::Secondary)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
        .disabled(busy)
        .build(t)
        .key(format!("crew-idea-start-{}", idea.id))
        .on_press(move |s: &mut State, tx: &mut rune::Tx| s.press_idea_start(&start_id, &shown, tx));
    let small = |glyph, label: String, slug: &str| {
        let button = Button::icon_only(glyph, label, if phone { ButtonSize::IconLg } else { ButtonSize::IconXs })
            .variant(ButtonVariant::Ghost)
            .rest_ink(t.colors.muted_foreground)
            .disabled(busy)
            .build(t)
            .key(format!("crew-idea-{slug}-{}", idea.id));
        // A finger on a desktop window needs the same room as on a phone.
        if ui::pointer::coarse() { button.min_w(44.0).min_h(44.0) } else { button }
    };
    let (menu_id, away_id) = (idea.id.clone(), idea.id.clone());
    let more = small(&i::MORE_HORIZONTAL, format!("More for {}'s idea", m.name), "more")
        .on_press(move |s: &mut State| s.crew_ui.initiative.menu = Some(menu_id.clone()));
    let away = small(&i::X, "Put this idea away".to_owned(), "dismiss")
        .on_press(move |s: &mut State| s.answer_idea(&away_id, Answer::Dismiss));
    if phone {
        return row().w_full().gap(8.0).items_center().child(start.grow(1.0)).child(more).child(away);
    }
    // Quiet until the row is hovered or focused; a finger has neither, so it stays visible.
    let open = s.crew_ui.initiative.menu.as_ref() == Some(&idea.id);
    let rest = if open || ui::pointer::coarse() { 1.0 } else { 0.0 };
    row().gap(8.0).items_center().child(row().group_opacity(rest, 1.0).child(more)).child(start).child(away)
}

/// The frame of a line in an idea's place, as high as the row was.
fn note_frame(s: &State, t: &Tokens, id: &str, phone: bool) -> El {
    let height = s.crew_ui.initiative.places.height(id).unwrap_or(0.0).max(52.0);
    let out = frame(t, phone).key(format!("crew-idea-{id}")).min_h(height);
    if phone { out.justify_center() } else { out }
}

/// Which idea it was, muted, over what became of it. One the host lists no more has no title.
fn note_words(t: &Tokens, id: &str, idea: Option<&CrewIdea>, words: String, phone: bool) -> El {
    let c = &t.colors;
    let title = idea.map(|idea| {
        text(idea.lines().0.to_owned())
            .key(format!("crew-idea-title-{id}"))
            .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0))
            .color(c.muted_foreground)
            .wrap_anywhere()
    });
    let said = text(words)
        .key(format!("crew-idea-note-{id}"))
        .role("status")
        .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, if phone { 20.0 } else { 16.0 }))
        .color(c.secondary_foreground)
        .wrap_anywhere();
    col().key("words").grow(1.0).min_w(0.0).children(title).child(said)
}

/// An idea nobody can answer any more, until its place may close.
fn gone_row(s: &State, t: &Tokens, id: &str, idea: Option<&CrewIdea>, phone: bool) -> El {
    // On a phone the frame is a column, where only a row lets the words take the width.
    let words = row().w_full().child(note_words(t, id, idea, "This idea is gone".to_owned(), phone));
    note_frame(s, t, id, phone).child(words)
}

/// What became of an idea, in its row's place.
fn note_row(s: &State, t: &'static Tokens, idea: &CrewIdea, m: &CrewMemberView, said: Said, phone: bool) -> El {
    let name = &m.name;
    let words = match said {
        Said::OnIt => format!("{name} is on it"),
        Said::Away { muted: false } => "Put away".to_owned(),
        Said::Away { muted: true } => format!("{name} won't suggest this kind again"),
        Said::Elsewhere => "Already answered on another device".to_owned(),
        Said::Gone => return gone_row(s, t, &idea.id, Some(idea), phone),
    };
    let id = idea.id.clone();
    let button = |label: &str, slug: &str| {
        Button::new(label)
            .variant(ButtonVariant::Secondary)
            .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
            .disabled(s.crew_ui.initiative.doing(&idea.id).is_some())
            .build(t)
            .key(format!("crew-idea-{slug}-{}", idea.id))
    };
    let act = match said {
        Said::OnIt => Some(button("Open", "open").on_press(move |s: &mut State| s.open_idea_chat(&id))),
        Said::Away { .. } => {
            Some(button("Undo", "undo").on_press(move |s: &mut State| s.answer_idea(&id, Answer::Restore)))
        }
        Said::Elsewhere | Said::Gone => None,
    };
    let line = note_words(t, &idea.id, Some(idea), words, phone).children(error_text(s, t, &idea.id, phone));
    let body = row().w_full().gap(12.0).items_center().child(face(s, m, phone)).child(line).children(act);
    note_frame(s, t, &idea.id, phone).child(body)
}

/// The open menu and the edit dialog, over Today. `phone` is the window on a phone.
pub(super) fn layer(s: &State, t: &'static Tokens, phone: Option<(f32, f32)>, layer: &mut Vec<El>) {
    if !s.on_today() {
        return;
    }
    let ui = &s.crew_ui.initiative;
    if let Some(idea) = ui.menu.as_ref().and_then(|id| ui.list.idea(id))
        && let Some(m) = member(s, &idea.member_id)
    {
        menu(t, idea, m, phone, layer);
    }
    if let Some(edit) = &ui.edit
        && let Some(idea) = ui.list.idea(&edit.idea)
        && let Some(m) = member(s, &idea.member_id)
    {
        dialog(s, t, edit, idea, m, phone, layer);
    }
}

/// A row of the phone's sheet, as a menu has it on a computer.
fn sheet_row(t: &Tokens, n: usize, label: String) -> El {
    let c = &t.colors;
    row()
        .key(format!("{MENU}-row{n}"))
        .role("button")
        .label(label.clone())
        .w_full()
        .min_h(48.0)
        .px(16.0)
        .items_center()
        .focusable(true)
        .focus_ring(2.0, -2.0, c.focus_ring)
        .press(c.row_hover)
        .child(text(label).font(sans(15.0, 400.0, 20.0)).color(c.foreground).wrap())
}

/// On a phone the menu would lie over the idea it is about, so it is a sheet with its title.
fn menu(t: &'static Tokens, idea: &CrewIdea, m: &CrewMemberView, phone: Option<(f32, f32)>, layer: &mut Vec<El>) {
    let (edit, mute, about) = (idea.id.clone(), idea.id.clone(), m.id.clone());
    let close = |s: &mut State| s.crew_ui.initiative.menu = None;
    let why = Some(idea.why.trim()).filter(|why| !why.is_empty()).map(str::to_owned);
    if let Some(window) = phone {
        let why = why.map(|why| text(why).font(sans(15.0, 400.0, 20.0)).color(t.colors.muted_foreground).wrap_anywhere().px(16.0).pb(8.0));
        let rows = col()
            .w_full()
            .pb(12.0)
            .children(why)
            .child(sheet_row(t, 0, DIALOG_TITLE.to_owned()).on_press(move |s: &mut State| s.edit_idea(&edit)))
            .child(
                sheet_row(t, 1, "Don't suggest this kind".to_owned())
                    .on_press(move |s: &mut State| s.answer_idea(&mute, Answer::Mute)),
            )
            .child(sheet_row(t, 2, format!("Open About {}", m.name)).on_press(move |s: &mut State| s.open_member_initiative(&about)));
        MobileSheet::new(MENU, idea.title.clone()).open(true).child(rows).on_close(close).build(t, window, layer);
        return;
    }
    let mut menu = Menu::new(MENU).name("Idea").open(true).on_close(close);
    if let Some(why) = why {
        // The tooltip's words, for a screen reader.
        menu = menu.width(260.0).note(why).separator();
    }
    menu.item(MenuItem::new(DIALOG_TITLE).on_select(move |s: &mut State| s.edit_idea(&edit)))
        .item(MenuItem::new("Don't suggest this kind").on_select(move |s: &mut State| s.answer_idea(&mute, Answer::Mute)))
        .item(MenuItem::new(format!("Open About {}", m.name)).on_select(move |s: &mut State| s.open_member_initiative(&about)))
        .overlay(t, layer, &format!("crew-idea-more-{}", idea.id));
}

fn edit_text(s: &mut State) -> &mut TextEdit {
    let ui = &mut s.crew_ui.initiative;
    match &mut ui.edit {
        Some(edit) => &mut edit.text,
        // The dialog closed under a key press already on its way.
        None => &mut ui.scratch,
    }
}

fn close(s: &mut State) {
    s.crew_ui.initiative.edit = None;
}

fn dialog(
    s: &State,
    t: &'static Tokens,
    edit: &Edit,
    idea: &CrewIdea,
    m: &CrewMemberView,
    phone: Option<(f32, f32)>,
    layer: &mut Vec<El>,
) {
    let c = &t.colors;
    let touch = phone.is_some();
    let ui = &s.crew_ui.initiative;
    // Here, or on another device.
    let starting = idea.state == IdeaState::Starting || ui.doing(&edit.idea).is_some();
    let bytes = edit.text.text.trim().len();
    let over = bytes > MAX_TEXT_BYTES;
    let size = if touch { 15.0 } else { 12.0 };
    let line = |words: String, ink: rune::Color| text(words).font(sans(size, 400.0, 18.0)).color(ink).wrap_anywhere();
    let field = Textarea::new(&edit.text)
        .label(format!("What {} will do", m.name))
        .placeholder(format!("What should {} do?", m.name))
        .rows(5)
        .coarse(touch)
        .disabled(starting)
        .build(t)
        .key("crew-idea-edit-field")
        .w_full()
        .max_h(280.0)
        .autofocus()
        .on_edit_menu(edit_text)
        .on_input_key(|s: &mut State, key, _| {
            let send = key.key == rune::Key::Enter && (key.mods.ctrl || key.mods.cmd);
            if send {
                s.submit_idea_edit();
            }
            send
        });
    let hint = over.then(|| line("This is too long. Make it shorter to start.".to_owned(), c.destructive).role("alert"));
    let error = ui.errors.get(&edit.idea).map(|why| line(why.clone(), c.destructive).role("alert").key("crew-idea-edit-error"));
    let note = line(format!("{} gets the first line and your words as your next message", m.name), c.muted_foreground);
    // The host puts this line before the words, whatever they are changed to.
    let title = line(idea.first_line(), c.foreground).key("crew-idea-edit-title");
    let height = if touch { 44.0 } else { 36.0 };
    let cancel = Button::new(if starting { "Close" } else { "Cancel" })
        .variant(ButtonVariant::Secondary)
        .build(t)
        .key("crew-idea-edit-cancel")
        .min_h(height)
        .on_press(close);
    let start = Button::new(if starting { "Starting…" } else { "Start" })
        .disabled(starting || over || bytes == 0 || s.ideas_locked())
        .build(t)
        .key("crew-idea-edit-start")
        .min_h(height)
        .on_press(|s: &mut State| s.submit_idea_edit());
    let body = [Some(note), Some(title), Some(field), hint, error].into_iter().flatten();
    match phone {
        Some(window) => MobileSheet::new(DIALOG, DIALOG_TITLE)
            .open(true)
            .child(
                col()
                    .w_full()
                    .gap(16.0)
                    .px(16.0)
                    .pb(16.0)
                    .children(body)
                    .child(row().key("crew-idea-edit-foot").w_full().gap(8.0).justify_end().child(cancel).child(start)),
            )
            .on_close(close)
            .build(t, window, layer),
        None => {
            let title = text(DIALOG_TITLE).font(sans(14.0, 500.0, 20.0)).color(c.foreground).role("heading");
            let mut dialog = Dialog::new(DIALOG, DIALOG_TITLE).width(480.0).header(title);
            for part in body {
                dialog = dialog.child(part);
            }
            dialog.footer(cancel).footer(start).open(true).on_close(close).build(t, layer);
        }
    }
}

/// "Looking around": who looked at what, or who stopped at the limit the user set. None while
/// there is no such thing to say. A phone has one line for all of it.
pub(super) fn looking_around(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let c = &t.colors;
    let list = &s.crew_ui.initiative.list;
    let now = crate::ids::now_ms() as i64;
    let looked = |x: &MemberInitiative| {
        let m = member(s, &x.member_id)?;
        Some((m, x.looked(&m.name, now)?))
    };
    let rows: Vec<El> = match &list.status {
        Status::Error(_) => {
            let retry = button(t, "crew-looking-retry", "Try again", phone).on_press(|s: &mut State| s.retry_initiative());
            let words = text("Could not read your crew's ideas.")
                .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, if phone { 20.0 } else { 16.0 }))
                .color(c.muted_foreground)
                .wrap()
                .shrink()
                .min_w(0.0);
            let out = row().key("crew-looking-failed").role("status").w_full().min_h(if phone { 44.0 } else { 36.0 });
            vec![out.gap(8.0).items_center().child(words).child(retry)]
        }
        Status::Ready if phone => {
            let today = crate::ids::day_start(now as f64) as i64;
            let who = list.members().iter().filter_map(looked).filter(|(_, said)| said.at.is_some_and(|at| at >= today));
            let who: Vec<&CrewMemberView> = who.map(|(m, _)| m).collect();
            return (!who.is_empty()).then(|| looked_today(s, t, &who));
        }
        Status::Ready => list.members().iter().filter_map(looked).map(|(m, said)| looking_row(s, t, m, said, now)).collect(),
        Status::Loading | Status::Unsupported => return None,
    };
    (!rows.is_empty()).then(|| today_routines::section(t, "crew-looking", "Looking around", 0, phone).children(rows))
}

fn looking_row(s: &State, t: &'static Tokens, m: &CrewMemberView, said: Looked, now: i64) -> El {
    let c = &t.colors;
    let id = m.id.clone();
    if said.stopped {
        let words = text(said.words).font(sans(12.0, 400.0, 16.0)).color(c.secondary_foreground).wrap();
        // The limit is on the same tab as what they look at.
        let change = button(t, &format!("crew-looking-change-{id}"), "Change", false)
            .label(format!("Change when {} stops looking", m.name))
            .shrink_by(0.0)
            .on_press(move |s: &mut State| s.open_member_initiative(&id));
        return row()
            .key(format!("crew-looking-{}", m.id))
            .w_full()
            .min_h(36.0)
            .py(4.0)
            .gap(10.0)
            .items_center()
            .child(member_view::avatar(s, m, 20.0, ui::crew_face::Motion::Still))
            .child(words.grow(1.0).min_w(0.0))
            .child(change);
    }
    let key = format!("crew-looking-{id}");
    let at = said.at.map(|at| local_time::ended(at, now));
    let label = at.as_ref().map_or_else(|| said.words.clone(), |at| format!("{}, {at}", said.words));
    let line = today_routines::Line { words: said.words, under: None, at: at.unwrap_or_default() };
    let out = today_routines::line(s, t, key, m, line, false).label(label);
    out.on_press(move |s: &mut State| s.open_member_initiative(&id))
}

/// "Leo, Mia and 3 more looked around today", with their faces. A press opens what each looks at.
fn looked_today(s: &State, t: &'static Tokens, who: &[&CrewMemberView]) -> El {
    let c = &t.colors;
    let names: Vec<&str> = who.iter().map(|m| m.name.as_str()).collect();
    let names = match names[..] {
        [one] => one.to_owned(),
        [one, two] => format!("{one} and {two}"),
        [one, two, three] => format!("{one}, {two} and {three}"),
        _ => format!("{}, {} and {} more", names[0], names[1], names.len() - 2),
    };
    let words = format!("{names} looked around today");
    let faces = who.iter().take(3).map(|m| member_view::avatar(s, m, 24.0, ui::crew_face::Motion::Still));
    row()
        .key("crew-looking")
        .role("button")
        .label(words.clone())
        .min_h(52.0)
        .py(4.0)
        .gap(12.0)
        .items_center()
        .mx(-8.0)
        .px(8.0)
        .radius(8.0)
        .press(c.row_hover)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(row().gap(4.0).shrink_by(0.0).children(faces))
        .child(text(words).font(sans(15.0, 400.0, 20.0)).color(c.secondary_foreground).wrap().max_lines(2).grow(1.0).min_w(0.0))
        .child(icon(&i::CHEVRON_RIGHT, 16.0).color(c.muted_foreground).a11y_hidden())
        .on_press(|s: &mut State| s.open_crew_initiative())
}
