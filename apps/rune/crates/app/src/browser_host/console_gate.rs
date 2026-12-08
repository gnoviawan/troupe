//! Which `browser_tab_console` entries a pane shows after a preview reload: the host
//! log's `seq` survives navigation, so entries of the document a reload replaced are
//! told apart by their document `epoch`. Until the reload resolves, entries it may
//! hide are held rather than dropped: a failed navigate leaves the old document in
//! place and shows them, and a later commit-correlated epoch can release them.

use serde_json::Value;

use super::state::{BrowserConsoleEntry, PaneRuntime};

/// The most entries a pane keeps shown, and the most it holds back.
const MAX_ENTRIES: usize = 500;

/// How a pane filters console entries after its latest preview reload.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReloadGate {
    /// No reload pending: every entry shows.
    #[default]
    Open,
    /// The reload committed over document `epoch`: entries of it, an earlier one
    /// or without an epoch stay out.
    AfterEpoch(u64),
    /// A reload whose outcome is not settled yet.
    Pending(PendingReload),
}

/// A preview reload not yet settled by a commit-correlated epoch or its navigate reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PendingReload {
    /// The console generation its navigate was sent in.
    generation: u64,
    /// The navigated URL's `r=` value when it differs from the previous show's,
    /// so a tab view carrying it is the new document.
    marker: Option<u64>,
    /// The newest epoch of the replaced document, once known.
    replaced: Option<u64>,
    /// `replaced` is only a guess taken at commit from held entries: a tab view
    /// of the new document can still move it down.
    guessed: bool,
    /// The navigate reply came back ok.
    committed: bool,
}

/// The `r` query value of a preview URL.
fn reload_marker(url: &str) -> Option<u64> {
    let (_, query) = url.split_once('?')?;
    let query = query.split('#').next().unwrap_or_default();
    query
        .split('&')
        .find_map(|pair| pair.strip_prefix("r=")?.parse().ok())
}

impl PaneRuntime {
    /// A preview reload to `reload` starts in the current console generation while
    /// `known` is the newest document epoch.
    pub(super) fn start_reload(&mut self, known: Option<u64>, reload: u64) {
        let marker = (self.console_last_reload != Some(reload)).then_some(reload);
        self.console_last_reload = Some(reload);
        self.console_held.clear();
        self.console_reload = ReloadGate::Pending(PendingReload {
            generation: self.console_generation,
            marker,
            replaced: known,
            guessed: false,
            committed: false,
        });
    }

    /// The navigate reply of console `generation` arrived; `ok` means it committed.
    pub(super) fn reload_committed(&mut self, generation: u64, ok: bool) {
        let ReloadGate::Pending(mut pending) = self.console_reload else {
            return;
        };
        if pending.generation != generation {
            return;
        }
        if !ok {
            // The replaced document is still the page: everything held is its output.
            log::info!("[browser] preview reload failed; held console entries show");
            self.release_held(0);
            self.console_reload = ReloadGate::Open;
            return;
        }
        pending.committed = true;
        match pending.replaced {
            Some(replaced) => return self.settle(replaced),
            None => {
                // Entries polled before the commit most likely came from the replaced
                // document; keep them held in case a tab view proves otherwise.
                pending.replaced = self.console_held.iter().filter_map(|e| e.epoch).max();
                pending.guessed = pending.replaced.is_some();
            }
        }
        self.console_reload = ReloadGate::Pending(pending);
    }

    /// A tab view of `url` at document `epoch` arrived.
    pub(super) fn reload_view(&mut self, url: &str, epoch: u64) {
        let ReloadGate::Pending(pending) = self.console_reload else {
            return;
        };
        if pending.marker.is_none() || reload_marker(url) != pending.marker {
            return;
        }
        // The page at the reload's own URL is the new document: it commits here.
        self.release_held(epoch);
        match epoch.checked_sub(1) {
            Some(replaced) => self.settle(replaced),
            None => self.console_reload = ReloadGate::Open,
        }
    }

    fn settle(&mut self, replaced: u64) {
        self.console_held.clear();
        self.console_reload = ReloadGate::AfterEpoch(replaced);
    }

    /// Moves held entries of `epoch` or later into the shown console, in log order.
    fn release_held(&mut self, epoch: u64) {
        let held = std::mem::take(&mut self.console_held);
        let before = self.console.len();
        self.console.extend(
            held.into_iter()
                .filter(|e| e.epoch.is_some_and(|e| e >= epoch) || epoch == 0),
        );
        if self.console.len() > before {
            self.console.sort_by_key(|e| e.seq);
        }
    }

    /// Applies a `browser_tab_console` reply `v` of the pane's current generation.
    pub(super) fn apply_console_reply(&mut self, v: &Value) {
        let entries = v
            .get("entries")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let before = self.console_cursor;
        if let Some(cursor) = v.get("cursor").and_then(Value::as_u64) {
            self.console_cursor = self.console_cursor.max(cursor);
        }
        if let ReloadGate::Pending(PendingReload {
            committed: true,
            replaced: None,
            ..
        }) = self.console_reload
        {
            // Committed with nothing seen of either document: the newest epoch is the new one.
            let reply_newest = entries
                .iter()
                .filter_map(|e| e.get("epoch").and_then(Value::as_u64))
                .max();
            if let Some(newest) = reply_newest.into_iter().chain(self.console_epoch).max() {
                self.console_epoch = Some(newest);
                match newest.checked_sub(1) {
                    Some(replaced) => self.settle(replaced),
                    None => self.console_reload = ReloadGate::Open,
                }
            }
        }
        for entry in entries {
            let seq = entry.get("seq").and_then(Value::as_u64).unwrap_or(0);
            let epoch = entry.get("epoch").and_then(Value::as_u64);
            let newest_before = self.console_epoch;
            if let Some(epoch) = epoch {
                self.console_epoch = Some(self.console_epoch.map_or(epoch, |seen| seen.max(epoch)));
            }
            let older_than_known =
                epoch.is_some_and(|epoch| newest_before.is_some_and(|newest| epoch < newest));
            if seq <= before || older_than_known {
                continue;
            }
            let entry = BrowserConsoleEntry {
                seq,
                epoch,
                level: entry
                    .get("level")
                    .and_then(Value::as_str)
                    .unwrap_or("log")
                    .to_owned(),
                text: entry
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                source: entry
                    .get("source")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            };
            self.console_cursor = self.console_cursor.max(seq);
            match self.console_reload {
                ReloadGate::Open => self.console.push(entry),
                // The host always tags entries; without the tag this reply cannot
                // prove it is not the document the reload replaced.
                ReloadGate::AfterEpoch(replaced) if epoch.is_none_or(|e| e <= replaced) => {}
                ReloadGate::AfterEpoch(_) => self.console.push(entry),
                ReloadGate::Pending(pending) => match pending.replaced {
                    Some(replaced) if epoch.is_some_and(|e| e > replaced) => {
                        self.console.push(entry)
                    }
                    _ => self.console_held.push(entry),
                },
            }
        }
        self.newer_held_document();
        for list in [&mut self.console, &mut self.console_held] {
            if list.len() > MAX_ENTRIES {
                let extra = list.len() - MAX_ENTRIES;
                list.drain(..extra);
            }
        }
    }

    /// With the replaced document unknown, held entries of two documents tell them
    /// apart: the newer one is the reload's, even before the navigate reply.
    fn newer_held_document(&mut self) {
        let ReloadGate::Pending(pending) = self.console_reload else {
            return;
        };
        if pending.replaced.is_some() {
            return;
        }
        let epochs = || self.console_held.iter().filter_map(|e| e.epoch);
        let (Some(oldest), Some(newest)) = (epochs().min(), epochs().max()) else {
            return;
        };
        if newest == oldest {
            return;
        }
        log::info!("[browser] preview console saw the new document before the navigate reply");
        self.release_held(newest);
        self.settle(newest - 1);
    }
}
