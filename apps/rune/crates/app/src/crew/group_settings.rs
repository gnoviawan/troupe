//! About this group (mockup 21): who is in it, how it works, what everyone in it knows, and the
//! ways to put it away. A page inside the group's own, so a saved place still opens the group.

use model::crew::CrewMemberView;
use model::crew_groups::{Change, CrewGroupView, MAX_BRIEF_BYTES, MAX_MEMBERS, MAX_NAME_CHARS, MIN_HOPS};
use model::crew_room_words::name_list;
use model::crew_rooms::TurnState;
use rune::{El, Key, TextEdit, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::ThinBar as _;
use ui::base::panel_styles::panel_field_state;
use ui::overlay::{ConfirmDialog, ConfirmVariant, FieldMenu, Menu, MenuItem};
use ui::settings::{self, card};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Switch, SwitchSize, Textarea};

use super::form_rows::pressed;
use super::about::{COLUMN, PAD, column_width, in_place, part};
use super::group_parts::{
    ACTS, ACTS_NOTE, ANSWERS as WHO_ANSWERS, ANSWERS_NOTE, Answerers, At, HOPS as ASK_AFTER, HOPS_NOTE, LEAD as WHO_LEADS, Note, TOLD,
    TOLD_NOTE, asks_notes,
    at_once, back_to, before_acting, fold, hop_labels, setting, under_words,
};
use super::group_turn::deciding;
use super::groups::{ADD, ANSWERS, FULL, HOPS, LEAD, name_ok};
use super::member_view::{BACK_AT, how_to_update};
use super::page::Page;
use super::routine_parts::{FADE, choices, picker};
use super::routines::here;
use crate::State;

const ROW_MENU: &str = "crew-group-member-menu";
const ADD_ROW: &str = "crew-group-add-someone";
/// The brief says how much room is left once a tenth of it is.
const NEAR_CAP: usize = MAX_BRIEF_BYTES / 10 * 9;
/// What "Ask me first" can and cannot do, for whoever wants to know.
const WHY: &str = "Troupe asks each teammate's AI to check with you first. Some AIs can't do that, or only for some of what they do, and \
                   then Troupe can't hold them back. A helper that a teammate starts may not ask at all.";

/// Words and their line height on a desktop window and on a phone.
fn font(phone: bool, weight: f32) -> rune::TextStyle {
    if phone { sans(15.0, weight, 20.0) } else { sans(12.0, weight, 16.0) }
}

pub(super) fn page(s: &State, t: &'static Tokens, group: &CrewGroupView, phone: bool, layer: &mut Vec<El>) -> Page {
    let c = &t.colors;
    let locked = s.groups_locked();
    let off = locked.is_some() || s.group_deleting(&group.id);
    let width = if phone { 390.0 } else { column_width(s.crew_ui.pane_width.get()) };
    let sections = settings::crew_page(width, || {
        let mut out = vec![
            members(s, t, group, off, phone, layer),
            how_it_works(s, t, group, off, phone, layer),
            brief(s, t, group, off, phone),
        ];
        out.extend(here::on_page(s, t, group, phone));
        out.push(put_away(s, t, group, off, phone));
        out
    });
    // The banner already says why a read-only record cannot change.
    let note = locked.filter(|_| !s.crew.read_only).map(|why| {
        text(why).key("crew-group-locked").role("status").font(font(phone, 400.0)).color(c.muted_foreground).wrap()
    });
    let content = col()
        .key("crew-group-settings")
        .w_full()
        .max_w(if phone { 900.0 } else { COLUMN + 2.0 * PAD })
        .px(super::page::side(s, phone, PAD))
        .py(if phone { 24.0 } else { 32.0 })
        .gap(24.0)
        .children(note)
        .children(sections);
    let content = if phone { content } else { in_place(s, content) };
    Page::new("crew-group-about-page").bar(top(s, t, group, off, phone)).child(
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(rune::ScrollSpec { stick_bottom: false })
            .child(content)
            .thin_bar(t),
    )
}

fn edit_name(s: &mut State) -> &mut TextEdit {
    let ui = &mut s.crew_ui.groups;
    match &mut ui.name {
        Some(name) => &mut name.edit,
        None => &mut ui.scratch,
    }
}

/// Back, "About <name>", and the name's own field while it is being changed.
fn top(s: &State, t: &'static Tokens, group: &CrewGroupView, off: bool, phone: bool) -> El {
    let c = &t.colors;
    let side = if phone { 44.0 } else { 28.0 };
    let bar = row()
        .key("crew-group-about-bar")
        .w_full()
        .h(if phone { ui::mobile::HEADER } else { ui::shell::TOP_ROW })
        .pl(if phone { BACK_AT } else { 8.0 })
        .pr(8.0)
        .gap(4.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        .child(back_to(t, group, phone).key("crew-group-about-back").on_press(|s: &mut State| s.leave_group_about()));
    if let Some(name) = &s.crew_ui.groups.name {
        let edit = &name.edit;
        // The words stay in the field until the host has them.
        let saving = s.crew_ui.groups.saving_name(&group.id);
        let (enter, save) = (group.id.clone(), group.id.clone());
        let field = panel_field_state(t, edit, "Name", phone, off || saving)
            .key("crew-group-rename-field")
            .label("Group name")
            .max_len(MAX_NAME_CHARS)
            .autofocus()
            .on_edit_menu(edit_name)
            .on_input_key(move |s: &mut State, key, _| match key.key {
                Key::Enter => {
                    s.save_group_name(&enter);
                    true
                }
                Key::Escape => {
                    s.crew_ui.groups.name = None;
                    true
                }
                _ => false,
            });
        let field = if phone { field.grow(1.0).min_w(0.0) } else { field.w(260.0) };
        return bar
            .child(field)
            .child(
                Button::new(if saving { "Saving…" } else { "Save" })
                    .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
                    .disabled(off || saving || !name_ok(&edit.text))
                    .build(t)
                    .key("crew-group-rename-save")
                    .min_h(side)
                    .on_press(move |s: &mut State| s.save_group_name(&save)),
            )
            .child(
                Button::new("Cancel")
                    .variant(ButtonVariant::Ghost)
                    .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
                    .build(t)
                    .key("crew-group-rename-cancel")
                    .min_h(side)
                    .on_press(|s: &mut State| s.crew_ui.groups.name = None),
            );
    }
    let id = group.id.clone();
    let title = text(format!("About {}", group.name))
        .font(if phone { sans(16.0, 500.0, 24.0) } else { sans(12.0, 500.0, 16.0) })
        .color(c.foreground)
        .role("heading")
        // The arrow brings room of its own, as on every page of a phone.
        .ml(if phone { -12.0 } else { 0.0 })
        .single_line()
        .truncate()
        .shrink()
        .min_w(0.0);
    let bar = bar.child(title).child(
        Button::icon_only(&i::EDIT, "Rename group", ButtonSize::IconXs)
            .variant(ButtonVariant::Ghost)
            .rest_ink(c.muted_foreground)
            .disabled(off)
            .build(t)
            .min_w(side)
            .min_h(side)
            .key("crew-group-rename")
            .on_press(move |s: &mut State| s.rename_group(&id)),
    );
    let rest = el().grow(1.0).h_full();
    // In Code this row is not the window's top.
    bar.child(if s.in_crew() { rest.window_drag() } else { rest })
}

fn members(s: &State, t: &'static Tokens, group: &CrewGroupView, off: bool, phone: bool, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let find = |id: &String| s.crew.members.iter().find(|m| m.id == *id);
    let mut rows: Vec<El> = group.members.iter().filter_map(find).map(|m| member_row(s, t, group, m, phone)).collect();
    // Nothing to press where nobody can be added: the note says why.
    if can_add(s, group) {
        let add = row()
            .key(ADD_ROW)
            .role("button")
            .label("Add someone")
            .w_full()
            .min_h(52.0)
            .px(14.0)
            .gap(12.0)
            .items_center()
            .child(icon(&i::PLUS, 14.0).color(c.muted_foreground).a11y_hidden())
            .child(text("Add someone").font(font(phone, 400.0)).color(c.secondary_foreground));
        rows.push(if off {
            add.disabled(true).opacity(0.5)
        } else {
            add_menu(s, t, group, phone, ADD_ROW, layer);
            add.focusable(true)
                .focus_ring(2.0, -2.0, c.focus_ring)
                .hover(c.row_hover)
                .on_press(|s: &mut State| s.overlays.open(ADD))
        });
    }
    row_menu(s, t, group, off, phone, layer);
    let mut note = match group.lead_name(&s.crew.members) {
        Some(lead) => format!("{lead} leads. Anyone can ask anyone in here."),
        None => "Anyone can ask anyone in here.".to_owned(),
    };
    if s.crew.members.iter().all(|m| group.members.contains(&m.id)) {
        note.push_str(" Your whole crew is in it.");
    } else if group.members.len() >= MAX_MEMBERS {
        note = format!("{note} {FULL}");
    }
    part(
        t,
        phone,
        "crew-group-members",
        "Who's in it",
        &group.members.len().to_string(),
        &note,
        vec![card(t, "crew-group-members-card", rows)],
    )
}

/// Whether there is a teammate to add, and room for them.
pub(super) fn can_add(s: &State, group: &CrewGroupView) -> bool {
    group.members.len() < MAX_MEMBERS && s.crew.members.iter().any(|m| !group.members.contains(&m.id))
}

/// Everyone who is not in the group, under the button keyed `anchor`.
pub(super) fn add_menu(s: &State, t: &'static Tokens, group: &CrewGroupView, phone: bool, anchor: &str, layer: &mut Vec<El>) {
    if !s.overlays.is_open(ADD) {
        return;
    }
    let mut menu =
        Menu::new(ADD).name("Add someone").open(true).touch(phone).max_height(360.0).on_close(|s: &mut State| s.close(ADD));
    for m in s.crew.members.iter().filter(|m| !group.members.contains(&m.id)) {
        let (group, member) = (group.id.clone(), m.id.clone());
        let face = super::member_view::avatar(s, m, 20.0, ui::crew_face::Motion::Still);
        menu = menu.item(MenuItem::new(m.name.clone()).leading(face).on_select(move |s: &mut State| {
            s.close(ADD);
            s.change_group(&group, Change::Add(member.clone()));
        }));
    }
    menu.overlay(t, layer, anchor);
}

fn member_row(s: &State, t: &'static Tokens, group: &CrewGroupView, m: &CrewMemberView, phone: bool) -> El {
    let c = &t.colors;
    let mut words = col().grow(1.0).min_w(0.0).child(
        text(m.name.clone()).font(font(phone, 500.0)).color(c.foreground).single_line().truncate_fade_width(FADE),
    );
    if !m.job.is_empty() {
        words = words.child(
            text(m.job.clone()).font(font(phone, 400.0)).color(c.muted_foreground).single_line().truncate_fade_width(FADE),
        );
    }
    let leads = (group.lead.as_ref() == Some(&m.id)).then(|| {
        row()
            .key(format!("crew-group-leads-{}", m.id))
            .h(if phone { 24.0 } else { 20.0 })
            .px(7.0)
            .items_center()
            .radius(6.0)
            .fill(c.muted)
            .child(text("Leads").font(font(phone, 400.0)).color(c.secondary_foreground))
    });
    let id = m.id.clone();
    row()
        .key(format!("crew-group-member-{}", m.id))
        .w_full()
        .min_h(if phone { 58.0 } else { 48.0 })
        .px(14.0)
        .py(8.0)
        .gap(12.0)
        .items_center()
        .child(super::member_view::avatar_on_page(s, m, 28.0, ui::crew_face::Motion::Still))
        .child(words)
        .children(leads)
        .child(
            Button::icon_only(&i::MORE_HORIZONTAL, format!("More for {}", m.name), ButtonSize::IconXs)
                .variant(ButtonVariant::Ghost)
                .rest_ink(c.muted_foreground)
                .build(t)
                .min_w(if phone { 44.0 } else { 24.0 })
                .min_h(if phone { 44.0 } else { 24.0 })
                .key(format!("crew-group-more-{}", m.id))
                .on_press(move |s: &mut State| s.crew_ui.groups.menu = Some(id.clone())),
        )
}

fn row_menu(s: &State, t: &'static Tokens, group: &CrewGroupView, off: bool, phone: bool, layer: &mut Vec<El>) {
    let Some(id) = s.crew_ui.groups.menu.as_ref().filter(|id| group.members.contains(id)) else { return };
    let (chat, lead, leaver) = (id.clone(), id.clone(), id.clone());
    let (led, left) = (group.id.clone(), group.id.clone());
    let last = group.members.len() < 2;
    let remove = MenuItem::new("Remove from group").destructive().disabled(off || last).on_select(move |s: &mut State| {
        s.crew_ui.groups.menu = None;
        s.remove_from_group(&left, &leaver);
    });
    Menu::new(ROW_MENU)
        .name("Teammate")
        .open(true)
        .touch(phone)
        .on_close(|s: &mut State| s.crew_ui.groups.menu = None)
        .item(MenuItem::new("Make lead").disabled(off || group.lead.as_ref() == Some(id)).on_select(
            move |s: &mut State| {
                s.crew_ui.groups.menu = None;
                s.change_group(&led, Change::Lead(Some(lead.clone())));
            },
        ))
        .item(MenuItem::new("Open chat").on_select(move |s: &mut State| s.open_member_here(&chat)))
        .separator()
        .item(if last { remove.help("A group keeps at least one teammate.") } else { remove })
        .overlay(t, layer, &format!("crew-group-more-{id}"));
}

fn how_it_works(s: &State, t: &'static Tokens, group: &CrewGroupView, off: bool, phone: bool, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let who = Answerers::of(s, &group.members, group.who_answers(), group.lead.as_ref());
    let at = |menu, key| At { menu, key, locked: off, phone };
    let id = group.id.clone();
    let answers = who.pick(s, t, at(ANSWERS, "crew-group-answers-pick"), layer, move |s, answers| {
        s.change_group(&id, Change::Answers(answers));
    });
    let id = group.id.clone();
    let lead = who.pick_lead(s, t, at(LEAD, "crew-group-lead-pick"), layer, move |s, lead| {
        s.change_group(&id, Change::Lead(Some(lead)));
    });
    let labels = hop_labels();
    let options: Vec<&str> = labels.iter().map(String::as_str).collect();
    let picked = usize::from(group.hop_cap.saturating_sub(MIN_HOPS));
    let times = options.get(picked).copied().unwrap_or_default();
    let hops = picker(t, "crew-group-hops-pick", ASK_AFTER, times, s.overlays.is_open(HOPS), off, phone, |s| s.overlays.open(HOPS));
    let id = group.id.clone();
    choices(s, t, HOPS, "crew-group-hops-pick", ASK_AFTER, &options, Some(picked), layer, move |s, n| {
        s.change_group(&id, Change::Hops(MIN_HOPS + n as u8));
    });
    let note = format!("{ANSWERS_NOTE}.\n{}", who.note());
    let mut rows = vec![setting(t, "crew-group-answers-row", WHO_ANSWERS, &note, under_words(answers, phone), true, phone)];
    rows.extend(lead.map(|lead| setting(t, "crew-group-lead-row", WHO_LEADS, who.lead_note(), under_words(lead, phone), true, phone)));
    rows.push(setting(t, "crew-group-hops-row", ASK_AFTER, HOPS_NOTE, under_words(hops, phone), true, phone));
    let mut under = Vec::new();
    if s.group_approvals_offered() {
        let id = group.id.clone();
        let acts = before_acting(t, "crew-group-acts", group.just_do_it(), off, phone, move |s, on| {
            s.change_group(&id, Change::JustDoIt(on));
        });
        rows.push(setting(t, "crew-group-acts-row", ACTS, ACTS_NOTE, acts, true, phone));
        rows.extend(group.just_do_it().then(|| at_once(s, t, "crew-group-acts-warning", phone)));
        let notes = asks_notes(s, group);
        let warned = !notes.is_empty();
        // On an older Troupe the one line says it all.
        let why = !group.just_do_it() && s.crew.asks.as_ref().is_some_and(|asks| asks.holds_groups());
        under.extend(notes.into_iter().map(|note| asks_line(s, t, note, phone, layer)));
        if why {
            let open = s.crew_ui.groups.why;
            let label = if warned { "Why?" } else { "Does it always ask?" };
            under.push(
                fold(t, "crew-group-asks-why", label, open, phone).on_press(|s: &mut State| s.crew_ui.groups.why = !s.crew_ui.groups.why),
            );
            under.extend(open.then(|| {
                text(WHY).key("crew-group-asks-because").font(font(phone, 400.0)).color(c.muted_foreground).wrap()
            }));
        }
    }
    if let Some(on) = group.told_elsewhere() {
        let id = group.id.clone();
        let size = if phone { SwitchSize::Default } else { SwitchSize::Sm };
        let told = Switch::new(on).size(size).label(TOLD).disabled(off).build(t).key("crew-group-told").shrink_by(0.0);
        let told = pressed(told, off, move |s| s.change_group(&id, Change::ToldElsewhere(!on)));
        rows.push(setting(t, "crew-group-told-row", TOLD, TOLD_NOTE, told, false, phone));
    }
    let mut body = vec![card(t, "crew-group-rules-card", rows)];
    if !under.is_empty() {
        body.push(col().key("crew-group-asks").w_full().gap(4.0).items_start().children(under));
    }
    part(t, phone, "crew-group-rules", "How it works", "", "", body)
}

/// One line for whom "Ask me first" does not hold, and the way to what the user can do about it.
fn asks_line(s: &State, t: &'static Tokens, note: Note, phone: bool, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let (key, menu, older) = (note.key(), note.pick_ai(), note.is_older());
    let words = text(note.words).font(font(phone, 400.0)).color(c.muted_foreground).wrap().min_w(0.0);
    let line = if phone { col().items_start() } else { row().min_h(28.0).gap(8.0).items_center() };
    let line = line.key(key).w_full();
    let Some(menu) = menu else {
        let update = older.then(|| how_to_update(t, if phone { ButtonSize::Touch } else { ButtonSize::Xs }));
        return line.child(if phone { words.w_full() } else { words.shrink() }).gap(8.0).children(update);
    };
    let anchor = format!("{key}-pick");
    if s.overlays.is_open(menu) {
        let close = move |s: &mut State| s.close(menu);
        let mut names = Menu::new(menu).name("Pick another AI for").open(true).touch(phone).max_height(360.0).on_close(close);
        for (id, name) in &note.who {
            let id = id.clone();
            names = names.item(MenuItem::new(name.clone()).on_select(move |s: &mut State| s.pick_another_ai(&id)));
        }
        names.overlay(t, layer, &anchor);
    }
    let one = <[_; 1]>::try_from(note.who).ok().map(|[(id, _)]| id);
    let pick = Button::new("Pick another AI")
        .variant(ButtonVariant::Ghost)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
        .build(t)
        .shrink_by(0.0)
        .key(anchor)
        .on_press(move |s: &mut State| match &one {
            Some(id) => s.pick_another_ai(id),
            None => s.overlays.open(menu),
        });
    if phone { line.child(words.w_full()).child(pick.ml(-16.0)) } else { line.child(words.shrink()).child(pick) }
}

fn brief(s: &State, t: &'static Tokens, group: &CrewGroupView, off: bool, phone: bool) -> El {
    let c = &t.colors;
    let note = match group.members.len() {
        1 => "What a teammate remembers alone is kept apart.".to_owned(),
        n => format!("Shared by all {n}. What a teammate remembers alone is kept apart."),
    };
    let mut body = Vec::new();
    if let Some(brief) = s.crew_ui.groups.brief(&group.id) {
        let saving = s.crew_ui.groups.saving_brief(&group.id);
        let (edited, typed, sent) = (group.id.clone(), group.id.clone(), group.id.clone());
        body.push(
            Textarea::new(&brief.edit)
                .label("What everyone here knows")
                .placeholder("Prices, opening hours, how we say things")
                .rows(4)
                .coarse(phone)
                .disabled(off || saving)
                .build(t)
                .key("crew-group-brief")
                .w_full()
                .max_len(MAX_BRIEF_BYTES)
                .on_edit_menu(move |s: &mut State| s.group_brief_edit(&edited))
                .on_input_change(move |s: &mut State, _| s.clip_group_brief(&typed))
                .on_input_key(move |s: &mut State, key, _| {
                    let send = key.key == Key::Enter && (key.mods.ctrl || key.mods.cmd);
                    if send {
                        s.save_group_brief(&sent);
                    }
                    send
                }),
        );
        let stored = s.crew.groups.iter().find(|g| g.id == group.id).map_or("", |g| g.brief.as_str());
        let elsewhere = brief.changed_elsewhere(stored);
        if elsewhere {
            body.push(
                text("Someone else changed this while you were typing. Saving replaces their words.")
                    .key("crew-group-brief-changed")
                    .role("status")
                    .font(font(phone, 400.0))
                    .color(c.warning)
                    .wrap(),
            );
        }
        let used = brief.edit.text.len();
        if used >= NEAR_CAP {
            let words = match MAX_BRIEF_BYTES.saturating_sub(used) {
                0 => "That's all that fits here.".to_owned(),
                left => format!("About {left} characters left"),
            };
            body.push(
                text(words)
                    .key("crew-group-brief-count")
                    .font(font(phone, 400.0))
                    .color(if used >= MAX_BRIEF_BYTES { c.warning } else { c.muted_foreground }),
            );
        }
        if brief.dirty() {
            let (back, save) = (group.id.clone(), group.id.clone());
            let height = if phone { 44.0 } else { 28.0 };
            body.push(
                row()
                    .key("crew-group-brief-actions")
                    .w_full()
                    .gap(8.0)
                    .justify_end()
                    .child(
                        Button::new(if elsewhere { "Use theirs" } else { "Cancel" })
                            .variant(ButtonVariant::Secondary)
                            .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
                            .disabled(saving)
                            .build(t)
                            .key("crew-group-brief-cancel")
                            .min_h(height)
                            .on_press(move |s: &mut State| s.use_saved_group_brief(&back)),
                    )
                    .child(
                        Button::new(if saving { "Saving…" } else { "Save" })
                            .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
                            .disabled(off || saving)
                            .build(t)
                            .key("crew-group-brief-save")
                            .min_h(height)
                            .on_press(move |s: &mut State| s.save_group_brief(&save)),
                    ),
            );
        }
    }
    part(t, phone, "crew-group-brief-section", "What everyone here knows", "", &note, body)
}

/// Archive and Delete, under the right-hand column.
fn put_away(s: &State, t: &'static Tokens, group: &CrewGroupView, off: bool, phone: bool) -> El {
    let size = if phone { ButtonSize::Touch } else { ButtonSize::Default };
    let button = |label: &str| Button::new(label).variant(ButtonVariant::Ghost).size(size).disabled(off);
    // A ghost button's words line up with the cards above it, not its unseen edge.
    let mut actions = row().key("body").grow(1.0).ml(-16.0).gap(8.0).flex_wrap();
    if s.group_approvals_offered() {
        let (id, archived) = (group.id.clone(), group.archived);
        actions = actions.child(
            button(if archived { "Bring back group" } else { "Archive group" })
                .build(t)
                .key("crew-group-archive")
                .min_h(44.0)
                .on_press(move |s: &mut State| s.archive_group(&id, !archived)),
        );
    }
    let id = group.id.clone();
    actions = actions.child(
        button(if s.group_deleting(&group.id) { "Deleting…" } else { "Delete group…" })
            .ink(t.colors.destructive)
            .build(t)
            .key("crew-group-delete")
            .min_h(44.0)
            .on_press(move |s: &mut State| s.crew_ui.groups.delete = Some(id.clone())),
    );
    if settings::split() {
        let left = el().w(settings::HEADING).h(1.0).a11y_hidden();
        return settings::split_row(t, "crew-group-put-away", "Archive or delete", left, actions);
    }
    actions
}

/// "Mia is" or "Mia and Raka are", for whoever works in the group now, and does not only read a
/// message. The rail counts all of them before the conversation is read.
fn working_now(s: &State, group: &str) -> Option<String> {
    let mut names: Vec<&str> = Vec::new();
    let mut read = 0;
    if let Some(room) = s.crew_ui.rooms.group(group) {
        for turn in room.room.turns().filter(|turn| turn.state == TurnState::Running) {
            if deciding::only_reads(s, room, turn) {
                read += 1;
            } else if !names.contains(&turn.member_name.as_str()) {
                names.push(&turn.member_name);
            }
        }
    }
    match names.len() {
        0 => (s.crew_ui.rooms.running(group) > read).then(|| "Somebody is".to_owned()),
        1 => Some(format!("{} is", names[0])),
        2 | 3 => Some(format!("{} are", name_list(&names))),
        n => Some(format!("{n} teammates are")),
    }
}

/// The question Delete asks.
pub(super) fn delete_dialog(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    let Some(group) = s.crew_ui.groups.delete.as_ref().and_then(|id| s.shown_group(id)) else { return };
    let now = working_now(s, &group.id).map_or_else(String::new, |who| format!("{who} working in it now. "));
    let what = match s.routines_that_go(&group.id) {
        Some(routines) => format!("The conversation, {routines} and what each teammate did for it"),
        None => "The conversation and what each teammate did for it".to_owned(),
    };
    let words = format!("{now}Work under way here stops. {what} are deleted. Their own chats stay.");
    ConfirmDialog::new("crew-group-delete", format!("Delete {}?", group.name), words)
        .variant(ConfirmVariant::Danger)
        .confirm_label("Delete group")
        .phone(phone)
        .open(true)
        .on_cancel(|s: &mut State| s.crew_ui.groups.delete = None)
        .on_confirm(|s: &mut State| s.delete_group())
        .build(t, layer);
}
