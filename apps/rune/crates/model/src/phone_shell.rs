//! The phone shell's derived text: the header's attention pill (`MobileShellHeader`,
//! `useMobileAttentionCount`), the project subtitle and the drawer's project row
//! (`useChatIsolationContext`, `describeProjectSubtitle`, `describeIsolationDetail`), and the
//! Recents grouping and created time (`groupSessionsByRecency`, `formatChatCreatedTime`).

use std::collections::BTreeMap;

/// Where a chat's agent works (`ChatIsolationContext`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Isolation {
    pub is_worktree: bool,
    /// The worktree's branch, or the project's for a chat in the project folder.
    pub branch: Option<String>,
    pub is_detached_head: bool,
}

impl Isolation {
    /// `useChatIsolationContext`: a worktree chat never falls back to the project branch (the
    /// agent is not on it); a git project with no branch is on a detached HEAD.
    #[must_use]
    pub fn new(
        worktree_path: Option<&str>,
        worktree_branch: Option<&str>,
        project_branch: Option<&str>,
        project_is_git: bool,
    ) -> Self {
        let present = |v: Option<&str>| v.filter(|s| !s.is_empty()).map(str::to_owned);
        let is_worktree = worktree_path.is_some_and(|p| !p.is_empty());
        let branch = if is_worktree { present(worktree_branch) } else { present(project_branch) };
        let is_detached_head = branch.is_none() && !is_worktree && project_is_git;
        Self { is_worktree, branch, is_detached_head }
    }

    fn mode_label(&self) -> &'static str {
        if self.is_worktree { "Worktree" } else { "Local" }
    }

    /// `describeIsolationBranch`: the branch, or "Detached HEAD".
    fn shown_branch(&self) -> Option<&str> {
        self.branch.as_deref().or(self.is_detached_head.then_some("Detached HEAD"))
    }

    /// `describeIsolationDetail`: `branch · Local|Worktree`, `Worktree` alone for a worktree
    /// chat with no recorded branch, nothing for a non-git project.
    #[must_use]
    pub fn detail(&self) -> Option<String> {
        match self.shown_branch() {
            Some(branch) => Some(format!("{branch} · {}", self.mode_label())),
            None => self.is_worktree.then(|| "Worktree".to_owned()),
        }
    }
}

/// `describeProjectSubtitle`: the header subtitle `project · where` and its accessible name.
/// A worktree chat names its worktree folder (else its branch, else "Worktree"); a chat in the
/// project folder names the branch (or "Detached HEAD"); a non-git project shows its name.
#[must_use]
pub fn project_subtitle(project_name: Option<&str>, isolation: &Isolation, worktree_path: Option<&str>) -> (String, String) {
    let Some(name) = project_name.filter(|n| !n.is_empty()) else {
        return ("No project".to_owned(), "No project, switch project".to_owned());
    };
    let branch = isolation.shown_branch();
    let path = worktree_path.filter(|p| !p.is_empty());
    let where_ = if isolation.is_worktree {
        Some(match path {
            Some(p) => folder_name(p).to_owned(),
            None => branch.unwrap_or("Worktree").to_owned(),
        })
    } else {
        branch.map(str::to_owned)
    };
    let text = match &where_ {
        Some(w) => format!("{name} · {w}"),
        None => name.to_owned(),
    };
    let extra = match (isolation.is_worktree, path, branch) {
        (true, Some(_), Some(b)) if Some(b) != where_.as_deref() => format!(", branch {b}"),
        _ => String::new(),
    };
    let label = format!("{text}{extra}, switch project");
    (text, label)
}

/// The last segment of a path.
fn folder_name(path: &str) -> &str {
    path.split(['/', '\\']).rfind(|s| !s.is_empty()).unwrap_or(path)
}

/// `useMobileAttentionCount`: the active project's needs-you chats, less the one on screen.
#[must_use]
pub fn attention_count(needs_you: &BTreeMap<String, String>, project_id: Option<&str>, on_screen: Option<&str>) -> usize {
    let Some(project) = project_id else { return 0 };
    needs_you
        .iter()
        .filter(|(id, p)| p.as_str() == project && Some(id.as_str()) != on_screen)
        .count()
}

/// The pill's accessible name.
#[must_use]
pub fn attention_pill_label(count: usize) -> String {
    if count == 1 { "1 other chat needs you".to_owned() } else { format!("{count} other chats need you") }
}

/// The pill's visible count, capped at `9+`.
#[must_use]
pub fn attention_pill_text(count: usize) -> String {
    if count > 9 { "9+".to_owned() } else { count.to_string() }
}

/// The menu button's name: with the pill folded into a dot (narrow phones) it carries the
/// count.
#[must_use]
pub fn menu_label(count: usize, folded: bool) -> String {
    if !folded || count == 0 {
        return "Open menu".to_owned();
    }
    let needs = if count == 1 { "1 chat needs you".to_owned() } else { format!("{count} chats need you") };
    format!("Open menu, {needs}")
}

/// The drawer's Chats tab name (`MobileShellDrawer`'s section nav): with chats that need the
/// user it carries their count, as its badge shows it.
#[must_use]
pub fn chats_tab_label(attention: usize) -> String {
    match attention {
        0 => "Chats".to_owned(),
        1 => "Chats, 1 needs you".to_owned(),
        n => format!("Chats, {n} need you"),
    }
}

/// `MobileRecentsList` with no chat at all.
pub const NO_CHATS: &str = "No chats yet. Start one with the New chat button.";
/// `MobileRecentsList` when the search hides every chat.
pub const NO_MATCHES: &str = "No chats match this search.";
/// `ProjectSwitcherDrawer` with no project.
pub const NO_PROJECTS: &str = "No projects available. Add one to get started.";

/// What the drawer's Recents say instead of rows: nothing while a chat shows, else that there
/// is no chat at all (`total`), else that the search matched none.
#[must_use]
pub fn recents_empty(total: usize, matched: usize) -> Option<&'static str> {
    if total == 0 {
        Some(NO_CHATS)
    } else if matched == 0 {
        Some(NO_MATCHES)
    } else {
        None
    }
}

/// Below this width (`(max-width: 360px)`) the pill folds into a dot on the menu button.
pub const NARROW_WIDTH: f32 = 360.0;

/// A Recents section (`RecencyGroup` plus the open chats' Active group).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Active,
    Today,
    Yesterday,
    Earlier,
}

impl Group {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Active => "Active",
            Self::Today => "Today",
            Self::Yesterday => "Yesterday",
            Self::Earlier => "Earlier",
        }
    }
}

/// The local midnights the groups split on, in epoch milliseconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Days {
    pub today: f64,
    pub yesterday: f64,
}

impl Days {
    #[must_use]
    pub fn group(self, at: f64) -> Group {
        if at >= self.today {
            Group::Today
        } else if at >= self.yesterday {
            Group::Yesterday
        } else {
            Group::Earlier
        }
    }
}

/// The drawer's Recents (`useChatHistoryEntries` with `timeKey: 'createdAt'`): open chats
/// first under Active, the rest under Today, Yesterday and Earlier, each newest created first.
/// Empty groups are left out. `items` pairs each id with its creation time.
#[must_use]
pub fn group_recents<T: Clone>(items: &[(T, f64)], is_open: impl Fn(&T) -> bool, days: Days) -> Vec<(Group, Vec<T>)> {
    let mut sorted: Vec<&(T, f64)> = items.iter().collect();
    sorted.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut out: Vec<(Group, Vec<T>)> = Vec::new();
    for group in [Group::Active, Group::Today, Group::Yesterday, Group::Earlier] {
        let members: Vec<T> = sorted
            .iter()
            .filter(|(item, at)| {
                let open = is_open(item);
                if group == Group::Active { open } else { !open && days.group(*at) == group }
            })
            .map(|(item, _)| item.clone())
            .collect();
        if !members.is_empty() {
            out.push((group, members));
        }
    }
    out
}

/// `formatChatCreatedTime`: the clock today, `Yesterday <clock>`, else the date. A missing or
/// zero time shows nothing. `clock` and `date` are the locale's renderings of `at`.
#[must_use]
pub fn created_label(at: f64, days: Days, clock: &str, date: &str) -> String {
    if !at.is_finite() || at <= 0.0 {
        return String::new();
    }
    match days.group(at) {
        Group::Today | Group::Active => clock.to_owned(),
        Group::Yesterday => format!("Yesterday {clock}"),
        Group::Earlier => date.to_owned(),
    }
}

#[cfg(test)]
#[path = "phone_shell_tests.rs"]
mod tests;
