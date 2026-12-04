# Remote access implementation design

Design for #2380, #2381–#2384; #2385 integrates from `remote/p2385-admin-policy`. Hosted relay #2386 is excluded. This document specifies proposed behavior, not implemented behavior.

## 1. Data shapes and persistence

All ids are UUID strings; times are UTC Unix milliseconds (u64/number). Bytes use unpadded base64url. Rust structs below use serde camelCase; enums use kebab-case. Secret wrappers must redact Debug. Public wire projections never serialize private keys or registry credential hashes.

```rust
struct HostIdentity { version: u32, id: String, private_pkcs8: String,
    public_spki: String, display_name: String, generation: u64 }
enum Access { ViewOnly, FullControl }
enum Approval { Pending, Approved, Rejected }
struct Device { id: String, name: String, platform: String,
    first_seen: u64, last_seen: u64, access: Access, approval: Approval,
    public_spki: String, credential_hash: String, revoked: bool }
struct DeviceRegistry { version: u32, require_approval: bool, devices: Vec<Device> }
struct PairingCode { hash: String, expires_at: u64, access: Access,
    consumed: bool }
struct PushSubscription { id: String, device_id: String, origin: String,
    endpoint: String, p256dh: String, auth: String, expires_at: Option<u64>,
    hide_content: bool }
struct HostPolicy { remote: RemotePolicy }
enum RemotePolicy { Off, ViewOnly, Allowed }
struct Route { url: String, kind: String, source: String, last_seen: u64 }
struct SavedHost { id: String, public_spki: String, display_name: String,
    device_id: String, credential: String, key_ref: String,
    routes: Vec<Route>, archived: bool }
```

```ts
type Access = 'view-only' | 'full-control';
type Approval = 'pending' | 'approved' | 'rejected';
type HostIdentity = { version: number; id: string; privatePkcs8: string;
  publicSpki: string; displayName: string; generation: number };
type Device = { id: string; name: string; platform: string; firstSeen: number;
  lastSeen: number; access: Access; approval: Approval; publicSpki: string;
  credentialHash: string; revoked: boolean };
type PairingCode = { hash: string; expiresAt: number; access: Access; consumed: boolean };
type PushSubscriptionRecord = { id: string; deviceId: string; origin: string;
  endpoint: string; p256dh: string; auth: string; expiresAt: number | null;
  hideContent: boolean };
type HostPolicy = { remote: 'off' | 'view-only' | 'allowed' };
type Route = { url: string; kind: 'lan' | 'tailnet' | 'tunnel' | 'custom';
  source: 'advertised' | 'manual'; lastSeen: number };
type SavedHost = { id: string; publicSpki: string; displayName: string;
  deviceId: string; credential: string; keyRef: string; routes: Route[];
  archived: boolean };
type NetworkMemory = { networkKey: string; hostId: string; routeUrl: string;
  lastSuccess: number };
```

Host state root is the existing service-account state directory on standalone and app_data_dir on desktop. Use `remote/identity.json`, `remote/devices.json`, `remote/push.json`, `remote/vapid.json` (version, publicSpki, privatePkcs8, subject), `remote/routes.json` (version, stable URL, named tunnel id, credentials-file path). Pairing codes and challenge nonces are memory-only; restart invalidates them. Policy is administrator-owned input, not a writable remote settings file; #2385 owns its path and precedence.

Single service writer owns the directory lock. JSON writes use same-directory unique create_new temporary file, owner-only permissions at creation (0600 Unix, owner-only Windows DACL), write, sync_all, atomic replace, then directory sync where supported. Reject symlinks, unsafe ownership, unknown versions and corrupt files; never silently recreate an identity. Registry is authoritative: a revoked device cannot push even if push-file cleanup was interrupted. Reset atomically advances identity generation and clears registry; stale push records become inert through identity-generation validation. First boot uses create_new/adopts winner. Crash tests cover each boundary.

Browser: IndexedDB `troupe-remote-v1` stores hosts, routes, network memory, per-host cached chats, and nonextractable CryptoKeys. Native Rune uses owner-only `remote/client.json` and OS keychain references. Rune web uses the same browser storage/key bridge. Never localStorage private keys. Cache keys and command journals include host id; archive is local only. Do not copy a credential between web origins: re-pair at the desired origin. Direct WebCrypto requires a secure context; insecure LAN pages without WebCrypto show a secure-pairing instruction and may retain legacy access until migrated from HTTPS/localhost.

## 2. Authentication and pairing protocol

Extend shared contracts in `crates/troupe-protocol`, regenerate schema and TS. Preserve existing request envelope/id, cursor and commandId fields. Both `/ws` and `/terminal/ws` use the same authenticator, not two registries. Server sends `authChallenge` immediately after upgrade: `{version:2,hostId,publicSpki,nonce,expiresAt,carrier}`. Nonce is random 32 bytes, socket-bound, expires in 30 seconds, consumed once. Before authentication there are no snapshots, presence, replay events or terminal output.

`authenticate` payload becomes `{version:2, deviceId?, credential?, publicSpki?, signature?, pairingCode?, token?, clientInstanceId, name?, platform?, cursor?}`. Exactly one of credential, pairingCode or legacy token is accepted. Signature is mandatory for v2: ECDSA P-256 SHA-256, 64-byte IEEE-P1363 r||s; transcript UTF-8 is `troupe-auth-v2\n<hostId>\n<carrier>\n<nonce>\n<sha256(credential-or-code-or-token)>\n<sha256(publicSpki)>`, all digests base64url. Validate key encoding/curve, credential hash, signature, nonce, approval and revocation before attaching subscriptions. Host pins its key on initial pairing; changed key requires explicit re-pair and never merges host data automatically.

Reply adds `{version:2,host:{id,displayName,publicSpki,generation},device:{id,approval,access},capabilities,credential?,routes:Route[],approvalCode?}`. Credential returned only at enrollment is random 32 bytes, hashed SHA-256 in registry, bound to public key and host. It is an opaque lookup secret, not a self-contained authorization token. Lost enrollment reply can be recovered by a fresh signed challenge plus the same public key and still-valid enrollment secret; retain consumed-code recovery mapping for 120 seconds, restricted to that exact key, and return the same credential. Never allow a second key to redeem it.

Trusted full-control or host-local operator sends `pairing.create {access}`; reply `{url,expiresAt}`. URL is `<route>/#pair=<32-byte-random-code>&host=<id>&key=<public-key-fingerprint>`. TTL 120 seconds, single use under registry lock, hash stored only. Remove fragment immediately via history.replaceState; do not log URL. Client generates its own WebCrypto key, then signs pairing authenticate. Rate limit attempts per peer and globally; cap pending devices at 32; names <=80 characters, platform <=40. Pairing never exports the shared token.

Management requests: `devices.list {}` returns public device records without key/hash; `devices.revoke {deviceId}` returns `{deviceId,revoked:true}`; `devices.approve {deviceId,approvalCode,access}` returns public device; `devices.reject {deviceId}` returns rejection. Only approved full-control administrators or host-local operator can use them; view-only devices cannot manage trust. Events `device.paired {device,approvalCode?}`, `device.approved {deviceId,access}`, `device.revoked {deviceId}`, `routes.changed {routes}` go only to authorized recipients. No credential appears in events. Pairing approval code is six random digits for human comparison, never an authentication secret.

Each socket records authenticated device id distinct from tab/clientInstanceId. Shared device-id cancellation registry covers relay and terminal sockets; revoke commits registry first, invalidates HTTP sessions, cancels sockets/forwarders, removes push subscriptions, then acknowledges. Recheck live registry on every operation and before replay/output delivery; a one-second watchdog closes idle sockets within two seconds. Other devices remain streaming; detach terminal attachments without killing PTYs. HTTP needs the same principal: `POST /api/auth/session` uses an HTTP challenge and signed transcript including method/path; issues memory-held five-minute session bearer bound to device, checked against registry on every request. No new long-lived bearer bypass in router middleware. Cross-origin routes use explicit paired-origin CORS allowlists, never wildcard credentialed access.

## 3. Legacy migration

Coordinator ruling: presenting the existing shared token silently enrolls that client as its own device on that connect, returning a distinct credential. Updated clients generate/persist their key before authenticate and submit token plus signed challenge/publicSpki. Reuse an existing record only after proof of the same key; client-supplied deviceId alone is not trust. Preserve existing effective access ceiling, mark legacy enrollment approved, and emit the new-device notice. Approval mode does not retroactively demote an already authorized legacy holder.

Truly old clients cannot sign or persist a new credential. Accept their old authenticate shape, enroll a compatibility device keyed by their existing stable device id, return the additive credential field, and keep the socket on legacy authorization. Treat that identity as unverified, never use it to authenticate a v2 device or revoke unrelated clients. Revoking a compatibility record blocks that claimed id but cannot prevent the shared-token holder enrolling again; UI must explain rotation is required. Token remains valid until user rotates it. Rotation disables old token sessions only, not paired credentials. New pairing never uses token. Do not claim strong device revocation for an unupgraded bearer client.

## 4. Approval mode

Pending device receives only its own enrollment receipt and approval state/code. Nothing read and nothing written: no chats, titles, files, terminals, presence, routes, push registration, store keys, replay cursor, or management. Only an auth-control channel may poll its own approval status or receive approval/rejection. Approval forces a new signed authenticate before any normal data flows. Reject removes authority permanently; expired requests require re-pairing. Check this before capabilities: current view-only exception for `device/<id>/` store writes must not grant pending devices anything. Trusted screens show the same short code and explicit approve/reject buttons; pending screen says “Waiting for approval”.

## 5. Policy integration (#2385)

Consume the policy service from `remote/p2385-admin-policy`; do not implement a competing policy loader. Hook startup before server_main binds, listener start/restart/rotate in listeners_api, RemoteServerState::start_with_access, cloudflared spawn/attach, pairing.create/redemption and auth admission. `off` denies remote listeners, tunnel and pairing regardless of API/UI path. Preserve the explicitly host-local channel needed by the desktop according to that branch's local/remote classification; proxy loopback is never host-local solely because of peer IP.

`view-only` intersects device grant, existing deployment flags and capabilities::write_decision. Enforce in relay dispatch, terminal gate and HTTP read/write middleware; deny prompt, terminal mutations, file edits and trust administration. Host-local identity in host_secrets remains separate; device credentials never inherit it. If policy reload is supported, cancel remote sessions on off and recalculate grants on view-only before next operation. Push obeys off as well. UI uses “Turned off by your administrator”.

## 6. Saved hosts and routes (#2382)

Advertise normalized base URLs only after approved authenticate, plus routes.changed on tunnel/listener change. Never derive advertised routes from untrusted Host/proxy headers. Merge by pinned host id and normalized URL; retain manual routes, expire unseen advertised transient routes after seven days. Route probes must authenticate and match pinned host identity before winning.

Race direct LAN/tailnet and last successful permitted route immediately; start tunnel/custom fallback after 250ms. Each attempt has 3s deadline; cancel losers after a winner authenticates. Preserve existing heartbeat, jitter/backoff, cursor fallback and command journal above a replaceable socket. Standby direct route must remain authenticated/healthy for 10s before replacing a healthy tunnel; minimum 30s dwell between voluntary switches. Failure bypasses dwell. Resume cursor and resend existing commandIds on winner only; never send mutations to two routes. Bound concurrent probes to three per host and reconnect independently per host.

Network memory is a locally salted available network hint (native interface/gateway fingerprint); browsers lacking network identity use a session-scoped connectivity epoch, not fabricated SSIDs. Retain at most 16 hints/host for 30 days. Hints alter ordering, never authentication. HTTPS pages filter ws:// routes before racing; show “LAN requires a secure address from this page”. Native clients can use plaintext private-network routes with warning; a secure PWA cannot promise LAN return without wss. Persist per-host snapshots for offline reading and host labels; no host switch kills live PTYs. Both renderer roots and Rune app/client/model need host context to prevent cross-host store/journal leakage.

## 7. Stable hostname and Web Push

#2383 adds TunnelMode Quick | Named {tunnelId,credentialsFile,hostname} | External {url}. Keep quick default. Named runs installed cloudflared with explicit credentials file and tunnel id, targets existing loopback listener, and advertises configured HTTPS hostname after readiness. User provisions DNS/login externally; never log tunnel credentials or import account secrets into settings. External advertises a validated HTTPS URL without spawning cloudflared. Reject credentials/query/fragment in URL. Restart three times must preserve route/origin, host identity and VAPID key. Quick hostname changes cannot preserve origin-bound browser storage or subscription; show this limitation.

Measured dependency inventory: src-tauri/Cargo.toml directly uses sha2 and base64; src-tauri/Cargo.lock already contains p256, ring, ed25519-dalek, aes-gcm and hkdf. Root Cargo.lock is absent. Promote p256/ring only as required direct dependencies; do not rely on transitive imports. Use ring P-256 signing/verification for device/host identity and VAPID, WebCrypto in browser; no new web crypto library. For RFC8291 use a maintained Web Push/ece implementation rather than hand-rolled encryption; select/pin the minimal compatible crate during the push unit after verifying its RFC8188 aes128gcm vectors, maintenance and dependency footprint. Existing locked primitives alone are not a reason to implement encryption framing ourselves. Dependency selection is a recorded implementation gate, not permission to ship untested crypto.

Persist VAPID key once, separate from host identity; subject is operator-configured mailto/HTTPS contact. Expose public key only to approved device via `push.config`. `push.subscribe {subscription,origin,hideContent}` derives deviceId from principal; `push.unsubscribe {id}` is owner-scoped. Validate endpoint HTTPS, subscription key lengths, expiration and size; prevent SSRF with public-address DNS resolution checks on every connection, no redirects and restricted outbound port 443. Push services must not reach host-private networks. Rate limit registration and sends.

Host agent event pipeline emits turn-finished, permission-needed, question-waiting and device-paired to approved subscribed devices. Device-paired management details go to administrators only. Dedupe by host/event/device id, collapse repeated permission updates, bounded queue, exponential retry with Retry-After, delete on 404/410, never retry beyond event TTL (five minutes). Check revocation immediately before send; revoke cancels queued sends, but cannot retract messages accepted by an external push service. Payload <=3KB, includes version,eventId,hostId,chatId?,kind,url and privacy-safe title/body. Default hideContent=true: “An agent needs you”. Omit prompts/paths in privacy mode. Local chat-notify and push share event-id dedupe.

public/sw.js push handler validates version, builds same-origin chat deep link from ids, shows notification with tag=eventId and data={hostId,chatId,url}; never trusts arbitrary payload URL. notificationclick closes notification, focuses/navigates existing same-origin window or openWindow. App selects saved host then chat; offline shows cached chat and reconnect state. Subscription requires user gesture, secure context and service-worker support. Explain HTTPS requirement on LAN and installed-PWA requirement on iOS. Rune web must serve the same worker capability; native Rune uses its notification bridge and does not pretend browser PushManager exists. Test locked Android and installed iOS PWA on actual hardware; delivery latency is best effort, not a guaranteed SLA.

## 8. Ordered PR units

Each row targets <=800 changed lines, <=50 files; split further if exceeded. New Rust tests are sibling files. Listed test paths are proposed unless already present. Branch is `remote/<id>`, target dev. Protocol additions belong with their producer and generated artifacts; count generated lines when sizing. Classic/Rune UI pairs form linked stacks and cannot merge out of parity order.

| Id / issue | Scope paths | Depends on / parallel | Checkable acceptance and proof files |
|---|---|---|---|
| d1 /2381 | web/auth/identity.rs, registry.rs, persistence.rs | first | restart preserves id; corruption fails closed; crash-safe revoke; auth/identity_tests.rs, registry_tests.rs |
| d2 /2381 | troupe-protocol, web/auth/challenge.rs, ws auth dispatch | d1 | replay/wrong key/expired nonce rejected; literal transcript vectors; auth/challenge_tests.rs |
| d3 /2381 | web/router middleware, terminal_ws, auth/session.rs, capabilities | d2 | every carrier uses device principal; pending has zero data; auth/carrier_tests.rs |
| d4 /2381 | auth/pairing.rs, listeners_api sharing | d3 | one redemption under race; retry same key only; no token QR; pairing_tests.rs |
| d5 /2381 | auth/legacy.rs, web-auth-token/client identity | d3; parallel d4 | token enrolls, rotation spares v2; legacy_tests.rs, lib/__tests__/web-auth-migration.test.ts |
| d6 /2381 | auth/devices.rs, presence, socket cancellation | d4 | revoke one of two clients <=2s; pending cannot list; devices_tests.rs, web/tests/device_revocation.rs |
| d7 /2381 | server_main, server_devices.rs | d6 | list/approve/revoke/reset via owner-only local control, no offline concurrent writer; server_devices_tests.rs |
| d8 /2381 | renderer ServerQrPopover, server-section, trust hooks; both roots | d5,d6 | QR expiry, approval, revoke, errors/empty states; components/__tests__/DeviceTrust.test.tsx |
| d9 /2381 | rune app trust views, client key bridge/model | d5,d6; parallel d8 | same states/copy/actions; app/device_trust_tests.rs; tools/parity/surfaces/device-trust; matrix and pair.png |
| r1 /2382 | web/auth route advertisement, remote host | d3 | only approved receives normalized routes; auth/routes_tests.rs |
| r2 /2382 | renderer lib/saved-hosts, route-racer | r1 | 250ms fallback, 10s stability, mixed-content filter, one mutation path; __tests__/route-racer.test.ts |
| r3 /2382 | renderer host context/cache/journal namespaces | r2 | two hosts with colliding chat ids stay isolated/offline readable; __tests__/host-context.test.ts |
| r4 /2382 | renderer host switcher, both roots | r3 | labeled offline chats/archive, PTYs survive; components/__tests__/HostSwitcher.test.tsx |
| r5 /2382 | rune client route racing/model host cache | r1; parallel r2-r4 | same timing/isolation vectors; client/route_tests.rs, model/host_tests.rs |
| r6 /2382 | rune app host switcher | r5,r4 | same screens; app/host_switcher_tests.rs, parity/surfaces/saved-hosts |
| s1 /2383 | remote/cloudflared, tunnel config, server CLI | r1 | Quick default; Named/External stable three restarts; remote/cloudflared/tests.rs, tunnel_config_tests.rs |
| s2 /2383 | renderer server-section stable URL controls | s1 | validation/errors/secrets redacted; __tests__/StableRoute.test.tsx |
| s3 /2383 | rune app server controls | s1; parallel s2 | identical config UX; app/stable_route_tests.rs, parity/surfaces/stable-route |
| p1 /2384 | web/push storage, config/subscription routes, crypto dependency | d6,s1 | RFC vectors; owner scoping; SSRF denied; push/crypto_tests.rs, subscriptions_tests.rs |
| p2 /2384 | push dispatcher + host agent event hooks | p1 | four event types, dedupe/retry/revoke; push/dispatcher_tests.rs |
| p3 /2384 | public/sw.js, renderer push settings, chat-notify | p2 | click right chat, privacy default, insecure message; lib/__tests__/push.test.ts, tests/e2e/push.spec.ts |
| p4 /2384 | rune web worker integration/app settings/native notifications | p2; parallel p3 | same supported states, native bridge tested; app/push_tests.rs, parity/surfaces/push |
| v1 /2380 | tools/parity fixtures, integration tests, evidence doc | all +2385 | two-device revoke, pending no data, policy both modes, restart x3, real phone push recordings; tests/e2e/remote-access.spec.ts |

CLI local control uses existing host-local credential and loopback transport with owner-only discovery, not the remote bearer. Reset requires explicit destructive command confirmation flag; no remote reset API. #2385 can run independently; d3/d4/r1/s1/p2 consume its hook interface and v1 validates composition. No UI unit is considered shipped until its partner proof exists.

Implementation CI runs scoped Rust tests, generated protocol blessing/check, targeted Vitest, web typecheck, Rune pin check and store-vector replay. UI units run `bun run parity:matrix --only <surface> --client rune-web --against react` and attach pair.png, with every difference explained. Store behavior changes re-record vectors and re-record after merging dev. Local work must not run cargo build/test, cargo fmt or full bun tests under current disk constraint; CI provides these checks.

## 9. Risks, decisions and rejected alternatives

- Opaque key-bound credentials plus challenge proof chosen over bearer-only JWTs: revocation is immediate and no claim cache bypasses registry. P-256 chosen over Ed25519 for broad WebCrypto/VAPID compatibility; identity and VAPID keys remain separate.
- Plain LAN remains supported, but signatures do not encrypt traffic or prevent a live network relay. Rejected mandatory HTTPS because issue explicitly preserves LAN; secure-origin pairing and mixed-content limits are visible constraints, not silent fallback.
- Silent migration follows coordinator ruling over mandatory rescans. Old software cannot implement proof of possession retroactively; compatibility identities have explicitly weaker revoke semantics until upgrade/rotation. Do not falsely promise otherwise.
- Pending is a distinct authentication state, not view-only. Existing device store write exceptions make merely setting write=false unsafe.
- Per-origin browser keys cannot magically move from random tunnel origins to a stable hostname. Rejected credential-bearing redirect links; pair once on the final stable origin. Native host lists can span all routes.
- Policy always intersects grants, never expands them. Existing host-local secrets remain a separate trust boundary. Coordinate API names with parallel #2385 rather than duplicating its implementation.
- Prefer maintained RFC encryption over hand-rolled framing. Exact push dependency/version remains a bounded selection gate with vector tests before implementation acceptance; lockfile presence is measured, crypto interoperability is not yet measured.
- Push revocation guarantees no new send after commit, not withdrawal from third-party queues. Push is an external delivery dependency; hardware tests are required before latency claims.
- Host-key changes block automatic reconnect; rejected silently adopting replacement keys. VM cloning requires reset before exposure, which invalidates all prior device trust.
- Route racing preserves command ledger/cursor semantics; rejected racing mutations or independent reconnect stacks. Browser network hints are intentionally weaker than native hints.
- Design-only deviation: no implementation or runtime tests were run. Read six issue bodies and cited source surfaces; code graph tools were unavailable, so source reads were used. Dependency inventory used src-tauri/Cargo.lock because there is no root lockfile. Proposed tests/paths are implementation contracts, not claims that coverage already exists.
