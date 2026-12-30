# Remote access — end-to-end evidence (#2380)

What remote access can do today, what has been proven, and what still needs a
human with real hardware. Each section maps to one #2380 sub-issue.

The end-to-end proof lives in `tests/e2e/remote-access.spec.ts` and runs in the
**Playwright e2e (troupe-server)** job of `.github/workflows/e2e.yml`. The unit
tests named below run in the **Test (N/N)** shards of **PR Validation** (`bun
scripts/test.ts`) and in **Rust Checks** (`cargo test`).

## #2381 — Host identity and per-device pairing

Merged work (React client, Rune client, host):

- #2409 host identity and device registry storage
- #2415 signed device challenge on connect
- #2455 pair a device with a one-time code
- #2453 device principal on every socket, nothing for pending devices
- #2457 move devices off the shared token without re-pairing
- #2454 signed device sessions for HTTP requests
- #2459 list, approve and revoke devices; revoke disconnects only that device
- #2460 the web client signs in with its own device key
- #2499 / #2528 / #2591 / #2630 / #2673 the same sign-in, pairing and device
  management in Rune
- #2505 `troupe-server devices` CLI (owner-only loopback control)
- #2506 tunnelled browsers count as remote for writes and enrollment
- #2527 approve, reject and revoke devices from the app
- #2532 device sessions for web requests and terminals

Proven end to end in `remote-access.spec.ts` (Playwright e2e job); the device
scenarios drive the host through a Node `ws` protocol client (`WsClient`), not
a browser, so they prove the signed-device wire contract itself:

- `two paired devices: revoking one disconnects only it` — two devices pair
  through `pairing.create` + the signed challenge; `devices.revoke` closes
  only A's socket with code 4001 `DEVICE_REVOKED`, B keeps working and receives
  the `device.revoked` event, and A's key is refused `AUTH_REVOKED` forever.
- `a pending device gets no host data until the operator approves` — with
  `requireApproval`, a redeemed device authenticates `pending`, every
  project/chat request is refused `DEVICE_PENDING`, and no pushed watch or
  session frame reaches the socket; after `devices.approve` and a credential
  re-authenticate, `watch projects` delivers the seeded project by name and
  id and `list_persisted_sessions` answers.
- `a paired device re-authenticates with its device key across three host
  restarts` — after three SIGTERM restarts the same `credential` signature
  re-authenticates as `approved` with no pairing code and no bearer token.

Covered by Rust tests in the same flows (`pairing_peer_tests.rs`,
`challenge_tests.rs`, `registry_tests.rs`) in the Rust Checks job.

## #2382 — Saved hosts with several routes each, and automatic route choice

Merged work:

- #2458 saved hosts and automatic route choice in the web client
- #2461 the same in Rune
- #2456 the host advertises its addresses to paired devices (`routes` in the
  authenticate reply)
- #2498 each saved host keeps its own cached chats and journal
- #2531 / #2537 switch between saved hosts in React and in Rune

Proven end to end:

- `remote-access.spec.ts` asserts the authenticate reply carries the host's
  advertised `routes` and a stable `host.id` across restarts.
- Bun tests in `src/renderer/lib/__tests__/host-switch-routing.test.ts` prove
  route racing picks the saved host: `desktop /health probe never records a
  route win for a reply naming a different host (#2380 v1a)` — a `/health`
  reply now carries `hostId` and an impostor answer cannot win a route.
- `reaches host-offline on the same unreachable budget when the host dies
  mid-session (#2380 v1a)` +
  `re-surfaces OfflineHostScreen mid-session when the loaded workspace host
  goes unreachable (#2380 v1a)` — a host that dies after a successful session
  reaches `OfflineHostScreen` (cached chats, reconnect, host switch) on the
  same 10 s / 2-attempt budget as boot.

## #2383 — Stable tunnel hostname that survives restarts

Merged work:

- #2411 named tunnel and custom URL that survive restarts (`routes.json`)
- #2439 settings for a tunnel address that survives restarts
- #2452 the same settings in Rune
- #2456 the host advertises those addresses to paired devices

Proven end to end: the restart test in `remote-access.spec.ts` re-opens the
same durable `remote/` state each round, so the host identity — the id every
saved route is pinned to — survives `SIGTERM` restarts and devices re-attach
without re-pairing. Tunnel-mode persistence is covered by
`tunnel_config_tests.rs` (Rust Checks).

Still needs a human: a real `cloudflared` named tunnel surviving an actual
host reboot (the e2e uses `external` tunnel mode; no cloudflared dependency).

## #2384 — Web Push from the host

Merged work:

- #2410 VAPID keys and web-push encryption on the host
- #2501 push subscriptions stored per device on the host
- #2515 send push notifications for agent events
- #2530 turn on push notifications in the web app
- #2534 push and native notifications in Rune

Proven end to end (bun tests, Test shards):

- `sw-push.test.ts` — `notificationclick` reuses an existing window and
  navigates it to the deep link of ITS OWN shell: a React window goes to
  `/?host=…&chat=…`, a Rune window to `/rune/?host=…&chat=…` — never the other
  client's shell (`…React window…Rune was the last loaded client (#2380 v1a)`
  and the inverse).
- `pwa-register.test.ts` — React posts `troupe:client-ready {client:'react'}`
  to the service worker on boot (controller present and ready-promise
  fallback), same contract as the Rune bridge.
- `push-move-recovery.test.ts` — a host move crash mid-restore no longer
  leaks a dead subscription row: the restore registration id is persisted in
  the move marker before the record write, recovery recognises and cleans it
  (`persists the restore registration id…`, `recognizes a restore that
  registered but died before the record write…`, `revokes the unrecorded
  restore row…`, `keeps the move marker when the supersede write fails…`
  — all `#2380 v1a`).

Still needs a human: real-phone push recordings — a locked Android Chrome and
an installed iOS PWA receiving and opening a notification. The shimmed
PushEvent in `sw-push.test.ts` proves the worker logic, not the OS delivery.

## #2385 — Admin policy to turn remote access off or cap it at view-only

Merged work:

- #2434 admin policy to turn remote access off or view-only
  (`TROUPE_REMOTE_POLICY` env / `policy.toml`, process-wide at startup)
- #2441 the policy states in Rune

Proven end to end in `remote-access.spec.ts` (Playwright e2e job), once per
enabled mode (`allow` and `view-only`):

- `remote policy off refuses remote auth; recovers by itself after restore
  to <mode>` — under `off`, a remote (proxied) `GET /projects` is refused 403
  `REMOTE_POLICY_OFF`, the `/ws` authenticate is refused `REMOTE_POLICY_OFF`,
  and the web client shows the "Turned off by your administrator" screen;
  `Try again` keeps it up while the policy is off, and after the server
  restarts with remote access restored the transport's own recovery (the
  `/ws` authenticate retry, or the host-offline `/health` probe) reconnects
  and the app opens with its projects — no click.
- `remote policy off: "Try again" opens the app once access is restored` —
  with every page-side `/ws` connect refused via `routeWebSocket` so no
  authenticate retry can recover the channel, the gate screen survives the
  restart until the explicit click, whose `retryWebAuthGate` re-probe flips
  the gate and opens the workspace on the restored host.
