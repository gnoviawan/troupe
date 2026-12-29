/* Troupe PWA service worker (termul-server / shared-live web client).
 *
 * Hand-rolled caching for the static shell only — no offline data. On install
 * the worker precaches the shell files AND the hashed /assets/* entry bundle
 * that index.html references (parsed from the cached HTML), so an installed
 * launch boots to the app's own connection-error UI even when the host is
 * down and the browser HTTP cache was cleared. Terminals and chat still need
 * the live server.
 *
 * Cache policy:
 * - Navigations (any same-origin GET navigate, incl. non-allowlisted paths)
 *   and /index.html → network-first (fresh shell after an upgrade; cached
 *   copy is the fallback when the fetch rejects OR answers 5xx — a tunnel /
 *   reverse proxy 502/503 is the same outage as a refused connection; 4xx is
 *   a real response and passes through). Navigations get an 8s AbortSignal
 *   timeout (feature-detected — older iOS SW runtimes lack it) so a hung
 *   connection falls back to the shell instead of spinning.
 * - /assets/* (Vite content-hashed) → cache-first (immutable by name).
 * - Other allowlisted unversioned files (/manifest.webmanifest, /sw.js,
 *   /favicon.ico, /icons/*) → network-first. Cache-first would pin them
 *   until a CACHE_NAME bump, defeating the server's no-cache headers.
 * - Everything the SW is allowed to cache is an explicit allowlist — API
 *   routes (/projects, /fs/, /git/, /log/, …) and the WS endpoints (/ws,
 *   /terminal/ws) are never intercepted and never cached. Non-allowlisted
 *   navigations ARE intercepted (so an offline deep-link boots the cached
 *   shell) but their responses are never stored.
 *
 * - The Rune web client (/rune, /rune/*) is cached under its own `/rune/`
 *   shell entry and `/rune/*` static assets (JS/WASM) so Rune boots offline
 *   without ever falling back to the classic React shell. `?ui=` client
 *   switch navigations always bypass the worker so the server sets
 *   `troupe_ui`. The server serves Rune at `/` by default, so `/` is a
 *   redirect: the precached `/` entry is the followed (redirected) Rune
 *   page, and the offline fallback sends the browser to `/rune/` instead of
 *   serving that redirected response, which browsers refuse for a
 *   navigation.
 *
 * Keys are normalized to the URL pathname (query strings ignored) so
 * ?foo=bar variants share one entry. Cache writes are waitUntil'd so the
 * worker can't terminate mid-put; CacheStorage failures degrade to plain
 * fetch (the page keeps working when caching is unavailable).
 *
 * Bump CACHE_NAME whenever the caching strategy or allowlist changes; the
 * activate handler purges stale `termul-pwa-*` caches. /assets/ writes are
 * bounded at WRITE time (not just activate — an unchanged sw.js never
 * re-activates across deploys, yet new deploys emit new hashed names): each
 * stored entry is capped at MAX_ASSET_ENTRY_BYTES by Content-Length and the
 * set is trimmed to the newest MAX_ASSET_ENTRIES after every put.
 */
const CACHE_NAME = 'termul-pwa-v5'

/** Upper bound on cached /assets/* entries kept across deploys. */
const MAX_ASSET_ENTRIES = 150

/** Upper bound on a single cached /assets/* body (by Content-Length). */
const MAX_ASSET_ENTRY_BYTES = 8 * 1024 * 1024

/** Upper bound on a single cached /rune/* bundle body (app_bg.wasm). */
const MAX_RUNE_ASSET_BYTES = 32 * 1024 * 1024

/** Cache key holding the last active client shell ('rune' | 'react'). */
const PREFERRED_CLIENT_CACHE_KEY = '/__troupe_preferred_client'

/** Milliseconds a navigation fetch may hang before we fall back to cache. */
const NAVIGATION_TIMEOUT_MS = 8000

/** Milliseconds to wait for a warm client to ack `troupe:push-navigate`. */
const PUSH_NAVIGATE_ACK_TIMEOUT_MS = 300

// Same-origin shell files precached on install so an installed launch can
// boot to the app's connect-error UI even when the host is unreachable.
const PRECACHE_URLS = [
  '/',
  '/index.html',
  '/manifest.webmanifest',
  '/favicon.ico',
  '/icons/pwa-192.png',
  '/icons/pwa-512.png',
  '/icons/pwa-maskable-512.png',
  '/icons/apple-touch-icon.png'
]

/** True for a `?ui=` client switch query that must always go to the server. */
function isClientSwitchRequest(url) {
  return url.searchParams.has('ui')
}

/** True for the Rune web client mount (`/rune` or `/rune/*`). */
function isRunePath(pathname) {
  return pathname === '/rune' || pathname.startsWith('/rune/')
}

/** True for static Rune web bundle assets served under `/rune/`. */
function isRuneAssetPath(pathname) {
  return (
    pathname.startsWith('/rune/') &&
    /\.(?:js|mjs|wasm|css|html|svg|png|ico|woff2?)$/i.test(pathname)
  )
}

/** A Rune side file named by its content: `/rune/<stem>.<12 hex digits>.<ext>`. */
const HASHED_RUNE_ASSET = /^(\/rune\/.+)\.[0-9a-f]{12}(\.[a-z0-9]+)$/

/** True iff `pathname` is an allowlisted static path the SW may serve/cache. */
function isAllowlistedPath(pathname) {
  return (
    pathname === '/' ||
    pathname === '/index.html' ||
    pathname === '/manifest.webmanifest' ||
    pathname === '/sw.js' ||
    pathname === '/favicon.ico' ||
    pathname.startsWith('/assets/') ||
    pathname.startsWith('/icons/') ||
    pathname === '/rune' ||
    pathname === '/rune/' ||
    isRuneAssetPath(pathname)
  )
}

/**
 * Open the cache, tolerating CacheStorage being unavailable or rejecting
 * (private mode, quota pressure, disabled storage). Returns null on failure —
 * callers then behave like a pass-through proxy so the page still works.
 */
async function openCache() {
  try {
    return await caches.open(CACHE_NAME)
  } catch {
    return null
  }
}

/** Best-effort `cache.put` covered by the fetch event's lifetime; `stored` runs once it wrote. */
function putAsync(event, cache, key, response, stored) {
  if (!cache) {
    return
  }
  // waitUntil keeps the worker alive until the write finishes — a floating
  // put could be killed mid-write once respondWith's promise resolves. The
  // catch keeps a quota/serialization failure from poisoning the event.
  event.waitUntil(cache.put(key, response).then(stored).catch(() => {}))
}

/**
 * First cache hit among `keys` (null/undefined skipped), else null. Used for
 * the offline/5xx fallbacks: try the request's own entry, then the `/` shell
 * (the hash router resolves the route client-side once the shell boots).
 */
async function matchCached(cache, keys) {
  for (const key of keys) {
    if (!key) {
      continue
    }
    try {
      const hit = await cache.match(key)
      if (hit) {
        return hit
      }
    } catch {
      // match failed — try the next fallback key.
    }
  }
  return null
}

/**
 * Navigation fallback: a navigation response must not carry the `redirected`
 * flag (the browser refuses it), and `/` is now a server redirect to
 * `/rune/`. When the cached `/` entry is that followed redirect — or only
 * `/rune/` is cached — send the browser to `/rune/` instead of returning a
 * response it would reject with an error page. Like the server's handoff,
 * the redirect keeps the query (a push deep link's `host`/`chat`) minus the
 * `ui`/`fallback` client markers.
 */
async function cachedNavigation(cache, keys, search) {
  const hit = await matchCached(cache, keys)
  if (hit && !hit.redirected) {
    return hit
  }
  if (hit || (await matchCached(cache, ['/rune/']))) {
    const rest = search
      .replace(/^\?/, '')
      .split('&')
      .filter((pair) => pair && !pair.startsWith('ui=') && !pair.startsWith('fallback='))
    return Response.redirect(rest.length ? `/rune/?${rest.join('&')}` : '/rune/', 302)
  }
  return null
}

/**
 * Drop the oldest /assets/* entries beyond MAX_ASSET_ENTRIES. cache.keys()
 * is insertion-ordered, so the prefix is the oldest. Runs on activate AND
 * after every runtime asset put — a deploy that leaves sw.js unchanged never
 * re-activates, yet still emits new hashed names that must not accumulate.
 */
async function trimAssetEntries(cache) {
  try {
    const keys = await cache.keys()
    const assetKeys = keys.filter((req) =>
      new URL(req.url).pathname.startsWith('/assets/')
    )
    const excess = assetKeys.length - MAX_ASSET_ENTRIES
    if (excess > 0) {
      await Promise.all(assetKeys.slice(0, excess).map((req) => cache.delete(req)))
    }
  } catch {
    // keys()/delete() failed (quota, transient) — trimming is best-effort;
    // the next write or activate retries.
  }
}

/** How many versions of one hashed Rune side file stay cached. */
const MAX_RUNE_FILE_VERSIONS = 2

/**
 * Keep the newest versions of the hashed Rune side file at `pathname`. A new
 * build renames the file, so without this each deploy leaves one copy behind.
 * Two stay: a tab on the build before still asks for its own, and its late
 * answer must not push out the new one. cache.keys() is insertion-ordered.
 */
async function dropOldRuneVersions(cache, pathname) {
  const [, stem, ext] = HASHED_RUNE_ASSET.exec(pathname) ?? []
  if (!stem) {
    return
  }
  try {
    const versions = (await cache.keys()).filter((req) => {
      const key = new URL(req.url).pathname
      const match = HASHED_RUNE_ASSET.exec(key)
      // Builds before the hashed names cached the file as plain `<stem>.<ext>`.
      return key === stem + ext || (match?.[1] === stem && match[2] === ext)
    })
    await Promise.all(versions.slice(0, -MAX_RUNE_FILE_VERSIONS).map((req) => cache.delete(req)))
  } catch {
    // Best-effort, like trimAssetEntries: the next write retries.
  }
}

/**
 * Pull the hashed entry bundle that index.html references (`<script src>` /
 * `<link href>` to /assets/*) into the cache. Without it an installed launch
 * could open the cached HTML offline yet fail to boot — first-visit loads
 * happen before the worker controls the page, so the bundle may live only in
 * the (evictable) HTTP cache. Best-effort: parse/match failures must not
 * abort install — runtime caching repopulates on the next online visit.
 */
async function precacheShellAssets(cache) {
  const shell = await matchCached(cache, ['/index.html', '/'])
  if (!shell) {
    return
  }
  let html
  try {
    html = await shell.text()
  } catch {
    return
  }
  const assetUrls = new Set()
  for (const match of html.matchAll(/(?:src|href)="(\/assets\/[^"]+)"/g)) {
    assetUrls.add(match[1])
  }
  await Promise.allSettled([...assetUrls].map((url) => cache.add(url)))
}

/** Best-effort precache of `/rune/` and the `./app.js` + `./app_bg.wasm` it loads. */
async function precacheRuneShellAssets(cache) {
  try {
    await cache.add('/rune/')
  } catch {
    return
  }
  const shell = await matchCached(cache, ['/rune/'])
  if (!shell) {
    return
  }
  let html
  try {
    html = await shell.text()
  } catch {
    return
  }
  const assetUrls = new Set()
  for (const match of html.matchAll(/(?:src|href|from|new URL\()[\s"']*(\.\/[^"'\s)]+|\/rune\/[^"'\s)]+)/g)) {
    const raw = match[1]
    try {
      const resolved = new URL(raw, `${self.location.origin}/rune/`).pathname
      if (isRuneAssetPath(resolved)) {
        assetUrls.add(resolved)
      }
    } catch {
      // Ignore malformed relative references.
    }
  }
  await Promise.allSettled([...assetUrls].map((url) => cache.add(url)))
}

/** Remember which client shell ('rune' | 'react') the user last loaded. */
function recordPreferredClient(event, cache, client) {
  if (!cache || (client !== 'rune' && client !== 'react')) {
    return
  }
  putAsync(event, cache, PREFERRED_CLIENT_CACHE_KEY, new Response(client))
}

async function readPreferredClient(cache) {
  if (!cache) {
    return 'react'
  }
  const hit = await matchCached(cache, [PREFERRED_CLIENT_CACHE_KEY])
  if (hit) {
    try {
      const text = (await hit.text()).trim()
      if (text === 'rune' || text === 'react') {
        return text
      }
    } catch {
      // Fall through to default.
    }
  }
  return 'react'
}

function isWithinByteLimit(response, limit) {
  const declared = Number(response.headers.get('content-length'))
  return !Number.isFinite(declared) || declared <= 0 || declared <= limit
}

/**
 * Network-first for Rune shell navigations (`/rune`, `/rune/*`) and Rune
 * static assets (`/rune/app.js`, `/rune/app_bg.wasm`). Offline navigations
 * fall back strictly to `/rune/` — never to the React `/` shell.
 */
async function networkFirstRune(request, event) {
  const url = new URL(request.url)
  const isAsset = isRuneAssetPath(url.pathname)
  const isNav = !isAsset && (request.mode === 'navigate' || url.pathname === '/rune' || url.pathname === '/rune/')
  const cacheKey = isAsset ? url.pathname : isNav ? '/rune/' : null
  const cache = await openCache()
  try {
    const response = await fetch(request, navigationFetchInit(request))
    if (response.ok && cacheKey && isWithinByteLimit(response, MAX_RUNE_ASSET_BYTES)) {
      // Only a stored file replaces an older one: a failed write drops nothing.
      putAsync(event, cache, cacheKey, response.clone(), () => dropOldRuneVersions(cache, cacheKey))
    }
    if (response.ok && isNav) {
      recordPreferredClient(event, cache, 'rune')
    }
    if (response.status >= 500 && cache && cacheKey) {
      const hit = await matchCached(cache, [cacheKey])
      if (hit) {
        return hit
      }
    }
    return response
  } catch {
    if (cache && cacheKey) {
      const hit = await matchCached(cache, [cacheKey])
      if (hit) {
        return hit
      }
    }
    return Response.error()
  }
}

/**
 * fetch() init for navigations: an AbortSignal timeout so a hung server
 * connection falls back to the cached shell instead of spinning forever.
 * `AbortSignal.timeout` is missing on older iOS SW runtimes — feature-detect.
 */
function navigationFetchInit(request) {
  if (
    request.mode === 'navigate' &&
    typeof AbortSignal !== 'undefined' &&
    typeof AbortSignal.timeout === 'function'
  ) {
    return { signal: AbortSignal.timeout(NAVIGATION_TIMEOUT_MS) }
  }
  return undefined
}

/**
 * Network-first: fresh response when reachable; the pathname-keyed cached
 * copy (navigations may fall back to the cached `/` shell) when offline.
 * Responses are only stored for allowlisted paths.
 */
async function networkFirst(request, event) {
  const url = new URL(request.url)
  const cacheKey = isAllowlistedPath(url.pathname) ? url.pathname : null
  const cache = await openCache()
  try {
    const response = await fetch(request, navigationFetchInit(request))
    if (response.ok && cacheKey) {
      putAsync(event, cache, cacheKey, response.clone())
    }
    if (response.ok && (request.mode === 'navigate' || url.pathname === '/')) {
      recordPreferredClient(event, cache, 'react')
    }
    // A reachable-but-broken host (tunnel/proxy 502/503/…) is the same
    // user-facing outage as a refused connection — serve the cached shell
    // for navigations rather than the proxy's error page. 4xx (401/404) is
    // a REAL response and passes through untouched.
    if (request.mode === 'navigate' && response.status >= 500 && cache) {
      const shell = await cachedNavigation(cache, [cacheKey, '/'], url.search)
      if (shell) {
        return shell
      }
    }
    return response
  } catch {
    if (cache) {
      // A navigation anywhere falls back to the cached Rune shell — the
      // hash router resolves the route client-side once the shell boots.
      // Non-navigations (manifest, icons, …) only ever get their own entry.
      if (request.mode === 'navigate') {
        const shell = await cachedNavigation(cache, [cacheKey, '/'], url.search)
        if (shell) {
          return shell
        }
      } else {
        const hit = await matchCached(cache, [cacheKey])
        if (hit) {
          return hit
        }
      }
    }
    return Response.error()
  }
}

/**
 * Cache-first for immutable content-hashed assets — keyed by pathname so a
 * differing query string still hits the stored entry. Miss → fetch + store.
 */
async function cacheFirst(request, event) {
  const key = new URL(request.url).pathname
  const cache = await openCache()
  if (cache) {
    try {
      const cached = await cache.match(key)
      if (cached) {
        return cached
      }
    } catch {
      // match failed — treat as a miss and hit the network.
    }
  }
  const response = await fetch(request)
  // Store only bounded-size successes (Content-Length absent/invalid →
  // allowed; a declared oversized body is never cached). The put chains into
  // a trim so the entry count stays bounded at WRITE time — a deploy that
  // leaves sw.js unchanged emits new hashed names without a new activate.
  if (response.ok && cache) {
    const declared = Number(response.headers.get('content-length'))
    if (!Number.isFinite(declared) || declared <= 0 || declared <= MAX_ASSET_ENTRY_BYTES) {
      event.waitUntil(
        cache
          .put(key, response.clone())
          .then(() => trimAssetEntries(cache))
          .catch(() => {})
      )
    }
  }
  return response
}

self.addEventListener('install', (event) => {
  event.waitUntil(
    (async () => {
      // Precache is best-effort: a single missing file (or a missing
      // CacheStorage) must not abort install — runtime caching still
      // populates the shell on the next online visit.
      const cache = await openCache()
      if (cache) {
        await Promise.allSettled(PRECACHE_URLS.map((url) => cache.add(url)))
        // The shell alone can't boot — also precache the hashed entry
        // bundle index.html references (see precacheShellAssets), plus
        // the Rune shell/bundle when present on the server.
        await precacheShellAssets(cache)
        await precacheRuneShellAssets(cache)
      }
    })()
  )
  // Activate immediately: installed PWAs and kept-open tabs must not stall a
  // new worker (and its updated caches) behind the old one.
  self.skipWaiting()
})

self.addEventListener('activate', (event) => {
  event.waitUntil(
    (async () => {
      const names = await caches.keys()
      await Promise.all(
        names
          .filter((name) => name.startsWith('termul-pwa-') && name !== CACHE_NAME)
          .map((name) => caches.delete(name))
      )
      // Bound quota growth left over from before write-time trimming existed
      // (and from any transient write-path failure). cache.keys() is
      // insertion-ordered — trimAssetEntries drops the oldest /assets/*.
      const cache = await openCache()
      if (cache) {
        await trimAssetEntries(cache)
      }
      await self.clients.claim()
    })()
  )
})

self.addEventListener('fetch', (event) => {
  const { request } = event
  // GET only — POSTs and every other method go straight to the network.
  if (request.method !== 'GET') {
    return
  }
  const url = new URL(request.url)
  // Same-origin only — cross-origin requests are never touched.
  if (url.origin !== self.location.origin) {
    return
  }
  // `?ui=` client switch navigations always belong to the server so it can
  // set `troupe_ui` and redirect.
  if (isClientSwitchRequest(url)) {
    return
  }
  // A page a crew member made, alone in its tab: no visit to the app, so it
  // neither falls back to the app's shell nor counts as the client used last.
  if (url.pathname.startsWith('/preview/alone/')) {
    return
  }
  // Rune web client navigations and static bundle files (`/rune/`, `app.js`,
  // `app_bg.wasm`) use network-first with a dedicated `/rune/` offline shell.
  if (isRunePath(url.pathname)) {
    if (
      request.mode === 'navigate' ||
      url.pathname === '/rune' ||
      url.pathname === '/rune/' ||
      isRuneAssetPath(url.pathname)
    ) {
      event.respondWith(networkFirstRune(request, event))
    }
    return
  }
  // ANY same-origin GET navigation goes network-first, even on a
  // non-allowlisted path, so an offline deep-link reload boots the cached
  // shell (fallback to '/') instead of the browser's error page. The
  // response is stored only when the path is allowlisted.
  if (
    request.mode === 'navigate' ||
    url.pathname === '/' ||
    url.pathname === '/index.html'
  ) {
    event.respondWith(networkFirst(request, event))
    return
  }
  // Non-navigation requests outside the allowlist — WS endpoints and API
  // routes (/ws, /terminal/ws, /projects, /fs/, /git/, /log/, …) — are never
  // intercepted and never cached.
  if (!isAllowlistedPath(url.pathname)) {
    return
  }
  if (url.pathname.startsWith('/assets/')) {
    event.respondWith(cacheFirst(request, event))
  } else {
    // Unversioned files (sw.js, manifest.webmanifest, favicon, icons):
    // network-first — cache-first would pin them until a CACHE_NAME bump.
    event.respondWith(networkFirst(request, event))
  }
})

self.addEventListener('message', (event) => {
  if (event.origin !== self.location.origin) {
    return
  }
  const data = event?.data
  if (!data || typeof data !== 'object') {
    return
  }
  if (data.type === 'troupe:client-ready' && (data.client === 'rune' || data.client === 'react')) {
    event.waitUntil(
      (async () => {
        const cache = await openCache()
        if (cache) {
          await cache.put(PREFERRED_CLIENT_CACHE_KEY, new Response(data.client)).catch(() => {})
        }
      })()
    )
  }
})

/**
 * Build a same-origin relative deep link strictly from validated ids. Rune is
 * the default client at `/` (the server hands `/` to `/rune/` unless the
 * device chose React); React lives at `/` after `?ui=react`.
 */
function buildPushDeepLink(hostId, chatId, client = 'react') {
  const base = client === 'rune' ? '/rune/' : '/'
  let url = `${base}?host=${encodeURIComponent(hostId)}`
  if (chatId) {
    url += `&chat=${encodeURIComponent(chatId)}`
  }
  return url
}

/**
 * Parse and validate a Web Push payload. Rejects anything other than v===1
 * with non-empty string ids, and ignores any URL carried in the payload.
 */
function parsePushPayload(data) {
  if (!data) {
    return null
  }
  let payload
  try {
    if (typeof data.json === 'function') {
      payload = data.json()
    } else if (typeof data.text === 'function') {
      payload = JSON.parse(data.text())
    } else {
      return null
    }
  } catch {
    return null
  }
  if (!payload || typeof payload !== 'object' || Array.isArray(payload)) {
    return null
  }
  if (payload.v !== 1) {
    return null
  }
  if (typeof payload.eventId !== 'string' || payload.eventId.length === 0) {
    return null
  }
  if (typeof payload.hostId !== 'string' || payload.hostId.length === 0) {
    return null
  }
  if (
    payload.chatId !== undefined &&
    payload.chatId !== null &&
    (typeof payload.chatId !== 'string' || payload.chatId.length === 0)
  ) {
    return null
  }
  const chatId = typeof payload.chatId === 'string' ? payload.chatId : null
  const url = buildPushDeepLink(payload.hostId, chatId)
  const title =
    typeof payload.title === 'string' && payload.title.length > 0 ? payload.title : 'Troupe'
  const body = typeof payload.body === 'string' ? payload.body : ''
  const answerToken =
    typeof payload.answerToken === 'string' &&
    payload.answerToken.length > 0 &&
    payload.answerToken.length <= 4096
      ? payload.answerToken
      : null
  let actions = null
  if (answerToken && Array.isArray(payload.actions)) {
    const seen = new Set()
    const valid = payload.actions.every((entry) => {
      if (!entry || typeof entry !== 'object' || Array.isArray(entry)) return false
      if (entry.action !== 'approve' && entry.action !== 'reject') return false
      if (seen.has(entry.action)) return false
      seen.add(entry.action)
      return typeof entry.title === 'string' && entry.title.length > 0 && entry.title.length <= 80
    })
    // Reject alone is valid: the host leaves Approve out when the
    // notification cannot show what would be approved.
    if (valid && seen.has('reject')) {
      actions = payload.actions.map((entry) => ({ action: entry.action, title: entry.title }))
    }
  }
  return {
    eventId: payload.eventId,
    hostId: payload.hostId,
    chatId,
    url,
    title,
    body,
    actions,
    answerToken: actions ? answerToken : null
  }
}

/**
 * Rebuild a safe same-origin relative deep link strictly from validated ids
 * for the given client shell ('rune' | 'react'). Never trusts `data.url` from
 * notification payloads; without a host id it opens the client's root.
 */
function resolveClickDeepLink(data, client) {
  if (data && typeof data === 'object') {
    if (typeof data.hostId === 'string' && data.hostId.length > 0) {
      const chatId =
        typeof data.chatId === 'string' && data.chatId.length > 0 ? data.chatId : null
      return {
        hostId: data.hostId,
        chatId,
        url: buildPushDeepLink(data.hostId, chatId, client)
      }
    }
  }
  return { hostId: null, chatId: null, url: client === 'rune' ? '/rune/' : '/' }
}

self.addEventListener('push', (event) => {
  const parsed = parsePushPayload(event.data)
  if (!parsed) {
    return
  }
  event.waitUntil(
    (async () => {
      // Tell open same-origin windows which eventId arrived via push so local
      // chat notifications can dedupe against it in addition to OS tag matching.
      if (self.clients && typeof self.clients.matchAll === 'function') {
        try {
          const list = await self.clients.matchAll({ type: 'window', includeUncontrolled: true })
          for (const client of list) {
            try {
              if (
                new URL(client.url).origin === self.location.origin &&
                typeof client.postMessage === 'function'
              ) {
                client.postMessage({ type: 'troupe:push-received', eventId: parsed.eventId })
              }
            } catch {
              // Ignore detached clients or unparseable URLs.
            }
          }
        } catch {
          // Dedupe broadcast is best-effort; still show the notification.
        }
      }
      const data = {
        hostId: parsed.hostId,
        chatId: parsed.chatId,
        url: parsed.url
      }
      const options = {
        body: parsed.body,
        tag: parsed.eventId,
        data
      }
      if (parsed.actions && parsed.answerToken) {
        options.actions = parsed.actions
        data.answerToken = parsed.answerToken
      }
      await self.registration.showNotification(parsed.title, options)
    })()
  )
})

/**
 * Ask an existing window client to handle a push deep link in-place and wait
 * briefly for an acknowledgement over a MessageChannel. If the tab is still
 * booting or runs an older bundle without the listener, resolves false so
 * `notificationclick` falls back to `client.navigate(url)`.
 */
function sendPushNavigateWithAck(client, payload) {
  if (
    typeof client.postMessage !== 'function' ||
    typeof MessageChannel !== 'function' ||
    typeof setTimeout !== 'function'
  ) {
    return Promise.resolve(false)
  }
  return new Promise((resolve) => {
    const channel = new MessageChannel()
    let settled = false
    const finish = (acked) => {
      if (settled) return
      settled = true
      clearTimeout(timer)
      channel.port1.onmessage = null
      try {
        channel.port1.close()
      } catch {
        // Ignore close errors.
      }
      resolve(acked)
    }
    const timer = setTimeout(() => finish(false), PUSH_NAVIGATE_ACK_TIMEOUT_MS)
    channel.port1.onmessage = (msgEvent) => {
      const data = msgEvent && msgEvent.data
      if (data && data.type === 'troupe:push-navigate-ack') {
        finish(true)
      }
    }
    try {
      client.postMessage(payload, [channel.port2])
    } catch {
      try {
        channel.port2.close()
      } catch {
        // Ignore close errors.
      }
      finish(false)
    }
  })
}

/** True when a window client is showing the Rune web client. */
function isRuneWindowClient(client) {
  try {
    return isRunePath(new URL(client.url).pathname)
  } catch {
    return false
  }
}

/**
 * True when a window client is showing the React shell. The React SPA's
 * client routes live in the URL hash (a hash router), so the shell is only
 * ever at `/` or `/index.html` — every other same-origin path is a non-shell
 * document (`/preview/<token>` previews, `/canvas/<id>` docs, API answers).
 */
function isReactShellClient(client) {
  try {
    const pathname = new URL(client.url).pathname
    return pathname === '/' || pathname === '/index.html'
  } catch {
    return false
  }
}

/** Post one validated push action to the host-owned answer endpoint. */
async function postPushAnswer(action, data) {
  if (
    !data ||
    typeof data !== 'object' ||
    typeof data.answerToken !== 'string' ||
    data.answerToken.length === 0 ||
    data.answerToken.length > 4096
  ) {
    return { ok: false, alreadyAnswered: false }
  }
  try {
    const response = await fetch('/api/push/answer', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      credentials: 'same-origin',
      body: JSON.stringify({ answerToken: data.answerToken, action })
    })
    if (response && response.status === 409) {
      return { ok: true, alreadyAnswered: true }
    }
    return { ok: Boolean(response && response.ok), alreadyAnswered: false }
  } catch {
    return { ok: false, alreadyAnswered: false }
  }
}

/** Focus or open the validated chat deep link for a plain notification click. */
async function openPushChat(data) {
  // Cold starts open whichever client shell the user last loaded.
  const preferredClient = await readPreferredClient(await openCache())
  if (self.clients && typeof self.clients.matchAll === 'function') {
    const list = await self.clients.matchAll({ type: 'window', includeUncontrolled: true })
    const sameOrigin = list.filter((client) => {
      try {
        return new URL(client.url).origin === self.location.origin
      } catch {
        return false
      }
    })
    const existing =
      sameOrigin.find((client) => client.focused || client.visibilityState === 'visible') ??
      sameOrigin[0]
    if (existing) {
      if (typeof existing.focus === 'function') {
        try {
          await existing.focus()
        } catch {
          // Ignore focus failures on detached/backgrounded clients.
        }
      }
      // The deep link targets the shell the REUSED window is actually
      // running: a Rune tab gets a /rune/ link, a React tab a / link. A
      // window on neither shell (a /preview/<token> tab, a canvas doc)
      // gets `preferredClient`, like a cold openWindow below — it must
      // not inherit the React shell just for being same-origin.
      const target = resolveClickDeepLink(
        data,
        isRuneWindowClient(existing)
          ? 'rune'
          : isReactShellClient(existing)
            ? 'react'
            : preferredClient
      )
      const acked = await sendPushNavigateWithAck(existing, {
        type: 'troupe:push-navigate',
        hostId: target.hostId,
        chatId: target.chatId,
        url: target.url
      })
      if (acked) {
        return
      }
      if (typeof existing.navigate === 'function') {
        try {
          await existing.navigate(target.url)
          return
        } catch {
          // Fall through to openWindow if navigate is unsupported or fails.
        }
      }
    }
  }
  if (self.clients && typeof self.clients.openWindow === 'function') {
    await self.clients.openWindow(resolveClickDeepLink(data, preferredClient).url)
  }
}

self.addEventListener('notificationclick', (event) => {
  if (event.notification && typeof event.notification.close === 'function') {
    event.notification.close()
  }
  const data = event.notification ? event.notification.data : null
  event.waitUntil(
    (async () => {
      if (event.action === 'approve' || event.action === 'reject') {
        const result = await postPushAnswer(event.action, data)
        if (result.ok) {
          try {
            await self.registration.showNotification('Troupe', {
              body: result.alreadyAnswered
                ? 'Already answered'
                : event.action === 'approve'
                  ? 'Permission approved'
                  : 'Permission rejected',
              data: {
                hostId: data && typeof data.hostId === 'string' ? data.hostId : null,
                chatId: data && typeof data.chatId === 'string' ? data.chatId : null,
                url: data && typeof data.url === 'string' ? data.url : null
              }
            })
          } catch {
            // Confirmation is best-effort; the answer already reached the host.
          }
          return
        }
      }
      await openPushChat(data)
    })()
  )
})
