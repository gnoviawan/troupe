//! Property tests for the Troupe Connect model, one per past fix (#3012, P1.2b).

use proptest::prelude::*;
use proptest::sample::{select, subsequence};

use super::*;

const HOSTS: [&str; 4] = ["host-a", "host-b", "host-c", "host-d"];

fn fleet() -> impl Strategy<Value = Vec<FleetHostRecord>> {
    subsequence(&HOSTS[..], 0..=HOSTS.len()).prop_map(|ids| {
        ids.into_iter()
            .map(|id| FleetHostRecord {
                host_id: id.to_string(),
                display_name: format!("{id} name"),
                public_spki: format!("{id}-spki"),
                e2ee_only: false,
                online: true,
                relay_connected: true,
                last_seen_at_ms: 0,
                managed_hostname: None,
                routes: Vec::new(),
                repos: Vec::new(),
            })
            .collect()
    })
}

proptest! {
    /// From 2a6d16306 (#2842): the host switcher already lists this desktop as "This computer",
    /// so syncing the Connect fleet saves every other computer as a remote host and never this
    /// one (it listed this PC twice and routed it to itself through the relay).
    #[test]
    fn fleet_sync_saves_every_computer_but_this_one(
        fleet in fleet(),
        this in proptest::option::of(select(&HOSTS[..])),
        now in 0u64..1_000_000,
    ) {
        let model = TroupeConnectModel { fleet_hosts: fleet.clone(), ..TroupeConnectModel::default() };
        let mut saved = SavedHosts::default();
        model.sync_fleet_into_saved_hosts(&mut saved, now, this);
        let mut saved_ids: Vec<String> = saved.hosts().into_iter().map(|host| host.id).collect();
        saved_ids.sort();
        let mut expected: Vec<String> =
            fleet.iter().map(|host| host.host_id.clone()).filter(|id| Some(id.as_str()) != this).collect();
        expected.sort();
        prop_assert_eq!(saved_ids, expected);
    }
}
