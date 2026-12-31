# :feature:hosts — hosts and Connect UI

Pure Compose screens for first run, the Connect sign-in gate, the computer picker, the three
add-host paths (QR, pairing code, address), the device pending/rejected and policy-off gates, the
offline host screen with cached chats, and the connection banners.

## Contract

Every screen is `XScreen(state: XUiState, onEvent: (XEvent) -> Unit)`. State types
(`HostsModels.kt`) are plain immutable data: no Flows, no stores, no network, no database. The
wiring unit maps the session layer onto them and executes the events.

| Screen | State | Events |
|---|---|---|
| `FirstRunScreen` | `FirstRunUiState` | `FirstRunEvent` |
| `ConnectSignInScreen` | `ConnectSignInUiState` | `ConnectSignInEvent` |
| `HostPickerScreen` | `HostPickerUiState` | `HostPickerEvent` |
| `AddHostScreen` | `AddHostUiState` | `AddHostEvent` |
| `ScanQrScreen` | `ScanQrUiState` | `ScanQrEvent` |
| `ManualUrlScreen` | `ManualUrlUiState` | `ManualUrlEvent` |
| `PairingCodeScreen` | `PairingCodeUiState` | `PairingCodeEvent` |
| `DevicePendingScreen` | `DevicePendingUiState` | `DevicePendingEvent` |
| `RemotePolicyOffScreen` | `RemotePolicyOffUiState` | `RemotePolicyOffEvent` |
| `OfflineHostScreen` | `OfflineHostUiState` | `OfflineHostEvent` |
| `ConnectionBanner` | `ConnectionBannerUiState` | — (display only) |
| `ComputersScreen`, `ComputerScreen` | `HostPickerUiState` | `HostPickerEvent` |
| `DevicesScreen` | `DevicesUiState` | `DevicesEvent` |
| `AddDeviceScreen` | `AddDeviceUiState` | `AddDeviceEvent` |
| `BootLoadingScreen` | — | — |

## Rules

- Colours, type, spacing, radii, icons and shadows come only from `:core:design` (`TroupeTheme`,
  `TroupeIcons`, `TroupeButton`, …). No Tailwind primitives.
- Copy is verbatim from the PWA: `HostsCopy.kt` cites the React file and line range for every
  string. Never edit a string without changing the PWA.
- Pure logic lives in `HostsLogic.kt` and is unit-tested (`HostsLogicTest`): pairing-link parsing,
  address validation, the approval code, relative ages, host ordering, status lines.
- The camera is behind the `preview` composable slot of `ScanQrScreen`, so nothing in a test opens one.
- What only Android can do stands in the files that end in `.android.kt`.
- Screenshots: `HostsScreensScreenshotTest` captures every screen and state at 412×915 dp; run
  `./gradlew :feature:hosts:testDebugUnitTest -Proborazzi.test.record=true`.

Local primitives (`Lamp`, `Tag`, `StatusWord`, `SettingsGroup`, `SettingsCard`, `SettingsNotice`,
`HostsTextField`, `HostsCenteredScreen`, `HostsScreenScaffold`) belong in `:core:design` once a
second feature needs them; see the unit report's follow-ups.
