//! Crew workspace state for the Rune client: Code vs Crew mode, each
//! workspace's last place, the member and group lists the shell draws, and
//! Today's Needs you / Working now rows from chat activity flags.
//!
//! Members are a view type until the host owns CrewMember records. The list
//! starts empty. Mode lives here, never in sidebar layout, shell layout or
//! workspace tabs.

use serde::{Deserialize, Serialize};

use crate::chat_activity::{ChatActivity, chat_needs_you};

/// Device-store key for this client's Crew place (`device/<id>/crew/workspace`).
pub const KEY: &str = "crew/workspace";

/// Which workspace the window shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkspaceMode {
    #[default]
    Code,
    Crew,
}

/// A page inside the Crew shell.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CrewPage {
    #[default]
    Today,
    Chat {
        session_id: String,
    },
    Settings,
    Member {
        id: String,
    },
    Group {
        id: String,
    },
}

/// One hired member as the Crew rail draws them. Host records land later.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrewMemberView {
    pub id: String,
    pub name: String,
    pub job: String,
}

/// One group as the Crew rail draws it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrewGroupView {
    pub id: String,
    pub name: String,
}

/// What this device last saved of the two-workspace place.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    #[serde(default)]
    pub mode: WorkspaceMode,
    #[serde(default)]
    pub crew_page: CrewPage,
    #[serde(default)]
    pub last_code_tab: Option<String>,
}

/// Live Crew view state. Members and groups stay empty until the host lists them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    pub mode: WorkspaceMode,
    pub crew_page: CrewPage,
    pub last_crew_page: CrewPage,
    pub last_code_tab: Option<String>,
    pub members: Vec<CrewMemberView>,
    pub groups: Vec<CrewGroupView>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            mode: WorkspaceMode::Code,
            crew_page: CrewPage::Today,
            last_crew_page: CrewPage::Today,
            last_code_tab: None,
            members: Vec::new(),
            groups: Vec::new(),
        }
    }
}

/// One Today row: a chat that needs the user, or one that is working.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TodayRow {
    pub session_id: String,
    pub title: String,
}

/// Today v1: Needs you, then Working now. A chat that needs you is not also listed as working.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TodayBoard {
    pub needs_you: Vec<TodayRow>,
    pub working: Vec<TodayRow>,
}

impl State {
    /// The saved record of mode and place.
    #[must_use]
    pub fn record(&self) -> Record {
        Record {
            mode: self.mode,
            crew_page: self.crew_page.clone(),
            last_code_tab: self.last_code_tab.clone(),
        }
    }

    /// Apply a saved record. Unknown pages fall back to Today.
    pub fn hydrate(&mut self, record: Record) {
        self.mode = record.mode;
        self.crew_page = record.crew_page;
        self.last_crew_page = self.crew_page.clone();
        self.last_code_tab = record.last_code_tab.filter(|id| !id.is_empty());
    }

    /// Switch workspace and restore that workspace's last place.
    /// `code_tab` is the Code tab on screen when leaving Code.
    pub fn switch(&mut self, mode: WorkspaceMode, code_tab: Option<String>) {
        if self.mode == mode {
            return;
        }
        match mode {
            WorkspaceMode::Crew => {
                self.last_code_tab = code_tab.filter(|id| !id.is_empty());
                self.crew_page = self.last_crew_page.clone();
            }
            WorkspaceMode::Code => {
                self.last_crew_page = self.crew_page.clone();
            }
        }
        self.mode = mode;
    }

    /// Open a Crew page and remember it as this workspace's place.
    pub fn open_page(&mut self, page: CrewPage) {
        self.crew_page = page.clone();
        self.last_crew_page = page;
        self.mode = WorkspaceMode::Crew;
    }

    /// The chat the Crew shell is drawing, if the current page is a chat.
    #[must_use]
    pub fn open_chat(&self) -> Option<&str> {
        match &self.crew_page {
            CrewPage::Chat { session_id } if self.mode == WorkspaceMode::Crew => Some(session_id),
            _ => None,
        }
    }
}

/// Today's rows from the host's per-chat activity. `title` names a session.
#[must_use]
pub fn today_board(activity: &ChatActivity, mut title: impl FnMut(&str) -> String) -> TodayBoard {
    let mut needs_you = Vec::new();
    let mut working = Vec::new();
    for (session_id, record) in &activity.sessions {
        let row = TodayRow {
            session_id: session_id.clone(),
            title: title(session_id),
        };
        if chat_needs_you(Some(record), None) {
            needs_you.push(row);
        } else if record.busy {
            working.push(row);
        }
    }
    TodayBoard { needs_you, working }
}

#[cfg(test)]
#[path = "crew_tests.rs"]
mod tests;
