//! The mention menu's project file-name search and its device-local recents
//! (`use-composer-mentions.ts`, `acp-mention-recents-persistence.ts`).

use serde_json::Value;
use troupe_protocol::ws::WsRequestType;
use ui::composer::field::TriggerKind;
use ui::composer::menu::{self, Entry, Panel};

use crate::State;
use crate::composer::Host;
use crate::sync::Pending;

/// The project file-name search behind one mention query (`composerMentionExplorerSearch`).
#[derive(Default)]
pub(crate) struct MentionSearch {
    /// The normalized project root the query searched.
    pub(crate) root: Option<String>,
    /// The debounced query the answers below belong to.
    pub(crate) query: String,
    /// When this search may fire, in `State::now` seconds.
    pub(crate) due: Option<f64>,
    /// A request is out; empty rows say they are searching instead of absent.
    pub(crate) pending: bool,
    /// Reject an answer an older query asked for.
    pub(crate) generation: u64,
    /// Files and folders the current answer produced, files first.
    pub(crate) matches: Vec<Entry>,
}

impl MentionSearch {
    pub(crate) fn clear(&mut self) {
        self.root = None;
        self.query.clear();
        self.due = None;
        self.pending = false;
        self.generation += 1;
        self.matches.clear();
    }
}

/// The mention recents one `(project, cwd)` composer scope read.
#[derive(Default)]
pub(crate) struct MentionRecents {
    pub(crate) entries: Vec<Entry>,
    /// The stored value was read (or failed): a pick may write the list.
    pub(crate) loaded: bool,
    /// A pick landed before the read: the read merges it instead of replacing it.
    pub(crate) picked_early: bool,
    /// The last read failed (not a missing key): the next menu open or pick reads again,
    /// and nothing is written over a history this client never saw.
    pub(crate) failed: bool,
}

/// `compositeKey(projectId, cwd)`: the raw pair joined by NUL, not a filesystem-safe key.
pub(crate) fn mention_recents_partition(project_id: &str, cwd: &str) -> String {
    format!("{project_id}\0{cwd}")
}

/// `mentionRecentsKey(compositeKey)`, before `device_key` namespaces it for this device.
pub(crate) fn mention_recents_key(partition: &str) -> String {
    format!(
        "acp/mention-recents/{}",
        ui::composer::encode_query(partition)
    )
}

fn partition_cwd(partition: &str) -> &str {
    partition.split_once('\0').map_or("", |(_, cwd)| cwd)
}

/// The entry's relative path against this composer's folder: a shared listing or search hit
/// may have been read under another composer's root, and recents store the relative path.
/// The composer's own folder has no relative path to store, so it is not kept as a recent.
pub(crate) fn rebase_recent(entry: &Entry, cwd: &str) -> Option<Entry> {
    let root = menu::normalize_root(cwd);
    let Some(rest) = entry
        .abs_path
        .strip_prefix(&root)
        .and_then(|rest| rest.strip_prefix('/'))
    else {
        return Some(entry.clone());
    };
    let rel = rest.trim_end_matches('/');
    (!rel.is_empty()).then(|| Entry {
        rel_path: rel.to_owned(),
        ..entry.clone()
    })
}

/// The mention filename-search route. Both query parts are URI-encoded exactly as the web
/// facade encodes its one-shot `GET /search/file-names` URL.
pub(crate) fn mention_search_path(root: &str, query: &str) -> String {
    format!(
        "/search/file-names?root={}&query={}&includeIgnored=true",
        // A project at `/` normalizes to `""`, which the host cannot canonicalize.
        ui::composer::encode_query(&menu::listing_path(root)),
        ui::composer::encode_query(query)
    )
}

impl State {
    /// The raw `(project, cwd)` scope React keys mention recents by.
    pub(crate) fn mention_partition(&self, host: &Host) -> Option<String> {
        let project = self.project_of(host)?;
        let cwd = self.root_of(host).filter(|cwd| !cwd.is_empty())?;
        Some(mention_recents_partition(&project, &cwd))
    }

    pub(crate) fn mention_recents(&self, host: &Host) -> &[Entry] {
        let Some(partition) = self.mention_partition(host) else {
            return &[];
        };
        self.composer
            .mention_recents
            .get(&partition)
            .map_or(&[], |recents| recents.entries.as_slice())
    }

    /// Reads this device's scoped recents once when a mention menu can show them.
    /// `retry` (user input or a pick, never the search poll) reads again after a failure.
    pub(crate) fn ensure_mention_recents(&mut self, host: &Host, retry: bool) {
        let Some(partition) = self.mention_partition(host) else {
            return;
        };
        match self.composer.mention_recents.get_mut(&partition) {
            Some(recents) if recents.failed && retry => {
                log::info!("[composer] retrying the mention recents read");
                recents.failed = false;
            }
            Some(_) => return,
            None => {
                self.composer
                    .mention_recents
                    .insert(partition.clone(), MentionRecents::default());
            }
        }
        let logical = mention_recents_key(&partition);
        let key = self.device_key(&logical);
        self.call(
            WsRequestType::StoreRead,
            serde_json::json!({ "key": key }),
            Pending::ReadMentionRecents {
                partition,
                legacy: false,
            },
        );
    }

    /// Applies a scoped or legacy recents read. A missing scoped key falls back to the
    /// pre-project key once, as `readMentionRecents` does; every value stays device-local.
    pub(crate) fn mention_recents_read(
        &mut self,
        partition: String,
        legacy: bool,
        result: Result<Option<Value>, troupe_protocol::ws::WsError>,
    ) {
        enum Loaded {
            Missing,
            Value(Value),
            Failed,
        }
        let loaded = match result {
            Ok(reply) => match crate::sync::stored_value(reply) {
                Some(value) => Loaded::Value(value),
                None => Loaded::Missing,
            },
            Err(e) if e.code == "KEY_NOT_FOUND" => Loaded::Missing,
            Err(e) => {
                log::warn!("[composer] reading mention recents failed: {}", e.code);
                Loaded::Failed
            }
        };
        if matches!(loaded, Loaded::Missing) && !legacy {
            let key = self.device_key("acp/mention-recents");
            self.call(
                WsRequestType::StoreRead,
                serde_json::json!({ "key": key }),
                Pending::ReadMentionRecents {
                    partition,
                    legacy: true,
                },
            );
            return;
        }
        let entries = match loaded {
            Loaded::Value(value) => {
                let scoped = if legacy {
                    value.get(&partition).cloned()
                } else {
                    Some(value)
                };
                match scoped {
                    Some(value) => {
                        match menu::parse_recent_entries(&value, partition_cwd(&partition)) {
                            Some(entries) => entries,
                            None => {
                                log::warn!("[composer] unreadable mention recents value");
                                Vec::new()
                            }
                        }
                    }
                    None => Vec::new(),
                }
            }
            Loaded::Missing => Vec::new(),
            Loaded::Failed => {
                // Keep the read unresolved: early picks wait for a retry instead of replacing
                // the stored history with only themselves.
                if let Some(recents) = self.composer.mention_recents.get_mut(&partition) {
                    recents.failed = true;
                }
                return;
            }
        };
        let Some(recents) = self.composer.mention_recents.get_mut(&partition) else {
            return;
        };
        recents.loaded = true;
        if !std::mem::take(&mut recents.picked_early) {
            recents.entries = entries;
            return;
        }
        // Picks made while the read was out go on top of the stored history, newest first.
        let picks = std::mem::take(&mut recents.entries);
        recents.entries = picks
            .iter()
            .rev()
            .fold(entries, |list, pick| menu::push_recent(&list, pick));
        let next = recents.entries.clone();
        self.write_mention_recents(&partition, &next);
    }

    /// `pushRecent` plus its device-local write when a file or folder pill is picked.
    pub(crate) fn push_mention_recent(&mut self, host: &Host, entry: &Entry) {
        let Some(partition) = self.mention_partition(host) else {
            return;
        };
        self.ensure_mention_recents(host, true);
        let Some(entry) = rebase_recent(entry, partition_cwd(&partition)) else {
            return;
        };
        let recents = self
            .composer
            .mention_recents
            .entry(partition.clone())
            .or_default();
        recents.entries = menu::push_recent(&recents.entries, &entry);
        if !recents.loaded {
            // Writing now would replace the stored history the read has not returned yet.
            recents.picked_early = true;
            return;
        }
        let next = recents.entries.clone();
        self.write_mention_recents(&partition, &next);
    }

    fn write_mention_recents(&mut self, partition: &str, entries: &[Entry]) {
        let logical = mention_recents_key(partition);
        let key = self.device_key(&logical);
        self.write(&logical, menu::recents_value(entries), Pending::Write(key));
    }

    /// The active project file-name search, if this composer is in a file panel and has a
    /// non-empty query. Conversations and Notes keep filtering locally instead.
    pub(crate) fn mention_search_scope(&self, host: &Host) -> Option<(String, String)> {
        let trigger = self.open_trigger(host)?;
        if trigger.kind != TriggerKind::Mention {
            return None;
        }
        let draft = self.draft(host)?;
        // These panels filter their own lists; the Canvas panel filters the editor's layers.
        if matches!(
            draft.panel,
            Panel::Conversations | Panel::Notes | Panel::Canvas
        ) {
            return None;
        }
        let query = trigger.query.trim().to_owned();
        if query.is_empty() {
            return None;
        }
        let raw = self.root_of(host).filter(|root| !root.is_empty())?;
        Some((menu::normalize_root(&raw), query))
    }

    /// Mirrors the mention search effect: a changed query is debounced anew, while answers
    /// for the query it replaces can no longer land.
    pub(crate) fn sync_mention_search(&mut self, host: &Host) -> bool {
        let scope = self.mention_search_scope(host);
        let now = self.now;
        let draft = self.draft_mut(host);
        let search = &mut draft.mention_search;
        let Some((root, query)) = scope else {
            if search.root.is_some()
                || !search.query.is_empty()
                || search.due.is_some()
                || search.pending
            {
                search.clear();
                return true;
            }
            return false;
        };
        if search.root.as_deref() != Some(root.as_str()) || search.query != query {
            search.generation += 1;
            search.root = Some(root);
            search.query = query.clone();
            search.due = Some(now + model::explorer::search::debounce_ms(&query) / 1000.0);
            search.pending = false;
            search.matches.clear();
            return true;
        }
        false
    }

    /// Fires every due mention search; returns whether state changed and the next debounce wake.
    pub(crate) fn mention_search_tick(&mut self) -> (bool, Option<f64>) {
        let hosts: Vec<Host> = self.composer.drafts.keys().cloned().collect();
        let mut changed = false;
        let mut next = None;
        for host in hosts {
            if self
                .open_trigger(&host)
                .is_some_and(|trigger| trigger.kind == TriggerKind::Mention)
            {
                self.ensure_mention_recents(&host, false);
            }
            changed |= self.sync_mention_search(&host);
            let fire = self
                .draft(&host)
                .and_then(|d| d.mention_search.due)
                .is_some_and(|due| due <= self.now);
            if fire {
                changed |= self.fire_mention_search(&host);
            }
            if let Some(due) = self.draft(&host).and_then(|d| d.mention_search.due) {
                next = Some(next.map_or(due, |at: f64| at.min(due)));
            }
        }
        (changed, next)
    }

    /// `GET /search/file-names` for a debounced mention query. The URL itself is never logged:
    /// both path pieces are user text.
    pub(crate) fn fire_mention_search(&mut self, host: &Host) -> bool {
        let prepared = {
            let search = &mut self.draft_mut(host).mention_search;
            if search.due.take().is_none() {
                None
            } else {
                search.pending = true;
                search.matches.clear();
                Some((
                    search.generation,
                    search.root.clone().unwrap_or_default(),
                    search.query.clone(),
                ))
            }
        };
        let Some((id, root, query)) = prepared else {
            return false;
        };
        if query.is_empty() {
            self.draft_mut(host).mention_search.pending = false;
            return true;
        }
        let path = mention_search_path(&root, &query);
        log::info!("[composer] mention file search started");
        if let Some(link) = &mut self.host {
            link.fetch(
                path,
                crate::host::Fetch::MentionSearch {
                    host: host.clone(),
                    id,
                    root,
                },
            );
        } else {
            self.draft_mut(host).mention_search.pending = false;
        }
        true
    }

    /// Applies the current generation's file-name answer; older answers are dropped.
    pub(crate) fn mention_searched(
        &mut self,
        host: &Host,
        id: u64,
        root: &str,
        result: Result<Value, client::http::HttpError>,
    ) {
        let matches = {
            let Some(draft) = self.draft(host) else {
                return;
            };
            let search = &draft.mention_search;
            if search.generation != id || search.root.as_deref() != Some(root) || !search.pending {
                return;
            }
            match result {
                Ok(value) => match menu::file_name_entries(root, &value) {
                    Some(entries) => entries,
                    None => {
                        log::warn!("[composer] mention file search answer unreadable");
                        Vec::new()
                    }
                },
                Err(_) => {
                    log::warn!("[composer] mention file search failed");
                    Vec::new()
                }
            }
        };
        let count = matches.len();
        let search = &mut self.draft_mut(host).mention_search;
        search.pending = false;
        search.matches = matches;
        log::info!("[composer] mention file search returned {count} matches");
    }
}
