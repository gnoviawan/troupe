//! Every `wire_enum!` name set is a bijection with its wire strings (#3012, P1.1).
//!
//! Fixes such as cf95cad85 (#2481, `permission_resolved`) and 4f9ef0ada
//! (#2993, `devices.restore` / `devices.forget`) add names to these sets. The
//! fixture tests cover request, event, watch and terminal request names, and
//! catch a duplicate there because each name has its own fixture. Value sets
//! with no fixtures (`DeviceAccess`, `RouteKind`, `TitleSource` and others)
//! had no such check: a string copied onto a second variant reads back as
//! the first one. This test covers all 20 sets the same way.

use std::collections::BTreeSet;

use crate::terminal::{TerminalKind, WebTerminalErrorCode, WebTerminalRequestType};
use crate::ws::{
    AgentsWatchEvent, CanvasLeaseLostReason, ChatAskKind, DeviceAccess, DeviceApproval,
    HistoryMode, ListedChatKind, PersistedSessionStatus, ReliabilityTier, RouteKind, RouteSource,
    SshHostKeyStatus, TitleSource, WsErrorCode, WsEventType, WsRequestType, WsWatchName,
};

macro_rules! check_wire_names {
    ($($ty:ty),* $(,)?) => {
        $({
            let name = stringify!($ty);
            let mut seen = BTreeSet::new();
            for value in <$ty>::ALL {
                let wire = value.as_str();
                assert!(seen.insert(wire), "{name}: wire string {wire:?} is used by more than one variant");
                assert_eq!(
                    serde_json::to_value(value).unwrap(),
                    serde_json::Value::String(wire.to_owned()),
                    "{name}::{value:?} serializes to something other than as_str()"
                );
                let back: $ty = serde_json::from_value(serde_json::Value::String(wire.to_owned())).unwrap();
                assert_eq!(back, *value, "{name}: {wire:?} reads back as {back:?}, not {value:?}");
            }
        })*
    };
}

#[test]
fn every_wire_name_maps_to_exactly_one_variant() {
    check_wire_names!(
        AgentsWatchEvent,
        CanvasLeaseLostReason,
        ChatAskKind,
        DeviceAccess,
        DeviceApproval,
        HistoryMode,
        ListedChatKind,
        PersistedSessionStatus,
        ReliabilityTier,
        RouteKind,
        RouteSource,
        SshHostKeyStatus,
        TerminalKind,
        TitleSource,
        WebTerminalErrorCode,
        WebTerminalRequestType,
        WsErrorCode,
        WsEventType,
        WsRequestType,
        WsWatchName,
    );
}
