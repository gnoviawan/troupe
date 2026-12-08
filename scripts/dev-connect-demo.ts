/**
 * Live local end-to-end Troupe Connect demo stack (`bun scripts/dev-connect-demo.ts`).
 *
 * Boots and supervises:
 *   1. Authenticated local Git HTTP server (`http://127.0.0.1:8788`) with 3 real bare repos:
 *      - `gnoviawan/troupe` (already present on Home Mac Studio)
 *      - `gnoviawan/marketing-site` (private, uncloned -> "Download on start")
 *      - `octocat/hello-world` (private, uncloned -> "Download on start")
 *   2. Troupe Connect control plane + blind E2EE relay (`http://localhost:8787`)
 *      with 1-click local preview sign-in (`@gnoviawan`, Free plan max 3 computers).
 *   3. Two live linked `troupe-server` computers + one pending 6-digit headless request:
 *      - `Home Mac Studio` (`127.0.0.1:4123`, `Online · Cloud`)
 *      - `Cloud Ubuntu VPS` (`127.0.0.1:4124`, `--e2ee-only`, `Online · Encrypted relay`)
 *      - `Office Mac Mini` (pending 6-digit headless verification request)
 *   4. Web gateway (`http://localhost:5173`) serving `dist-web/` and proxying same-origin
 *      HTTP + `/ws` + `/terminal/ws` to `Home Mac Studio` (`127.0.0.1:4123`).
 */

import { spawn, spawnSync } from 'node:child_process'
import { existsSync, mkdirSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { startConnectServer } from '../infra/connect/src/server'

const REPO_ROOT = resolve(import.meta.dir, '..')
const TROUPE_SERVER_BIN = resolve(REPO_ROOT, 'src-tauri/target/debug/troupe-server')
const DIST_WEB_DIR = resolve(REPO_ROOT, 'dist-web')
const DEMO_ROOT = '/tmp/troupe-connect-live-demo'

const GIT_PORT = 8788
const CONNECT_PORT = 8787
const HOST1_PORT = 4123
const HOST2_PORT = 4124
const WEB_PORT = 5173

if (!existsSync(TROUPE_SERVER_BIN)) {
  console.error(`Missing binary: ${TROUPE_SERVER_BIN}`)
  process.exit(1)
}
if (!existsSync(join(DIST_WEB_DIR, 'index.html'))) {
  console.error(
    `Missing dist-web/index.html. Run: VITE_TROUPE_CONNECT_URL=http://localhost:${CONNECT_PORT} bun run build:web`
  )
  process.exit(1)
}

rmSync(DEMO_ROOT, { recursive: true, force: true })
mkdirSync(DEMO_ROOT, { recursive: true })

function runGit(cwd: string, args: string[]): void {
  const res = spawnSync('git', args, {
    cwd,
    env: {
      ...process.env,
      GIT_AUTHOR_NAME: 'Troupe Demo',
      GIT_AUTHOR_EMAIL: 'demo@usetroupe.dev',
      GIT_COMMITTER_NAME: 'Troupe Demo',
      GIT_COMMITTER_EMAIL: 'demo@usetroupe.dev'
    },
    encoding: 'utf8'
  })
  if (res.status !== 0) {
    throw new Error(`git ${args.join(' ')} failed: ${res.stderr}`)
  }
}

function seedBareRepo(
  bareRoot: string,
  slug: string,
  branch: string,
  files: Record<string, string>
): void {
  const workDir = join(DEMO_ROOT, 'seed-work', slug.replace('/', '__'))
  mkdirSync(workDir, { recursive: true })
  runGit(workDir, ['init', '-b', branch])
  for (const [rel, content] of Object.entries(files)) {
    writeFileSync(join(workDir, rel), content)
  }
  runGit(workDir, ['add', '.'])
  runGit(workDir, ['commit', '-m', `Seed ${slug}`])

  const bareDir = join(bareRoot, `${slug.toLowerCase()}.git`)
  mkdirSync(resolve(bareDir, '..'), { recursive: true })
  runGit(DEMO_ROOT, ['clone', '--bare', workDir, bareDir])
  runGit(bareDir, ['update-server-info'])
}

// 1. Start authenticated local Git HTTP server on :8788
const bareRoot = join(DEMO_ROOT, 'bare-repos')
seedBareRepo(bareRoot, 'gnoviawan/troupe', 'dev', {
  'README.md': '# Troupe Workspace (Home Mac Studio)\n\nConnected via Troupe Connect.\n',
  'package.json': JSON.stringify({ name: 'troupe-demo-workspace', private: true }, null, 2)
})
seedBareRepo(bareRoot, 'gnoviawan/marketing-site', 'main', {
  'README.md': '# Troupe Marketing Site\n\nAuto-downloaded via 1-hour ephemeral GitHub token.\n',
  'index.html': '<!doctype html><html><body><h1>usetroupe.dev</h1></body></html>\n'
})
seedBareRepo(bareRoot, 'octocat/hello-world', 'main', {
  'README.md': '# Hello World\n\nCloned on-demand from Composer GitHub Repository Picker.\n'
})

const gitServer = Bun.serve({
  port: GIT_PORT,
  hostname: '127.0.0.1',
  fetch(req) {
    const url = new URL(req.url)
    const match = url.pathname.match(/^\/([^/]+\/[^/]+?)(?:\.git)?\/(.*)$/)
    if (!match) return new Response('Not found', { status: 404 })
    const repoSlug = match[1]!.toLowerCase()
    const repoName = repoSlug.split('/')[1] ?? ''
    const relFile = match[2]!
    if (relFile.includes('..')) return new Response('Forbidden', { status: 403 })

    const authHeader = req.headers.get('authorization') ?? ''
    if (!authHeader.startsWith('Basic ')) {
      return new Response('Git auth required', {
        status: 401,
        headers: { 'WWW-Authenticate': 'Basic realm="Troupe Demo Git"' }
      })
    }
    const decoded = Buffer.from(authHeader.slice('Basic '.length).trim(), 'base64').toString('utf8')
    const colon = decoded.indexOf(':')
    const token = colon >= 0 ? decoded.slice(colon + 1) : ''
    if (!token.startsWith(`ghs_dev_${repoName}_`)) {
      return new Response('Invalid or wrong-repo ephemeral token', { status: 403 })
    }

    const diskPath = join(bareRoot, `${repoSlug}.git`, relFile)
    if (!existsSync(diskPath)) return new Response('Not found', { status: 404 })
    return new Response(Bun.file(diskPath))
  }
})

// 2. Start Troupe Connect control plane + blind E2EE relay on :8787
const gitBaseUrl = `http://127.0.0.1:${GIT_PORT}`
const connectUrl = `http://localhost:${CONNECT_PORT}`
const connectServer = await startConnectServer({
  port: CONNECT_PORT,
  hostname: '0.0.0.0',
  dbPath: join(DEMO_ROOT, 'connect.sqlite'),
  config: {
    connectPublicUrl: connectUrl,
    appPublicUrl: `http://localhost:${WEB_PORT}`,
    defaultMaxHosts: 3,
    proMaxHosts: 15,
    teamMaxHosts: 50,
    enableDevAuth: true,
    billingWebhookSecret: 'whsec_demo_local',
    devRepos: [
      {
        fullName: 'gnoviawan/troupe',
        defaultBranch: 'dev',
        isPrivate: false,
        description: 'Troupe desktop and server agent workspace',
        cloneBaseUrl: gitBaseUrl
      },
      {
        fullName: 'gnoviawan/marketing-site',
        defaultBranch: 'main',
        isPrivate: true,
        description: 'Landing page and product docs (private)',
        cloneBaseUrl: gitBaseUrl
      },
      {
        fullName: 'octocat/hello-world',
        defaultBranch: 'main',
        isPrivate: true,
        description: 'Sample private repository for auto-clone test',
        cloneBaseUrl: gitBaseUrl
      }
    ]
  }
})

// 3. Create @gnoviawan account & link 2 live computers + 1 pending 6-digit server request
const loginRes = await fetch(`${connectUrl}/v1/auth/token-login`, {
  method: 'POST',
  headers: { 'Content-Type': 'application/json' },
  body: JSON.stringify({ devLogin: 'gnoviawan', devUserId: 72639723 })
})
const { sessionToken } = (await loginRes.json()) as { sessionToken: string }

function prepareHostDirs(index: number) {
  const hostRoot = join(DEMO_ROOT, `host-${index}`)
  const stateDir = join(hostRoot, 'state', 'termul')
  const homeDir = join(hostRoot, 'home')
  mkdirSync(stateDir, { recursive: true })
  mkdirSync(homeDir, { recursive: true })
  return { hostRoot, stateDir, homeDir }
}

function runConnectCli(index: number, args: string[]) {
  const dirs = prepareHostDirs(index)
  const res = spawnSync(TROUPE_SERVER_BIN, ['connect', ...args, '--state-dir', dirs.stateDir], {
    env: {
      ...process.env,
      HOME: dirs.homeDir,
      XDG_STATE_HOME: join(dirs.hostRoot, 'state')
    },
    encoding: 'utf8'
  })
  if (res.status !== 0) {
    throw new Error(`connect CLI failed (${args.join(' ')}): ${res.stderr || res.stdout}`)
  }
  return { ...dirs, stdout: res.stdout }
}

const host1 = runConnectCli(1, [
  'link',
  '--token',
  sessionToken,
  '--url',
  connectUrl,
  '--name',
  'Home Mac Studio'
])
const host2 = runConnectCli(2, [
  'link',
  '--token',
  sessionToken,
  '--url',
  connectUrl,
  '--name',
  'Cloud Ubuntu VPS',
  '--e2ee-only'
])
runConnectCli(3, [
  'request',
  '--for',
  'gnoviawan',
  '--url',
  connectUrl,
  '--name',
  'Office Mac Mini',
  '--no-wait'
])

const childProcs: ReturnType<typeof spawn>[] = []
const allowedOrigins = [
  `http://localhost:${WEB_PORT}`,
  `http://127.0.0.1:${WEB_PORT}`,
  `http://localhost:${CONNECT_PORT}`,
  `http://127.0.0.1:${CONNECT_PORT}`
].join(',')

function spawnHostDaemon(dirs: ReturnType<typeof prepareHostDirs>, port: number, label: string) {
  const proc = spawn(
    TROUPE_SERVER_BIN,
    [
      '--host',
      '127.0.0.1',
      '--port',
      String(port),
      '--state-dir',
      dirs.stateDir,
      '--allow-remote-writes',
      '--allowed-origins',
      allowedOrigins
    ],
    {
      env: {
        ...process.env,
        HOME: dirs.homeDir,
        XDG_STATE_HOME: join(dirs.hostRoot, 'state')
      },
      stdio: ['ignore', 'pipe', 'pipe']
    }
  )
  proc.stderr?.on('data', (chunk: Buffer) => {
    const line = chunk.toString('utf8').trim()
    if (line) console.log(`[${label}] ${line}`)
  })
  childProcs.push(proc)
  return proc
}

spawnHostDaemon(host1, HOST1_PORT, 'Home Mac Studio')
spawnHostDaemon(host2, HOST2_PORT, 'Cloud Ubuntu VPS')

async function waitForHealth(port: number): Promise<void> {
  const deadline = Date.now() + 15_000
  while (Date.now() < deadline) {
    try {
      const r = await fetch(`http://127.0.0.1:${port}/health`)
      if (r.ok) return
    } catch {
      // wait
    }
    await new Promise((r) => setTimeout(r, 150))
  }
  throw new Error(`Host on port ${port} did not become healthy`)
}

await Promise.all([waitForHealth(HOST1_PORT), waitForHealth(HOST2_PORT)])

// Seed `gnoviawan/troupe` on Home Mac Studio so it starts with 1 active project ready!
const seedTokenRes = await fetch(`${connectUrl}/v1/github/repo-token`, {
  method: 'POST',
  headers: {
    Authorization: `Bearer ${sessionToken}`,
    'Content-Type': 'application/json'
  },
  body: JSON.stringify({ repoFullName: 'gnoviawan/troupe' })
})
const seedToken = (await seedTokenRes.json()) as { token: string; expiresAtMs: number }
await fetch(`http://127.0.0.1:${HOST1_PORT}/projects/ensure-repo`, {
  method: 'POST',
  headers: { 'Content-Type': 'application/json' },
  body: JSON.stringify({
    repoFullName: 'gnoviawan/troupe',
    baseBranch: 'dev',
    createWorktree: false,
    ephemeralCloneToken: { token: seedToken.token, expiresAtMs: seedToken.expiresAtMs },
    cloneBaseUrl: gitBaseUrl
  })
})

// 4. Web UI + same-origin reverse-proxy gateway on :5173 -> Home Mac Studio (:4123)
interface ProxyWsData {
  upstreamUrl: string
  upstream?: WebSocket
  queue: Array<string | Uint8Array>
}

const webGateway = Bun.serve<ProxyWsData>({
  port: WEB_PORT,
  hostname: '0.0.0.0',
  async fetch(req, srv) {
    const url = new URL(req.url)
    const upgrade = req.headers.get('upgrade')?.toLowerCase()
    if (upgrade === 'websocket') {
      const upstreamUrl = `ws://127.0.0.1:${HOST1_PORT}${url.pathname}${url.search}`
      const ok = srv.upgrade(req, { data: { upstreamUrl, queue: [] } })
      return ok ? undefined : new Response('WS upgrade failed', { status: 500 })
    }

    if (req.method === 'GET' || req.method === 'HEAD') {
      if (url.pathname === '/' || url.pathname === '/index.html') {
        return new Response(Bun.file(join(DIST_WEB_DIR, 'index.html')))
      }
      const rel = url.pathname.replace(/^\/+/, '')
      if (!rel.includes('..')) {
        const candidate = join(DIST_WEB_DIR, rel)
        if (existsSync(candidate) && statSync(candidate).isFile()) {
          return new Response(Bun.file(candidate))
        }
      }
    }

    const upstreamHttp = `http://127.0.0.1:${HOST1_PORT}${url.pathname}${url.search}`
    const headers = new Headers(req.headers)
    headers.set('host', `127.0.0.1:${HOST1_PORT}`)
    const body = req.method === 'GET' || req.method === 'HEAD' ? undefined : await req.arrayBuffer()
    return fetch(upstreamHttp, {
      method: req.method,
      headers,
      body,
      redirect: 'manual'
    })
  },
  websocket: {
    open(clientWs) {
      const upstream = new WebSocket(clientWs.data.upstreamUrl)
      upstream.binaryType = 'arraybuffer'
      clientWs.data.upstream = upstream

      upstream.onopen = () => {
        for (const item of clientWs.data.queue) {
          upstream.send(item)
        }
        clientWs.data.queue.length = 0
      }
      upstream.onmessage = (ev) => {
        if (typeof ev.data === 'string') {
          clientWs.send(ev.data)
        } else if (ev.data instanceof ArrayBuffer) {
          clientWs.send(new Uint8Array(ev.data))
        }
      }
      upstream.onclose = () => {
        try {
          clientWs.close()
        } catch {
          // ignore
        }
      }
      upstream.onerror = () => {
        try {
          clientWs.close()
        } catch {
          // ignore
        }
      }
    },
    message(clientWs, msg) {
      const payload =
        typeof msg === 'string' ? msg : new Uint8Array(msg.buffer, msg.byteOffset, msg.byteLength)
      const upstream = clientWs.data.upstream
      if (upstream && upstream.readyState === WebSocket.OPEN) {
        upstream.send(payload)
      } else {
        clientWs.data.queue.push(payload)
      }
    },
    close(clientWs) {
      try {
        clientWs.data.upstream?.close()
      } catch {
        // ignore
      }
    }
  }
})

const fleet = (await (
  await fetch(`${connectUrl}/v1/fleet`, {
    headers: { Authorization: `Bearer ${sessionToken}` }
  })
).json()) as {
  pendingRequests: Array<{ displayName: string; code: string }>
}
const pendingInfo = fleet.pendingRequests[0]

console.log('\n============================================================')
console.log('Troupe Connect Live End-to-End Stack is READY!')
console.log(`  App Web Preview : http://localhost:${WEB_PORT}`)
console.log(`  Connect Relay   : http://localhost:${CONNECT_PORT}`)
console.log(`  Host 1 (Mac)    : http://127.0.0.1:${HOST1_PORT} (Home Mac Studio)`)
console.log(`  Host 2 (VPS)    : http://127.0.0.1:${HOST2_PORT} (Cloud Ubuntu VPS - E2EE Only)`)
if (pendingInfo) {
  console.log(`  Pending Server  : ${pendingInfo.displayName} (6-digit code: ${pendingInfo.code})`)
}
console.log('============================================================\n')

const shutdown = () => {
  webGateway.stop(true)
  connectServer.stop()
  gitServer.stop(true)
  for (const p of childProcs) {
    try {
      p.kill('SIGTERM')
    } catch {
      // ignore
    }
  }
  process.exit(0)
}
process.on('SIGINT', shutdown)
process.on('SIGTERM', shutdown)
