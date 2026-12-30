use troupe_protocol::ws::{
    DeviceAccess, DeviceApproval, DeviceApprovedEvent, DeviceOrigin, DevicePairedEvent,
    DevicePublic, DeviceRevokedEvent, PairingCreateReply,
};

use super::*;

fn sample_device(
    id: &str,
    name: &str,
    approval: DeviceApproval,
    revoked: bool,
    last_seen: u64,
) -> DevicePublic {
    DevicePublic {
        id: id.into(),
        name: name.into(),
        platform: "macOS".into(),
        first_seen: 1_000,
        last_seen,
        access: DeviceAccess::FullControl,
        approval,
        revoked,
        origin: DeviceOrigin::Paired,
        compat: false,
        requires_token_rotation: false,
        can_approve: false,
        changes_requested: false,
    }
}

#[test]
fn pairing_countdown_and_expiry_regeneration_signal() {
    assert_eq!(format_pairing_countdown(120_000), "Expires in 2:00");
    assert_eq!(format_pairing_countdown(65_001), "Expires in 1:06");
    assert_eq!(format_pairing_countdown(5_000), "Expires in 0:05");
    assert_eq!(format_pairing_countdown(0), "Expires in 0:00");

    let mut pairing = PairingModel::default();
    let gen1 = pairing.begin_create(DeviceAccess::FullControl);
    assert_eq!(pairing.status, PairingStatus::Loading);
    assert!(pairing.apply_reply(
        gen1,
        PairingCreateReply {
            url: "https://troupe.example/#pair=secret-code&host=h1&key=fp".into(),
            expires_at: 200_000,
        },
        80_000,
        80_000,
    ));
    assert_eq!(pairing.status, PairingStatus::Ready);
    assert_eq!(pairing.remaining_ms, 120_000);
    assert_eq!(pairing.display_origin().as_deref(), Some("https://troupe.example/"));
    assert!(!pairing.tick(199_000));
    assert_eq!(pairing.remaining_ms, 1_000);
    assert!(pairing.tick(200_000), "expiry returns true so caller regenerates");
    assert_eq!(pairing.remaining_ms, 0);
}

#[test]
fn pairing_drops_stale_generations_and_classifies_policy_off() {
    let mut pairing = PairingModel::default();
    let gen1 = pairing.begin_create(DeviceAccess::FullControl);
    let gen2 = pairing.begin_create(DeviceAccess::ViewOnly);
    assert!(!pairing.apply_reply(
        gen1,
        PairingCreateReply {
            url: "https://stale.example/#pair=old".into(),
            expires_at: 100_000,
        },
        10_000,
        10_000,
    ));
    assert!(pairing.apply_error(gen2, Some("REMOTE_POLICY_OFF")));
    assert_eq!(pairing.status, PairingStatus::PolicyOff);
    assert_eq!(pairing.error_message, Some("Turned off by your administrator"));
}

#[test]
fn sorts_devices_by_state_current_device_and_last_seen() {
    let devices = vec![
        sample_device("revoked", "Old", DeviceApproval::Approved, true, 9_000),
        sample_device("approved-old", "Mac", DeviceApproval::Approved, false, 2_000),
        sample_device("approved-cur", "ThisMac", DeviceApproval::Approved, false, 1_000),
        sample_device("approved-new", "iPad", DeviceApproval::Approved, false, 5_000),
        sample_device("pending", "Phone", DeviceApproval::Pending, false, 500),
        sample_device("rejected", "Guest", DeviceApproval::Rejected, false, 8_000),
    ];
    let sorted = sort_devices(&devices, Some("approved-cur"));
    let ids: Vec<&str> = sorted.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(
        ids,
        vec!["pending", "approved-cur", "approved-new", "approved-old", "rejected", "revoked"]
    );
}

#[test]
fn live_events_record_and_clear_pending_approval_codes() {
    let mut list = DeviceListModel::default();
    let dev = sample_device("dev-p", "Phone", DeviceApproval::Pending, false, 1_000);
    list.on_device_paired(&DevicePairedEvent {
        device: dev,
        approval_code: Some("482913".into()),
        legacy: false,
    });
    assert_eq!(list.pending_approval_codes.get("dev-p").map(String::as_str), Some("482913"));

    list.on_device_approved(&DeviceApprovedEvent {
        device_id: "dev-p".into(),
        access: DeviceAccess::FullControl,
    });
    assert!(!list.pending_approval_codes.contains_key("dev-p"));

    list.pending_approval_codes.insert("dev-r".into(), "111222".into());
    list.on_device_revoked(&DeviceRevokedEvent {
        device_id: "dev-r".into(),
    });
    assert!(!list.pending_approval_codes.contains_key("dev-r"));
}

#[test]
fn this_device_gate_preserves_code_across_pending_repolls_and_clears_on_auth() {
    let mut gate = ThisDeviceGate::default();
    gate.enter_waiting(Some("123456".into()));
    gate.enter_waiting(None);
    assert_eq!(
        gate,
        ThisDeviceGate::Waiting {
            approval_code: Some("123456".into()),
            cancelling: false,
        }
    );
    gate.clear_on_authenticated();
    assert_eq!(gate, ThisDeviceGate::None);
    gate.enter_rejected();
    assert_eq!(gate, ThisDeviceGate::Rejected);
}

#[test]
fn formats_last_seen_buckets() {
    let now = 1_700_000_000_000_u64;
    assert_eq!(format_device_last_seen(0, now), "Unknown");
    assert_eq!(format_device_last_seen(now - 30_000, now), "Just now");
    assert_eq!(format_device_last_seen(now - 5 * 60_000, now), "5m ago");
    assert_eq!(format_device_last_seen(now - 3 * 3_600_000, now), "3h ago");
    assert_eq!(format_device_last_seen(1_700_000_000_000, 1_700_200_000_000), "Nov 14, 2023");
    assert_eq!(
        format_device_last_seen_with(1_700_000_000_000, 1_700_200_000_000, |_| "Local Date".into()),
        "Local Date"
    );
}

#[test]
fn switching_pairing_access_clears_previous_url_immediately() {
    let mut model = PairingModel::default();
    let gen1 = model.begin_create(DeviceAccess::FullControl);
    assert!(model.apply_reply(
        gen1,
        PairingCreateReply {
            url: "https://host.example/#pair=full-secret".into(),
            expires_at: 200_000,
        },
        100_000,
        100_000,
    ));
    assert_eq!(model.status, PairingStatus::Ready);
    assert_eq!(model.url_access, Some(DeviceAccess::FullControl));

    // Same-access regeneration preserves the matching-access URL while refreshing.
    let gen2 = model.begin_create(DeviceAccess::FullControl);
    assert!(model.regenerating);
    assert_eq!(model.status, PairingStatus::Ready);
    assert_eq!(model.url_access, Some(DeviceAccess::FullControl));
    assert!(model.url.is_some());

    // Downgrading to ViewOnly clears the stale FullControl URL immediately.
    let gen3 = model.begin_create(DeviceAccess::ViewOnly);
    assert_ne!(gen3, gen2);
    assert_eq!(model.status, PairingStatus::Loading);
    assert!(!model.regenerating);
    assert!(model.url.is_none());
    assert!(model.url_access.is_none());
    assert!(model.received_mono_ms.is_none());
    assert_eq!(model.remaining_ms, 0);

    // A stale FullControl reply from gen2 is rejected.
    assert!(!model.apply_reply(
        gen2,
        PairingCreateReply {
            url: "https://host.example/#pair=stale-full".into(),
            expires_at: 300_000,
        },
        110_000,
        110_000,
    ));
    assert!(model.url.is_none());

    // The matching ViewOnly reply populates url and url_access.
    assert!(model.apply_reply(
        gen3,
        PairingCreateReply {
            url: "https://host.example/#pair=view-secret".into(),
            expires_at: 300_000,
        },
        110_000,
        110_000,
    ));
    assert_eq!(model.status, PairingStatus::Ready);
    assert_eq!(model.url_access, Some(DeviceAccess::ViewOnly));
    assert_eq!(model.url.as_deref(), Some("https://host.example/#pair=view-secret"));
}

#[test]
fn pairing_reset_invalidates_inflight_and_expired_regeneration_clears_url() {
    let mut model = PairingModel::default();
    let gen1 = model.begin_create(DeviceAccess::FullControl);
    model.reset();
    assert!(
        !model.apply_reply(
            gen1,
            PairingCreateReply {
                url: "https://host.example/#pair=late".into(),
                expires_at: 200_000,
            },
            100_000,
            100_000,
        ),
        "late replies after reset must be discarded"
    );
    assert!(model.url.is_none());

    let gen2 = model.begin_create(DeviceAccess::FullControl);
    assert!(model.apply_reply(
        gen2,
        PairingCreateReply {
            url: "https://host.example/#pair=expiring".into(),
            expires_at: 200_000,
        },
        100_000,
        100_000,
    ));
    assert!(model.tick(200_000));
    assert_eq!(model.remaining_ms, 0);
    let _gen3 = model.begin_create(DeviceAccess::FullControl);
    assert_eq!(model.status, PairingStatus::Loading);
    assert!(model.url.is_none(), "expired URL must not stay visible during regeneration");
    assert!(model.url_access.is_none());
}

#[test]
fn device_list_drops_superseded_replies_and_tracks_concurrent_busy_devices() {
    let mut list = DeviceListModel::default();
    let gen1 = list.begin_load();
    let gen2 = list.begin_load();
    let d1 = sample_device("dev-1", "Phone", DeviceApproval::Approved, false, 1_000);
    let d2 = sample_device("dev-2", "Tablet", DeviceApproval::Pending, false, 2_000);
    assert!(list.apply_list_ok(gen2, vec![d1.clone(), d2.clone()]));
    assert!(!list.apply_list_ok(gen1, vec![d1]), "stale list reply must not clobber newer snapshot");
    assert!(!list.apply_list_err(gen1, Some("UNAVAILABLE")));
    assert_eq!(list.devices.len(), 2);

    list.begin_action("dev-1");
    list.begin_action("dev-2");
    assert!(list.is_busy("dev-1"));
    assert!(list.is_busy("dev-2"));
    list.apply_action_ok("dev-1");
    assert!(!list.is_busy("dev-1"));
    assert!(list.is_busy("dev-2"), "finishing dev-1 must not clear dev-2 busy state");
    list.apply_action_err("dev-2", Some("FORBIDDEN"));
    assert!(!list.is_busy("dev-2"));
}

#[test]
fn unresolved_remote_policy_fails_closed() {
    assert_eq!(RemotePolicy::from_wire(None), RemotePolicy::Unresolved);
    assert_eq!(RemotePolicy::from_wire(Some("unresolved")), RemotePolicy::Unresolved);
    assert_eq!(RemotePolicy::from_wire(Some("unknown")), RemotePolicy::Unresolved);
    assert_eq!(RemotePolicy::from_wire(Some("off")), RemotePolicy::Off);
    assert_eq!(RemotePolicy::from_wire(Some("view-only")), RemotePolicy::ViewOnly);
    assert_eq!(RemotePolicy::from_wire(Some("unrestricted")), RemotePolicy::Unrestricted);

    assert!(!RemotePolicy::Unresolved.allows_device_trust());
    assert!(!RemotePolicy::Off.allows_device_trust());
    assert!(RemotePolicy::ViewOnly.allows_device_trust());
    assert!(RemotePolicy::Unrestricted.allows_device_trust());

    let model = PairingModel::default();
    assert_eq!(model.resolve_access(true, RemotePolicy::Unresolved), DeviceAccess::ViewOnly);
    assert_eq!(model.resolve_access(true, RemotePolicy::Off), DeviceAccess::ViewOnly);
    assert_eq!(model.resolve_access(true, RemotePolicy::ViewOnly), DeviceAccess::ViewOnly);
    assert_eq!(model.resolve_access(true, RemotePolicy::Unrestricted), DeviceAccess::FullControl);
}

#[test]
fn this_device_gate_clear_waiting_and_recovery_transitions() {
    let mut gate = ThisDeviceGate::default();
    gate.enter_waiting(Some("654321".into()));
    gate.clear_waiting();
    assert_eq!(gate, ThisDeviceGate::None);

    gate.enter_rejected();
    gate.clear_waiting();
    assert_eq!(gate, ThisDeviceGate::Rejected);

    gate.enter_host_key_changed();
    gate.clear_waiting();
    assert_eq!(gate, ThisDeviceGate::HostKeyChanged);
    gate.clear_on_authenticated();
    assert_eq!(gate, ThisDeviceGate::None);

    gate.enter_auth_unavailable();
    gate.clear_on_authenticated();
    assert_eq!(gate, ThisDeviceGate::None);
}

#[test]
fn pairing_reply_that_lands_after_reset_is_dropped() {
    let mut pairing = PairingModel::default();
    let generation = pairing.begin_create(DeviceAccess::FullControl);
    pairing.reset();
    assert!(!pairing.apply_reply(
        generation,
        PairingCreateReply {
            url: "https://late.example/#pair=old".into(),
            expires_at: 100_000,
        },
        10_000,
        10_000,
    ));
    assert_eq!(pairing.url, None);
    assert_eq!(pairing.status, PairingStatus::Idle);
}

#[test]
fn pairing_unmount_drops_the_code_and_the_access_choice_but_reset_keeps_the_choice() {
    let mut pairing = PairingModel::default();
    pairing.requested_access = DeviceAccess::ViewOnly;
    let generation = pairing.begin_create(DeviceAccess::ViewOnly);
    pairing.reset();
    assert_eq!(pairing.requested_access, DeviceAccess::ViewOnly, "a policy blip keeps the choice");
    let generation2 = pairing.begin_create(DeviceAccess::ViewOnly);
    assert!(generation2 > generation);
    pairing.unmount();
    assert_eq!(pairing.requested_access, DeviceAccess::FullControl, "a remounted panel starts at its default");
    assert_eq!(pairing.status, PairingStatus::Idle);
    assert!(!pairing.apply_error(generation2, Some("INTERNAL")), "a late reply after unmount is dropped");
}

#[test]
fn a_reply_already_expired_on_this_clock_keeps_one_host_lifetime() {
    // This device's clock runs ahead of the host: `expiresAt` is already past on receipt.
    let mut pairing = PairingModel::default();
    let generation = pairing.begin_create(DeviceAccess::ViewOnly);
    assert!(pairing.apply_reply(
        generation,
        PairingCreateReply { url: "https://host.example/#pair=skew".into(), expires_at: 1 },
        500_000,
        500_000,
    ));
    assert_eq!(pairing.remaining_ms, PAIRING_TTL_MS);
    assert_eq!(pairing.received_mono_ms, Some(500_000));
    assert_eq!(pairing.lifetime_ms, PAIRING_TTL_MS);
    assert!(!pairing.tick(500_000), "a past expiresAt does not regenerate at once");
    assert!(!pairing.tick(500_000 + PAIRING_TTL_MS - 1));
    assert!(pairing.tick(500_000 + PAIRING_TTL_MS), "it expires one host lifetime after receipt");
}

#[test]
fn a_clock_behind_the_host_never_outlives_the_host_lifetime() {
    let mut pairing = PairingModel::default();
    let generation = pairing.begin_create(DeviceAccess::ViewOnly);
    assert!(pairing.apply_reply(
        generation,
        PairingCreateReply { url: "https://host.example/#pair=late".into(), expires_at: 1_000_000 },
        280_000,
        280_000,
    ));
    assert_eq!(pairing.remaining_ms, PAIRING_TTL_MS, "720 s by this clock is capped at the host's 120 s");
    assert!(pairing.tick(280_000 + PAIRING_TTL_MS));
}

#[test]
fn moving_the_wall_clock_back_after_receipt_does_not_extend_the_lifetime() {
    // The code arrives at wall 1_000_000 (monotonic 50_000) with the host's full lifetime.
    let mut pairing = PairingModel::default();
    let generation = pairing.begin_create(DeviceAccess::FullControl);
    assert!(pairing.apply_reply(
        generation,
        PairingCreateReply {
            url: "https://host.example/#pair=back".into(),
            expires_at: 1_000_000 + PAIRING_TTL_MS,
        },
        1_000_000,
        50_000,
    ));
    assert_eq!(pairing.remaining_ms, PAIRING_TTL_MS);
    // The wall clock then jumps back five minutes; only the monotonic clock drives the
    // countdown, so 30 s later 90 s remain, not 390 s.
    assert!(!pairing.tick(50_000 + 30_000));
    assert_eq!(pairing.remaining_ms, PAIRING_TTL_MS - 30_000);
    assert!(pairing.tick(50_000 + PAIRING_TTL_MS), "it still expires one host lifetime after receipt");
    assert_eq!(pairing.remaining_ms, 0);
}

#[test]
fn pairing_lifetime_follows_the_host_clock_within_one_lifetime() {
    assert_eq!(pairing_lifetime_ms(200_000, 100_000), 100_000);
    assert_eq!(pairing_lifetime_ms(100_500, 100_000), PAIRING_TTL_MS, "under a second left reads as skew");
    assert_eq!(pairing_lifetime_ms(50_000, 100_000), PAIRING_TTL_MS);
    assert_eq!(pairing_lifetime_ms(900_000, 100_000), PAIRING_TTL_MS);
}

#[test]
fn change_access_action_toggles_labels_and_respects_view_only_policy() {
    assert_eq!(toggled_device_access(DeviceAccess::ViewOnly), DeviceAccess::FullControl);
    assert_eq!(toggled_device_access(DeviceAccess::FullControl), DeviceAccess::ViewOnly);
    assert_eq!(format_change_access_action(DeviceAccess::ViewOnly), "Change to Full control");
    assert_eq!(format_change_access_action(DeviceAccess::FullControl), "Change to View only");
    assert!(access_change_blocked(DeviceAccess::ViewOnly, RemotePolicy::ViewOnly));
    assert!(!access_change_blocked(DeviceAccess::FullControl, RemotePolicy::ViewOnly));
    assert!(!access_change_blocked(DeviceAccess::ViewOnly, RemotePolicy::Unrestricted));
    let refused = classify_error(Some("REMOTE_POLICY_VIEW_ONLY"), ErrorScope::Action);
    assert_eq!(refused.kind, DeviceTrustErrorKind::NotAllowed);
    assert_eq!(refused.message, "Limited to view-only by your administrator");
}

#[test]
fn self_view_only_confirm_copy_matches_react() {
    assert_eq!(copy::SELF_VIEW_ONLY_CONFIRM_TITLE, "Change this device to View only?");
    assert_eq!(copy::SELF_VIEW_ONLY_CONFIRM_LABEL, "Change this device to View only");
    assert_eq!(
        self_view_only_confirm_message("Studio iPad"),
        "Warning: Studio iPad is this device. Changing it to View only will reconnect your session and remove its full control, including managing paired devices. Only another full-control device can change it back."
    );
}

#[test]
fn compat_devices_lock_access_changes_with_react_copy() {
    let mut compat = sample_device("dev-compat", "Legacy Browser", DeviceApproval::Approved, false, 2_000);
    assert!(!is_compat_device(&compat));
    compat.origin = DeviceOrigin::Compat;
    assert!(is_compat_device(&compat));
    compat.origin = DeviceOrigin::Paired;
    compat.compat = true;
    assert!(is_compat_device(&compat));
    assert_eq!(
        copy::COMPAT_ACCESS_LOCKED,
        "Legacy token clients keep their access. To change it, revoke this device, then sign in to Troupe Connect on it."
    );
    let refused = classify_error(Some("DEVICE_ACCESS_COMPAT_UNSUPPORTED"), ErrorScope::Action);
    assert_eq!(refused.kind, DeviceTrustErrorKind::NotAllowed);
    assert_eq!(refused.message, copy::COMPAT_ACCESS_LOCKED);
}

#[test]
fn a_returned_device_replaces_its_row_and_ignores_unknown_ids() {
    let mut list = DeviceListModel::default();
    let mut viewer = sample_device("dev-1", "iPad", DeviceApproval::Approved, false, 2_000);
    viewer.access = DeviceAccess::ViewOnly;
    list.devices = vec![viewer.clone()];
    let mut raised = viewer.clone();
    raised.access = DeviceAccess::FullControl;
    list.apply_device_update(raised);
    assert_eq!(list.devices[0].access, DeviceAccess::FullControl);
    list.apply_device_update(sample_device("dev-missing", "Ghost", DeviceApproval::Approved, false, 1));
    assert_eq!(list.devices.len(), 1);
}
