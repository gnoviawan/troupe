//! About this group (mockup 21): its members, how it works, what everyone in it knows, and the
//! ways to put it away. A page inside the group's own, so a saved place still opens the group.

use model::crew::CrewMemberView;
use model::crew_groups::{Change, CrewGroupView, DEFAULT_HOPS, MAX_BRIEF_BYTES, MAX_HOPS, MAX_MEMBERS, MAX_NAME_CHARS, MIN_HOPS};
use rune::{El, Key, TextEdit, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::ThinBar as _;
use ui::base::panel_styles::panel_field_state;
use ui::overlay::{ConfirmDialog, ConfirmVariant, FieldMenu, Menu, MenuItem};
use ui::settings::{self, Stepper, card};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Textarea};

use super::about::{COLUMN, PAD, column_width, section, section_meta};
use super::group_parts::{ACTS, ANSWERS as WHO_ANSWERS, ANSWERS_NOTE, Answerers, asks_notes, before_acting, setting};
use super::groups::{ADD, ANSWERS, name_ok};
use super::routine_parts::{FADE, choices, picker};
use crate::State;

const ROW_MENU: &str = "crew-group-member-menu";
const HOPS: &str = "Hand-offs before asking you";
/// The brief's counter shows once the text is this near the cap.
const NEAR_CAP: usize = MAX_BRIEF_BYTES - 512;

/// Words and their line height on a desktop window and on a phone.
fn font(phone: bool, weight: f32) -> rune::TextStyle {
    if phone { sans(15.0, weight, 20.0) } else { sans(12.0, weight, 16.0) }
}

pub(super) fn page(s: &State, t: &'static Tokens, group: &CrewGroupView, phone: bool, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let locked = s.groups_locked();
    let off = locked.is_some() || s.group_deleting(&group.id);
    let width = if phone { 390.0 } else { column_width(s.crew_ui.pane_width.get()) };
    let sections = settings::page(width, || {
        vec![
            members(s, t, group, off, phone, layer),
            how_it_works(s, t, group, off, phone, layer),
            brief(s, t, group, off, phone),
            put_away(s, t, group, off),
        ]
    });
    // The banner already says why a read-only record cannot change.
    let note = locked.filter(|_| !s.crew.read_only).map(|why| {
        text(why).key("crew-group-locked").role("status").font(font(phone, 400.0)).color(c.muted_foreground).wrap()
    });
    let content = col()
        .key("crew-group-settings")
        .w_full()
        .max_w(if phone { 900.0 } else { COLUMN + 2.0 * PAD })
        .px(if phone { 16.0 } else { PAD })
        .py(if phone { 24.0 } else { 32.0 })
        .gap(24.0)
        .children(note)
        .children(sections);
    col()
        .key("crew-group-about-page")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(top(s, t, group, off, phone))
        .children(phone.then(|| super::member_view::banner(s, t, true)))
        .child(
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
        Some(name) => name,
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
        .px(8.0)
        .gap(4.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        .child(
            Button::icon_only(&i::CHEVRON_LEFT, format!("Back to {}", group.name), ButtonSize::IconXs)
                .variant(ButtonVariant::Ghost)
                .build(t)
                .min_w(side)
                .min_h(side)
                .key("crew-group-about-back")
                .on_press(|s: &mut State| s.close_group_about()),
        );
    if let Some(edit) = &s.crew_ui.groups.name {
        let (enter, save) = (group.id.clone(), group.id.clone());
        let field = panel_field_state(t, edit, "Name", phone, off)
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
                Button::new("Save")
                    .size(ButtonSize::Xs)
                    .disabled(off || !name_ok(&edit.text))
                    .build(t)
                    .key("crew-group-rename-save")
                    .min_h(side)
                    .on_press(move |s: &mut State| s.save_group_name(&save)),
            )
            .child(
                Button::new("Cancel")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Xs)
                    .build(t)
                    .key("crew-group-rename-cancel")
                    .min_h(side)
                    .on_press(|s: &mut State| s.crew_ui.groups.name = None),
            );
    }
    let name = group.name.clone();
    let title = text(format!("About {}", group.name))
        .font(if phone { sans(16.0, 500.0, 24.0) } else { sans(12.0, 500.0, 16.0) })
        .color(c.foreground)
        .role("heading")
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
            .on_press(move |s: &mut State| {
                let mut edit = TextEdit::new(&name);
                edit.focused = true;
                s.crew_ui.groups.name = Some(edit);
            }),
    );
    let rest = el().grow(1.0).h_full();
    // Under a tab this row is no longer the window's top.
    bar.child(if s.group_has_tab() { rest } else { rest.window_drag() })
}

fn members(s: &State, t: &'static Tokens, group: &CrewGroupView, off: bool, phone: bool, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let inside = |m: &&CrewMemberView| group.members.contains(&m.id);
    let find = |id: &String| s.crew.members.iter().find(|m| m.id == *id);
    let mut rows: Vec<El> = group.members.iter().filter_map(find).map(|m| member_row(s, t, group, m, phone)).collect();
    let others: Vec<&CrewMemberView> = s.crew.members.iter().filter(|m| !inside(m)).collect();
    let why = if others.is_empty() {
        Some("Everyone on your crew is in this group.")
    } else {
        (group.members.len() >= MAX_MEMBERS).then_some("A group can have 32 members.")
    };
    let add = row()
        .key("crew-group-add-someone")
        .role("button")
        .label("Add someone")
        .w_full()
        .min_h(52.0)
        .px(14.0)
        .gap(12.0)
        .items_center()
        .child(icon(&i::PLUS, 14.0).color(c.muted_foreground).a11y_hidden())
        .child(text("Add someone").font(font(phone, 400.0)).color(c.secondary_foreground));
    rows.push(if off || why.is_some() {
        let add = add.disabled(true).opacity(0.5);
        if let Some(why) = why { add.help(why) } else { add }
    } else {
        add.focusable(true)
            .focus_ring(2.0, -2.0, c.focus_ring)
            .hover(c.row_hover)
            .on_press(|s: &mut State| s.overlays.open(ADD))
    });
    if s.overlays.is_open(ADD) && !off {
        let mut menu =
            Menu::new(ADD).name("Add someone").open(true).touch(phone).max_height(360.0).on_close(|s: &mut State| s.close(ADD));
        for m in others {
            let (group, member) = (group.id.clone(), m.id.clone());
            let face = super::member_view::avatar(s, m, 20.0, ui::crew_face::Motion::Still);
            menu = menu.item(MenuItem::new(m.name.clone()).leading(face).on_select(move |s: &mut State| {
                s.close(ADD);
                s.change_group(&group, Change::Add(member.clone()));
            }));
        }
        menu.overlay(t, layer, "crew-group-add-someone");
    }
    row_menu(s, t, group, off, phone, layer);
    let note = match group.lead_name(&s.crew.members) {
        Some(lead) => format!("{lead} leads. Anyone can ask anyone in here."),
        None => "Anyone can ask anyone in here.".to_owned(),
    };
    section_meta(
        t,
        "crew-group-members",
        "Members",
        &group.members.len().to_string(),
        &note,
        vec![card(t, "crew-group-members-card", rows)],
    )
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
        .child(super::member_view::avatar(s, m, 28.0, ui::crew_face::Motion::Still))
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
        s.change_group(&left, Change::Remove(leaver.clone()));
    });
    Menu::new(ROW_MENU)
        .name("Member")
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
        .item(if last { remove.help("A group keeps at least one member.") } else { remove })
        .overlay(t, layer, &format!("crew-group-more-{id}"));
}

fn how_it_works(s: &State, t: &'static Tokens, group: &CrewGroupView, off: bool, phone: bool, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let who = Answerers::of(s, &group.members, group.lead.as_ref());
    let answers =
        picker(
            t,
            "crew-group-answers-pick",
            WHO_ANSWERS,
            who.value(),
            s.overlays.is_open(ANSWERS),
            off,
            phone,
            |s| s.overlays.open(ANSWERS),
        );
    let (id, ids) = (group.id.clone(), who.ids.clone());
    choices(
        s,
        t,
        ANSWERS,
        "crew-group-answers-pick",
        WHO_ANSWERS,
        &who.options(),
        who.picked,
        layer,
        move |s, n| s.change_group(&id, Change::Lead(ids[n].clone())),
    );
    let hops = group.hop_cap;
    let stepper = Stepper {
        key: "crew-group-hops",
        label: HOPS,
        value: hops.to_string(),
        decrement: "Fewer hand-offs",
        increment: "More hand-offs",
        at_min: off || hops <= MIN_HOPS,
        at_max: off || hops >= MAX_HOPS,
        at_reset: true,
        reset: None,
    };
    let stepper = settings::stepper(t, stepper, |key, step| {
        let next = if key.ends_with("-inc") { hops + 1 } else { hops - 1 };
        let id = group.id.clone();
        step.on_press(move |s: &mut State| s.change_group(&id, Change::Hops(next)))
    });
    let mut rows = vec![
        setting(t, "crew-group-answers-row", WHO_ANSWERS, ANSWERS_NOTE, answers, false, phone),
        setting(t, "crew-group-hops-row", HOPS, &format!("The default is {DEFAULT_HOPS}"), stepper, false, phone),
    ];
    let mut notes = Vec::new();
    if s.group_approvals_offered() {
        let id = group.id.clone();
        let acts = before_acting(t, "crew-group-acts", group.just_do_it(), off, phone, move |s, on| {
            s.change_group(&id, Change::JustDoIt(on));
        });
        rows.push(setting(t, "crew-group-acts-row", ACTS, "A member's own Ask me first setting still counts", acts, true, phone));
        notes = asks_notes(s, group);
    }
    let mut body = vec![card(t, "crew-group-rules-card", rows)];
    body.extend(notes.into_iter().map(|note| {
        text(note.words)
            .key(note.key)
            .font(font(phone, 400.0))
            .color(c.muted_foreground)
            .wrap()
    }));
    section(t, "crew-group-rules", "How it works", "", body)
}

fn brief(s: &State, t: &'static Tokens, group: &CrewGroupView, off: bool, phone: bool) -> El {
    let c = &t.colors;
    let note = match group.members.len() {
        1 => "Each member keeps their own memory too.".to_owned(),
        n => format!("Shared by all {n}. Each member keeps their own memory too."),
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
        let bytes = brief.edit.text.len();
        if bytes >= NEAR_CAP {
            body.push(
                text(format!("{bytes} of {MAX_BRIEF_BYTES} bytes"))
                    .key("crew-group-brief-count")
                    .font(font(phone, 400.0))
                    .color(if bytes >= MAX_BRIEF_BYTES { c.warning } else { c.muted_foreground }),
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
                            .size(ButtonSize::Xs)
                            .disabled(saving)
                            .build(t)
                            .key("crew-group-brief-cancel")
                            .min_h(height)
                            .on_press(move |s: &mut State| s.use_saved_group_brief(&back)),
                    )
                    .child(
                        Button::new(if saving { "Saving…" } else { "Save" })
                            .size(ButtonSize::Xs)
                            .disabled(off || saving)
                            .build(t)
                            .key("crew-group-brief-save")
                            .min_h(height)
                            .on_press(move |s: &mut State| s.save_group_brief(&save)),
                    ),
            );
        }
    }
    section(t, "crew-group-brief-section", "What everyone here knows", &note, body)
}

/// Archive and Delete, under the right-hand column.
fn put_away(s: &State, t: &'static Tokens, group: &CrewGroupView, off: bool) -> El {
    let button = |label: &str| Button::new(label).variant(ButtonVariant::Ghost).disabled(off);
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

/// The question Delete asks.
pub(super) fn delete_dialog(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    let Some(group) = s.crew_ui.groups.delete.as_ref().and_then(|id| s.shown_group(id)) else { return };
    ConfirmDialog::new(
        "crew-group-delete",
        format!("Delete {}?", group.name),
        "Its conversation is deleted. Members keep what they did in their own chats.",
    )
    .variant(ConfirmVariant::Danger)
    .confirm_label("Delete group")
    .phone(phone)
    .open(true)
    .on_cancel(|s: &mut State| s.crew_ui.groups.delete = None)
    .on_confirm(|s: &mut State| s.delete_group())
    .build(t, layer);
}
