//! The web client's `#/c/<sessionId>` route (`components/ChatRoute.tsx`,
//! `lib/router-navigate.ts`). The URL follows the stores' route effects as React's does:
//! `NavigateToChat` (a chat tab added or activated, a placeholder or switch remapped in place)
//! and `ClearChatRoute` (a project switch), plus the quick chat view's open and close. A route
//! the page loads with, or one Back or Forward lands on, opens its chat once the host's chat
//! list (and, for a project chat, the workspace) is in. While an overlay holds its history
//! sentinels, a URL write waits for it to close. Native builds have no URL: the route is kept
//! in memory and never written.
//!
//! This file owns every write of the URL hash, the hash router's (`first_run::follow_hash`)
//! included, so the hash it last wrote or read never differs from the browser's. A route
//! write compares against the live hash, as `isChatRouteCurrent` does.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use model::chat_route::{self, Write};
use model::workspace::Tab;

use crate::new_chat::QuickView;
use crate::{Route, State};

#[derive(Default)]
pub struct ChatRouteUi {
    /// The URL hash as the app last wrote or read it. Native builds' only URL.
    pub(crate) hash: String,
    /// The chat a route names that waits for the lists to open it.
    pub(crate) pending: Option<String>,
    /// The quick chat view's chat at the last tick.
    quick: Option<String>,
    /// A write that waits for the overlay history to settle; a newer one replaces it.
    queued: Option<Write>,
    /// A chat the URL already names, being opened in its own project: the project switch it
    /// causes writes no `#/` entry, so Back and Forward don't grow the history.
    quiet: Option<String>,
    /// Hashes the browser moved to (Back, Forward, an edited URL), waiting for the next poll.
    pub(crate) incoming: Rc<RefCell<VecDeque<String>>>,
    /// Whether the browser listeners are on.
    installed: bool,
    /// Every URL write, for the tests.
    #[cfg(test)]
    pub(crate) writes: Vec<Write>,
}

fn quick_chat(s: &State) -> Option<String> {
    match &s.new_chat.quick {
        Some(QuickView::Chat(id)) => Some(id.clone()),
        _ => None,
    }
}

impl State {
    /// The chat on screen: the quick chat view's, else the visible pane's active chat tab.
    fn routed_chat(&self) -> Option<String> {
        if self.route != Route::Workspace {
            return None;
        }
        if let Some(id) = quick_chat(self) {
            return Some(id);
        }
        if !self.workspace.ready {
            return None;
        }
        let pane = &self.workspace.tree().active_pane_id;
        let leaf = model::workspace::leaves(self.workspace.root()).into_iter().find(|l| &l.id == pane)?;
        match leaf.tabs.iter().find(|tab| Some(tab.id()) == leaf.active_tab_id.as_deref()) {
            Some(Tab::AgentChat { session_id, .. }) => Some(session_id.clone()),
            _ => None,
        }
    }

    /// The page's URL hash at launch: a chat route waits to open its chat.
    pub(crate) fn chat_route_start(&mut self, hash: &str) {
        self.chat_route.hash = hash.to_owned();
        self.chat_route.pending = chat_route::session_of(hash);
        if self.chat_route.pending.is_some() {
            log::info!("[route] the page opened on a chat route");
        }
    }

    /// The URL's hash now: the browser's on the web, the in-memory route on native builds.
    pub(crate) fn url_hash(&self) -> String {
        web::hash().unwrap_or_else(|| self.chat_route.hash.clone())
    }

    /// The hash router's write: the current entry's hash, changed in place.
    pub(crate) fn url_replace(&mut self, hash: &str) {
        let write = Write::Replace(hash.to_owned());
        self.chat_route.hash = hash.to_owned();
        web::write(&write);
        #[cfg(test)]
        self.chat_route.writes.push(write);
    }

    fn chat_route_write(&mut self, write: Option<Write>) {
        let Some(write) = write else { return };
        if ui::overlay::history::on_sentinel_entry() {
            self.chat_route.queued = Some(write);
            return;
        }
        let (Write::Push(hash) | Write::Replace(hash)) = &write;
        self.chat_route.hash = hash.clone();
        web::write(&write);
        #[cfg(test)]
        self.chat_route.writes.push(write);
    }

    /// `navigateToChatSession`, from the workspace store's `NavigateToChat`.
    pub(crate) fn chat_route_navigate(&mut self, session_id: &str, replace_if_on: Option<&str>) {
        if self.chat_route.quiet.as_deref() == Some(session_id) {
            self.chat_route.quiet = None;
        }
        let write = chat_route::navigate(&self.url_hash(), session_id, replace_if_on);
        // The chat's route replaces a routed page on screen (Snapshots, a 404), as React's
        // router does.
        if write.is_some() && self.route != Route::Workspace {
            log::info!("[route] a chat route left the routed page");
            self.route = Route::Workspace;
        }
        self.chat_route_write(write);
    }

    /// `clearChatRoute`, from the project store's `ClearChatRoute`. A route still waiting for
    /// its chat is dropped: the user picked a project first.
    pub(crate) fn chat_route_clear(&mut self) {
        if self.chat_route.pending.take().is_some() {
            log::info!("[route] a project switch cancelled the routed chat");
        }
        if self.chat_route.quiet.is_some() && self.chat.open_when_shown.as_ref().map(|(_, id)| id) == self.chat_route.quiet.as_ref() {
            return;
        }
        let write = chat_route::clear(&self.url_hash(), None);
        self.chat_route_write(write);
    }

    /// The browser moved to `hash` (Back, Forward or an edited URL).
    pub(crate) fn chat_route_arrived(&mut self, hash: &str) {
        if hash == self.chat_route.hash {
            return;
        }
        self.chat_route.hash = hash.to_owned();
        self.chat_route.queued = None;
        self.chat_route.quiet = None;
        let target = chat_route::session_of(hash);
        // A chat a previous route was still opening in its project is superseded.
        if self.chat.open_when_shown.as_ref().is_some_and(|(_, id)| Some(id) != target.as_ref()) {
            self.chat.open_when_shown = None;
        }
        match target {
            Some(id) => {
                log::info!("[route] history moved to a chat route");
                self.chat_route.pending = Some(id);
            }
            None => {
                self.chat_route.pending = None;
                // Back to the root closes the quick chat on screen; the quick launcher stays
                // (`useQuickChatRouteSync`).
                if quick_chat(self).is_some() {
                    self.leave_quick_view("route");
                }
                self.route = Route::from_hash(hash);
            }
        }
        self.chat_route.quick = quick_chat(self);
    }

    /// One poll: browser moves in, a queued write out, a waiting route's chat opened, and the
    /// quick chat view's open or close on the URL. Whether anything changed on screen.
    pub(crate) fn chat_route_tick(&mut self) -> bool {
        if !self.chat_route.installed {
            self.chat_route.installed = true;
            web::install(self.chat_route.incoming.clone(), self.waker.clone());
        }
        let moved: Vec<String> = self.chat_route.incoming.borrow_mut().drain(..).collect();
        let mut changed = !moved.is_empty();
        for hash in moved {
            self.chat_route_arrived(&hash);
        }
        if self.chat_route.queued.is_some() && !ui::overlay::history::on_sentinel_entry() {
            let write = self.chat_route.queued.take();
            self.chat_route_write(write);
        }
        if let Some(id) = self.chat_route.pending.clone()
            && self.chats.is_loaded
        {
            // A quick chat shows in the quick chat view and needs no project.
            let quick = self.chats.get(&id).is_some_and(model::chats::Chat::is_quick);
            if quick || self.workspace.ready {
                self.chat_route.pending = None;
                if self.routed_chat().as_deref() != Some(id.as_str()) {
                    log::info!("[route] opening the routed chat");
                    self.route = Route::Workspace;
                    if quick {
                        self.leave_ssh_workspace_if_open();
                        self.new_chat.quick = Some(QuickView::Chat(id));
                    } else {
                        self.chat_route.quiet = Some(id.clone());
                        self.open_chat(&id);
                        if self.chat.open_when_shown.is_none() {
                            self.chat_route.quiet = None;
                        }
                    }
                    changed = true;
                }
            }
        }
        let quick = quick_chat(self);
        if quick != self.chat_route.quick {
            let left = std::mem::replace(&mut self.chat_route.quick, quick.clone());
            let write = match (quick, left) {
                (Some(id), _) => chat_route::navigate(&self.url_hash(), &id, None),
                (None, Some(old)) => chat_route::clear(&self.url_hash(), Some(&old)),
                (None, None) => None,
            };
            self.chat_route_write(write);
        }
        changed
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;

    use model::chat_route::Write;
    use rune::Waker;
    use wasm_bindgen::JsCast;
    use wasm_bindgen::JsValue;
    use wasm_bindgen::closure::Closure;

    fn live_hash() -> String {
        web_sys::window().and_then(|w| w.location().hash().ok()).unwrap_or_default()
    }

    /// The browser's hash: the URL is the browser's, not the app's copy.
    pub fn hash() -> Option<String> {
        Some(live_hash())
    }

    /// Listens for Back, Forward (`popstate`) and an edited URL (`hashchange`).
    pub fn install(incoming: Rc<RefCell<VecDeque<String>>>, wake: Option<Waker>) {
        let Some(window) = web_sys::window() else { return };
        let on_move = Closure::<dyn Fn()>::new(move || {
            incoming.borrow_mut().push_back(live_hash());
            if let Some(wake) = &wake {
                wake();
            }
        });
        for event in ["popstate", "hashchange"] {
            if window.add_event_listener_with_callback(event, on_move.as_ref().unchecked_ref()).is_err() {
                log::warn!("[route] no {event} listener");
            }
        }
        on_move.forget();
    }

    pub fn write(write: &Write) {
        let Some(history) = web_sys::window().and_then(|w| w.history().ok()) else { return };
        let done = match write {
            Write::Push(hash) => history.push_state_with_url(&JsValue::NULL, "", Some(hash)),
            Write::Replace(hash) => history.replace_state_with_url(&JsValue::NULL, "", Some(hash)),
        };
        if done.is_err() {
            log::warn!("[route] the URL could not change");
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod web {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;

    pub fn install(_incoming: Rc<RefCell<VecDeque<String>>>, _wake: Option<rune::Waker>) {}

    pub fn write(_write: &model::chat_route::Write) {}

    /// No browser: the in-memory route is the URL.
    pub fn hash() -> Option<String> {
        None
    }
}
