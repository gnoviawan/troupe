//! The launcher hands keyboard focus to the chat it starts (#2967, React's `launch-focus.ts`).
//! The launcher's field holds focus while it sends, and the chat it opens draws its field
//! disabled until the transcript loads, so nothing took focus: Tab, the agent's predicted next
//! prompt included, did nothing until the user clicked the field.
//!
//! One request per launch: the launch names the chat, the view notes how it drew that chat's
//! composer, and the poll focuses the field once it is drawn editable on the desktop. The phone
//! gets none (it would raise the on-screen keyboard over the first reply). Focus the user moved
//! anywhere but the leaving launcher, or leaving the chat, drops the request; switching tabs and
//! reopening chats never make one.

use std::cell::Cell;

use rune::Tx;

use crate::State;
use crate::composer::Host;

const LOG: &str = "[composer-launch-focus]";

/// The chat a launch asked to focus, and whether the view has drawn it yet.
#[derive(Default)]
pub struct LaunchFocus {
    pub(crate) session: Option<String>,
    /// How the last frame drew the chat's composer: `(phone, editable)`.
    pub(crate) drawn: Cell<Option<(bool, bool)>>,
    /// The chat was drawn at least once since the launch.
    pub(crate) seen: bool,
    /// The focus the first poll after the launch found, while the launcher was not holding it.
    /// The launcher's field going away moves focus on its own (to the next focusable): only a
    /// change from this is the user's.
    pub(crate) baseline: Option<Option<String>>,
}

impl State {
    /// The launcher opened `session_id`'s chat from a prompt.
    pub(crate) fn request_launch_focus(&mut self, session_id: &str) {
        self.session.composer.launch_focus = LaunchFocus { session: Some(session_id.to_owned()), ..LaunchFocus::default() };
    }

    /// The view drew `host`'s composer: note it when it is the launched chat.
    pub(crate) fn note_launch_focus_drawn(&self, host: &Host, phone: bool, editable: bool) {
        let focus = &self.session.composer.launch_focus;
        if matches!(host, Host::Chat(id) if focus.session.as_deref() == Some(id.as_str())) {
            focus.drawn.set(Some((phone, editable)));
        }
    }

    /// Each poll: focus the launched chat's field once it is drawn editable on the desktop.
    pub(crate) fn launch_focus_tick(&mut self, tx: &mut Tx) {
        let Some(id) = self.session.composer.launch_focus.session.clone() else { return };
        let field = format!("{}-field", Host::Chat(id.clone()).key());
        // `chat.drawn` holds the chats the last frame drew, until the next frame redraws.
        let on_screen = self.session.chat.drawn.borrow().contains(&id);
        let drawn = self.session.composer.launch_focus.drawn.get().filter(|_| on_screen);
        let now = tx.focused().map(str::to_owned);
        let launcher = |key: &Option<String>| key.as_deref().is_some_and(|k| k.starts_with("composer-launcher-"));
        let focus = &mut self.session.composer.launch_focus;
        // While the launcher holds focus, and the frame it lets go, follow focus along.
        if focus.baseline.as_ref().is_none_or(launcher) || launcher(&now) {
            focus.baseline = Some(now.clone());
        }
        let moved = focus.baseline.as_ref().is_some_and(|b| *b != now) && now.as_deref() != Some(field.as_str());
        let left = !on_screen && self.session.composer.launch_focus.seen;
        let outcome = match drawn {
            _ if moved => Some("dropped: the user moved focus"),
            _ if left => Some("dropped: its chat was left"),
            Some((true, _)) => Some("skipped on the phone"),
            Some((false, true)) => {
                tx.focus(field, true);
                Some("the launched chat's field takes focus")
            }
            Some((false, false)) | None => None,
        };
        match outcome {
            Some(what) => {
                log::info!("{LOG} {what}");
                self.session.composer.launch_focus = LaunchFocus::default();
            }
            None => self.session.composer.launch_focus.seen |= drawn.is_some(),
        }
    }
}
