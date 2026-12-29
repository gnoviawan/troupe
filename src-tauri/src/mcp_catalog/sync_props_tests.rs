//! Property for what the MCP catalog holds as it syncs (#3012, P1.3ax), from 581495214 (#1754):
//! after an upgrade to a release with a newer built-in snapshot, the first sync threw its
//! changes away and crawled the whole registry, and the user kept a full-size cache from then on.
//!
//! A registry changes over time while a host syncs, loads and unloads its catalog, restarts, upgrades to
//! later snapshots, and finds its files missing, cut short or out of date. What the registry
//! sends for a plan is worked out from its history; the crawl itself has its own tests.
//! - Every catalog shown is the registry exactly as it was at the catalog's own cursor.
//! - An idle host drops its catalog only when a reload shows the same one.
//! - After a sync that cursor is now, and a restart shows the same catalog.
//! - A full crawl is left for a sample snapshot and for damaged files.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use chrono::{DateTime, TimeDelta, Utc};
use proptest::prelude::*;
use proptest::sample::select;
use serde_json::json;

use super::super::{fold_cache, idle::survives_reload, snapshot::OFFICIAL_META};
use super::*;

const NAMES: [&str; 5] = ["a", "b", "c", "d", "e"];

/// What the registry lists: each server's latest version.
type Listing = BTreeMap<String, String>;

fn at(second: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(1_793_000_000, 0).expect("a time") + TimeDelta::seconds(second)
}

fn listed_row(name: &str, version: &str) -> Box<RawValue> {
    let row = json!({
        "server": { "name": name, "description": "", "version": version },
        "_meta": { OFFICIAL_META: { "status": "active", "isLatest": true } }
    });
    serde_json::value::to_raw_value(&row).expect("a row")
}

/// Every change so far as (second, server, its new version unless it was deleted).
#[derive(Default)]
struct Registry(Vec<(i64, &'static str, Option<String>)>);

impl Registry {
    fn listing(&self, second: i64) -> Listing {
        let mut listing = Listing::new();
        for (when, name, version) in &self.0 {
            if *when <= second {
                match version {
                    Some(version) => listing.insert((*name).to_owned(), version.clone()),
                    None => listing.remove(*name),
                };
            }
        }
        listing
    }

    /// What a crawl for `plan` brings back at `now`.
    fn crawl(&self, plan: SyncPlan, now: i64) -> Delta {
        let listing = self.listing(now);
        let row = |name: &str| listing.get(name).map(|version| listed_row(name, version));
        let mut delta = Delta::default();
        for (when, name, _) in &self.0 {
            let row = row(name);
            let wanted = match plan {
                SyncPlan::Full => row.is_some(),
                SyncPlan::Since(from) => at(*when) >= from,
            };
            if wanted {
                delta.rows.insert((*name).to_owned(), row);
            }
        }
        delta
    }
}

/// A release's built-in snapshot: all of the registry at `second`, or a sample of it.
#[derive(Clone, Copy, Debug)]
struct Snapshot {
    second: i64,
    sample: bool,
}

impl Snapshot {
    fn catalog(self, registry: &Registry) -> LoadedCatalog {
        let items = registry
            .listing(self.second)
            .iter()
            .take(if self.sample { 1 } else { usize::MAX })
            .filter_map(|(name, version)| item_from_raw(&listed_row(name, version)))
            .collect();
        let source = McpCatalogSource {
            updated_at: Some(rfc3339(at(self.second))),
            sample: self.sample,
        };
        LoadedCatalog::from_items(items, source)
    }
}

/// The service's state. Its methods stand in for the service's own `sync_source`, `store` and
/// `sync_once`, which need a server to crawl; `sync_tests.rs` runs those.
struct Host {
    snapshot: Snapshot,
    loaded: Option<LoadedCatalog>,
    cursor: Option<McpCatalogSource>,
}

impl Host {
    fn started(snapshot: Snapshot) -> Self {
        Self {
            snapshot,
            loaded: None,
            cursor: None,
        }
    }

    /// What a request loads after a start.
    fn load(&self, dir: &Path, registry: &Registry) -> LoadedCatalog {
        let base = self.snapshot.catalog(registry);
        let cache = read_cache(dir, &base.source);
        fold_cache(base, cache)
    }

    /// Where the next crawl starts. The service keeps this from the first time it asks, even
    /// when the crawl then fails.
    fn source(&mut self, dir: &Path, snapshot: &McpCatalogSource) -> McpCatalogSource {
        if let Some(loaded) = &self.loaded {
            return loaded.source.clone();
        }
        let stored = || stored_source(dir, snapshot);
        self.cursor.get_or_insert_with(stored).clone()
    }

    /// Syncs, and says whether that took a full crawl, and how many crawls.
    fn sync(&mut self, dir: &Path, registry: &Registry, now: i64) -> (bool, usize) {
        let snapshot = self.snapshot.catalog(registry).source;
        let source = self.source(dir, &snapshot);
        let mut plan = SyncPlan::for_catalog(&source);
        for crawls in 1.. {
            let delta = registry.crawl(plan, now);
            let stored = match &self.loaded {
                Some(loaded) => {
                    commit(dir, loaded, &snapshot, plan, delta, at(now)).map(|(catalog, _)| {
                        self.cursor = Some(catalog.source.clone());
                        self.loaded = Some(catalog);
                    })
                }
                None => update_cache(dir, &source, &snapshot, plan, delta, at(now)).map(|_| {
                    self.cursor = Some(source_after_sync(&source, plan, at(now)));
                }),
            };
            match stored {
                Ok(()) => return (plan.is_full(), crawls),
                Err(error) => {
                    assert!(!plan.is_full(), "a full crawl was refused: {error}");
                    assert!(error.to_string().contains(CACHE_UNAVAILABLE), "{error}");
                    plan = SyncPlan::Full;
                }
            }
        }
        unreachable!("a full crawl is stored or fails")
    }
}

#[derive(Clone, Copy, Debug)]
enum Damage {
    Gone,
    CutShort,
    /// As before the last sync, as if that sync could not write it. Only for the stamp.
    Outdated,
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Change(&'static str, bool),
    Sync,
    /// A sync whose crawl fails or is stopped.
    FailedSync,
    Load,
    /// The catalog was not used for a while. The cursor stays.
    Idle,
    Restart,
    /// To a release whose snapshot is from this share of the time since the current one.
    Upgrade(f64),
    /// To a release whose snapshot is from the second of the last sync.
    UpgradeToSync,
    /// What happens to the cache and to the stamp.
    Damage(Option<Damage>, Option<Damage>),
}

fn change() -> impl Strategy<Value = Step> {
    (select(&NAMES[..]), prop::bool::weighted(0.75)).prop_map(|(name, up)| Step::Change(name, up))
}

fn damage() -> impl Strategy<Value = Step> {
    use Damage::{CutShort, Gone, Outdated};
    let cache = prop::option::weighted(0.8, select(&[Gone, CutShort][..]));
    let stamp = prop::option::weighted(0.6, select(&[Gone, CutShort, Outdated][..]));
    (cache, stamp).prop_map(|(cache, stamp)| Step::Damage(cache, stamp))
}

fn step() -> impl Strategy<Value = Step> {
    let share = prop_oneof![3 => 0.0..=1.0f64, 1 => Just(1.0)];
    prop_oneof![
        6 => change(),
        5 => Just(Step::Sync),
        1 => Just(Step::FailedSync),
        2 => Just(Step::Load),
        2 => Just(Step::Idle),
        2 => Just(Step::Restart),
        2 => share.prop_map(Step::Upgrade),
        1 => damage(),
    ]
}

/// Files found damaged between two syncs, maybe after an upgrade, by a host that may have its
/// catalog loaded.
fn episode() -> impl Strategy<Value = Vec<Step>> {
    let started = select(
        &[
            Step::Load,
            Step::Restart,
            Step::UpgradeToSync,
            Step::Upgrade(0.5),
        ][..],
    );
    let loaded = select(&[None, Some(Step::Load), Some(Step::FailedSync)][..]);
    (change(), started, loaded, damage(), change()).prop_map(
        |(first, started, loaded, damage, last)| {
            let mut steps = vec![first, Step::Sync, started];
            steps.extend(loaded);
            steps.extend([damage, last, Step::Sync]);
            steps
        },
    )
}

fn damage_file(path: &Path, damage: Option<Damage>, outdated: Option<&[u8]>) {
    let left = match damage {
        None => return,
        Some(Damage::Gone) => None,
        Some(Damage::CutShort) => fs::read(path)
            .ok()
            .map(|bytes| bytes[..bytes.len() / 2].to_vec()),
        Some(Damage::Outdated) => outdated.map(<[u8]>::to_vec),
    };
    match left {
        Some(bytes) => fs::write(path, bytes).expect("a file"),
        None => drop(fs::remove_file(path)),
    }
}

fn shown(catalog: &LoadedCatalog) -> Listing {
    let item = |item: &std::sync::Arc<CatalogItem>| (item.name.clone(), item.version.clone());
    catalog.items.iter().map(item).collect()
}

/// The registry at the catalog's own cursor. A sample doesn't claim to be it.
fn check(catalog: &LoadedCatalog, registry: &Registry, when: &str) -> Result<(), TestCaseError> {
    if !catalog.source.sample {
        let cursor = source_cursor(&catalog.source).expect("a cursor");
        let listing = registry.listing((cursor - at(0)).num_seconds());
        prop_assert_eq!(shown(catalog), listing, "{}, at {}", when, cursor);
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn a_catalog_is_the_registry_at_its_cursor(
        // The registry before the first release.
        first in proptest::collection::vec(select(&NAMES[..]), 1..6),
        sample in prop::bool::weighted(0.3),
        steps in proptest::collection::vec(
            prop_oneof![9 => step().prop_map(|step| vec![step]), 1 => episode()],
            1..30,
        ).prop_map(|steps| steps.concat()),
    ) {
        let temp = tempfile::tempdir().expect("temp dir");
        let dir = temp.path();
        let mut registry = Registry::default();
        for (second, name) in first.iter().enumerate() {
            registry.0.push((second as i64, name, Some(format!("0.{second}"))));
        }
        let mut now = first.len() as i64;
        let mut host = Host::started(Snapshot { second: now, sample });
        let mut damaged = false;
        // The second of the last full crawl a sample release can still use.
        let mut filled: Option<i64> = None;
        let mut syncs = BTreeSet::new();
        let mut last_stamp: Option<Vec<u8>> = None;
        for step in &steps {
            now += 1;
            match *step {
                Step::Change(name, up) => {
                    registry.0.push((now, name, up.then(|| format!("{now}.0"))));
                }
                Step::Sync => {
                    last_stamp = fs::read(dir.join(STAMP_FILE)).ok();
                    // A fresh start sees that its cache is gone before it asks for changes.
                    let sees_the_loss = host.loaded.is_none()
                        && host.cursor.is_none()
                        && !dir.join(CACHE_FILE).exists()
                        && load_stamp(dir).is_ok();
                    let (full, crawls) = host.sync(dir, &registry, now);
                    if sees_the_loss {
                        prop_assert_eq!(crawls, 1, "a wasted crawl, in {:?}", steps);
                    }
                    if !damaged {
                        let usable = filled.is_some_and(|second| second >= host.snapshot.second);
                        prop_assert_eq!(full, sample && !usable, "a full crawl, in {:?}", steps);
                    }
                    (damaged, filled) = (false, Some(now));
                    syncs.insert(now);
                    let restarted = Host::started(host.snapshot).load(dir, &registry);
                    for (catalog, when) in [
                        (Some(&restarted), "after a restart"),
                        (host.loaded.as_ref(), "after a sync"),
                    ] {
                        let Some(catalog) = catalog else { continue };
                        prop_assert_eq!(&catalog.source.updated_at, &Some(rfc3339(at(now))));
                        prop_assert!(!catalog.source.sample, "still a sample {}", when);
                        check(catalog, &registry, when)?;
                    }
                }
                Step::FailedSync => {
                    let snapshot = host.snapshot.catalog(&registry).source;
                    host.source(dir, &snapshot);
                }
                Step::Load => {
                    if host.loaded.is_none() {
                        let catalog = host.load(dir, &registry);
                        check(&catalog, &registry, "when loaded")?;
                        host.cursor = Some(catalog.source.clone());
                        host.loaded = Some(catalog);
                    }
                }
                Step::Idle => {
                    let snapshot = host.snapshot.catalog(&registry).source;
                    let survives = |catalog: &mut LoadedCatalog| {
                        survives_reload(Some(dir), &snapshot, &catalog.source)
                    };
                    if let Some(unloaded) = host.loaded.take_if(survives) {
                        let reloaded = host.load(dir, &registry);
                        prop_assert_eq!(&reloaded.source, &unloaded.source);
                        prop_assert_eq!(shown(&reloaded), shown(&unloaded), "in {:?}", steps);
                    } else if !damaged {
                        prop_assert!(host.loaded.is_none(), "kept, in {:?}", steps);
                    }
                }
                Step::Restart => host = Host::started(host.snapshot),
                Step::Upgrade(share) => {
                    let from = host.snapshot.second;
                    let mut second = from + ((now - from) as f64 * share) as i64;
                    // A sample from the instant of a sync could be extended by a delta once the
                    // files are lost. Real cursors have milliseconds, so leave that out.
                    while sample && syncs.contains(&second) {
                        second += 1;
                    }
                    host = Host::started(Snapshot { second, sample });
                }
                Step::UpgradeToSync => {
                    let after = i64::from(sample);
                    let second = filled.map_or(0, |at| at + after).max(host.snapshot.second);
                    host = Host::started(Snapshot { second, sample });
                }
                Step::Damage(cache, stamp) => {
                    damaged = true;
                    damage_file(&dir.join(CACHE_FILE), cache, None);
                    damage_file(&dir.join(STAMP_FILE), stamp, last_stamp.as_deref());
                }
            }
        }
    }
}

/// A cache of changes since one snapshot is folded onto an older one after a downgrade.
#[test]
#[ignore = "#3474: what changed between the two snapshots stays out of date"]
fn a_downgrade_misses_no_changes() {
    let temp = tempfile::tempdir().expect("temp dir");
    let mut registry = Registry(vec![(0, "a", Some("1.0".to_owned()))]);
    let old = Snapshot {
        second: 1,
        sample: false,
    };
    registry.0.push((2, "a", Some("2.0".to_owned())));
    let new = Snapshot {
        second: 3,
        sample: false,
    };
    Host::started(new).sync(temp.path(), &registry, 4);

    let mut host = Host::started(old);
    host.sync(temp.path(), &registry, 5);
    let catalog = host.load(temp.path(), &registry);
    assert_eq!(shown(&catalog), registry.listing(5));
}
