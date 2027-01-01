//! The web client's one router: it owns the URL hash and the route state, as React's hash
//! router does (`App.tsx` routes, `lib/router-navigate.ts`, `components/ChatRoute.tsx`,
//! `use-quick-chat-route-sync.ts`). Native builds have no URL; the same router keeps it in
//! memory and never writes, so they behave the same.
//!
//! - Navigation pushes, as React's `navigate` does: a route the app moves to (Snapshots, the
//!   workspace from a routed page, a 404) and a chat's `#/c/<id>` from the stores' route
//!   effects (`NavigateToChat`, `ClearChatRoute`) and the quick chat view's open and close. Only
//!   a remapped chat (`replace_if_on`) and taking a `#token=` off the URL replace.
//! - Following: only a browser move (`popstate`, `hashchange`) moves the route. The router never
//!   polls the URL for drift, so its own writes can never read back as user navigation.
//! - Overlays: while an overlay holds its history sentinels, a write waits for them to go. The
//!   `popstate` of the overlay history's own back step lands on the entry under the sentinels,
//!   whose URL predates the navigation that closed the overlay: it is not followed.
//! - The app's route changes are written once per poll, at its end
//!   ([`State::chat_route_sync`]), after the store effects ran, so a chat route and the route
//!   it leaves never write two entries.
//! - The pages of the Crew workspace have addresses of their own (`#/crew/…`, `crew::address`).
//!   While one is on screen, only that page decides the URL.
//! - What Code shows of Crew has one too (`#/g/<id>`, `#/t`, `crew::code_address`). Any other tab
//!   that is no chat is at `#/`.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use model::chat_route::{self, Write};
use model::code_route;
use model::crew_route::{Place, same};
use model::workspace::Tab;

use crate::crew::code_address::CodeAt;
use crate::new_chat::QuickView;
use crate::{Route, State};

/// A browser move, as its listener saw it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arrival {
    pub hash: String,
    /// The overlay history's own back step (an overlay closed), not the user's.
    pub overlay_back: bool,
}

impl Arrival {
    /// A move the user made: Back, Forward or an edited URL.
    pub fn user(hash: &str) -> Arrival {
        Arrival { hash: hash.to_owned(), overlay_back: false }
    }
}

#[derive(Default)]
pub struct ChatRouteUi {
    /// The URL hash as the router last wrote or followed it. Native builds' only URL.
    pub(crate) hash: String,
    /// The route the URL was last brought in line with; a different `State::route` is a
    /// navigation the app made.
    shown: Route,
    /// The chat a route names that waits for the lists to open it.
    pub(crate) pending: Option<String>,
    /// The quick chat view's chat at the last sync.
    quick: Option<String>,
    /// A write that waits for the overlay history to settle; a newer one replaces it.
    pub(crate) queued: Option<Write>,
    /// A chat the URL already names, being opened in its own project: the project switch it
    /// causes writes no `#/` entry, so Back and Forward don't grow the history.
    quiet: Option<String>,
    /// What Code had in front, and a group an address names.
    pub(crate) code: CodeAt,
    /// The access token a `#token=` launch URL carried, for the first-run boot.
    pub(crate) landing_token: Option<String>,
    /// Browser moves waiting for the next poll.
    pub(crate) incoming: Rc<RefCell<VecDeque<Arrival>>>,
    /// Whether the browser listeners are on.
    installed: bool,
    /// Every URL write, for the tests.
    #[cfg(test)]
    pub(crate) writes: Vec<Write>,
    /// Stands in for an overlay's sentinel entry, for the tests.
    #[cfg(test)]
    pub(crate) sentinel: bool,
}

fn quick_chat(s: &State) -> Option<String> {
    match &s.new_chat.quick {
        Some(QuickView::Chat(id)) => Some(id.clone()),
        _ => None,
    }
}

/// The hash a route shows (`#/`, `#/snapshots`, the path a 404 named).
pub fn route_hash(route: &Route) -> String {
    match route {
        Route::Workspace => "#/".to_owned(),
        Route::Snapshots => "#/snapshots".to_owned(),
        Route::NotFound(path) => format!("#{path}"),
        Route::ThreadWindow(id) => model::thread_window::hash_of(id),
    }
}

/// The token of a `#token=` hash, decoded (`decodeURIComponent`, a bad escape kept as is).
pub fn token_of(hash: &str) -> Option<String> {
    hash.strip_prefix("#token=").filter(|t| !t.is_empty()).map(decode)
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| char::from(b).to_digit(16);
        match (bytes[i], bytes.get(i + 1).and_then(|b| hex(*b)), bytes.get(i + 2).and_then(|b| hex(*b))) {
            (b'%', Some(h), Some(l)) => {
                out.push((h * 16 + l) as u8);
                i += 3;
            }
            (b, ..) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

impl State {
    /// The chat on screen: the quick chat view's, else the visible pane's active chat tab.
    pub(crate) fn routed_chat(&self) -> Option<String> {
        if self.route != Route::Workspace {
            return None;
        }
        if let Some(id) = quick_chat(self) {
            return Some(id);
        }
        if !self.session.workspace.ready {
            return None;
        }
        let pane = &self.session.workspace.tree().active_pane_id;
        let leaf = model::workspace::leaves(self.session.workspace.root()).into_iter().find(|l| &l.id == pane)?;
        match leaf.tabs.iter().find(|tab| Some(tab.id()) == leaf.active_tab_id.as_deref()) {
            Some(Tab::AgentChat { session_id, .. }) => Some(session_id.clone()),
            _ => None,
        }
    }

    /// The page's URL hash at launch. A `#token=` landing keeps its token for the first-run
    /// boot and comes off the URL; a chat route waits to open its chat.
    pub(crate) fn chat_route_start(&mut self, hash: &str) {
        if let Some(token) = token_of(hash) {
            log::info!("[route] took the access token off the launch URL");
            self.session.chat_route.landing_token = Some(token);
            self.session.chat_route.hash = String::new();
            self.route = Route::Workspace;
            self.url_write(Write::Replace(String::new()));
        } else {
            self.session.chat_route.hash = hash.to_owned();
            self.route = Route::from_hash(hash);
            self.session.chat_route.pending = chat_route::session_of(hash);
            self.crew_address.launched(hash);
            self.session.chat_route.code.arrived(hash);
            if self.session.chat_route.pending.is_some() {
                log::info!("[route] the page opened on a chat route");
            }
        }
        self.session.chat_route.shown = self.route.clone();
    }

    /// The page opened on a chat's link: the user's open of that chat. A reload and a browser tab
    /// that came back open the same URL without a press.
    pub(crate) fn chat_route_linked(&mut self, load: &str) {
        if load == "navigate"
            && let Some(id) = self.session.chat_route.pending.clone()
        {
            self.chat_open_asked(&id);
        }
    }

    /// The URL's hash now: the browser's on the web (`isChatRouteCurrent` reads the live
    /// hash), the in-memory route on native builds.
    pub(crate) fn url_hash(&self) -> String {
        web::hash().unwrap_or_else(|| self.session.chat_route.hash.clone())
    }

    /// The hash the URL is headed to: a write waiting for an overlay to close, else the URL's.
    fn target_hash(&self) -> String {
        match &self.session.chat_route.queued {
            Some(write) => write.hash().to_owned(),
            // The browser is on its way to the address this app has already.
            None if self.crew_address.leaving(self.now) => self.session.chat_route.hash.clone(),
            None => self.url_hash(),
        }
    }

    /// A write now would land on the wrong entry: an overlay's own, or the one Back is leaving.
    pub(crate) fn address_held(&self) -> bool {
        self.on_sentinel() || self.crew_address.leaving(self.now)
    }

    /// Whether the URL belongs to a page of Crew, on screen or being left for Code.
    fn address_is_crews(&self) -> bool {
        self.in_crew() || self.route == Route::Workspace && Place::of(&self.session.chat_route.hash).is_some()
    }

    fn on_sentinel(&self) -> bool {
        #[cfg(test)]
        if self.session.chat_route.sentinel {
            return true;
        }
        ui::overlay::history::on_sentinel_entry()
    }

    /// One URL change, now.
    pub(crate) fn url_write(&mut self, write: Write) {
        let left = std::mem::replace(&mut self.session.chat_route.hash, write.hash().to_owned());
        let back = self.crew_address.wrote(&write, left, self.now);
        web::write(&write, back, &self.crew_address.kept());
        #[cfg(test)]
        self.session.chat_route.writes.push(write);
    }

    /// One URL change, once no overlay sentinel is the current entry.
    fn chat_route_write(&mut self, write: Option<Write>) {
        let Some(write) = write else { return };
        if self.address_held() {
            self.session.chat_route.queued = Some(write);
            return;
        }
        self.url_write(write);
    }

    /// `navigateToChatSession`, from the workspace store's `NavigateToChat`. A chat's route
    /// replaces a routed page on screen (Snapshots, a 404), whether or not the URL changes:
    /// the chat is what the user asked for.
    pub(crate) fn chat_route_navigate(&mut self, session_id: &str, replace_if_on: Option<&str>) {
        if self.session.chat_route.quiet.as_deref() == Some(session_id) {
            self.session.chat_route.quiet = None;
        }
        if self.route != Route::Workspace {
            log::info!("[route] a chat route left the routed page");
            self.route = Route::Workspace;
        }
        if self.address_is_crews() {
            return;
        }
        // The tab that comes back on the way out of Crew was not asked for.
        if !self.crew_address.settle {
            self.session.chat_route.code.drop_link();
        }
        let write = match chat_route::navigate(&self.target_hash(), session_id, replace_if_on) {
            // Back left Crew for an entry of Code's: the tab that comes back adds none.
            Some(Write::Push(hash)) if self.crew_address.settle => Some(Write::Replace(hash)),
            // The arrow of a group or a page in Code goes back to the chat under it.
            Some(Write::Push(hash)) if self.crew_address.up => {
                Some(code_route::step(&self.target_hash(), &hash, self.crew_address.last(), true))
            }
            write => self.after_hire(write),
        };
        self.chat_route_write(write);
    }

    /// The first chat of a new teammate takes the place of the form that hired them.
    fn after_hire(&self, write: Option<Write>) -> Option<Write> {
        match write {
            Some(Write::Push(hash)) if self.code_hire_over(&self.target_hash()) => Some(Write::Replace(hash)),
            write => write,
        }
    }

    /// The quick chat `from` goes on as `to`: its history entry changes in place, so Back doesn't stop at the chat that ended.
    pub(crate) fn chat_route_follows(&mut self, from: &str, to: &str) {
        self.session.chat_route.quick = quick_chat(self);
        let hash = self.target_hash();
        if chat_route::session_of(&hash).as_deref() == Some(from) {
            self.chat_route_write(chat_route::navigate(&hash, to, Some(from)));
        }
    }

    /// `clearChatRoute`, from the project store's `ClearChatRoute`. A route still waiting for
    /// its chat is dropped: the user picked a project first.
    pub(crate) fn chat_route_clear(&mut self) {
        if self.session.chat_route.pending.take().is_some() {
            log::info!("[route] a project switch cancelled the routed chat");
        }
        self.session.chat_route.code.drop_link();
        if self.session.chat_route.quiet.is_some() && self.session.chat.open_when_shown.as_ref().map(|(_, id)| id) == self.session.chat_route.quiet.as_ref() {
            return;
        }
        if self.address_is_crews() {
            return;
        }
        let write = chat_route::clear(&self.target_hash(), None);
        self.chat_route_write(write);
    }

    /// The browser moved (Back, Forward, an edited URL, or an overlay's own back step).
    pub(crate) fn chat_route_arrived(&mut self, arrival: Arrival) {
        if arrival.overlay_back {
            // The entry under a closed overlay's sentinels: its URL predates whatever the
            // overlay's pick navigated to, which is queued and goes out once it settles.
            return;
        }
        self.crew_address.landed();
        let hash = arrival.hash;
        if let Some(token) = token_of(&hash) {
            let back = if self.session.chat_route.hash.is_empty() { route_hash(&self.route) } else { self.session.chat_route.hash.clone() };
            self.url_write(Write::Replace(back));
            self.first_run_url_token(token);
            return;
        }
        if hash == self.session.chat_route.hash {
            return;
        }
        let here = self.session.chat_route.hash.clone();
        self.crew_address.followed(&here, &hash);
        // Back closes what is open over a page of Crew first, in Code too, and the page keeps its
        // address.
        if self.close_crew_sheet() {
            self.session.chat_route.hash = hash;
            self.url_write(Write::Push(here));
            return;
        }
        let place = Place::of(&hash);
        if place.is_none() && self.in_crew() && Route::from_hash(&hash) == Route::Workspace {
            self.crew_address.settle = true;
            self.leave_crew_for_code();
        }
        self.session.chat_route.hash = hash.clone();
        self.session.chat_route.queued = None;
        self.session.chat_route.quiet = None;
        self.session.chat_route.code.arrived(&hash);
        let target = chat_route::session_of(&hash);
        // A chat a previous route was still opening in its project is superseded.
        if self.session.chat.open_when_shown.as_ref().is_some_and(|(_, id)| Some(id) != target.as_ref()) {
            self.session.chat.open_when_shown = None;
        }
        let route = Route::from_hash(&hash);
        log::info!("[route] history moved to {}", route_kind(&route, target.is_some()));
        match target {
            Some(id) => self.session.chat_route.pending = Some(id),
            None => {
                self.session.chat_route.pending = None;
                // Back to the root closes the quick chat on screen; the quick launcher stays
                // (`useQuickChatRouteSync`).
                if place.is_none() && quick_chat(self).is_some() {
                    self.leave_quick_view("route");
                }
                if same(&hash, "#/") {
                    self.code_root_arrived();
                }
            }
        }
        if route == Route::Snapshots {
            self.open_snapshots();
        } else {
            self.route = route;
        }
        self.crew_address.launch = None;
        if let Some(place) = place {
            self.crew_address.settle = true;
            self.open_crew_place(place);
        }
        self.session.chat_route.shown = self.route.clone();
        self.session.chat_route.quick = quick_chat(self);
    }

    /// The poll's first router step: browser moves in, and a waiting route's chat opened.
    /// Whether anything changed on screen.
    pub(crate) fn chat_route_tick(&mut self) -> bool {
        if !self.session.chat_route.installed {
            self.session.chat_route.installed = true;
            web::install(self.session.chat_route.incoming.clone(), self.waker.clone());
        }
        let mut moved: Vec<Arrival> = self.session.chat_route.incoming.borrow_mut().drain(..).collect();
        // An edited URL fires both `popstate` and `hashchange`: one move.
        moved.dedup();
        let mut changed = !moved.is_empty();
        for arrival in moved {
            self.chat_route_arrived(arrival);
        }
        changed |= self.crew_address_launch();
        changed |= self.code_crew_tick();
        if let Some(id) = self.session.chat_route.pending.clone()
            && self.session.chats.is_loaded
        {
            let row = self.session.chats.get(&id);
            let (quick, crews) = row.map_or((false, false), |c| (c.is_quick(), c.is_crew()));
            if crews && !self.crew_is_read() {
                return changed;
            }
            // A teammate's own chat opens the teammate, and their work for a group its group.
            if self.crew.seat(&id).is_some_and(|seat| seat.on_crew()) {
                // A tab needs the panes.
                if !self.in_crew() && !(self.session.projects.store.is_loaded && self.workspace_settled()) {
                    return changed;
                }
                log::info!("[route] opening the place of the routed chat");
                self.session.chat_route.pending = None;
                self.route = Route::Workspace;
                self.session.chat_route.shown = Route::Workspace;
                return self.show_linked_crew_chat(&id) || changed;
            }
            if crews && self.in_crew() {
                log::info!("[route] opening the routed chat in Crew");
                self.session.chat_route.pending = None;
                self.open_crew_place(Place::Chat(id));
                return true;
            }
            // A quick or crew chat shows in the quick chat view and needs no project.
            let quick = quick || crews;
            if quick || self.session.workspace.ready {
                self.session.chat_route.pending = None;
                // The user asked for this chat, and Crew covers Code's tabs.
                if self.in_crew() {
                    self.leave_crew_for_code();
                    changed = true;
                }
                if self.routed_chat().as_deref() != Some(id.as_str()) {
                    log::info!("[route] opening the routed chat");
                    self.route = Route::Workspace;
                    self.session.chat_route.shown = Route::Workspace;
                    if quick {
                        self.leave_ssh_workspace_if_open();
                        self.new_chat.quick = Some(QuickView::Chat(id));
                        self.session.chat_route.quick = quick_chat(self);
                    } else {
                        self.session.chat_route.quiet = Some(id.clone());
                        self.show_chat(&id);
                        if self.session.chat.open_when_shown.is_none() {
                            self.session.chat_route.quiet = None;
                        }
                    }
                    changed = true;
                }
            }
        }
        changed
    }

    /// The poll's last router step, after the store effects ran: the route the app moved to
    /// and the quick chat view's open or close go on the URL, and a write an overlay held goes
    /// out once its sentinels are gone.
    pub(crate) fn chat_route_sync(&mut self) {
        if self.address_is_crews() {
            // A write of Code's that still waits is for a chat that is not on screen.
            self.session.chat_route.queued = None;
            self.session.chat_route.quick = quick_chat(self);
            self.session.chat_route.shown = self.route.clone();
            self.session.chat_route.code.forget_front();
            self.crew_address_sync();
            return;
        }
        self.crew_address.settle = false;
        if self.session.chat_route.queued.is_some() && !self.address_held() {
            let write = self.session.chat_route.queued.take();
            self.chat_route_write(write);
        }
        let quick = quick_chat(self);
        if quick != self.session.chat_route.quick {
            let left = std::mem::replace(&mut self.session.chat_route.quick, quick.clone());
            let write = match (quick, left) {
                (Some(id), _) => {
                    self.session.chat_route.code.drop_link();
                    self.after_hire(chat_route::navigate(&self.target_hash(), &id, None))
                }
                // It was left by its arrow, and what is in front now has an address (`code_address_sync`).
                (None, Some(_)) if self.crew_address.up && self.code_front().is_some() => None,
                (None, Some(old)) => chat_route::clear(&self.target_hash(), Some(&old)),
                (None, None) => None,
            };
            self.chat_route_write(write);
        }
        if self.route != self.session.chat_route.shown {
            self.session.chat_route.shown = self.route.clone();
            if Route::from_hash(&self.target_hash()) != self.route {
                log::info!("[route] the app moved to {}", route_kind(&self.route, false));
                self.chat_route_write(Some(Write::Push(route_hash(&self.route))));
            }
        }
        let write = self.code_address_sync();
        self.chat_route_write(write);
    }
}

pub(crate) use web::{load_type, state as entry_state};

/// A route for the logs, without the path or id it names.
fn route_kind(route: &Route, chat: bool) -> &'static str {
    match route {
        Route::Workspace if chat => "a chat route",
        Route::Workspace => "the workspace",
        Route::Snapshots => "snapshots",
        Route::NotFound(_) => "an unknown route",
        Route::ThreadWindow(_) => "a thread window",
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

    use super::Arrival;

    fn live_hash() -> String {
        web_sys::window().and_then(|w| w.location().hash().ok()).unwrap_or_default()
    }

    /// The browser's hash: the URL is the browser's, not the app's copy.
    pub fn hash() -> Option<String> {
        Some(live_hash())
    }

    /// Listens for Back, Forward (`popstate`) and an edited URL (`hashchange`). Added after
    /// the overlay history's own `popstate` listener, so it can tell that history's back step.
    pub fn install(incoming: Rc<RefCell<VecDeque<Arrival>>>, wake: Option<Waker>) {
        let Some(window) = web_sys::window() else { return };
        for event in ["popstate", "hashchange"] {
            let (incoming, wake) = (incoming.clone(), wake.clone());
            let pop = event == "popstate";
            let on_move = Closure::<dyn Fn()>::new(move || {
                let overlay_back = pop && ui::overlay::history::last_pop_was_own();
                incoming.borrow_mut().push_back(Arrival { hash: live_hash(), overlay_back });
                if let Some(wake) = &wake {
                    wake();
                }
            });
            if window.add_event_listener_with_callback(event, on_move.as_ref().unchecked_ref()).is_err() {
                log::warn!("[route] no {event} listener");
            }
            on_move.forget();
        }
    }

    /// How the browser came to this page (`PerformanceNavigationTiming.type`): `navigate`,
    /// `reload` or `back_forward`.
    pub fn load_type() -> Option<String> {
        let get = |from: &JsValue, name: &str| js_sys::Reflect::get(from, &JsValue::from_str(name)).ok();
        let performance = get(&js_sys::global(), "performance")?;
        let entries: js_sys::Function = get(&performance, "getEntriesByType")?.dyn_into().ok()?;
        let entries = entries.call1(&performance, &JsValue::from_str("navigation")).ok()?;
        get(&js_sys::Array::from(&entries).get(0), "type")?.as_string()
    }

    /// What the browser keeps with the current entry.
    pub fn state() -> Option<String> {
        web_sys::window()?.history().ok()?.state().ok()?.as_string()
    }

    /// Changes the URL. `kept` stays with the entry, and `back` is how far a Back goes.
    pub fn write(write: &Write, back: usize, kept: &str) {
        let Some(window) = web_sys::window() else { return };
        let Ok(history) = window.history() else { return };
        let url = |hash: &String| {
            if hash.is_empty() {
                // No hash at all: the page's path and query, the fragment dropped.
                let location = window.location();
                format!("{}{}", location.pathname().unwrap_or_else(|_| "/".into()), location.search().unwrap_or_default())
            } else {
                hash.clone()
            }
        };
        let kept = JsValue::from_str(kept);
        let done = match write {
            Write::Push(hash) => history.push_state_with_url(&kept, "", Some(&url(hash))),
            Write::Replace(hash) => history.replace_state_with_url(&kept, "", Some(&url(hash))),
            Write::Back(_) => history.go_with_delta(-i32::try_from(back).unwrap_or(1)),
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

    use super::Arrival;

    pub fn install(_incoming: Rc<RefCell<VecDeque<Arrival>>>, _wake: Option<rune::Waker>) {}

    pub fn write(_write: &model::chat_route::Write, _back: usize, _kept: &str) {}

    pub fn state() -> Option<String> {
        None
    }

    pub fn load_type() -> Option<String> {
        None
    }

    /// No browser: the in-memory route is the URL.
    pub fn hash() -> Option<String> {
        None
    }
}
