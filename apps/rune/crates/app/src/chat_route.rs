//! The web client's `#/c/<sessionId>` route (`components/ChatRoute.tsx`,
//! `lib/router-navigate.ts`). The chat on screen puts its route on the URL as a new history
//! entry, so a reload reopens it and the browser's Back and Forward move between chats; a
//! project switch leaves the route for `#/`. A route the page loads with, or one Back or
//! Forward lands on, opens its chat once the host's chat list and the workspace are in.
//! Native builds have no URL: the route is kept in memory and never written.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use model::chat_route::{self, Nav};
use model::workspace::Tab;

use crate::{Route, State};

#[derive(Default)]
pub struct ChatRouteUi {
    /// The URL hash as the app last wrote or read it.
    pub(crate) hash: String,
    /// The chat a route names that waits for the lists to open it.
    pub(crate) pending: Option<String>,
    /// The chat on screen at the last tick.
    shown: Option<String>,
    /// The project on screen at the last tick.
    project: Option<String>,
    /// Hashes the browser moved to (Back, Forward, an edited URL), waiting for the next poll.
    pub(crate) incoming: Rc<RefCell<VecDeque<String>>>,
    /// Whether the browser listeners are on.
    installed: bool,
    /// A project switch: its chat on screen is adopted without an entry once its workspace
    /// shows, as React navigates only when a chat tab is activated.
    adopt: bool,
    /// Every URL write, for the tests.
    #[cfg(test)]
    pub(crate) writes: Vec<String>,
}

impl State {
    /// The chat on screen: the quick chat view's, else the visible pane's active chat tab.
    fn routed_chat(&self) -> Option<String> {
        if self.route != Route::Workspace {
            return None;
        }
        let tab = match self.quick_chat_tab() {
            Some(tab) => Some(tab),
            None if self.workspace.ready => {
                let pane = &self.workspace.tree().active_pane_id;
                let leaf = model::workspace::leaves(self.workspace.root()).into_iter().find(|l| &l.id == pane)?;
                leaf.tabs.iter().find(|tab| Some(tab.id()) == leaf.active_tab_id.as_deref()).cloned()
            }
            None => None,
        };
        match tab {
            Some(Tab::AgentChat { session_id, .. }) => Some(session_id),
            _ => None,
        }
    }

    /// The page's URL hash at launch: a chat route waits to open its chat.
    pub(crate) fn chat_route_start(&mut self, hash: &str) {
        self.chat_route.hash = hash.to_owned();
        self.chat_route.pending = chat_route::session_of(hash).map(str::to_owned);
        if self.chat_route.pending.is_some() {
            log::info!("[route] the page opened on a chat route");
        }
    }

    /// The browser moved to `hash` (Back, Forward or an edited URL).
    pub(crate) fn chat_route_arrived(&mut self, hash: &str) {
        if hash == self.chat_route.hash {
            return;
        }
        self.chat_route.hash = hash.to_owned();
        match chat_route::session_of(hash) {
            Some(id) => {
                log::info!("[route] history moved to a chat route");
                self.chat_route.pending = Some(id.to_owned());
            }
            None => {
                self.chat_route.pending = None;
                let route = Route::from_hash(hash);
                if route != self.route {
                    self.route = route;
                }
            }
        }
        // What shows now came from the URL: no entry is written for it.
        self.chat_route.shown = self.routed_chat();
    }

    fn chat_route_write(&mut self, hash: String) {
        #[cfg(test)]
        self.chat_route.writes.push(hash.clone());
        web::write(&hash);
        self.chat_route.hash = hash;
    }

    /// One poll: browser moves in, a waiting route's chat opened, and the chat on screen
    /// written to the URL. Whether anything changed on screen.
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
        if let Some(id) = self.chat_route.pending.clone()
            && self.chats.is_loaded
            && self.workspace.ready
        {
            self.chat_route.pending = None;
            if self.routed_chat().as_deref() != Some(id.as_str()) {
                log::info!("[route] opening the routed chat");
                self.route = Route::Workspace;
                self.open_chat(&id);
                changed = true;
            }
            self.chat_route.shown = Some(id);
        }
        let project = self.active_project().map(|p| p.id.clone());
        if project != self.chat_route.project {
            let was = std::mem::replace(&mut self.chat_route.project, project.clone());
            // The first project to show is not a switch, and neither is the one a chat being
            // opened moves to (`open_when_shown`): its route stays.
            let opening = self.chat.open_when_shown.is_some() || self.chat_route.pending.is_some();
            if was.is_some() && !opening {
                if chat_route::project_left(&self.chat_route.hash) == Nav::Root {
                    log::info!("[route] a project switch leaves the chat route");
                    self.chat_route_write("#/".into());
                }
                self.chat_route.adopt = true;
            }
        }
        if self.chat_route.adopt {
            if self.workspace.ready && self.workspace.project() == project.as_deref() {
                self.chat_route.adopt = false;
                self.chat_route.shown = self.routed_chat();
            }
            return changed;
        }
        // While an overlay holds history entries, the URL waits for it to close.
        if self.chat_route.pending.is_none() && !ui::overlay::history::on_sentinel_entry() {
            let now = self.routed_chat();
            if let Nav::Push(hash) = chat_route::step(&self.chat_route.hash, self.chat_route.shown.as_deref(), now.as_deref()) {
                self.chat_route_write(hash);
            }
            self.chat_route.shown = now;
        }
        changed
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;

    use rune::Waker;
    use wasm_bindgen::JsCast;
    use wasm_bindgen::JsValue;
    use wasm_bindgen::closure::Closure;

    fn hash() -> String {
        web_sys::window().and_then(|w| w.location().hash().ok()).unwrap_or_default()
    }

    /// Listens for Back, Forward (`popstate`) and an edited URL (`hashchange`).
    pub fn install(incoming: Rc<RefCell<VecDeque<String>>>, wake: Option<Waker>) {
        let Some(window) = web_sys::window() else { return };
        let on_move = Closure::<dyn Fn()>::new(move || {
            incoming.borrow_mut().push_back(hash());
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

    /// Puts `hash` on the URL as a new history entry.
    pub fn write(hash: &str) {
        let Some(history) = web_sys::window().and_then(|w| w.history().ok()) else { return };
        if history.push_state_with_url(&JsValue::NULL, "", Some(hash)).is_err() {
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

    pub fn write(_hash: &str) {}
}
