//! The Notes side panel and phone sheet (`components/notes/NotesPanel.tsx` and `NoteCard.tsx`):
//! the chat's note cards newest-on-top, excerpt wells that jump back to their source message,
//! comment editing, deletion with undo, and the foot's quick-add field.

use ui::overlay::FieldMenu as _;
use model::note_markdown::{CheckItem, NoteSegment};
use model::notes::{self, NoteColor, NoteKind, ThreadNote};
use rune::{Color, El, Key, col, el, row, text, text_input};
use theme::Tokens;
use ui::ThinBar as _;
use theme::icons as i;
use ui::markdown::Hooks;
use ui::type_::{TEXT_BASE, TEXT_SM, TEXT_TOUCH, TEXT_XS, TEXT_XS_MEDIUM, TEXT_XS_RELAXED};
use ui::{Button, ButtonSize, ButtonVariant, IconActionButton, IconActionSize};

use crate::State;

fn color(t: &Tokens, note: &ThreadNote) -> Color {
    let c = &t.colors;
    match note.color {
        NoteColor::Amber => c.project_yellow,
        NoteColor::Violet => c.project_purple,
        NoteColor::Blue => c.project_blue,
        NoteColor::Emerald => c.project_green,
        NoteColor::Neutral => c.muted_foreground,
    }
}

fn source_of(s: &State, chat: &str, note: &ThreadNote) -> notes::NoteSource {
    let messages = s.session.chat.acp.messages.get(chat).map_or(&[][..], Vec::as_slice);
    notes::resolve_source(note, messages, s.session.chat.acp.history_complete(chat))
}

fn note_card(s: &State, t: &'static Tokens, chat: &str, note: &ThreadNote, phone: bool, wide: bool) -> El {
    let c = &t.colors;
    let ink = color(t, note);
    let editing = s.session.chat.notes.editing.as_deref() == Some(&note.id);
    let source = source_of(s, chat, note);
    // An unloaded source pages older history in (`jumpToNote`).
    let can_jump = matches!(source, notes::NoteSource::Live { .. }) || (matches!(source, notes::NoteSource::Unloaded) && note.source_message_id.is_some());
    let title = notes::note_title(note);
    let id = note.id.clone();
    // The card's footer meta (`NoteCard`'s footer): the author, a middle dot, then the relative
    // time. The kind lives in the card's accessible label.
    let relative = model::remote_cache::format_relative_time_ms(note.created_at.max(0.0) as u64, crate::ids::now_ms() as u64);
    let mut meta = row().items_center().gap(4.0).min_w(0.0).grow(1.0).help(notes::note_kind_label(note));
    if let Some(author) = note.source_author.as_deref().map(str::trim).filter(|a| !a.is_empty()) {
        meta = meta
            .child(text(author.to_owned()).font(TEXT_XS).color(c.muted_foreground).single_line().truncate().min_w(0.0))
            .child(text("·").font(TEXT_XS).color(c.muted_foreground).a11y_hidden());
    }
    meta = meta.child(text(relative).font(TEXT_XS).color(c.muted_foreground).single_line());
    // The card's actions: hidden until the card is hovered or holds focus, and always shown on a
    // touch screen (`NoteCard`'s `opacity-0 … pointer-coarse:opacity-100`). Editing hides them.
    let mut actions = row().key(format!("note-actions-{id}")).gap(if phone { 12.0 } else { 2.0 }).items_center();
    if !phone {
        actions = actions.group_opacity(0.0, 1.0);
    }
    if !editing {
        let (mention_chat, mention_id) = (chat.to_owned(), id.clone());
        actions = actions.child(
            IconActionButton::new(&i::AT_SIGN, "Mention in the composer")
                .size(IconActionSize::Sm)
                .build(t)
                .on_press(move |s: &mut State, tx: &mut rune::Tx| s.mention_note(&mention_chat, &mention_id, tx)),
        );
        let edit_id = id.clone();
        actions = actions.child(
            IconActionButton::new(&i::EDIT, "Edit note")
                .size(IconActionSize::Sm)
                .build(t)
                .on_press(move |s: &mut State| s.note_start_edit(&edit_id)),
        );
        let (delete_chat, delete_id) = (chat.to_owned(), id.clone());
        actions = actions.child(
            IconActionButton::new(&i::TRASH2, "Delete note")
                .size(IconActionSize::Sm)
                .build(t)
                .on_press(move |s: &mut State| s.note_delete(&delete_chat, &delete_id)),
        );
    }
    // Its own line under the note, as React's `<footer>`; the meta hides on a narrow panel
    // (`@[220px]/notes:flex`) while the actions stay.
    let mut footer = row()
        .key(format!("note-footer-{id}"))
        .w_full()
        .min_h(if phone { 36.0 } else { 24.0 })
        .gap(6.0)
        .items_center()
        .child(el().size(8.0, 8.0).radius(4.0).fill(ink).a11y_hidden());
    footer = if wide { footer.child(meta) } else { footer.child(el().grow(1.0)) };
    footer = footer.child(actions);

    let mut body = col().w_full().gap(8.0);
    if note.kind == NoteKind::Excerpt {
        let excerpt = note.excerpt.clone().unwrap_or_default();
        let mut well = col()
            .key(format!("note-excerpt-{id}"))
            .w_full()
            .px(10.0)
            .py(8.0)
            .radius(8.0)
            .fill(c.muted.alpha(0.45))
            .border_sides([0.0, 0.0, 0.0, 2.0], ink)
            .child(
                text(excerpt)
                    .font(if phone { TEXT_TOUCH } else { TEXT_XS_RELAXED })
                    .color(c.foreground)
                    .wrap()
                    .selectable(true),
            );
        if can_jump {
            let (jump_chat, jump_id) = (chat.to_owned(), id.clone());
            well = well
                .role("button")
                .label(format!("Jump to the excerpt in the chat: {title}"))
                .focusable(true)
                .on_press(move |s: &mut State, tx: &mut rune::Tx| s.note_jump(&jump_chat, &jump_id, tx));
        } else if matches!(source, notes::NoteSource::Gone) {
            well = well.child(
                text("The message this came from was deleted or compacted")
                    .font(TEXT_XS)
                    .color(c.muted_foreground)
                    .wrap(),
            );
        }
        body = body.child(well);
    }

    if editing {
        let edit = s.session.chat.notes.edits.get(&note.id).cloned().unwrap_or_else(|| rune::TextEdit::new(&note.comment));
        let (edit_chat, edit_id, cancel_id) = (chat.to_owned(), id.clone(), id.clone());
        let seed = note.comment.clone();
        let field = text_input(&edit, if phone { TEXT_BASE } else { TEXT_SM })
            .key(format!("note-edit-{id}"))
            .label(if note.kind == NoteKind::Excerpt { "Your note on this excerpt" } else { "Note" })
            .placeholder(edit_placeholder(note.kind), c.muted_foreground)
            .color(c.foreground)
            .w_full()
            .min_h(72.0)
            .px(10.0)
            .py(8.0)
            .radius(8.0)
            .fill(c.card)
            .border(1.0, c.field_border)
            .focus_within_ring(1.0, -1.0, c.focus_ring)
            .on_edit_menu(rune::edit_access(move |s: &mut State| s.session.chat.notes.edits.entry(edit_id.clone()).or_insert_with(|| rune::TextEdit::new(&seed))));
        let save_chat = edit_chat.clone();
        let save_id = id.clone();
        let buttons = row()
            .w_full()
            .justify_end()
            .gap(6.0)
            .child(
                Button::new("Cancel")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Xs)
                    .build(t)
                    .on_press(move |s: &mut State| s.note_cancel_edit(&cancel_id)),
            )
            .child(
                Button::new("Save")
                    .variant(ButtonVariant::Secondary)
                    .size(ButtonSize::Xs)
                    .build(t)
                    .on_press(move |s: &mut State| s.note_save_edit(&save_chat, &save_id)),
            );
        body = body.child(field).child(buttons);
    } else if !note.comment.is_empty() {
        body = body.child(note_markdown(t, chat, &id, &note.comment, phone));
    } else if note.kind == NoteKind::Freeform {
        body = body.child(
            text("Empty note")
                .font(TEXT_XS)
                .color(c.muted_foreground)
                .wrap(),
        );
    }

    let mut card = col()
        .key(format!("note-card-{id}"))
        .w_full()
        .gap(8.0)
        .padding(10.0)
        .radius(12.0)
        .fill(c.card)
        .border(1.0, c.border);
    // The hover group its actions read (`group-hover/card`).
    if !phone {
        card = card.hover_group();
    }
    card.child(body).child(footer)
}

/// The edit field's placeholder (`NoteCard.tsx:222`); the quick-add field's is "Add a note…".
pub(crate) fn edit_placeholder(kind: NoteKind) -> &'static str {
    if kind == NoteKind::Excerpt { "Add your note…" } else { "Write a note…" }
}

fn quick_add(s: &State, t: &'static Tokens, chat: &str, phone: bool) -> El {
    let draft_chat = chat.to_owned();
    let Some(draft) = s.session.chat.notes.drafts.get(chat) else {
        // The field is created on first edit; an empty placeholder edit draws before that.
        let empty = rune::TextEdit::new("");
        return quick_add_field(t, chat, &empty, phone);
    };
    let _ = draft_chat;
    quick_add_field(t, chat, draft, phone)
}

fn quick_add_field(t: &'static Tokens, chat: &str, draft: &rune::TextEdit, phone: bool) -> El {
    let c = &t.colors;
    let chat_edit = chat.to_owned();
    let chat_key = chat.to_owned();
    let input = text_input(draft, if phone { TEXT_BASE } else { TEXT_SM })
        .key(format!("note-quick-add-{chat}"))
        .label("Add a note")
        .placeholder("Add a note…", c.muted_foreground)
        .color(c.foreground)
        .w_full()
        .min_h(if phone { 40.0 } else { 28.0 })
        .px(10.0)
        .py(5.0)
        .on_edit_menu(rune::edit_access(move |s: &mut State| s.session.chat.notes.draft_mut(&chat_edit)))
        .on_input_key(move |s: &mut State, key: &rune::KeyEvent, _tx: &mut rune::Tx| {
            if key.key == Key::Enter && !key.mods.shift {
                s.submit_note(&chat_key);
                return true;
            }
            false
        });
    let check_chat = chat.to_owned();
    row()
        .key(format!("note-quick-add-band-{chat}"))
        .w_full()
        .items_end()
        .gap(4.0)
        .pr(4.0)
        .radius(8.0)
        .fill(c.card)
        .border(0.5, c.border)
        .child(input)
        .child(
            ui::quiet_icon_button(t, &i::LIST_CHECKS, "Add a checklist item", if phone { 32.0 } else { 24.0 }, 13.0)
                .key(format!("note-checklist-{chat}"))
                .on_press(move |s: &mut State| {
                    s.session.chat.notes.draft_mut(&check_chat).insert("- [ ] ");
                }),
        )
        .child(text("↵").font(TEXT_XS).color(c.muted_foreground).pb(5.0).a11y_hidden())
}

/// The panel body for `chat`; `None` is the no-chat state. The side panel frame supplies the
/// Notes header; the phone sheet supplies its own.
pub fn panel(s: &State, t: &'static Tokens, chat: Option<&str>, phone: bool) -> El {
    let c = &t.colors;
    let Some(chat) = chat else {
        return col().w_full().grow(1.0).min_h(0.0).child(
            text("Open a chat to keep notes on it.")
                .font(TEXT_XS)
                .color(c.muted_foreground)
                .padding(12.0)
                .wrap(),
        );
    };
    if s.session.chat.notes.is_unreadable(chat) {
        return col().w_full().grow(1.0).min_h(0.0).center().child(
            text("Couldn't load notes").font(TEXT_XS_MEDIUM).color(c.foreground),
        );
    }
    if s.session.chat.notes.is_loading(chat) {
        return col().w_full().grow(1.0).min_h(0.0).center().child(
            text("Loading notes…").font(TEXT_XS).color(c.muted_foreground),
        );
    }
    let notes = s.notes_of(chat);
    // React's notes container query (`@[220px]/notes`): the meta line hides on a narrow side
    // panel. The phone sheet is always wide enough.
    let wide = phone || s.width(crate::Edge::SidePanel) >= 220.0;
    let mut list = col()
        .key(format!("notes-list-{chat}"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(8.0)
        .padding(8.0)
        .scroll(rune::ScrollSpec { stick_bottom: false });
    // The Save to Notes chip held over the list: where its excerpt would land.
    let slot = s.note_drop_slot(chat);
    if notes.is_empty() {
        let active = slot.is_some();
        list = list.child(
            col()
                .key("notes-empty-drop-zone")
                .w_full()
                .grow(1.0)
                .center()
                .gap(4.0)
                .radius(8.0)
                .border(1.0, if active { c.primary_fill } else { c.border })
                .fill(if active { c.primary_fill.alpha(0.04) } else { rune::Color::TRANSPARENT })
                .px(16.0)
                .py(32.0)
                // Nothing drags onto the phone's Notes sheet, so it names only the button.
                .child(text(if phone { "No notes yet" } else { "Drop a selection here" }).font(TEXT_XS_MEDIUM).color(c.foreground))
                .child(text(if phone { "Select chat text and tap Save to Notes" } else { "or select chat text and click Save to Notes" }).font(TEXT_XS).color(c.muted_foreground).wrap().center()),
        );
    } else {
        for (n, note) in notes.iter().enumerate() {
            if slot == Some(n) {
                list = list.child(drop_line(t, n));
            }
            list = list.child(note_card(s, t, chat, note, phone, wide));
        }
        if slot == Some(notes.len()) {
            list = list.child(drop_line(t, notes.len()));
        }
    }
    col()
        .key(format!("notes-panel-{chat}"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(list.thin_bar(t))
        .child(col().w_full().border_sides([0.5, 0.0, 0.0, 0.0], c.border).padding(8.0).child(quick_add(s, t, chat, phone)))
}

/// `DropLine`: a 2 px bar between two cards; its negative margins cancel its height and the
/// extra gap, so the cards do not move.
fn drop_line(t: &'static Tokens, slot: usize) -> El {
    rune::el().key(format!("notes-drop-line-{slot}")).w_full().h(2.0).my(-5.0).radius(1.0).fill(t.colors.primary_fill).a11y_hidden()
}

/// The phone sheet title's chat notes.
pub const NOTES_SHEET: &str = "phone-notes";

/// `NoteMarkdown`: the body's prose as Markdown, with checklist lines as live checkboxes.
fn note_markdown(t: &'static Tokens, chat: &str, id: &str, source: &str, phone: bool) -> El {
    let mut out = col().w_full().gap(4.0);
    for (n, segment) in model::note_markdown::note_segments(source).into_iter().enumerate() {
        out = out.child(match segment {
            NoteSegment::Prose(md) => {
                let mut hooks = Hooks::default();
                crate::link_open::bind(&mut hooks);
                crate::markdown_links::bind_note_links(&mut hooks);
                ui::markdown::prose::<State>(t, &format!("note-md-{id}-{n}"), &md, false, &hooks)
            },
            NoteSegment::Checklist(items) => col().w_full().children(items.into_iter().map(|item| check_row(t, chat, id, item, phone))),
        });
    }
    out
}

/// `ChecklistItem`: a 13px box (filled with a check when done), then the item's text; the
/// whole row toggles, and grows to a 44px target on the phone.
fn check_row(t: &'static Tokens, chat: &str, id: &str, item: CheckItem, phone: bool) -> El {
    let c = &t.colors;
    // Centred on the first line: 20 px on a desktop pointer, 24 on the phone floor.
    let mut mark = row().size(13.0, 13.0).mt(if phone { 5.5 } else { 3.5 }).radius(4.0).center();
    mark = if item.checked {
        mark.fill(c.primary_fill).border(0.5, c.primary_fill).child(rune::icon(&i::CHECK, 10.0).color(c.primary_foreground).a11y_hidden())
    } else {
        mark.fill(c.background).border(0.5, c.field_border)
    };
    let len = item.text.len();
    let mut words = text(item.text).font(if phone { TEXT_TOUCH } else { TEXT_SM }).color(c.foreground).wrap().min_w(0.0).grow(1.0);
    if item.checked {
        words = words.color(c.muted_foreground).strike(0, len, Some(c.muted_foreground));
    }
    let (chat, note, line) = (chat.to_owned(), id.to_owned(), item.line);
    row()
        .key(format!("note-check-{id}-{line}"))
        .role("checkbox")
        .label(if item.checked { "Mark as not done" } else { "Mark as done" })
        .checked(item.checked)
        .focusable(true)
        .w_full()
        .items_start()
        .gap(8.0)
        .py(if phone { 12.0 } else { 0.0 })
        .child(mark)
        .child(words)
        .on_press(move |s: &mut State| s.note_toggle_item(&chat, &note, line))
}

/// The track's inset from the top and bottom of the chat viewport (`RAIL_INSET_PX`).
const RAIL_INSET: f32 = 24.0;
const RAIL_WIDTH: f32 = 24.0;
/// Each later dot on a shared spot steps down this far (`STACK_OFFSET_PX`).
const STACK_OFFSET: f32 = 7.0;

/// `NoteMinimapRail`: a thin track on the chat's left edge with one dot per live excerpt note,
/// placed where its message sits in the loaded thread; a dot jumps to its excerpt. None while
/// the chat has no live excerpt notes.
pub(crate) fn minimap_rail(s: &State, t: &'static Tokens, chat: &str) -> Option<El> {
    let notes = s.notes_of(chat);
    if !notes.iter().any(|n| n.kind == NoteKind::Excerpt) {
        return None;
    }
    let messages = s.session.chat.acp.messages.get(chat).map_or(&[][..], Vec::as_slice);
    let ids: Vec<&str> = messages.iter().map(|m| m.id.as_str()).collect();
    let live: Vec<(&ThreadNote, String)> = notes
        .iter()
        .filter_map(|note| match source_of(s, chat, note) {
            notes::NoteSource::Live { message_id } => Some((note, message_id)),
            _ => None,
        })
        .collect();
    let dots = notes::rail_dots(&ids, &live);
    if dots.is_empty() {
        return None;
    }
    // Spots (an anchor dot and the dots stacked under it) laid out by flex weights: the gap
    // before each spot grows by the distance from the previous one.
    let mut spots: Vec<(f32, Vec<&notes::RailDot>)> = Vec::new();
    for dot in &dots {
        match spots.last_mut() {
            Some((_, group)) if dot.stack > 0 => group.push(dot),
            _ => spots.push((dot.fraction, vec![dot])),
        }
    }
    let c = &t.colors;
    let mut rail = col()
        .key(format!("note-rail-{chat}"))
        .label("Note positions in this chat")
        .w(RAIL_WIDTH)
        .pin(Some(0.0), Some(RAIL_INSET), None, Some(RAIL_INSET))
        .child(el().w(1.0).fill(c.border).pin(Some(RAIL_WIDTH / 2.0 - 0.5), Some(0.0), None, Some(0.0)).a11y_hidden());
    let mut at = 0.0;
    for (fraction, group) in spots {
        rail = rail.child(el().w(RAIL_WIDTH).grow(fraction - at).min_h(0.0));
        at = fraction;
        let height = RAIL_WIDTH + STACK_OFFSET * (group.len() - 1) as f32;
        let mut spot = el().w(RAIL_WIDTH).h(height).mt(-RAIL_WIDTH / 2.0);
        for (n, dot) in group.into_iter().enumerate() {
            let Some(note) = notes::find_note(notes, &dot.note_id) else { continue };
            spot = spot.child(rail_dot(t, chat, note).pin(Some(0.0), Some(STACK_OFFSET * n as f32), None, None));
        }
        rail = rail.child(spot);
    }
    Some(rail.child(el().w(RAIL_WIDTH).grow((1.0 - at).max(0.0)).min_h(0.0)))
}

fn rail_dot(t: &'static Tokens, chat: &str, note: &ThreadNote) -> El {
    let title = notes::note_title(note);
    let (jump_chat, jump_id) = (chat.to_owned(), note.id.clone());
    row()
        .key(format!("note-rail-dot-{}", note.id))
        .role("button")
        .label(format!("Jump to note: {title}"))
        .help(title)
        .size(RAIL_WIDTH, RAIL_WIDTH)
        .center()
        .radius(RAIL_WIDTH / 2.0)
        .focusable(true)
        .child(el().size(6.0, 6.0).radius(3.0).fill(color(t, note)).border(2.0, t.colors.background).a11y_hidden())
        .on_press(move |s: &mut State, tx: &mut rune::Tx| s.note_jump(&jump_chat, &jump_id, tx))
}
