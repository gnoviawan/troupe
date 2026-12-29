use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use chrono::{TimeDelta, Utc};
use serde_json::json;
use serde_json::value::RawValue;
use tokio::time::sleep;

use super::super::snapshot::OFFICIAL_META;
use super::super::sync::{Delta, Registry, SyncHost, SyncPlan};
use super::super::{
    load_for_use, CommitRequest, FormReply, FormRequest, Icon, IconType, McpCatalogError,
    McpCatalogPage, McpCatalogSearchRequest, McpCatalogService, McpCatalogStatus, PlanCaller,
    PlanReply, PlanRequest, PlanSource, RunnerAvailability,
};
use super::*;

const MINUTE: Duration = Duration::from_secs(60);
const SECOND: Duration = Duration::from_secs(1);

fn row(name: &str, version: &str, description: &str) -> Box<RawValue> {
    serde_json::value::to_raw_value(&json!({
        "server": {
            "name": name,
            "description": description,
            "version": version,
            "icons": [{ "src": "https://example.com/icon.png" }],
            "remotes": [{ "type": "streamable-http", "url": "https://mcp.example.com/mcp" }]
        },
        "_meta": { OFFICIAL_META: { "status": "active", "isLatest": true } }
    }))
    .unwrap()
}

/// Servers with their new version, or `None` for one that was deleted.
fn delta(rows: &[(&str, Option<&str>)]) -> Delta {
    let mut delta = Delta::default();
    for (name, version) in rows {
        let row = version.map(|version| row(name, version, "a lab server"));
        delta.rows.insert((*name).to_string(), row);
    }
    delta
}

/// A service over the embedded snapshot and a real cache directory. Syncs go
/// through `store`, because a request to a registry would run into its timeout
/// on a paused clock.
struct Lab {
    dir: tempfile::TempDir,
    service: McpCatalogService,
    host: SyncHost,
    loads: Arc<AtomicUsize>,
    syncs: Cell<i64>,
}

#[derive(Debug, PartialEq)]
struct Answers {
    page: McpCatalogPage,
    form: FormReply,
    icon: Result<Icon, McpCatalogError>,
    status: McpCatalogStatus,
}

fn caller() -> PlanCaller {
    PlanCaller::Connection("lab".to_string())
}

fn alpha(version: &str) -> PlanSource {
    PlanSource::Catalog {
        name: "io.lab/alpha".to_string(),
        version: version.to_string(),
    }
}

impl Lab {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let loads = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&loads);
        let service = McpCatalogService::deferred(
            RunnerAvailability::default(),
            Arc::new(move |dir| {
                counted.fetch_add(1, Ordering::SeqCst);
                load_for_use(dir)
            }),
        );
        service.adopt_state_dir(dir.path().to_path_buf());
        let registry = Registry::new("http://127.0.0.1:9").unwrap();
        Self {
            host: SyncHost::new(dir.path().to_path_buf(), registry),
            dir,
            service,
            loads,
            syncs: Cell::new(0),
        }
    }

    async fn store(&self, plan: SyncPlan, source: &McpCatalogSource, delta: Delta) {
        self.syncs.set(self.syncs.get() + 1);
        let started_at = Utc::now() + TimeDelta::seconds(self.syncs.get());
        self.service
            .store(&self.host, plan, delta, started_at, source)
            .await
            .unwrap();
    }

    async fn sync(&self, delta: Delta) {
        let source = self.service.sync_source().await;
        self.store(SyncPlan::for_catalog(&source), &source, delta)
            .await;
    }

    async fn page(&self) -> McpCatalogPage {
        self.service
            .search(&McpCatalogSearchRequest {
                query: Some("io.lab".to_string()),
                ..McpCatalogSearchRequest::default()
            })
            .await
            .unwrap()
    }

    async fn listed(&self) -> Vec<(String, String)> {
        let page = self.page().await;
        page.items
            .into_iter()
            .map(|row| (row.name, row.version))
            .collect()
    }

    async fn answers(&self, version: &str) -> Answers {
        Answers {
            page: self.page().await,
            form: self
                .service
                .describe_install(&FormRequest {
                    source: alpha(version),
                    choice: None,
                })
                .await
                .unwrap(),
            icon: self.service.icon("io.lab/alpha").await,
            status: self.service.status().await,
        }
    }

    async fn plan(&self, version: &str) -> CommitRequest {
        let request = PlanRequest {
            source: alpha(version),
            choice: None,
            inputs: BTreeMap::new(),
        };
        match self.service.plan_install(&request, caller()).await {
            Ok(PlanReply::Plan { plan }) => CommitRequest {
                plan_id: plan.plan_id.clone(),
                launch_digest: plan.launch_digest.clone(),
                secret_values: BTreeMap::new(),
            },
            other => panic!("expected a plan, got {other:?}"),
        }
    }

    fn loads(&self) -> usize {
        self.loads.load(Ordering::SeqCst)
    }
}

fn servers(rows: &[(&str, &str)]) -> Vec<(String, String)> {
    rows.iter()
        .map(|(name, version)| ((*name).to_string(), (*version).to_string()))
        .collect()
}

#[tokio::test(start_paused = true)]
async fn an_idle_catalog_unloads_and_the_next_request_loads_the_same_one() {
    let lab = Lab::new();
    lab.service.attach_fixed_icon(
        lab.dir.path().join("icons"),
        Icon {
            content_type: IconType::Png,
            bytes: Arc::from(&b"png"[..]),
        },
    );
    lab.sync(delta(&[
        ("io.lab/alpha", Some("1.0.0")),
        ("io.lab/beta", Some("1.0.0")),
    ]))
    .await;
    lab.page().await;
    lab.sync(delta(&[
        ("io.lab/alpha", Some("2.0.0")),
        ("io.lab/beta", None),
        ("io.lab/gamma", Some("1.0.0")),
    ]))
    .await;
    assert_eq!(
        lab.listed().await,
        servers(&[("io.lab/alpha", "2.0.0"), ("io.lab/gamma", "1.0.0")])
    );
    let planned = lab.plan("2.0.0").await;
    let before = lab.answers("2.0.0").await;
    assert!(before.icon.is_ok(), "{:?}", before.icon);

    sleep(IDLE_WINDOW - SECOND).await;
    assert!(lab.service.is_loaded());
    sleep(2 * SECOND).await;
    assert!(!lab.service.is_loaded());

    lab.service.commit_install(&planned, &caller()).unwrap();
    assert_eq!(lab.service.status().await, before.status);
    assert_eq!(lab.loads(), 1, "neither of those needs the rows");

    assert_eq!(lab.answers("2.0.0").await, before);
    assert_eq!(lab.loads(), 2);
    let planned = lab.plan("2.0.0").await;
    lab.service.commit_install(&planned, &caller()).unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_request_restarts_the_idle_window() {
    let lab = Lab::new();
    lab.page().await;
    sleep(20 * MINUTE).await;
    lab.page().await;
    sleep(20 * MINUTE).await;
    assert!(lab.service.is_loaded());
    sleep(11 * MINUTE).await;
    assert!(!lab.service.is_loaded());
    assert_eq!(lab.loads(), 1);
}

#[tokio::test(start_paused = true)]
async fn syncs_and_status_reads_do_not_keep_the_catalog_loaded() {
    let lab = Lab::new();
    lab.sync(delta(&[("io.lab/alpha", Some("1.0.0"))])).await;
    lab.page().await;
    sleep(20 * MINUTE).await;
    lab.sync(delta(&[("io.lab/beta", Some("1.0.0"))])).await;
    let status = lab.service.status().await;
    let cursor = lab.service.sync_source().await;
    sleep(11 * MINUTE).await;
    assert!(!lab.service.is_loaded());

    assert_eq!(lab.service.sync_source().await, cursor);
    assert!(
        matches!(SyncPlan::for_catalog(&cursor), SyncPlan::Since(_)),
        "the next sync stays incremental: {cursor:?}"
    );
    lab.sync(delta(&[("io.lab/gamma", Some("1.0.0"))])).await;
    assert!(!lab.service.is_loaded());
    assert_eq!(lab.loads(), 1);

    let synced = lab.service.status().await;
    assert_eq!(synced.servers, status.servers + 1);
    assert_ne!(synced.source.updated_at, status.source.updated_at);
    assert_eq!(lab.loads(), 2, "only a load can count the synced servers");

    sleep(IDLE_WINDOW + SECOND).await;
    assert!(
        !lab.service.is_loaded(),
        "each load has its own idle window"
    );
}

#[tokio::test(start_paused = true)]
async fn a_sync_that_began_before_the_unload_is_in_the_next_load() {
    let lab = Lab::new();
    lab.sync(delta(&[("io.lab/alpha", Some("1.0.0"))])).await;
    lab.page().await;
    let source = lab.service.sync_source().await;
    sleep(IDLE_WINDOW + SECOND).await;
    assert!(!lab.service.is_loaded());

    lab.store(
        SyncPlan::for_catalog(&source),
        &source,
        delta(&[("io.lab/beta", Some("1.0.0"))]),
    )
    .await;
    assert_eq!(
        lab.listed().await,
        servers(&[("io.lab/alpha", "1.0.0"), ("io.lab/beta", "1.0.0")])
    );
}

#[tokio::test(start_paused = true)]
async fn a_catalog_the_disk_lost_stays_loaded_until_a_sync_writes_it_again() {
    for cut_short in [false, true] {
        let lab = Lab::new();
        lab.sync(delta(&[("io.lab/alpha", Some("1.0.0"))])).await;
        lab.page().await;
        let cache = lab.dir.path().join(sync::CACHE_FILE);
        if cut_short {
            let bytes = fs::read(&cache).unwrap();
            fs::write(&cache, &bytes[..bytes.len() - 4]).unwrap();
        } else {
            fs::remove_file(&cache).unwrap();
        }

        sleep(IDLE_WINDOW + SECOND).await;
        assert!(lab.service.is_loaded(), "cut_short={cut_short}");
        assert_eq!(
            lab.listed().await,
            servers(&[("io.lab/alpha", "1.0.0")]),
            "cut_short={cut_short}"
        );
        assert_eq!(lab.loads(), 1);

        let source = lab.service.sync_source().await;
        lab.store(
            SyncPlan::Full,
            &source,
            delta(&[("io.lab/beta", Some("1.0.0"))]),
        )
        .await;
        sleep(2 * IDLE_WINDOW + SECOND).await;
        assert!(!lab.service.is_loaded(), "cut_short={cut_short}");
        assert_eq!(lab.listed().await, servers(&[("io.lab/beta", "1.0.0")]));
    }
}

#[test]
fn without_a_state_dir_only_the_snapshot_itself_survives_a_reload() {
    let source = |at: &str| McpCatalogSource {
        updated_at: Some(at.to_string()),
        sample: false,
    };
    let snapshot = source("2026-10-27T00:00:00.000Z");
    assert!(survives_reload(None, &snapshot, &snapshot));
    let synced = source("2026-10-28T00:00:00.000Z");
    assert!(!survives_reload(None, &snapshot, &synced));
}

#[tokio::test(start_paused = true)]
async fn each_load_sync_and_unload_schedules_a_heap_trim() {
    let noted = |service: &McpCatalogService| std::mem::take(&mut *service.idle.noted.lock());
    let row_bytes = |name| row(name, "1.0.0", "a lab server").get().len();
    let alpha = row_bytes("io.lab/alpha");
    let both = alpha + row_bytes("io.lab/beta");
    let lab = Lab::new();

    lab.sync(delta(&[("io.lab/alpha", Some("1.0.0"))])).await;
    assert_eq!(noted(&lab.service), [alpha], "a sync while unloaded");
    lab.page().await;
    assert_eq!(noted(&lab.service), [alpha], "a load");
    lab.sync(delta(&[("io.lab/beta", Some("1.0.0"))])).await;
    assert_eq!(noted(&lab.service), [both], "a sync while loaded");
    sleep(IDLE_WINDOW + SECOND).await;
    assert!(!lab.service.is_loaded());
    assert_eq!(noted(&lab.service), [alpha], "an unload");

    let early = McpCatalogService::deferred(RunnerAvailability::default(), Arc::new(load_for_use));
    early.status().await;
    noted(&early);
    early.apply_cached_catalog(lab.dir.path()).await;
    assert_eq!(noted(&early), [both], "a cache merged into a loaded one");
}

/// Every test in the process shares the trimmer's counter, so this notes far
/// more than all the others together.
#[test]
fn noted_json_reaches_the_heap_trimmer() {
    const HUGE: usize = 1 << 40;
    let before = crate::heap_trim::noted_bytes();
    IdleState::new().note_json(HUGE);
    assert!(crate::heap_trim::noted_bytes() - before >= HUGE as u64);
}
