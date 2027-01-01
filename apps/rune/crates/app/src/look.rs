//! The app's look: the colour theme, its appearance, Glass and the translucent sidebar. It
//! belongs to this app, not to the computer a window shows, so it is saved on this device and
//! every computer, parked or shown, draws the same one.
//!
//! Earlier versions kept these fields in each host's `settings/app`. The record there still
//! fills in what this device has not saved yet, and the first one read from this computer (on
//! the web, from the page's host) is kept as this device's own. Picks no longer reach the host.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use model::remote_cache::LOCAL_HOST_ID;
use model::settings::HostRead;
use rune::Waker;
use serde_json::{Map, Value};

use crate::State;
use crate::push_storage::{KeyValueStore, default_store};

/// The device store's key. The value is a JSON object of [`FIELDS`].
pub(crate) const STORE_KEY: &str = "troupe.rune.look";

pub(crate) const THEME: &str = "colorTheme";
pub(crate) const APPEARANCE: &str = "appearanceMode";
pub(crate) const TRANSLUCENT_RAIL: &str = "translucentRail";
pub(crate) const GLASS: &str = "glass";
pub(crate) const GLASS_OPACITY: &str = "glassOpacity";

/// The settings this device keeps for itself, by their `settings/app` names.
const FIELDS: [&str; 5] = [THEME, APPEARANCE, TRANSLUCENT_RAIL, GLASS, GLASS_OPACITY];

pub(crate) fn is_field(key: &str) -> bool {
    FIELDS.contains(&key)
}

/// This device's look, shared by every window and every parked computer.
pub(crate) struct Look {
    store: Arc<dyn KeyValueStore>,
    saved: RefCell<Map<String, Value>>,
    /// What the store held when this app last read or wrote it. A pick that could not be stored
    /// is in `saved` alone.
    stored: RefCell<Map<String, Value>>,
    /// Counts the changes, so each window sees one it did not make.
    revision: Cell<u64>,
    /// The open windows by key: a change in one redraws the others.
    windows: RefCell<BTreeMap<String, Waker>>,
    /// The browser's `storage` events reach [`Self::reread`].
    #[cfg(target_arch = "wasm32")]
    following: Cell<bool>,
}

/// What one `State` has done with the [`Look`].
#[derive(Default)]
pub(crate) struct LookUi {
    /// The revision it draws.
    seen: u64,
    /// Its window redraws when another one changes the look.
    watching: bool,
}

impl Look {
    pub(crate) fn load() -> Rc<Self> {
        Self::with_store(default_store())
    }

    pub(crate) fn with_store(store: Arc<dyn KeyValueStore>) -> Rc<Self> {
        let saved = read(store.as_ref());
        Rc::new(Self {
            store,
            stored: RefCell::new(saved.clone()),
            saved: RefCell::new(saved),
            revision: Cell::new(0),
            windows: RefCell::default(),
            #[cfg(target_arch = "wasm32")]
            following: Cell::new(false),
        })
    }

    fn get(&self, key: &str) -> Option<Value> {
        self.saved.borrow().get(key).cloned()
    }

    /// Takes the fields another tab or process stored since the last look at the store. Returns
    /// whether there were any.
    fn pull(&self) -> bool {
        let now = read(self.store.as_ref());
        let was = self.stored.replace(now.clone());
        let mut saved = self.saved.borrow_mut();
        let mut changed = false;
        for (key, value) in now {
            if was.get(&key) != Some(&value) && saved.get(&key) != Some(&value) {
                saved.insert(key, value);
                changed = true;
            }
        }
        changed
    }

    /// Saves `updates` over what is there. One that cannot be stored holds until the app closes.
    fn save(&self, updates: Map<String, Value>) {
        self.pull();
        self.saved.borrow_mut().extend(updates);
        let saved = self.saved.borrow().clone();
        match self.store.set_item(STORE_KEY, &Value::Object(saved.clone()).to_string()) {
            Ok(()) => drop(self.stored.replace(saved)),
            Err(why) => log::warn!("[look] could not save the look on this device: {why}"),
        }
        self.changed();
    }

    fn changed(&self) {
        self.revision.set(self.revision.get() + 1);
        for wake in self.windows.borrow().values() {
            wake();
        }
    }

    /// Another tab of this browser saved a look.
    #[cfg(any(target_arch = "wasm32", test))]
    pub(crate) fn reread(&self) {
        if self.pull() {
            self.changed();
        }
    }
}

fn read(store: &dyn KeyValueStore) -> Map<String, Value> {
    let Some(text) = store.get_item(STORE_KEY) else { return Map::new() };
    match serde_json::from_str::<Map<String, Value>>(&text) {
        Ok(mut saved) => {
            saved.retain(|key, _| is_field(key));
            saved
        }
        Err(why) => {
            log::warn!("[look] the look saved on this device is unreadable: {why}");
            Map::new()
        }
    }
}

impl State {
    /// A look field: this device's, else the one the host's record holds.
    pub(crate) fn look_value(&self, key: &str) -> Value {
        self.look.get(key).unwrap_or_else(|| self.settings.get(key).clone())
    }

    /// Saves a look pick on this device.
    pub(crate) fn set_look(&mut self, updates: Map<String, Value>) {
        for key in updates.keys() {
            log::info!("[look] {key} changed on this device");
        }
        self.look.save(updates);
        self.read_look();
    }

    /// Takes the fields this device has not saved from the host's record, once. A desktop app
    /// takes them from its own computer only: a remote one's look is not this app's.
    pub(crate) fn look_adopt(&mut self) {
        let own = !self.host_switcher.is_desktop || self.host_switcher.active_host_id == LOCAL_HOST_ID;
        if !own || !matches!(self.settings.host_read, HostRead::Found | HostRead::Missing) {
            return;
        }
        let missing: Map<String, Value> = FIELDS
            .into_iter()
            .filter(|key| self.look.get(key).is_none())
            .map(|key| (key.to_owned(), self.settings.get(key).clone()))
            .collect();
        if !missing.is_empty() {
            log::info!("[look] kept {} look settings of this computer on this device", missing.len());
            self.look.save(missing);
        }
    }

    /// Settings → Reset: the look returns to its defaults too.
    pub(crate) fn reset_look(&mut self) {
        let defaults = model::settings::defaults();
        let look = FIELDS.into_iter().map(|key| (key.to_owned(), defaults.get(key).cloned().unwrap_or_default())).collect();
        self.set_look(look);
    }

    /// Draws the look `of` draws, from now on.
    pub(crate) fn share_look(&mut self, of: &State) {
        self.look = of.look.clone();
        self.read_look();
    }

    /// The theme and appearance this window draws now.
    pub(crate) fn read_look(&mut self) {
        self.look_ui.seen = self.look.revision.get();
        if let Some(family) = self.look_value(THEME).as_str().filter(|family| !family.is_empty()) {
            self.theme = theme::tokens(family, true).family.as_str();
        }
        self.dark = self.look_value(APPEARANCE) != "light";
    }

    /// Draws a look another window, or a parked computer, saved. Returns whether it changed.
    pub(crate) fn look_tick(&mut self) -> bool {
        if !self.look_ui.watching && let Some(wake) = &self.waker {
            self.look_ui.watching = true;
            self.look.windows.borrow_mut().insert(ui::window::current(), wake.clone());
        }
        if self.look_ui.seen == self.look.revision.get() {
            return false;
        }
        self.read_look();
        true
    }
}

/// Follows a look saved in another tab of this browser.
#[cfg(target_arch = "wasm32")]
pub(crate) fn follow_other_tabs(look: &Rc<Look>) {
    use wasm_bindgen::JsCast;
    let Some(window) = web_sys::window() else { return };
    // A reload inside the app sets up again on the same look.
    if look.following.replace(true) {
        return;
    }
    let look = look.clone();
    let reread = wasm_bindgen::closure::Closure::<dyn Fn()>::new(move || look.reread());
    if window.add_event_listener_with_callback("storage", reread.as_ref().unchecked_ref()).is_err() {
        log::warn!("[look] could not follow the look of other tabs");
    }
    reread.forget();
}

#[cfg(test)]
#[path = "look_tests.rs"]
mod tests;
