//! The pages only a phone has, because on a computer they are the rail: everybody on the crew with
//! the groups (the Crew tab), and the list of the Settings pages.

use model::crew::{CrewPage, WorkspaceMode};
use rune::{El, col, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::overlay::{Menu, MenuItem, Placement};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, ThinBar as _, mobile};

use super::page::Page;
use super::address::PhoneList;
use crate::State;

/// The ⋯ of the Crew page.
pub(super) const MENU: &str = "crew-people-menu";
const MORE: &str = "crew-people-more";

pub(super) fn page(s: &State, t: &'static Tokens, list: PhoneList, layer: &mut Vec<El>) -> Page {
    match list {
        PhoneList::People => {
            let body = col().key("crew-people-list").w_full().px(8.0).pt(8.0).pb(24.0).gap(1.0).children(people(s, t));
            let scroller = col().key("crew-people-scroll").w_full().grow(1.0).min_h(0.0);
            Page::new("crew-people")
                .bar(people_bar(s, t, layer))
                .child(scroller.scroll(rune::ScrollSpec { stick_bottom: false }).child(body).thin_bar(t))
        }
        PhoneList::Settings => {
            let back = super::member_view::back_button(s, t, "crew-phone-back");
            let head = col()
                .w_full()
                .child(super::shell::phone_bar(t, "Settings", Some(back), true))
                .child(super::member_view::banner(s, t, true));
            let list = super::settings_rail::body(s, t, false, 0.0, Some(head));
            Page::new("crew-settings-list").child(list.grow(1.0).min_h(0.0))
        }
    }
}

fn people_bar(s: &State, t: &'static Tokens, layer: &mut Vec<El>) -> El {
    let hire = mobile::icon_button(t, &i::PLUS, "Hire someone").key("crew-hire-add").shrink_by(0.0);
    let hire = if s.crew.hire_blocked().is_some() {
        hire.disabled(true).focusable(false).opacity(0.4)
    } else {
        hire.on_press(|s: &mut State| s.edit_crew_member(None))
    };
    let open = s.overlays.is_open(MENU);
    let more = mobile::icon_button(t, &i::MORE_HORIZONTAL, "More")
        .key(MORE)
        .shrink_by(0.0)
        .expanded(open)
        .on_press(|s: &mut State| s.overlays.open(MENU));
    Menu::new(MENU)
        .name("Crew")
        .open(open)
        .touch(true)
        .placement(Placement::BottomEnd)
        .on_close(|s: &mut State| s.close(MENU))
        .item(MenuItem::new("Activity").icon(&i::HISTORY).on_select(|s: &mut State| {
            s.close(MENU);
            s.open_crew_page(CrewPage::Activity);
        }))
        .item(MenuItem::new("Settings").icon(&i::SLIDERS).on_select(|s: &mut State| {
            s.close(MENU);
            s.open_phone_settings();
        }))
        .separator()
        .item(MenuItem::new("Open Code").icon(&i::TERMINAL_SQUARE).on_select(|s: &mut State| {
            s.close(MENU);
            s.switch_workspace(WorkspaceMode::Code);
        }))
        .overlay(t, layer, MORE);
    super::shell::phone_bar(t, "Crew", None, true).pr(8.0).child(super::rail::hire_help(s, hire)).child(more)
}

/// Everybody on the crew, then the groups, with nothing picked: a row opens its page over this one.
fn people(s: &State, t: &'static Tokens) -> Vec<El> {
    if let Some(reason) = &s.crew.unavailable {
        return vec![col().w_full().padding(8.0).child(super::member_view::unavailable(s, t, reason, true))];
    }
    if !s.crew.loaded {
        return vec![quiet(t, "Loading crew…").key("crew-people-loading").px(8.0).py(12.0)];
    }
    let mut out: Vec<El> = s
        .crew
        .members
        .iter()
        .map(|member| {
            let id = member.id.clone();
            super::rail::member_row(s, t, member, false, false, true, move |s: &mut State| s.open_crew_member(&id))
        })
        .collect();
    if out.is_empty() {
        out.push(nobody(s, t));
    }
    out.extend(super::group_rail::rows(s, t, false, 44.0, true));
    out
}

fn quiet(t: &Tokens, words: &str) -> El {
    text(words.to_owned()).font(sans(15.0, 400.0, 20.0)).color(t.colors.muted_foreground).wrap()
}

fn nobody(s: &State, t: &'static Tokens) -> El {
    let hire = Button::new("Hire someone")
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Touch)
        .disabled(s.crew.hire_blocked().is_some())
        .build(t)
        .key("crew-people-hire")
        .on_press(|s: &mut State| s.edit_crew_member(None));
    col()
        .key("crew-people-empty")
        .w_full()
        .px(8.0)
        .py(16.0)
        .gap(12.0)
        .child(quiet(t, "Nobody works here yet."))
        .child(row().w_full().child(super::rail::hire_help(s, hire)))
}
