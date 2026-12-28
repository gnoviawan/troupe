//! "Works well with your crew" on the Apps page: the shelf's listings as this computer's own
//! catalog has them. They are asked for once the page is open and the catalog has answered, by
//! exact name, so an app that is gone, or cannot be installed here, is not offered.

use std::collections::BTreeMap;

use client::http::{HttpError, HttpRequest};
use model::crew_apps::{fits, shelf_matches, ShelfApp, SHELF, SHELF_ROOM};
use model::settings::mcp::Object;
use model::settings::mcp_catalog::{Page, Row};
use serde_json::{json, Value};

use crate::mcp_catalog::CatalogFetch;
use crate::State;

/// The exact name is the first hit; the rest is room for names that hold it.
const HITS: usize = 5;

#[derive(Default)]
pub(crate) struct Shelf {
    pub rows: BTreeMap<String, Row>,
    /// The catalog version the rows were asked for.
    pub asked: Option<String>,
}

impl Shelf {
    /// A new link can be another computer's: ask again.
    pub fn link_replaced(&mut self) {
        self.asked = None;
    }

    /// The page opens with nothing to show: a read that failed gets another try.
    pub fn opened(&mut self) {
        if self.rows.is_empty() {
            self.asked = None;
        }
    }
}

/// The registry name of the listing a server was installed from.
pub(super) fn listing_of(server: &Object) -> &str {
    server
        .get("catalog")
        .and_then(|catalog| catalog.get("name"))
        .and_then(Value::as_str)
        .unwrap_or_default()
}

impl State {
    /// The version of the catalog on this computer, once it is the whole one. The sample that
    /// comes with Troupe has none of the shelf.
    fn crew_catalog_version(&self) -> Option<&str> {
        let results = self.mcp_ui.catalog.search.shown()?;
        results.updated_at.as_deref().filter(|_| !results.sample)
    }

    pub(super) fn crew_shelf_tick(&mut self) {
        if !self.crew_apps_open() || self.overlays.is_open(crate::settings_view::APP) {
            return;
        }
        let Some(version) = self.crew_catalog_version().map(str::to_owned) else {
            return;
        };
        if self.crew_apps.shelf.asked.as_ref() == Some(&version) {
            return;
        }
        self.crew_apps.shelf.asked = Some(version);
        log::info!("[crew.apps] looking the shelf up in the catalog");
        for app in &SHELF {
            let name = ui::composer::encode_query(app.listing);
            let request =
                HttpRequest::get(&format!("/mcp-catalog/search?query={name}&limit={HITS}"));
            self.catalog_send(request, CatalogFetch::Shelf(app.listing.to_owned()));
        }
    }

    pub(crate) fn crew_shelf_fetched(&mut self, listing: &str, result: Result<Value, HttpError>) {
        let page = result
            .map_err(|e| e.to_string())
            .and_then(|value| serde_json::from_value::<Page>(value).map_err(|e| e.to_string()));
        let found = match page {
            Ok(page) => page.items.into_iter().find(|row| row.name == listing),
            Err(e) => {
                log::warn!("[crew.apps] could not look a shelf app up: {e}");
                return;
            }
        };
        let rows = &mut self.crew_apps.shelf.rows;
        match found {
            Some(row) => {
                rows.insert(listing.to_owned(), row.clone());
                self.mcp_ui.catalog.listed.insert(listing.to_owned(), row);
            }
            None => {
                rows.remove(listing);
            }
        }
    }

    /// The shelf to show for `query`: what can be installed and is not in yet, the apps that suit
    /// the crew's jobs first, or the job of the teammate the page is for.
    pub(super) fn crew_shelf(&self, query: &str) -> Vec<(&'static ShelfApp, &Row)> {
        if self.crew_catalog_version().is_none() {
            return Vec::new();
        }
        let whom = self.crew_apps.member.as_deref();
        let jobs: Vec<&str> = self
            .crew
            .members
            .iter()
            .filter(|m| whom.is_none_or(|id| m.id == id))
            .map(|m| m.job.as_str())
            .collect();
        let installed: Vec<&str> = self.mcp_servers().iter().map(listing_of).collect();
        let mut out: Vec<(&'static ShelfApp, &Row)> = SHELF
            .iter()
            .filter(|app| shelf_matches(app, query) && !installed.contains(&app.listing))
            .filter_map(|app| Some((app, self.crew_apps.shelf.rows.get(app.listing)?)))
            .filter(|(_, row)| row.state == "installable")
            .collect();
        out.sort_by_key(|(app, _)| !jobs.iter().any(|job| fits(app.listing, app.title, job)));
        if query.is_empty() {
            out.truncate(SHELF_ROOM);
        }
        out
    }

    /// The shelf's listings that have a picture, as the servers `POST /mcp-servers/icons` reads.
    pub(crate) fn crew_shelf_icons(&self) -> Vec<Object> {
        let rows = self
            .crew_apps
            .shelf
            .rows
            .values()
            .filter(|row| row.has_icon);
        rows.filter_map(|row| {
            json!({"id": row.name, "catalog": {"name": row.name}})
                .as_object()
                .cloned()
        })
        .collect()
    }
}
