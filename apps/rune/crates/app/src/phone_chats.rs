//! The drawer's view tabs, its chat search and its Chats list (`MobileShellDrawer`'s section
//! nav and search, `MobileRecentsList`): the Chats tab carries the attention badge, the search
//! has Clear search, and the list says when there is no chat or the search matched none.

use model::chats::Chat;
use model::phone_shell;
use rune::{El, col, el, icon, row, text, text_input};
use theme::Tokens;
use ui::mobile::{self, TOUCH};
use ui::type_::sans;

use crate::phone::{SEARCH_PLACEHOLDER, glyph};
use crate::phone_terminals::Section;
use crate::{DRAWER, State};

/// The search field's key, which Clear search hands focus back to.
pub const SEARCH_FIELD: &str = "drawer-search-field";

/// The section tabs (`SECTION_NAV`). The Chats tab's name and its `CountBadge` (`max={9}`)
/// carry how many of the project's other chats need the user.
pub fn tabs(s: &State, t: &'static Tokens, attention: usize) -> El {
    let c = &t.colors;
    let section = s.phone.section;
    let tab = |name: &str, label: String, on: bool, badge: usize| {
        let mut glyph_box = el().child(icon(glyph(name), 16.0).color(c.foreground));
        if badge > 0 {
            // `-right-2.5 -top-2 h-4 min-w-4 text-3xs`, over the 16 px glyph.
            glyph_box = glyph_box.child(
                ui::CountBadge::new(badge as u64)
                    .max(9)
                    .text_size(ui::type_::MICRO)
                    .build(t)
                    .key("drawer-attention-badge")
                    .absolute(6.0, -8.0)
                    .h(16.0)
                    .min_w(16.0)
                    .a11y_hidden(),
            );
        }
        let mut e = row()
            .role("tab")
            .label(label)
            .focus_selected(on)
            .grow(1.0)
            .h(44.0)
            .center()
            .radius(22.0)
            .child(glyph_box);
        if on {
            e = e.fill(c.background);
        }
        e
    };
    row()
        .key("drawer-tabs")
        .role("tablist")
        .label("Views")
        .mx(8.0)
        .padding(4.0)
        .radius(26.0)
        .fill(c.secondary)
        .child(
            tab("MessageSquare", phone_shell::chats_tab_label(attention), section == Section::Chats, attention)
                .key("drawer-tab-chats")
                .on_press(|s: &mut State| s.drawer_section(Section::Chats)),
        )
        .child(
            tab("TerminalSquare", "Terminals".to_owned(), section == Section::Terminals, 0)
                .key("drawer-tab-terminals")
                .on_press(|s: &mut State| s.drawer_section(Section::Terminals)),
        )
        .child(
            tab("FileCode", "Editors".to_owned(), section == Section::Editors, 0)
                .key("drawer-tab-editors")
                .on_press(|s: &mut State| s.drawer_section(Section::Editors)),
        )
        .child(tab("Github", "GitHub".to_owned(), false, 0).on_press(|s: &mut State| {
            s.close(DRAWER);
            s.overlays.open(crate::github::GITHUB_SHEET);
        }))
}

/// The chat search: a pill field with the search glyph, and Clear search (a 44 px X at its
/// end) while it holds text, which empties it and puts focus back in it.
pub fn search(s: &State, t: &'static Tokens) -> El {
    let c = &t.colors;
    let typed = !s.phone.query.text.is_empty();
    let mut search = el()
        .key("drawer-search")
        .mx(8.0)
        .mt(12.0)
        .child(
            text_input(&s.phone.query, sans(16.0, 400.0, 24.0))
                .key(SEARCH_FIELD)
                .single_line()
                .label("Search chats")
                .placeholder(SEARCH_PLACEHOLDER.to_owned(), c.muted_foreground)
                .color(c.foreground)
                .w_full()
                .py(10.0)
                .pl(32.0)
                // `pr-11` while Clear search shows, so the text never runs under it.
                .pr(if typed { TOUCH } else { 12.0 })
                .radius(22.0)
                .fill(c.secondary)
                .on_edit(|s: &mut State| &mut s.phone.query),
        )
        .child(
            el().absolute(12.0, 15.0)
                .a11y_hidden()
                .child(icon(glyph("Search"), 14.0).color(c.muted_foreground)),
        );
    if typed {
        search = search.child(
            row()
                .key("drawer-search-clear")
                .role("button")
                .label("Clear search")
                .pin(Some(0.0), None, Some(0.0), Some(0.0))
                .w(TOUCH)
                .center()
                .radius(TOUCH / 2.0)
                .child(icon(glyph("X"), 16.0).color(c.muted_foreground).a11y_hidden())
                .on_press_tx(|s: &mut State, tx: &mut rune::Tx| {
                    s.phone.query = rune::TextEdit::default();
                    tx.focus(SEARCH_FIELD, true);
                }),
        );
    }
    search
}

/// The Chats list: the project's Recents, then Quick chats with its `+`, then Import chats.
/// With no chat at all, or none the search matches, a centred line says so; the Quick chats
/// heading stays (for its `+`) unless a search is hiding it.
pub fn list(s: &State, t: &'static Tokens) -> El {
    let c = &t.colors;
    let project = s.active_project();
    let query = s.phone.query.text.trim().to_lowercase();
    let hit = |chat: &&Chat| query.is_empty() || chat.label().to_lowercase().contains(&query);
    let mut list = col().key("drawer-list").role("list").label("Recents").w_full().grow(1.0).pt(8.0);
    // `SECTION_HEADINGS.chats`: an `sr-only` h2, named for assistive technology and drawn as
    // nothing.
    list = list.child(el().key("drawer-recents-heading").role("heading").level(2).label("Recents").size(1.0, 1.0));
    let all: Vec<&Chat> = project.map(|p| s.chats.of_project(&p.id).collect()).unwrap_or_default();
    let recents: Vec<&Chat> = all.iter().copied().filter(hit).collect();
    // Newest created first, as the project Recents (`timeKey: 'createdAt'`): reopening a
    // quick chat never moves it.
    let all_quick = s.chats.quick().count();
    let mut quick: Vec<&Chat> = s.chats.quick().filter(hit).collect();
    quick.sort_by(|a, b| b.created_at.total_cmp(&a.created_at));
    let empty = phone_shell::recents_empty(all.len() + all_quick, recents.len() + quick.len());
    let spaced = !recents.is_empty();
    list = list.children(crate::phone_recents::project_groups(s, t, recents));
    if let Some(line) = empty {
        list = list.child(
            col().key("drawer-chats-empty").w_full().grow(1.0).center().child(
                text(line)
                    .font(sans(15.0, 400.0, 22.0))
                    .color(c.muted_foreground)
                    .wrap()
                    .align(rune::Align::Center)
                    .px(16.0)
                    .py(24.0),
            ),
        );
    }
    if query.is_empty() || !quick.is_empty() {
        let new_quick = mobile::icon_button(t, glyph("Plus"), "New quick chat")
            .key("drawer-new-quick")
            .on_press(|s: &mut State| s.open_new_quick_chat("mobile-drawer-quick"));
        list = list.child(mobile::section(t, "Quick chats", Some(new_quick)).mt(if spaced { 12.0 } else { 0.0 }));
    }
    for chat in quick {
        list = list.child(crate::phone_recents::row_view(s, t, chat, false));
    }
    // `ImportChatsButton`: none without a working copy; a read-only server shows it off,
    // with the reason.
    if s.import_target().is_some() {
        let admitted = s.writes_admitted();
        let button = row()
            .key("drawer-import")
            .role("button")
            .label("Import chats")
            .w_full()
            .h(TOUCH + 8.0)
            .px(28.0)
            .gap(16.0)
            .items_center()
            .child(icon(glyph("Download"), 16.0).color(c.foreground).a11y_hidden())
            .child(text("Import chats").font(sans(16.0, 500.0, 24.0)).color(c.foreground));
        let button = if admitted {
            // The drawer goes first, so the dialog never sits over it.
            button.on_press(|s: &mut State| {
                s.close(crate::DRAWER);
                s.open_import_chats();
            })
        } else {
            button.disabled(true).opacity(0.5)
        };
        list = list.child(ui::write_gate(t, !admitted, button).w_full());
    }
    list
}
