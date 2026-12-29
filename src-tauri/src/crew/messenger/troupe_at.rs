//! Where the person opens Troupe on another device than this computer.

use std::path::Path;

use troupe_protocol::ws::RouteKind;

use crate::web::auth::connect_grant::{allowed_app_origins_for_config, ConnectConfigFile};
use crate::web::auth::identity::HostIdentity;
use crate::web::auth::routes;

/// A link to this computer for a phone that is anywhere: the one of the account
/// it is linked to, or the address that its owner gave it. `None` when it has
/// neither. An address that is another one after the next start does not count,
/// and neither does one of a private network. The link opens nothing by itself,
/// the device has to be let in as always.
pub(super) fn troupe_at(data_dir: &Path) -> Option<String> {
    let config = ConnectConfigFile::load(data_dir).ok().flatten();
    let apps = config.map(|config| allowed_app_origins_for_config(&config));
    if let Some(app) = apps.unwrap_or_default().first() {
        let host = HostIdentity::load_existing(data_dir).ok()?;
        return Some(format!("{app}/c/{}", host.id));
    }
    let mut routes = routes::current(data_dir).into_iter();
    let route =
        routes.find(|route| route.kind == RouteKind::Custom && route.url.starts_with("https://"));
    route.map(|route| route.url)
}
