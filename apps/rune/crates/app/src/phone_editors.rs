//! The phone drawer's Editors section (`MobileDrawerSectionList`'s editors list): the open
//! editor, Git Changes, Diff, Commit Diff, Browser and Canvas tabs of the project's panes
//! (`sectionForTab(tab) === 'editors'`), each a row that shows its tab, with a Close that goes
//! through the dirty-file guard. "No open editors" when there are none. The footer's primary
//! pill becomes Browse files, which opens the Files sheet.

use model::workspace::Tab;
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use ui::mobile::{self, TOUCH};
use ui::type_::sans;

use crate::{DRAWER, State};

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&theme::icons::X)
}

/// One Editors row: its pane and its tab.
#[derive(Clone, Debug, PartialEq)]
pub struct EditorRow {
    pub pane: String,
    pub tab: Tab,
}

/// Whether a tab belongs to the Editors section (`sectionForTab`).
pub fn is_editor_kind(tab: &Tab) -> bool {
    matches!(
        tab,
        Tab::Editor { .. }
            | Tab::Git { .. }
            | Tab::Diff { .. }
            | Tab::CommitDiff { .. }
            | Tab::Browser { .. }
            | Tab::Canvas { .. }
    )
}

/// The Editors tabs of every pane, in pane then tab order (`paneTabs`).
pub fn rows(s: &State) -> Vec<EditorRow> {
    model::workspace::leaves(s.workspace.root())
        .into_iter()
        .flat_map(|leaf| {
            leaf.tabs
                .iter()
                .filter(|tab| is_editor_kind(tab))
                .map(move |tab| EditorRow {
                    pane: leaf.id.clone(),
                    tab: tab.clone(),
                })
        })
        .collect()
}

fn base_name(path: &str) -> &str {
    path.rsplit(['/', '\\'])
        .find(|part| !part.is_empty())
        .unwrap_or("")
}

/// `editorTabLabel`: a row's label, also the name of its Close.
pub fn label(s: &State, tab: &Tab) -> String {
    match tab {
        Tab::Editor { file_path, .. } => {
            let name = base_name(file_path);
            if name.is_empty() {
                "editor tab".to_owned()
            } else {
                name.to_owned()
            }
        }
        Tab::Git { .. } => "Git Changes".to_owned(),
        Tab::Diff { path, staged, .. } => format!(
            "{}{}",
            base_name(path),
            if *staged { " (staged)" } else { "" }
        ),
        // `commitDiffTabLabel`: the last `/` segment, else the whole path.
        Tab::CommitDiff { path, commit, .. } => {
            let name = path
                .split('/')
                .filter(|p| !p.is_empty())
                .next_back()
                .unwrap_or(path);
            let short: String = commit.chars().take(7).collect();
            format!("{name} @ {short}")
        }
        // Title, then host, then "Browser" (React's `browserLabel`).
        Tab::Browser { browser_tab_id, .. } => {
            let Some(page) = s.browser.session.tabs.get(browser_tab_id) else {
                return "Browser".to_owned();
            };
            if !page.title.trim().is_empty() {
                return page.title.trim().to_owned();
            }
            if page.url.is_empty() {
                return "Browser".to_owned();
            }
            let host = model::browser::display_host(&page.url);
            if host.is_empty() {
                "Browser".to_owned()
            } else {
                host
            }
        }
        Tab::Canvas { doc_path, .. } => base_name(doc_path).to_owned(),
        _ => "Tab".to_owned(),
    }
}

fn row_icon(t: &'static Tokens, tab: &Tab) -> El {
    let c = &t.colors;
    let glyph = match tab {
        Tab::Editor { file_path, .. } => theme::icons::file(base_name(file_path), true),
        Tab::Git { .. } => glyph("GitBranch"),
        Tab::Diff { .. } | Tab::CommitDiff { .. } => glyph("FileDiff"),
        Tab::Browser { .. } => glyph("Globe"),
        Tab::Canvas { .. } => glyph("Canvas"),
        _ => glyph("FileCode"),
    };
    icon(glyph, 16.0).color(c.foreground).a11y_hidden()
}

/// The active pane's active tab (`activeTabId`).
fn active_tab(s: &State) -> Option<String> {
    let pane = &s.workspace.tree().active_pane_id;
    model::workspace::leaves(s.workspace.root())
        .into_iter()
        .find(|leaf| leaf.id == *pane)
        .and_then(|leaf| leaf.active_tab_id.clone())
}

/// The list under the section tabs.
pub fn list(s: &State, t: &'static Tokens) -> El {
    let c = &t.colors;
    let rows = rows(s);
    let list = col()
        .key("drawer-editors")
        .w_full()
        .px(8.0)
        .pt(8.0)
        .pb(8.0)
        .gap(2.0);
    if rows.is_empty() {
        return list.grow(1.0).center().child(
            text("No open editors")
                .key("drawer-editors-empty")
                .font(sans(15.0, 400.0, 22.0))
                .color(c.muted_foreground)
                .px(16.0)
                .py(24.0),
        );
    }
    let active = active_tab(s);
    let mut list = list.role("group").label("Editors");
    for r in rows {
        let on = active.as_deref() == Some(r.tab.id());
        list = list.child(editor_row(s, t, &r, on));
    }
    list
}

fn editor_row(s: &State, t: &'static Tokens, r: &EditorRow, active: bool) -> El {
    let c = &t.colors;
    let name = label(s, &r.tab);
    let id = r.tab.id().to_owned();
    // An editor with unsaved work shows the dirty dot (`fileNeedsAttention`).
    let dirty = match &r.tab {
        Tab::Editor { file_path, .. } => s
            .workspace
            .files
            .get(file_path)
            .is_some_and(|f| f.needs_attention()),
        _ => false,
    };
    let (pane, tab) = (r.pane.clone(), id.clone());
    let mut select = row()
        .key(format!("drawer-editor-{id}"))
        .role("button")
        .label(if dirty {
            format!("{name}, unsaved changes")
        } else {
            name.clone()
        })
        .grow(1.0)
        .min_w(0.0)
        .min_h(TOUCH)
        .px(16.0)
        .py(8.0)
        .gap(12.0)
        .items_center()
        .radius(TOUCH / 2.0)
        .child(row_icon(t, &r.tab))
        .child(
            text(name.clone())
                .font(sans(16.0, 400.0, 24.0))
                .color(c.foreground)
                .single_line()
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .on_press(move |s: &mut State| s.drawer_select_tab(&pane, &tab));
    if dirty {
        select = select.child(
            el().key(format!("drawer-editor-dirty-{id}"))
                .size(6.0, 6.0)
                .radius(3.0)
                .fill(c.primary_fill)
                .a11y_hidden(),
        );
    }
    if active {
        select = select.fill(c.secondary).focus_selected(true);
    }
    let close = mobile::icon_button(t, glyph("X"), &format!("Close {name}"))
        .key(format!("drawer-editor-close-{id}"))
        .on_press(move |s: &mut State| s.drawer_close_editor(&id));
    row()
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .items_center()
        .child(select)
        .child(close)
}

impl State {
    /// A row's press: its tab shows and the drawer closes.
    pub(crate) fn drawer_select_tab(&mut self, pane: &str, tab: &str) {
        // The same path as a terminal row: out of a quick chat or Snapshots, out of another
        // pane's fullscreen, then the tab.
        self.drawer_select_terminal(pane, tab);
    }

    /// The row's Close (`closePaneTab`): the tab goes as its tab bar ✕ would, through the
    /// unsaved-changes confirm for a dirty file. A confirm makes the drawer get out of its way
    /// (`onConfirmOpened`).
    pub(crate) fn drawer_close_editor(&mut self, tab: &str) {
        log::info!("[phone] closing an editor tab from the drawer");
        self.workspace.close(tab);
        if self.workspace.confirm_close.is_some() {
            self.close(DRAWER);
        }
    }

    /// Browse files, the Editors section's footer pill: the drawer hands off to the Files sheet.
    pub(crate) fn drawer_browse_files(&mut self) {
        self.close(DRAWER);
        self.open_files();
    }
}

#[cfg(test)]
#[path = "phone_editors_tests.rs"]
mod tests;
