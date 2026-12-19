//! Mode switch, place memory, and Today rows from activity flags.

use serde_json::json;

use super::*;
use crate::chat_activity::ChatActivity;

fn activity(sessions: serde_json::Value) -> ChatActivity {
    let mut activity = ChatActivity::default();
    activity
        .replace(json!({ "sessions": sessions }))
        .expect("activity");
    activity
}

#[test]
fn switching_to_crew_and_back_restores_each_place() {
    let mut state = State::default();
    state.open_page(CrewPage::Chat {
        session_id: "leo".into(),
    });
    assert_eq!(state.mode, WorkspaceMode::Crew);
    state.switch(WorkspaceMode::Code, None);
    assert_eq!(state.mode, WorkspaceMode::Code);
    assert_eq!(
        state.last_crew_page,
        CrewPage::Chat {
            session_id: "leo".into()
        }
    );
    assert_eq!(state.last_code_tab, None);

    state.switch(WorkspaceMode::Crew, Some("tab-code".into()));
    assert_eq!(state.mode, WorkspaceMode::Crew);
    assert_eq!(
        state.crew_page,
        CrewPage::Chat {
            session_id: "leo".into()
        }
    );
    assert_eq!(state.last_code_tab.as_deref(), Some("tab-code"));

    state.open_page(CrewPage::Today);
    state.switch(WorkspaceMode::Code, None);
    assert_eq!(state.last_crew_page, CrewPage::Today);
    state.switch(WorkspaceMode::Crew, Some("tab-code".into()));
    assert_eq!(state.crew_page, CrewPage::Today);
}

#[test]
fn a_switch_to_the_mode_already_shown_does_nothing() {
    let mut state = State::default();
    state.switch(WorkspaceMode::Code, Some("tab".into()));
    assert_eq!(state.last_code_tab, None);
    state.open_page(CrewPage::Settings);
    state.switch(WorkspaceMode::Crew, Some("tab".into()));
    assert_eq!(state.crew_page, CrewPage::Settings);
}

#[test]
fn hydrate_restores_mode_and_place() {
    let mut state = State::default();
    state.hydrate(Record {
        mode: WorkspaceMode::Crew,
        crew_page: CrewPage::Chat {
            session_id: "mia".into(),
        },
        last_code_tab: Some("edit-1".into()),
    });
    assert_eq!(state.mode, WorkspaceMode::Crew);
    assert_eq!(state.open_chat(), Some("mia"));
    assert_eq!(state.last_code_tab.as_deref(), Some("edit-1"));
}

#[test]
fn today_rows_come_from_needs_you_then_working_flags() {
    let activity = activity(json!({
        "idle": { "busy": false, "needsYou": false, "unread": true },
        "needs": { "busy": true, "needsYou": true, "unread": false },
        "work": { "busy": true, "needsYou": false, "unread": false },
        "also": { "busy": false, "needsYou": true, "unread": false }
    }));
    let board = today_board(&activity, |id| format!("Chat {id}"));
    let needs: Vec<_> = board
        .needs_you
        .iter()
        .map(|r| r.session_id.as_str())
        .collect();
    let working: Vec<_> = board
        .working
        .iter()
        .map(|r| r.session_id.as_str())
        .collect();
    assert_eq!(needs, ["also", "needs"]);
    assert_eq!(working, ["work"]);
    assert_eq!(board.needs_you[0].title, "Chat also");
    assert!(board.needs_you.iter().all(|r| r.session_id != "work"));
}

#[test]
fn members_start_empty() {
    let state = State::default();
    assert!(state.members.is_empty());
    assert!(state.groups.is_empty());
    assert_eq!(state.mode, WorkspaceMode::Code);
}

#[test]
fn shortcut_chords_ctrl_shift_1_and_2_are_free_on_every_default_map() {
    use crate::shortcuts::{Platform, defaults};
    let maps = [
        Platform {
            desktop: true,
            mac: false,
        },
        Platform {
            desktop: true,
            mac: true,
        },
        Platform {
            desktop: false,
            mac: false,
        },
        Platform {
            desktop: false,
            mac: true,
        },
    ];
    for platform in maps {
        let taken: Vec<String> = defaults(platform)
            .0
            .into_iter()
            .map(|(_, s)| s.default_key)
            .collect();
        for chord in ["ctrl+shift+1", "ctrl+shift+2", "cmd+shift+1", "cmd+shift+2"] {
            assert!(
                !taken.iter().any(|k| k == chord),
                "{chord} is free on {platform:?}: {taken:?}"
            );
        }
    }
}
