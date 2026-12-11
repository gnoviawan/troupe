# Rune Web Push & Notifications parity surface (`notifications.push`)

## Surface entry

- Surface id: `notifications.push` (`tools/parity/surfaces/push.ts`, registered in `tools/parity/surfaces/index.ts` and `RUNE_SHELL_SURFACES` in `tools/parity/drivers/rune-apps.ts`).
- Area: `notifications` (App Preferences → Preferences → Notifications).
- Steps:
  1. `a-dashboard`: Workspace dashboard loads.
  2. `b-preferences`: Open Settings (`Preferences`, `Notifications`).
  3. `c-push`: Verify Notifications controls (`Notify when an agent chat needs you`, plus `Push notifications on this device` and `Hide message content` when `TROUPE_PUSH_PARITY=1`, and `Turned off by your administrator` when `TROUPE_REMOTE_POLICY=off`).

## Measured proof

- Rust unit + rendered Rune UI tests (`push_tests`, `notify_tests`, `settings_tests` — verified in Rune CI across Linux, macOS, Windows, and wasm32):
  - Covers every Web Push state (`Native`, `Unsupported`, `Insecure`, `IosNotInstalled`, `Denied`, `PolicyOff`, `NotApproved`, `Off`, `Subscribing`, `On`, `Unsubscribing`) with literal expected wording matching React `p3` (`#2530`).
  - Covers user-gesture subscribe flow (`push.config` → browser subscribe → `push.subscribe` with `hideContent: true`), serialized `hideContent` live updates, discovery failure retry/revert, and `push.unsubscribe`.
  - Covers native desktop notification text under default `hideContent: true` (`"Troupe"` / `"An agent finished"` / `"An agent needs you"`) and click-to-open-chat.
  - Covers launch deep link parsing (`?host=<hostId>&chat=<chatId>`, `?chat=<chatId>`), host-id matching, and `parse_push_payload` `v === 1` validation + ignoring arbitrary `payload.url`.
- Web JS bridge unit tests (`bun scripts/test.ts scripts/rune/web-index.test.ts`): covers passive `detectJson`, tagged `existingSubscriptionJson`, `/sw.js` root-scope registration + base64url key extraction, and denied permission.
- Parity vector check (`bun scripts/test.ts tools/parity/vectors/record.test.ts`): passed.
- Rune pin check (`node scripts/rune/check-pin.mjs`): passed.

## Limits & checks not run locally

- `TROUPE_PUSH_PARITY=1 bun run parity:matrix --only notifications.push --client rune-web --against react` was not run locally because:
  1. No prebuilt `troupe-server` binary exists on this host and local `src-tauri` builds are forbidden under the disk constraint.
  2. React `p3` (`remote/p3-react-push`, PR `#2530`) is being built in parallel and has not landed on `dev` yet, so `dev`'s React client does not yet render `Push notifications on this device` or `Hide message content` or include the `public/sw.js` push handlers.
- Run `TROUPE_PUSH_PARITY=1 bun run parity:matrix --only notifications.push --client rune-web --against react` once `#2530` and a `troupe-server` build are both available to capture `pair.png` frames.
