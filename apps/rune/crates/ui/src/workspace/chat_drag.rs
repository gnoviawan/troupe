//! A rail chat row dragged over the panes (`startChatDrag` and the chat branch of
//! `handleDrop`): the same targets and drop overlay a dragged tab uses, but no tab exists for
//! the chat until it lands, so the release hands the app a placement to open.

use model::workspace::Position;

use super::{DropTarget, Geometry, Workspace, past_slop};

/// A rail chat row under the pointer (`DragPayload { type: 'chat' }`), from press to release.
/// No tab exists for it until it lands: the release places the chat (`openAgentChatPlaced`).
#[derive(Clone, Debug, PartialEq)]
pub struct ChatDrag {
    pub session_id: String,
    /// The pointer in window points.
    pub point: [f32; 2],
    /// Past the 4 pt slop: the row is being dragged, not pressed.
    pub moving: bool,
    pub target: Option<DropTarget>,
}

impl Workspace {
    /// A rail chat row was pressed: it may become a drag.
    pub fn begin_chat_drag(&mut self, session_id: &str, point: [f32; 2]) {
        self.chat_drag = Some(ChatDrag { session_id: session_id.to_owned(), point, moving: false, target: None });
    }

    /// The pointer moved `travel` (dx, dy) points from the press to `point`: past the slop
    /// ([`past_slop`], the same test that stops the release being a click) the row drags
    /// and the target under the pointer (from `geometry`, the last layout) lights up. True on
    /// the move that started the drag.
    pub fn move_chat_drag(&mut self, point: [f32; 2], travel: [f32; 2], geometry: &Geometry) -> bool {
        let fullscreen = self.store.tree.fullscreen_pane_id.clone();
        let Some(drag) = self.chat_drag.as_mut() else {
            return false;
        };
        let was = drag.moving;
        drag.point = point;
        drag.moving |= past_slop(travel[0], travel[1]);
        if drag.moving {
            drag.target = geometry.target(point, fullscreen.as_deref());
        }
        drag.moving && !was
    }

    /// The release: where the chat lands as `(session, pane, position)`, or None for a press,
    /// a cancel (Escape, focus lost) or a drop outside every pane. A tab bar takes the chat
    /// into its pane (`WorkspaceTabBar` drops chats at the centre).
    pub fn end_chat_drag(&mut self, cancelled: bool) -> Option<(String, String, Position)> {
        let drag = self.chat_drag.take()?;
        if cancelled || !drag.moving {
            return None;
        }
        let (pane, position) = match drag.target? {
            DropTarget::Zone { pane, position } => (pane, position),
            DropTarget::Bar { pane, .. } => (pane, Position::Center),
        };
        Some((drag.session_id, pane, position))
    }

    /// The target a moving drag (a tab or a rail chat) is over; `Some(None)` while one moves
    /// over nothing, None with no drag moving.
    #[must_use]
    pub fn drop_target(&self) -> Option<Option<&DropTarget>> {
        if let Some(drag) = self.drag.as_ref().filter(|d| d.moving) {
            return Some(drag.target.as_ref());
        }
        self.chat_drag.as_ref().filter(|d| d.moving).map(|d| d.target.as_ref())
    }

    /// The rail chat being dragged past the slop, if any.
    #[must_use]
    pub fn dragged_chat(&self) -> Option<&str> {
        self.chat_drag.as_ref().filter(|d| d.moving).map(|d| d.session_id.as_str())
    }
}
