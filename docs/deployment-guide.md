# Troupe - Deployment Guide

**Date:** 2026-07-28

## Overview

Troupe is distributed as a packaged Tauri desktop application. Releases are built on GitHub Actions, updater artifacts are signed with the existing Tauri minisign key, macOS bundles are additionally Developer ID signed and notarized, and one publish job owns every GitHub Release upload.

## Packaging Model

The app is bundled through Tauri with updater artifacts enabled by `createUpdaterArtifacts: true`. Runtime and production bundle settings live in:

- `src-tauri/tauri.conf.json`
- `src-tauri/tauri.conf.prod.json`

The stable updater endpoint is:

- `https://github.com/gnoviawan/troupe/releases/latest/download/latest.json`

The desktop release build also creates `dist-web/` before compiling so the embedded browser client is present in both desktop binaries and the standalone Linux server.

## Required Release Secrets

All platform builds require the updater signing contract:

- `TAURI_SIGNING_PUBLIC_KEY`
- `TAURI_SIGNING_PRIVATE_KEY`
- `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`

Both macOS architecture jobs also require:

- `APPLE_CERTIFICATE` — base64 Developer ID Application certificate (`.p12`)
- `APPLE_CERTIFICATE_PASSWORD`
- `APPLE_SIGNING_IDENTITY`
- `APPLE_ID`
- `APPLE_PASSWORD` — app-specific password
- `APPLE_TEAM_ID`

The macOS jobs check these categories immediately after checkout, before dependency installation. Missing values fail with names only; values are never printed. The same job imports the `.p12` into a temporary keychain, then passes the signing identity, Apple ID, app-specific password, and Team ID into the macOS build so Tauri can sign and notarize the app and the DMG. The `codesign`, `spctl`, and `stapler` checks run on every macOS build.

Nightly and release builds also upload debug symbols when both of these are set. Without them the upload is skipped with a warning and the build still passes:

- `POSTHOG_CLI_TOKEN` (secret) — PostHog personal API key with only the `error_tracking:write` scope
- `POSTHOG_PROJECT_ID` (repository variable) — the PostHog project that receives the symbols

Stable Homebrew publication additionally requires:

- `HOMEBREW_TAP_TOKEN` — write access to `gnoviawan/homebrew-termul`

The reusable Homebrew workflow generates `SHA256SUMS.txt` before this token is checked, so a missing token fails only the tap update.

## Version Numbers

A stable release is `X.Y.0`: bump the minor for a normal release and the major for a breaking one, then push the `vX.Y.0` tag. A fix for a stable release ships as the next minor, because the patch number belongs to nightlies.

A nightly is `X.Y.N`. `.github/workflows/nightly.yml` takes `X.Y` from the newest `vX.Y.Z` tag and sets N to the number of `dev` commits after it, so each nightly sorts above the stable it follows and below the next one. Nothing in the repository is bumped for a nightly; the workflow stamps the version at build time. The nightly fails if the newest tag's patch is not 0, and builds nothing when N is 0 or the version is already published. A Nightly user who switches to Stable stays on their build until the next stable minor ships.

The nightly release carries two updater manifests for the same build. `nightly.json` holds the `X.Y.N` version and is what current builds read. `latest-nightly.json` holds the same build under `X.Y.N-nightly.<YYYYMMDD>.<run>.g<sha>`, the only form that builds released before this scheme (0.5.0 and older, and the old nightlies) accept, so they update onto an `X.Y.N` build and read `nightly.json` from then on.

## Release Workflow

`.github/workflows/release.yml` is triggered by `v*` tags, and every such tag publishes a stable release. Tags must be plain `vX.Y.Z`, for example `v1.2.0`; the workflow fails on a prerelease suffix such as `-rc.1` or build metadata. There is no release-candidate channel. Pre-stable builds come from the nightly workflow.

The workflow order is:

1. Generate the changelog, normalize the tag, and create/update a draft release.
2. Build Windows x64, Linux x64, macOS arm64, and macOS Intel locally with `tauri-action` **without** `tagName`, `releaseId`, or other upload identifiers.
3. Verify both macOS `.app` bundles and DMGs with `codesign`, `spctl`, and `stapler`, and reject non-portable Mach-O dependency or `LC_RPATH` entries before collecting them.
4. Convert each platform's Tauri artifact output into an isolated workflow artifact containing release assets and a platform updater manifest.
5. Build the standalone Linux server as one workflow artifact per architecture (x64 on `ubuntu-22.04`, arm64 on the native `ubuntu-22.04-arm` runner) after creating the embedded browser bundle.
6. In one publish job, download every workflow artifact, reject conflicting asset names, deeply validate each updater `{url, signature}` record, reject conflicting duplicate platform records, require every supported updater key (desktop and both server keys), and authoritatively create `latest.json`.
7. Upload all release assets and `latest.json` once, then publish the draft.
8. Invoke the reusable Homebrew workflow, which generates `SHA256SUMS.txt` and updates the tap.
9. Build the `linux/amd64` and `linux/arm64` container image from the published server assets and push it to `ghcr.io/gnoviawan/troupe-server` and, for the 0.5 release cycle, to the old name `ghcr.io/gnoviawan/termul-server` (same digest), with BuildKit provenance and an SBOM. Every release gets a version tag and moves `latest`. The nightly workflow pushes the `nightly` tag the same way. See [Run in Docker](#run-in-docker).

No matrix/platform build job or standalone-server job is permitted to upload GitHub Release assets or write a shared `latest.json`.

## Required Updater Platforms

The centralized merge validates the conventions used by Tauri and the historical v0.4.8 manifest:

- `windows-x86_64`
- `windows-x86_64-msi`
- `windows-x86_64-nsis`
- `linux-x86_64`
- `linux-x86_64-appimage`
- `linux-x86_64-deb`
- `linux-x86_64-rpm`
- `darwin-aarch64`
- `darwin-aarch64-app`
- `darwin-x86_64`
- `darwin-x86_64-app`
- `linux-x86_64-server` (asset `troupe-server`)
- `linux-aarch64-server` (asset `troupe-server-linux-aarch64`)

The two server keys come from the standalone-server job's per-architecture fragments. The aarch64 key is required, so a failed arm64 build fails the whole publish rather than shipping a release without it.

Every record must have a nonempty URL and minisign signature. Missing keys, malformed records, version mismatches, and conflicting duplicate records fail before upload.

## Platform Notes

### Linux and Browser Bundle

Linux desktop and standalone-server builds preserve the current Ubuntu 22.04 dependency setup, including WebKitGTK 2.40 or later (the agent browser links a call added in 2.40), appindicator, SVG, D-Bus, and `patchelf`. The standalone server builds natively on both architectures: `ubuntu-22.04` for x64 and `ubuntu-22.04-arm` for arm64, with no cross-compilation. Both build paths create and validate `dist-web/index.html` before Rust compilation so the in-process browser client is embedded rather than relying on files outside the installation.

#### Installing `troupe-server`

The x64 asset is `troupe-server`; the arm64 asset is `troupe-server-linux-aarch64`. Pick the one matching `uname -m`:

```bash
case "$(uname -m)" in
  x86_64)          asset=troupe-server ;;
  aarch64|arm64)   asset=troupe-server-linux-aarch64 ;;
  *) echo "Unsupported architecture: $(uname -m)" >&2; exit 1 ;;
esac
curl -fL -o troupe-server "https://github.com/gnoviawan/troupe/releases/latest/download/$asset"
chmod +x troupe-server
```

`releases/latest/download/` resolves to the latest stable release only. For the nightly channel use `https://github.com/gnoviawan/troupe/releases/download/nightly/$asset`. Each asset has a minisign signature next to it (`$asset.sig`) and is listed in the release's `SHA256SUMS.txt`. The arm64 binary is built on Ubuntu 22.04 (glibc 2.35 or newer required), so musl-based distributions such as Alpine are not supported.

The server is one file and does not carry ripgrep, which file search, content search and `@` mentions run. Install it from the distribution (`sudo apt install ripgrep`, `sudo dnf install ripgrep`) so `rg` is on the server's `PATH`, or point `TROUPE_RG_PATH` at the binary. Without it the server logs one warning at startup and searches answer `RG_NOT_INSTALLED`. A search after the install works without a restart. The Docker image and the desktop packages include ripgrep.

The opt-in self-updater selects its manifest key from the architecture the binary was built for (`linux-x86_64-server` or `linux-aarch64-server`), so each host updates to its own binary and keeps the installed filename.

#### Agent browser host

`troupe-server` serves the agent `browser` tool and the browser pane from a headless Chrome, Edge or Chromium on the host, on by default. It looks in the standard install paths and on `PATH` (`TROUPE_CHROMIUM_PATH` picks a binary). Without a browser it logs one info line and starts without the host; the tool then answers `capability_unavailable`. Chromium is only started when a tab is opened, so startup is not slower.

- Turn it off with `--no-browser-host` or `TROUPE_BROWSER_HOST=0`. `--browser-host` is still accepted: it beats `TROUPE_BROWSER_HOST=0`, and as root it turns the host on without `--browser-host-no-sandbox` (a startup warning then says every tab will fail until that switch is given). `--no-browser-host` beats both.
- Tabs cannot reach loopback or private networks unless `--browser-host-allow-internal` is given. Rune desktop (`--desktop`) allows them, since it runs on the user's own machine.
- Chromium refuses its sandbox as root. A server running as root leaves the host off unless `--browser-host-no-sandbox` is given; Rune desktop passes it implicitly as root. Whenever Chromium runs without its sandbox, a warning is logged at startup.
- On Windows the browser host is now on by default too. It drives Chromium over a loopback CDP port, which other local users' processes could attach to. On shared Windows machines, start the server with `--no-browser-host`.

#### Connect QR

`troupe-server qr` prints a terminal QR code that opens the server on a phone. It resolves the address from `--url`, then `--host`/`--port`, then `server-config.json` (on a `0.0.0.0` bind it uses the detected primary LAN IPv4 address; a loopback bind is refused). The access token comes from `--web-auth-token`, `TROUPE_WEB_AUTH_TOKEN`, or `<state dir>/web-auth-token`, and is embedded as `#token=`. With a token, the command prints only to a TTY; `--no-token` emits a tokenless QR for non-interactive use. Options take a space-separated value (`--url <url>`). `troupe-server qr --help` lists them.

In setup mode on a `0.0.0.0` bind, an interactive terminal also gets a QR code of the setup link with the LAN address. `troupe-server onboard` prints the `qr` command with the quoted executable path when the host is `0.0.0.0`.

The web client shows the same QR (tool strip **Connect device** and the **Connect another device** group on Settings → About) only when `GET /health` reports `standaloneServer: true`, so it stays hidden on the desktop app and its shared-live host. When the browser is on a loopback origin, the client uses the `lanHost` that `GET /server/config` reports on a `0.0.0.0` bind.

#### Upgrading from `termul-server`

Releases before 0.5.0 named the server `termul-server`. An existing install keeps working without changes:

- The self-updater replaces the file it runs from, so `/usr/local/bin/termul-server` updated by a 0.4.x server stays at that path and now holds `troupe-server`. Systemd units and scripts that call `termul-server` keep working.
- Each release also publishes byte-identical copies named `termul-server` and `termul-server-linux-aarch64` (with their `.sig` files) for scripts that download by name. These copies are dropped after the 0.5 release cycle, so switch download scripts to the new names.
- `troupe-server onboard` rewrites an existing `termul-server.service` unit instead of adding a second unit. A fresh host gets `troupe-server.service`.
- The state directory (`~/.local/state/termul`) and the log file names do not change.
- Log lines from the server's entry point now carry the `troupe_server` tracing target. Change a `RUST_LOG=termul_server=...` filter to `RUST_LOG=troupe_server=...`. Library targets such as `termul_manager_lib` keep their names.

To use the new name for a manual install, install the new file next to the old one and keep a link: `ln -sf troupe-server /usr/local/bin/termul-server`. The updater follows the link and replaces `troupe-server`.

### Windows

Windows releases target `x86_64-pc-windows-msvc` and collect both MSI and NSIS updater records and signatures.

### macOS Portability, Signing, and Notarization

Both `aarch64-apple-darwin` and `x86_64-apple-darwin` are built, targeting macOS 13.3 (Ventura) or later via `bundle.macOS.minimumSystemVersion` in `src-tauri/tauri.conf.json` (matched by `depends_on macos: ">= :ventura"` in the generated Homebrew cask; named browser-automation profiles require macOS 14+ and fall back to ephemeral tabs on macOS 13). For these targets, the SSH dependency vendors OpenSSL so the packaged app does not require Homebrew OpenSSL on user systems.

The macOS collection gate requires exactly one `.app` and one DMG, resolves the app's declared `CFBundleExecutable`, and inspects that executable with `otool -L` and `otool -l`. It permits system libraries and relocatable `@rpath`, `@loader_path`, and `@executable_path` dependencies, but rejects Homebrew/local prefixes, runner-local absolute paths, unexpected relative load paths, and non-portable `LC_RPATH` entries. It then runs:

```bash
codesign --verify --deep --strict --verbose=2 "Troupe.app"
spctl --assess --type execute --verbose=4 "Troupe.app"
xcrun stapler validate "Troupe.app"
codesign --verify --strict --verbose=2 Troupe_*.dmg
spctl --assess --type open --context context:primary-signature --verbose=4 Troupe_*.dmg
xcrun stapler validate Troupe_*.dmg
```

After maintainers provision the Apple secrets, repeat these checks against both architectures on a real release. Existing v0.4.8 GitHub assets cannot be retroactively notarized.

## Homebrew and Checksums

`.github/workflows/publish-homebrew.yml` is both reusable and manually dispatchable. It:

1. validates full SemVer input;
2. downloads all release assets and uploads `SHA256SUMS.txt`;
3. strictly resolves exactly one checksum for each macOS DMG and updates the cask idempotently;
4. serializes reusable workflow runs with tap-wide concurrency so different release versions cannot race while pushing the cask.

Version `0.4.8` is a narrow historical exception. Its unsigned/unnotarized DMGs retain the cask `xattr -dr com.apple.quarantine` postflight. The cask generator omits that workaround for every other version, including all future signed/notarized releases.

## Additional Distribution Workflow

`.github/workflows/publish-aur.yml` remains the separate Arch Linux AUR publication workflow. It is not part of the centralized GitHub Release asset upload path.

## PWA / Installable Web Client

The web bundle (`dist-web/`, served by `troupe-server` and the desktop shared-live host) is installable as a Progressive Web App. `public/manifest.webmanifest`, `public/sw.js`, and `public/icons/` ship inside the bundle, and `index.html` links the manifest, favicon, `apple-touch-icon`, and the og/twitter card image.

**Install requirements.** Service workers and browser install prompts are gated by the platform secure-context rule: the client must be reached over `https://` (for example through the cloudflared tunnel) or via `localhost`. A plain `http://<LAN-IP>` visit stays a normal browser tab — registration is skipped deliberately and logged via `console.info` (the backend `POST /log/frontend-error` endpoint is loopback-gated, so a report from a non-loopback origin would be refused anyway). The desktop app never registers a service worker.

**Installing.** There is no in-app install button by design — use the browser-native affordance:

- Desktop Chrome/Edge: the install icon in the address bar (or menu → "Install Troupe").
- Android Chrome: menu → "Add to Home screen" / install prompt.
- iOS Safari: Share → "Add to Home Screen" (`apple-mobile-web-app-capable` + `black-translucent` status bar + opaque `apple-touch-icon` are set).

Launched installed, the app runs `display: standalone` with the Troupe name/icon. `start_url`/`scope` are `/`. Token auth normally carries over because `web-auth-token.ts` moves the `#token=` fragment into `localStorage` and strips it from the URL on first load.

**iOS caveat.** Home-screen web apps get an isolated `localStorage` separate from Safari's. On a token-gated server the token stored in the browser tab does NOT carry into the installed iOS app — since `#token=` is consumed into `localStorage` on first load, the installed app may need the token re-entered once in its own storage. This is a web-auth limitation, not PWA-specific.

**Notifications need HTTPS too.** Browser notifications (terminal idle/exit,
agent chat turn finished / permission or question waiting) use the Web
Notifications API, which — like service workers — is gated on a secure
context. Over plain `http://<LAN-IP>` the send path no-ops: the permission
prompt never appears and no notifications arrive. Serve over `https://`
(or `localhost`) for notifications; they are also skipped while the tab is
already showing the chat or terminal that finished, by design.

**Token re-entry (#854).** On a token-gated server the web client probes a
gated route at boot; a missing or rotated token opens a token-entry screen
instead of hanging on "Loading...", so an installed iOS PWA can re-enter a
token even though it cannot edit its URL to add `#token=`.

**Update semantics.** `sw.js` runtime-caches the static shell only — it never intercepts `/ws`, `/terminal/ws`, or any API route (non-GET and cross-origin requests pass straight through), and never caches API responses. Per-path policy:

- `/assets/*` (Vite content-hashed) → **cache-first**, keyed by pathname (query strings ignored).
- `index.html`, `/manifest.webmanifest`, `/sw.js`, `/favicon.ico`, `/icons/*` → **network-first** — unversioned files are never pinned behind a stale cache entry.
- Same-origin GET navigations → **network-first with an 8s `AbortSignal` timeout** (feature-detected; older iOS SW runtimes lack `AbortSignal.timeout`), falling back to the cached `/` shell when the fetch rejects *or answers HTTP 5xx* (a tunnel/proxy 502/503 is the same outage as a refused connection; 4xx responses are real and pass through) — including non-allowlisted paths so a deep-link reload boots the app instead of a browser error page (non-allowlisted responses are never stored).

Cache writes are `event.waitUntil`-covered so the worker can't terminate mid-`put`; a missing or rejecting CacheStorage degrades to a plain `fetch`. `install` precaches the shell files *plus* the hashed `/assets/*` entry bundle parsed from the cached `index.html` — without it, an offline installed launch could open cached HTML whose JS/CSS lived only in the evictable HTTP cache. `install` also calls `self.skipWaiting()` so open tabs don't stall updates. Quota stays bounded: `/assets/*` puts skip bodies over 8 MiB (by `Content-Length`) and each write trims the set to the newest 150 entries — a deploy that leaves `sw.js` unchanged never re-`activate`s, so trimming cannot wait for activation alone; `activate` still purges stale `termul-pwa-*` caches and re-trims as a safety net.

Server headers mirror the policy: the embedded release path serves `assets/` immutable and everything else `no-cache, must-revalidate`, and the disk `ServeDir` path (source-checkout deploys) gets the same shell `no-cache` via the `shell_no_cache_headers` router middleware.

**`CACHE_NAME` discipline.** Bump `termul-pwa-vN` in `public/sw.js` whenever the caching strategy or allowlist changes — `activate` purges every other `termul-pwa-*` cache, so the bump is what evicts entries shaped by the old policy.

**Offline scope.** The app is a thin shell over a live server — offline startup reaches the normal connection-error UI; terminals and chat still require the host.

**Manual verification.** Serve the client over `https://` or `localhost`, then in Chrome/Edge DevTools → **Application**: the Manifest tab shows name/icons with no errors; Service Workers shows `sw.js` activated and running; the install icon appears in the address bar (criteria met). `curl -I` on `/sw.js`, `/manifest.webmanifest`, `/index.html`, and an `/icons/*` file should show `Cache-Control: no-cache, must-revalidate` (and `application/manifest+json` for the manifest); a hashed `/assets/*` file shows `immutable`. On iOS, Share → "Add to Home Screen" should preview the opaque icon and "Troupe" title.

## Standalone server origins

`troupe-server` checks an `Origin` header when a client sends one. The header must name the same host and port as the request's `Host` header, or an origin passed to `--allowed-origins` / `TROUPE_ALLOWED_ORIGINS`. The embedded web client is served by the same process, so its requests match without an extra entry. Clients that omit `Origin` are unchanged, and `--web-auth-token` / `TROUPE_WEB_AUTH_TOKEN` still apply on their own.

A reverse proxy that preserves the public `Host` header (Caddy and cloudflared do this by default) matches `https://<public-host>` with no extra origin. When the proxy rewrites `Host` to the upstream address, list the public origin explicitly:

```bash
troupe-server --host 127.0.0.1 --port 8080 \
    --allowed-origins https://troupe.example.com
```

Comma-separate several origins, or repeat `--allowed-origins`. The flag replaces `TROUPE_ALLOWED_ORIGINS` when both are set. The server does not send `Access-Control-Allow-Origin`.

A server that runs without a bearer token also checks the `Host` header, so a DNS-rebinding page cannot reach it. It answers IP literals, `localhost`, and the hosts of `--allowed-origins`, and returns `403` for any other name. To reach a token-less server by a host name, such as a proxy that keeps the public `Host` header, list that origin with `--allowed-origins`. A server that requires the token accepts any `Host`, because a rebinding page cannot present the token.

The desktop app talks to the host through Tauri IPC, not these HTTP or WebSocket routes. The desktop shared-live server uses the same origin check. Browser clients of that server are served by it, so they match the request host. It always requires its token, so like a gated standalone server it answers any `Host` (its cloudflared tunnel host, a LAN or MagicDNS name, a reverse proxy name).

## Rune web client preview

The Rune web client is a wasm build of the new UI. It is a preview in 0.8.0, and it is the client that `/` hands off to whenever a bundle exists.

The desktop app and the standalone `troupe-server` embed the Rune bundle in nightly builds and in stable builds from 0.7.0, so they serve it at `/rune/` without any setting. From 0.8.0, the `troupe-server` packed in the Rune archives embeds it too, so Rune on a desktop can serve phones the Rune client. An operator can also build the bundle and name its directory:

```bash
troupe-server --rune-web-dir /path/to/rune-web
```

`TROUPE_RUNE_WEB_DIR` does the same. A named directory takes priority over an embedded bundle. To turn the client off on a server that embeds the bundle, set `TROUPE_EXPERIMENTAL_RUNE_CLIENT=false` (or `0`). `--experimental-rune-client` overrides that. The server logs a startup warning when a bundle directory is set but `TROUPE_EXPERIMENTAL_RUNE_CLIENT=false` turns the client off, and when `--experimental-rune-client` is on with no embedded bundle and no directory. It does not check that the named directory exists. When the directory has no `index.html`, `/` keeps serving the React client and only `/rune/` answers `404`, so check the path yourself. While the client is off, `/rune/` answers `404`, every `/` request gets the React client, and `/health` reports `runeClient: false`.

When the client is on, each device picks its own client:

- With no cookie, `/` redirects to `/rune/` when the bundle has an `index.html`.
- `/?ui=react` keeps this device on the React client for a year, and sets the `troupe_ui` cookie. `/?ui=rune` switches it back to Rune. `/?ui=react&fallback=1` keeps React for this browser session only; the Rune page uses it when it cannot start.
- In Rune, **Settings** > **About** has **Switch back**, which opens `/?ui=react`. In the React client, **Settings** > **Experimental** has **Try the Rune client**, which opens `/?ui=rune`.

<!-- Depends on W1 (unmerged when this was written): the year-long `?ui=react` cookie and the session-only `fallback=1` cookie replace today's clear-the-cookie behaviour, and `/` serves Rune with no cookie. The Rune page's boot-failure redirect that sets `fallback=1` ships in the same change. -->

The choice lives only in that browser's cookie, not in synced settings, so other devices keep their own client. The cookie only picks which client loads. The auth token check is the same for both. The desktop remote-access host and the onboarded server use the same rules, so phones on remote access can reach `/rune/` when the build embeds the bundle.

## Run in Docker

`Dockerfile` and `docker-compose.yml` at the repository root run `troupe-server` in a container as the non-root user `termul`. The image holds the published release binary for `linux/amd64` or `linux/arm64`, plus `bash`, `git`, `ssh`, `curl`, and `rg` (ripgrep, for search). The build checks the binary's minisign signature against the updater public key in `src-tauri/tauri.conf.json`. Release tags publish the image to `ghcr.io/gnoviawan/troupe-server`, and the nightly workflow publishes the `nightly` tag. For the 0.5 release cycle every tag is also pushed to the old name `ghcr.io/gnoviawan/termul-server`. Inside the image `/usr/local/bin/termul-server` is a link to `/usr/local/bin/troupe-server`, so a Compose file whose `entrypoint` names the old binary keeps working. The image's own entrypoint is `/usr/bin/tini -- /usr/local/bin/troupe-server`, so keep `tini` in an override, and `command` holds only server options, as before. The Compose project, the `termul-server` service, and the `termul-home` volume keep their names, so `docker compose up -d` with the new file replaces the running container and keeps its state.

### Start the server

1. In the directory that holds `docker-compose.yml`, create the workspace directory: `mkdir -p workspace`.
2. Start the container: `docker compose up -d`. Compose pulls `ghcr.io/gnoviawan/troupe-server:latest`. If it cannot pull the image, it builds one from the newest stable release.
3. Read the auth token:

	```bash
	docker compose exec termul-server cat /home/termul/.local/state/termul/web-auth-token
	```

4. Open `http://localhost:8080/#token=<token>`.
5. In the web UI, add `/workspace` or a folder under it as a project.

Inside the container the server binds `0.0.0.0`, so it always requires the token. On first start it generates the token, stores it in the `termul-home` volume, and never prints it. To set your own token, put `TROUPE_WEB_AUTH_TOKEN=<token>` in a `.env` file next to `docker-compose.yml`. The token then shows in `docker inspect` output. Each `TROUPE_*` setting also accepts its older `TERMUL_*` name, so an existing `.env` file keeps working. A `TROUPE_*` value that is not blank wins when both are set. The fallback needs Docker Compose v2.

Compose publishes the port on `127.0.0.1` only. Changing the mapping to `8080:8080` exposes the server on every host network, over plain HTTP. For remote access, put an HTTPS reverse proxy in front instead.

The token is a full credential. A holder of the token gets a shell and can start agents as the `termul` user, with every SSH key and agent login in `/home/termul` within reach. The holder can also register any path the container can see as a project. Treat the token like an SSH private key. Never expose the port beyond localhost without TLS and a reverse proxy you trust.

### Know what the container can see

| Path in the container | Source | Contents |
| --- | --- | --- |
| `/home/termul` | `termul-home` named volume | The state directory `.local/state/termul` (sessions, `projects.json`, `store.json`, `web-auth-token`), plus the home directory of the shells and agents the server starts: git config, SSH keys, agent logins. |
| `/workspace` | `./workspace` bind mount, or `TROUPE_WORKSPACE` | Your projects. This is the only host directory the server can see. |
| `/tmp` | tmpfs, mounted `exec` | Scratch files and helper binaries. Cleared when the container stops. |

The root filesystem is read-only, the container drops every Linux capability, and `no-new-privileges` is set. If a tool you run in Troupe must write somewhere else, remove `read_only: true` from `docker-compose.yml`.

Compose sets `TERMUL_SERVER_ALLOW_REMOTE_WRITES=true`. The key keeps its old name so an override file that sets the old name to `false` still replaces it. Browser requests reach the container from the Docker network, never from loopback. Without the setting, the server refuses project registration and every file and git write. With it, writes stay confined to registered projects, and the token is still required.

### Match the workspace owner

The `termul` user has UID 1000 and GID 1000. It must be able to write to the workspace. If your host user has other IDs, build the image with them before the first start:

```bash
TROUPE_UID=$(id -u) TROUPE_GID=$(id -g) docker compose up -d --build
```

The files in `termul-home` belong to the UID that created them. If you change the UID after the first start, run `chown -R` on the volume's files, or delete the volume with `docker compose down --volumes`. Deleting the volume also deletes the token, sessions, and project registry.

### Add agent CLIs

The image contains no agent CLIs such as Claude Code or Codex. `PATH` starts with `/home/termul/.local/bin`, so a tool installed there persists in the `termul-home` volume. For tools that need system packages, build a derived image: start `FROM ghcr.io/gnoviawan/troupe-server`, install as `root`, and end with `USER termul`.

### Put a reverse proxy in front

Run the proxy on the host and forward to `127.0.0.1:8080`, with WebSocket upgrades enabled. A proxy that keeps the public `Host` header needs no extra setting. Caddy does this by default:

```
troupe.example.com {
	reverse_proxy 127.0.0.1:8080
}
```

If the proxy rewrites `Host` to the upstream address, add the public origin to `.env`:

```bash
TROUPE_ALLOWED_ORIGINS=https://troupe.example.com
```

A proxy container on the same Compose network reaches the server at `termul-server:8080`. In that case, remove the `ports` entry.

### Update the image

```bash
docker compose pull
docker compose up -d
```

State stays in the `termul-home` volume. The image does not turn on self-update, and the server cannot replace its root-owned binary, so a new image is the only update path. To pin a version, set `TROUPE_IMAGE=ghcr.io/gnoviawan/troupe-server:<version>` in `.env`. Use `:nightly` to follow the nightly channel.

To build the image yourself, set `TROUPE_RELEASE` to a release tag such as `v0.5.0` or `nightly`, then run `docker compose up -d --build`. The default, `latest`, is the newest stable release. An `arm64` build needs a release that publishes `troupe-server-linux-aarch64`, or `termul-server-linux-aarch64` before 0.5.0. v0.4.21 publishes neither.

## Operational Risks and Release Checklist

- Version mismatches across JS, Rust, and Tauri configuration fail the release.
- Missing updater or Apple signing credentials block the affected build before publication.
- Missing signatures, missing updater keys, malformed URLs, conflicting manifests, or conflicting duplicate asset names fail the centralized publish job.
- Updater key rotation must be coordinated carefully to avoid breaking existing clients.

Recommended release checks:

1. Run focused release validation and normal repository CI validation.
2. Confirm version parity in `package.json`, `src-tauri/Cargo.toml`, and `src-tauri/tauri.conf.json`.
3. Confirm updater, Apple, and stable Homebrew secrets are provisioned for the intended channel.
4. Push the release tag.
5. Confirm both macOS portability/signing/notarization gates pass and that both `standalone-server` matrix entries (x64 and arm64) succeed.
6. Confirm the centralized publish job reports every required updater platform and uploads installers, updater archives, `.sig` files, `troupe-server`, `troupe-server-linux-aarch64`, their `termul-server` copies, and `latest.json` exactly once.
7. Confirm `SHA256SUMS.txt` exists; for stable releases, confirm the Homebrew cask update succeeds.
8. Confirm the `Publish container image` job pushed `ghcr.io/gnoviawan/troupe-server:<version>` and `ghcr.io/gnoviawan/termul-server:<version>`, and `latest` for a stable release. Nightly runs push `:nightly`, and a `promote` dispatch retags `:latest` on both names from the stable version tag. A new package is private, so after the first `troupe-server` publish set the package to public on its GitHub package page.

## Local Validation

Focused release validation does not require broad application builds:

```bash
actionlint .github/workflows/release.yml .github/workflows/publish-homebrew.yml
bun run test -- scripts/release/prepare-platform-artifacts.test.ts scripts/release/merge-updater-manifests.test.ts
npx bats scripts/tests/homebrew-release.bats
node --check scripts/release/prepare-platform-artifacts.mjs
node --check scripts/release/merge-updater-manifests.mjs
bash -n scripts/release/homebrew.sh
```

Normal pre-PR validation remains `bun run ci`, `bun run typecheck`, `bun run test`, Rust clippy/tests, and the repository's CI/CodeRabbit gates.

## Related Files

- `.github/workflows/release.yml`
- `.github/workflows/publish-homebrew.yml`
- `.github/workflows/publish-aur.yml`
- `.github/workflows/docker.yml`
- `Dockerfile`
- `docker-compose.yml`
- `scripts/release/prepare-platform-artifacts.mjs`
- `scripts/release/merge-updater-manifests.mjs`
- `scripts/release/homebrew.sh`
- `src-tauri/tauri.conf.json`
- `src-tauri/tauri.conf.prod.json`
- `public/manifest.webmanifest`
- `public/sw.js`
- `public/icons/`
- `src/renderer/lib/pwa-register.ts`
- `index.html`
