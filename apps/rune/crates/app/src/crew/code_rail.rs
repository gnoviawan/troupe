//! Code's Crew section reuses the authoritative watch, member rows and open attempt.
use super::code_hire::Start;
use super::code_home::{ADD_MENU, toggle_add_menu};
use super::code_tabs::Shown;
use super::{rail, rail_marks, today};
use crate::State;
use crate::new_chat::QuickView;
use model::crew::{CrewPage, MemberChat, WorkspaceMode};
use model::workspace::CrewTab;
use rune::{El, col, icon, row, text};
use theme::{Tokens, icons as i};
use ui::ThinBar as _;
use ui::type_::sans;

/// The way back from a Crew page that was opened from Code.
pub(crate) struct FromCode {
    /// The page it opened. Another page on screen has no way back to Code.
    pub page: CrewPage,
}

impl State {
    pub fn toggle_code_crew(&mut self) {
        // The Crew watch can arrive before this device's place. Never replace that
        // unseen record with defaults for a collapse-only interaction.
        if !self.crew_ui.place_loaded || self.crew_ui.collapse_pending {
            return;
        }
        self.rail.reopen_sections.clear();
        let previous = self.crew.code_rail_collapsed;
        self.crew.code_rail_collapsed = !previous;
        log::info!(
            "[crew] Code section collapsed={}",
            self.crew.code_rail_collapsed
        );
        self.crew_ui.collapse_pending = true;
        self.write(
            model::crew::KEY,
            serde_json::to_value(self.crew.record()).expect("crew record"),
            crate::sync::Pending::Crew(super::members::Call::Collapse(previous)),
        );
    }

    /// Use the same host home-chat request as Crew, then the normal Code rail tab path.
    pub fn open_code_crew_member(&mut self, id: &str) {
        self.member_chat_asked(id);
        self.show_code_crew_member(id);
    }

    /// [`State::open_code_crew_member`] without a press on the member: a hire that just landed.
    pub(super) fn show_code_crew_member(&mut self, id: &str) {
        if self.crew.mode != WorkspaceMode::Code
            || !self.crew.code_rail_visible()
            || !self.crew.members.iter().any(|m| m.id == id)
        {
            return;
        }
        self.request_crew_member_chat(id);
        self.crew_ui.code_open = Some((id.into(), self.crew.open_attempt));
    }

    /// Goes from Code to `page` of the Crew workspace, not to the one that was last open there:
    /// a member's page would start their agent. Every control that comes here says that it goes to
    /// the Crew workspace.
    pub(crate) fn leave_code_for(&mut self, page: CrewPage) {
        // Today is under Settings: its Back goes there.
        self.crew.last_crew_page = if page == CrewPage::Settings { CrewPage::Today } else { page.clone() };
        self.switch_workspace(WorkspaceMode::Crew);
        if matches!(page, CrewPage::Member { .. }) {
            // The switch opened them itself, with their chat, under a hire that was left open there.
            self.leave_hire_page();
        } else {
            self.open_crew_page(page.clone());
        }
        self.crew_ui.from_code = Some(FromCode { page });
    }

    /// Whether the Crew page on screen was opened from Code.
    pub(crate) fn page_from_code(&self) -> Option<&FromCode> {
        self.crew_ui.from_code.as_ref().filter(|from| from.page == self.crew.crew_page)
    }

    /// A phone's way out of a group's page: in Code it closes, in Crew as a member's.
    pub(crate) fn leave_group_page(&mut self, id: &str) {
        match self.crew.mode {
            WorkspaceMode::Code => self.leave_code_group(id),
            WorkspaceMode::Crew => self.leave_crew_page(),
        }
    }

    /// To Code, which shows the tab that was left.
    pub(crate) fn leave_crew_for_code(&mut self) {
        self.switch_workspace(WorkspaceMode::Code);
    }
}

/// How tall the Crew band grows before it scrolls: seven rows, or five of the taller rows of a
/// phone. The folded rail has [`folded_cut`].
fn band(phone: bool) -> f32 {
    if phone { 5.0 * 64.0 } else { 7.0 * rail::CODE_ROW + 6.0 * ROW_GAP }
}

/// The folded band has room for this much of the crew in a low window, and for this share of a
/// taller one. The projects under it keep the rest.
const FOLDED_BAND: f32 = 5.0 * 44.0;
const FOLDED_SHARE: f32 = 0.44;

/// How tall the folded rail draws its rows, of these heights, in `room`, and how many it shows.
/// One row more than fits is no reason to cut. It has no bar, so a longer list is cut in the middle
/// of a row: half a face says that there is more.
fn folded_cut(rows: &[f32], room: f32) -> (f32, usize) {
    let all: f32 = rows.iter().sum();
    if all - rows.last().copied().unwrap_or_default() <= room {
        return (all, rows.len());
    }
    let mut tall = 0.0;
    for (at, row) in rows.iter().enumerate() {
        if tall + row / 2.0 >= room {
            return (tall + row / 2.0, at + 1);
        }
        tall += row;
    }
    (all, rows.len())
}

/// The folded band's height, and whether something under it waits for the user.
fn folded_band(s: &State) -> (f32, bool) {
    let groups = super::group_rail::listed(s);
    let members = s.crew.members.iter().map(|_| 44.0);
    let rows: Vec<f32> = members.chain(groups.iter().map(|_| 32.0)).collect();
    let room = (s.rail.window_height.get() * FOLDED_SHARE).max(FOLDED_BAND);
    let (tall, shown) = folded_cut(&rows, room);
    let under = shown.saturating_sub(s.crew.members.len());
    let waits = s.crew.members.iter().skip(shown).any(|m| rail::member_waiting(s, m) > 0)
        || groups.iter().skip(under).any(|group| s.group_waiting(&group.id) > 0);
    (tall, waits)
}

const ROW_GAP: f32 = 1.0;

/// The phone drawer and desktop rail share the same controls and states.
pub fn section(s: &State, t: &'static Tokens, narrow: bool, phone: bool) -> Option<El> {
    if !s.crew.code_rail_visible() {
        return None;
    }
    let collapsed = s.crew.code_rail_collapsed;
    let size = if phone { 44.0 } else { 28.0 };
    let (tall, hidden_waits) = if narrow { folded_band(s) } else { (band(phone), false) };
    let head = if narrow {
        let home = home_button(s, t, true, phone, collapsed || hidden_waits);
        // Lower than the one of Projects, which must keep its first rows in view under a long crew.
        let line = ui::shell::section_divider(t).key("rail-section-crew").h(24.0).pt(8.0);
        col().items_center().child(line).child(home).child(toggle(s, t, size)).child(add_button(s, t, size))
    } else {
        // Its "+" stands over the ones of Projects and Quick chats.
        row()
            .items_center()
            .gap(2.0)
            .pr(if phone { 0.0 } else { 8.0 })
            .child(home_button(s, t, false, phone, false))
            .children(folded_mark(s, t, phone))
            .child(toggle(s, t, size))
            .child(add_button(s, t, size))
    };
    let mut section = col()
        .key("code-crew-section")
        .w_full()
        .px(if narrow { 0.0 } else { 8.0 })
        .pt(if narrow || phone { 0.0 } else { 20.0 })
        .child(head.w_full());
    if collapsed {
        return Some(section);
    }
    if s.crew.members.is_empty() && !narrow {
        section = section.child(new_member_row(s, t, phone));
    }
    let whose = whose_chat(s);
    let code = !narrow && !phone;
    // A long crew scrolls inside its own band, so Projects below always keeps its room.
    let mut rows = col()
        .key("code-crew-rows")
        .w_full()
        .gap(if code { ROW_GAP } else { 0.0 })
        .max_h(tall)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        });
    for member in &s.crew.members {
        let id = member.id.clone();
        let selected = whose == Some(member.id.as_str());
        let open = move |s: &mut State| s.open_code_crew_member(&id);
        rows = rows.child(if code {
            rail::code_member_row(s, t, member, selected, open)
        } else {
            rail::member_row(s, t, member, selected, narrow, phone, open)
        });
    }
    for group in super::group_rail::listed(s) {
        let id = group.id.clone();
        rows = rows.child(
            super::group_rail::group_row(s, t, &group, s.code_shows_group(&group.id), narrow, phone, code)
                .on_press(move |s: &mut State| s.open_group_here(&id)),
        );
    }
    // The folded rail's narrow column scrolls with no bar, as its own list does.
    let rows = if narrow { rows.no_bar() } else { rows.thin_bar(t) };
    Some(section.child(rows).children(opening(s, t, phone)))
}

/// Whose chat is in front: their own, or one of their work elsewhere.
fn whose_chat(s: &State) -> Option<&str> {
    let tab = s.active_code_tab_id();
    let chat = match &s.new_chat.quick {
        Some(QuickView::Chat(id)) => id.as_str(),
        Some(_) => return None,
        None => tab.as_deref()?.strip_prefix("chat-")?,
    };
    s.crew_chat_member(chat).filter(|_| s.crew.past_member(chat).is_none()).map(|m| m.id.as_str())
}

/// Folds the section. It keeps a target of its own beside the title.
fn toggle(s: &State, t: &'static Tokens, size: f32) -> El {
    let collapsed = s.crew.code_rail_collapsed;
    row()
        .key("code-crew-toggle")
        .role("button")
        .label(if collapsed { "Expand Crew" } else { "Collapse Crew" })
        .expanded(!collapsed)
        .focusable(true)
        .disabled(!s.crew_ui.place_loaded || s.crew_ui.collapse_pending)
        .w(size)
        .h(size)
        .center()
        .radius(6.0)
        .hover(t.colors.row_hover)
        .child(
            icon(if collapsed { &i::CHEVRON_RIGHT } else { &i::CHEVRON_DOWN }, 14.0)
                .color(t.colors.muted_foreground)
                .a11y_hidden(),
        )
        .on_press(|s: &mut State| s.toggle_code_crew())
}

/// What the folded section says of the rows it hides: how many things need you, else that
/// somebody works.
fn folded_mark(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    if !s.crew.code_rail_collapsed {
        return None;
    }
    let waiting = today::things_waiting(s);
    if waiting > 0 {
        return Some(rail::count_pill(t, waiting, "code-crew-count", phone).shrink_by(0.0));
    }
    let works = s.crew.members.iter().any(|m| s.member_works(m))
        || super::group_rail::listed(s).iter().any(|group| s.group_works(&group.id));
    works.then(|| {
        ui::Spinner::new()
            .size(12.0)
            .label("Your crew is working")
            .build(t.colors.muted_foreground, false)
            .key("code-crew-working")
            .shrink_by(0.0)
    })
}

/// The section's title, which opens Crew's page in a tab. `tells`: the folded rail hides rows, so
/// its icon says that something waits.
fn home_button(s: &State, t: &'static Tokens, narrow: bool, phone: bool, tells: bool) -> El {
    let size = if phone { 44.0 } else { 28.0 };
    let open = s.code_crew_in_front() == Some(Shown::Page(&CrewTab::Home));
    let out = if narrow {
        let waiting = if tells { today::things_waiting(s) } else { 0 };
        let label = match waiting {
            0 => "Crew".to_owned(),
            count => format!("Crew, {}", model::crew::needs_you_title(count)),
        };
        ui::shell::rail_button(t, &i::USERS, &label, size, 14.0, open)
            .children((waiting > 0).then(|| rail_marks::dot(t.colors.warning, t.colors.rail_ground, size)))
    } else {
        row()
            .role("button")
            .label("Crew")
            .focusable(true)
            .grow(1.0)
            .min_w(0.0)
            .h(size)
            .px(12.0)
            .items_center()
            .radius(6.0)
            .hover(t.colors.row_hover)
            .child(
                text("Crew")
                    .font(sans(if phone { 15.0 } else { 12.0 }, 500.0, 20.0))
                    .color(if open { t.colors.foreground } else { t.colors.muted_foreground }),
            )
    };
    out.key("code-crew-home").on_press(|s: &mut State| s.open_crew_home())
}

fn add_button(s: &State, t: &'static Tokens, size: f32) -> El {
    let open = s.overlays.is_open(ADD_MENU);
    ui::shell::rail_button(t, &i::PLUS, "Add to your crew", size, 14.0, open)
        .key("code-crew-add")
        .expanded(open)
        .on_press(toggle_add_menu)
}

/// The only row of an empty crew.
fn new_member_row(s: &State, t: &'static Tokens, phone: bool) -> El {
    let blocked = s.crew.hire_blocked();
    let out = row()
        .key("code-crew-new")
        .role("button")
        .label("Hire someone")
        .w_full()
        .h(if phone { 44.0 } else { 32.0 })
        .px(10.0)
        .gap(10.0)
        .items_center()
        .radius(8.0)
        .hover(t.colors.row_hover)
        .focusable(blocked.is_none())
        .disabled(blocked.is_some())
        .child(
            icon(&i::USER_PLUS, if phone { 18.0 } else { 14.0 })
                .color(t.colors.muted_foreground)
                .a11y_hidden(),
        )
        .child(
            text("Hire someone")
                .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 20.0))
                .color(t.colors.muted_foreground),
        )
        .on_press(|s: &mut State| s.open_code_hire(Start::Job));
    rail::hire_help(s, out)
}

/// A member's chat on its way, or why it did not open.
pub(super) fn opening(s: &State, t: &'static Tokens, phone: bool) -> Vec<El> {
    let font = sans(if phone { 15.0 } else { 12.0 }, 400.0, 20.0);
    match &s.crew.member_chat {
        MemberChat::Opening { member_id, .. } => vec![
            text(match s.crew.members.iter().find(|m| m.id == *member_id) {
                Some(m) => format!("Opening {}'s chat…", m.name),
                None => "Opening the chat…".to_owned(),
            })
                .key("code-crew-opening")
                .role("status")
                .font(font)
                .color(t.colors.muted_foreground)
                .wrap(),
        ],
        MemberChat::Error { member_id, message } => {
            let id = member_id.clone();
            vec![
                text(message.clone())
                    .key("code-crew-error")
                    .role("alert")
                    .font(font)
                    .color(t.colors.destructive)
                    .wrap(),
                ui::Button::new("Try again")
                    .variant(ui::ButtonVariant::Ghost)
                    .build(t)
                    .min_h(if phone { 44.0 } else { 28.0 })
                    .key("code-crew-retry")
                    .on_press(move |s: &mut State| s.open_code_crew_member(&id)),
            ]
        }
        _ => Vec::new(),
    }
}
