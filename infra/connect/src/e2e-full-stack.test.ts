import { afterAll, beforeAll, describe, expect, it } from 'bun:test'
import { spawn, spawnSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import {
  createDpopHeader,
  fromBase64Url,
  generateP256KeyPair,
  signHmacSha256Hex,
  signP256Transcript,
  toBase64Url
} from './crypto'
import { type RunningConnectServer, startConnectServer } from './server'

const REPO_ROOT = resolve(import.meta.dir, '../../..')
const TROUPE_SERVER_BIN = resolve(REPO_ROOT, 'src-tauri/target/debug/troupe-server')

/**
 * Creates a real bare Git repository served over HTTP (via `git update-server-info`)
 * that enforces single-repo `x-access-token:<ephemeral_token>` HTTP Basic auth.
 */
function createAuthenticatedGitHttpServer(rootDir: string) {
  const workDir = join(rootDir, 'seed-work')
  const bareRoot = join(rootDir, 'bare-repos')
  mkdirSync(workDir, { recursive: true })
  mkdirSync(join(bareRoot, 'octocat'), { recursive: true })

  const runGit = (cwd: string, args: string[]) => {
    const res = spawnSync('git', args, {
      cwd,
      env: {
        ...process.env,
        GIT_AUTHOR_NAME: 'Troupe E2E',
        GIT_AUTHOR_EMAIL: 'e2e@usetroupe.dev',
        GIT_COMMITTER_NAME: 'Troupe E2E',
        GIT_COMMITTER_EMAIL: 'e2e@usetroupe.dev'
      },
      encoding: 'utf8'
    })
    if (res.status !== 0) {
      throw new Error(`git ${args.join(' ')} failed: ${res.stderr}`)
    }
  }

  runGit(workDir, ['init', '-b', 'main'])
  writeFileSync(join(workDir, 'README.md'), '# Hello from Troupe Connect E2E\n')
  runGit(workDir, ['add', 'README.md'])
  runGit(workDir, ['commit', '-m', 'Initial commit'])

  const bareRepoPath = join(bareRoot, 'octocat', 'hello-world.git')
  runGit(rootDir, ['clone', '--bare', workDir, bareRepoPath])
  runGit(bareRepoPath, ['update-server-info'])

  const validTokens = new Map<string, string>() // token -> repoFullName ("octocat/hello-world")
  let authorizedFetchCount = 0

  const server = Bun.serve({
    port: 0,
    hostname: '127.0.0.1',
    fetch(req) {
      const url = new URL(req.url)
      const match = url.pathname.match(/^\/([^/]+\/[^/]+?)(?:\.git)?\/(.*)$/)
      if (!match) return new Response('Not found', { status: 404 })
      const repoSlug = match[1]!.toLowerCase()
      const relFile = match[2]!
      if (relFile.includes('..')) return new Response('Forbidden', { status: 403 })

      const authHeader = req.headers.get('authorization') ?? ''
      if (!authHeader.startsWith('Basic ')) {
        return new Response('Git auth required', {
          status: 401,
          headers: { 'WWW-Authenticate': 'Basic realm="Git"' }
        })
      }
      const decoded = Buffer.from(authHeader.slice('Basic '.length).trim(), 'base64').toString(
        'utf8'
      )
      const colon = decoded.indexOf(':')
      const token = colon >= 0 ? decoded.slice(colon + 1) : ''
      const allowedRepo = validTokens.get(token)
      if (!allowedRepo || allowedRepo.toLowerCase() !== repoSlug) {
        return new Response('Invalid or wrong-repo ephemeral token', { status: 403 })
      }
      authorizedFetchCount += 1

      const diskPath = join(bareRoot, `${repoSlug}.git`, relFile)
      if (!existsSync(diskPath)) return new Response('Not found', { status: 404 })
      return new Response(Bun.file(diskPath))
    }
  })

  return {
    url: `http://127.0.0.1:${server.port}`,
    registerEphemeralToken(token: string, repoFullName: string) {
      validTokens.set(token, repoFullName)
    },
    getAuthorizedFetchCount() {
      return authorizedFetchCount
    },
    stop() {
      server.stop(true)
    }
  }
}

async function waitForCondition(
  fn: () => boolean | Promise<boolean>,
  timeoutMs = 15_000
): Promise<void> {
  const deadline = Date.now() + timeoutMs
  while (Date.now() < deadline) {
    if (await fn()) return
    await new Promise((r) => setTimeout(r, 120))
  }
  throw new Error(`Timed out after ${timeoutMs}ms waiting for condition`)
}

function makeAesNonce(direction: number, seq: number): Uint8Array<ArrayBuffer> {
  const nonce = new Uint8Array(new ArrayBuffer(12))
  nonce[0] = direction
  const view = new DataView(nonce.buffer)
  view.setUint32(4, 0, false)
  view.setUint32(8, seq >>> 0, false)
  return nonce
}

describe('Troupe Connect Full-Stack E2E (real troupe-server + blind E2EE relay + HTTP Git)', () => {
  const hasServerBin = existsSync(TROUPE_SERVER_BIN)
  let scratchDir = ''
  let gitServer: ReturnType<typeof createAuthenticatedGitHttpServer> | null = null
  let connectServer: RunningConnectServer | null = null
  const childProcs: ReturnType<typeof spawn>[] = []

  beforeAll(async () => {
    if (!hasServerBin) return
    scratchDir = mkdtempSync(join(tmpdir(), 'troupe-connect-e2e-'))
    gitServer = createAuthenticatedGitHttpServer(scratchDir)

    connectServer = await startConnectServer({
      port: 0,
      hostname: '127.0.0.1',
      config: {
        connectPublicUrl: '',
        appPublicUrl: 'http://127.0.0.1:5173',
        defaultMaxHosts: 3,
        proMaxHosts: 15,
        teamMaxHosts: 50,
        enableDevAuth: true,
        billingWebhookSecret: 'whsec_e2e_polar_secret',
        devRepos: [
          {
            fullName: 'octocat/hello-world',
            defaultBranch: 'main',
            isPrivate: true,
            description: 'Private repo cloned via 1h ephemeral token',
            cloneBaseUrl: gitServer.url
          }
        ]
      }
    })
  })

  afterAll(() => {
    for (const proc of childProcs) {
      try {
        proc.kill('SIGTERM')
      } catch {
        // ignore
      }
    }
    connectServer?.stop()
    gitServer?.stop()
    if (scratchDir && existsSync(scratchDir)) {
      rmSync(scratchDir, { recursive: true, force: true })
    }
  })

  it('enforces 3-host Free cap, upgrades via billing webhook, approves 6-digit headless CLI, and auto-clones over blind E2EE relay', async () => {
    if (!hasServerBin || !connectServer || !gitServer) {
      console.warn(`Skipping binary E2E: ${TROUPE_SERVER_BIN} not built`)
      return
    }

    // 1. Sign in user via Connect token-login -> Free plan (maxHosts = 3)
    const loginRes = await fetch(`${connectServer.url}/v1/auth/token-login`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ devLogin: 'gnoviawan', devUserId: 72639723 })
    })
    expect(loginRes.status).toBe(200)
    const loginJson = (await loginRes.json()) as {
      sessionToken: string
      user: { githubUserId: number; githubLogin: string }
      entitlement: { plan: string; maxHosts: number }
    }
    expect(loginJson.entitlement.plan).toBe('free')
    expect(loginJson.entitlement.maxHosts).toBe(3)
    const sessionToken = loginJson.sessionToken

    // Helper to run `troupe-server connect ...` CLI against an isolated host dir
    const runConnectCli = (hostIndex: number, args: string[]) => {
      const hostRoot = join(scratchDir, `host-${hostIndex}`)
      const stateDir = join(hostRoot, 'state', 'termul')
      const homeDir = join(hostRoot, 'home')
      mkdirSync(stateDir, { recursive: true })
      mkdirSync(homeDir, { recursive: true })
      const res = spawnSync(TROUPE_SERVER_BIN, ['connect', ...args, '--state-dir', stateDir], {
        env: {
          ...process.env,
          HOME: homeDir,
          XDG_STATE_HOME: join(hostRoot, 'state')
        },
        encoding: 'utf8'
      })
      return { res, hostRoot, stateDir, homeDir }
    }

    // 2. Link 3 real hosts -> all 3 succeed on Free plan
    const h1 = runConnectCli(1, [
      'link',
      '--token',
      sessionToken,
      '--url',
      connectServer.url,
      '--name',
      'Home Mac Studio',
      '--e2ee-only'
    ])
    expect(h1.res.status).toBe(0)

    const h2 = runConnectCli(2, [
      'link',
      '--token',
      sessionToken,
      '--url',
      connectServer.url,
      '--name',
      'Cloud Ubuntu VPS'
    ])
    expect(h2.res.status).toBe(0)

    // 3rd host via 6-digit headless `troupe-server connect request --for gnoviawan` (polling background process)!
    // Let's also verify `--no-wait` prints the 6-digit code and registers a pending request on `/v1/fleet`.
    const h3Req = runConnectCli(3, [
      'request',
      '--for',
      'gnoviawan',
      '--url',
      connectServer.url,
      '--name',
      'Office Mac Mini',
      '--no-wait'
    ])
    expect(h3Req.res.status).toBe(0)

    const fleetBeforeApprove = (await (
      await fetch(`${connectServer.url}/v1/fleet`, {
        headers: { Authorization: `Bearer ${sessionToken}` }
      })
    ).json()) as {
      hosts: Array<{ hostId: string; displayName: string; publicSpki: string }>
      pendingRequests: Array<{ requestId: string; code: string; displayName: string }>
    }
    expect(fleetBeforeApprove.hosts).toHaveLength(2)
    expect(fleetBeforeApprove.pendingRequests).toHaveLength(1)

    const pending = fleetBeforeApprove.pendingRequests[0]!
    expect(pending.displayName).toBe('Office Mac Mini')
    const approveRes = await fetch(
      `${connectServer.url}/v1/host-requests/${pending.requestId}/approve`,
      {
        method: 'POST',
        headers: {
          Authorization: `Bearer ${sessionToken}`,
          'Content-Type': 'application/json'
        },
        body: JSON.stringify({ code: pending.code })
      }
    )
    expect(approveRes.status).toBe(200)

    // 3. 4th computer on Free plan MUST be rejected with HOST_LIMIT_EXCEEDED!
    const h4Blocked = runConnectCli(4, [
      'link',
      '--token',
      sessionToken,
      '--url',
      connectServer.url,
      '--name',
      'Fourth Laptop'
    ])
    expect(h4Blocked.res.status).not.toBe(0)
    expect(`${h4Blocked.res.stdout}\n${h4Blocked.res.stderr}`).toContain('3')

    // 4. Upgrade account to Pro (15 computers) via HMAC-verified billing webhook -> 4th computer now succeeds!
    const webhookBody = JSON.stringify({
      githubUserId: loginJson.user.githubUserId,
      plan: 'pro'
    })
    const webhookSig = await signHmacSha256Hex('whsec_e2e_polar_secret', webhookBody)
    const webhookRes = await fetch(`${connectServer.url}/v1/webhooks/billing`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        'X-Billing-Signature': webhookSig
      },
      body: webhookBody
    })
    expect(webhookRes.status).toBe(200)

    const h4Allowed = runConnectCli(4, [
      'link',
      '--token',
      sessionToken,
      '--url',
      connectServer.url,
      '--name',
      'Fourth Laptop'
    ])
    expect(h4Allowed.res.status).toBe(0)

    // 5. Boot real `troupe-server` daemon for Host 1 (`Home Mac Studio`) and wait for its outbound E2EE relay tunnel!
    const h1StatusJson = JSON.parse(runConnectCli(1, ['status', '--json']).res.stdout.trim()) as {
      hostId: string
      displayName: string
    }
    const host1Id = h1StatusJson.hostId
    expect(host1Id.length).toBeGreaterThan(8)

    const probePortSrv = Bun.serve({
      port: 0,
      hostname: '127.0.0.1',
      fetch: () => new Response('')
    })
    const host1Port = probePortSrv.port!
    probePortSrv.stop(true)

    const daemon = spawn(
      TROUPE_SERVER_BIN,
      ['--host', '127.0.0.1', '--port', String(host1Port), '--allow-remote-writes'],
      {
        env: {
          ...process.env,
          HOME: h1.homeDir,
          XDG_STATE_HOME: join(h1.hostRoot, 'state')
        },
        stdio: ['ignore', 'pipe', 'pipe']
      }
    )
    childProcs.push(daemon)

    await waitForCondition(() => connectServer!.runtime.relayHub.isHostConnected(host1Id), 15_000)

    // Attach wire-tap on RelayRoomHub to prove ZERO plaintext crosses the relay!
    const wireTappedFrames: string[] = []
    connectServer.runtime.relayHub.room(host1Id).onWireTap = (raw) => {
      wireTappedFrames.push(raw)
    }

    // Look up Host 1's pinned publicSpki from /v1/fleet
    const fleetNow = (await (
      await fetch(`${connectServer.url}/v1/fleet`, {
        headers: { Authorization: `Bearer ${sessionToken}` }
      })
    ).json()) as {
      hosts: Array<{
        hostId: string
        publicSpki: string
        online: boolean
        relayConnected: boolean
      }>
    }
    const host1Fleet = fleetNow.hosts.find((h) => h.hostId === host1Id)!
    expect(host1Fleet.online).toBe(true)
    expect(host1Fleet.relayConnected).toBe(true)

    // 6. Mint DPoP-bound `connectGrant` for a browser device keypair
    const deviceKeys = await generateP256KeyPair()
    const dpopHeader = await createDpopHeader(deviceKeys.privatePkcs8, {
      jti: crypto.randomUUID(),
      htm: 'POST',
      htu: '/v1/grants',
      iat: Date.now(),
      publicSpki: deviceKeys.publicSpki
    })
    const grantRes = await fetch(`${connectServer.url}/v1/grants`, {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${sessionToken}`,
        'Content-Type': 'application/json',
        'X-Troupe-Dpop': dpopHeader
      },
      body: JSON.stringify({ hostId: host1Id })
    })
    expect(grantRes.status).toBe(200)
    const { connectGrant } = (await grantRes.json()) as { connectGrant: string }
    expect(connectGrant.includes('.')).toBe(true)

    // 7. Mint 1-hour single-repo ephemeral GitHub clone token for `octocat/hello-world`
    const repoTokRes = await fetch(`${connectServer.url}/v1/github/repo-token`, {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${sessionToken}`,
        'Content-Type': 'application/json'
      },
      body: JSON.stringify({ repoFullName: 'octocat/hello-world' })
    })
    expect(repoTokRes.status).toBe(200)
    const mintedToken = (await repoTokRes.json()) as {
      token: string
      expiresAtMs: number
      cloneBaseUrl?: string
    }
    expect(mintedToken.token.startsWith('ghs_dev_hello-world_')).toBe(true)
    expect(mintedToken.cloneBaseUrl).toBe(gitServer.url)
    gitServer.registerEphemeralToken(mintedToken.token, 'octocat/hello-world')

    // 8. Connect browser client OVER BLIND E2EE RELAY (`ws://.../v1/relay/<host1Id>/ws`),
    //    complete P-256 ECDH + ECDSA handshake, authenticate with `connectGrant`, and run
    //    `projects.ensure_repo` (`createWorktree: true`)!
    const relayWsUrl = `${connectServer.url.replace(/^http/, 'ws')}/v1/relay/${encodeURIComponent(host1Id)}/ws`
    const ensureReply = await new Promise<{
      projectId: string
      projectPath: string
      cloned: boolean
      worktreePath?: string | null
      worktreeBranch?: string | null
    }>((resolvePromise, rejectPromise) => {
      const ws = new WebSocket(relayWsUrl)
      let c2hKey: CryptoKey | null = null
      let h2cKey: CryptoKey | null = null
      let sendSeq = 0
      let recvSeq = 0
      let handshakeDone = false

      const sendEncrypted = async (obj: unknown) => {
        const pt = new TextEncoder().encode(JSON.stringify(obj))
        const ct = await crypto.subtle.encrypt(
          { name: 'AES-GCM', iv: makeAesNonce(1, sendSeq) },
          c2hKey!,
          pt
        )
        const frame = JSON.stringify({
          type: 'e2ee_msg',
          seq: sendSeq++,
          ct: toBase64Url(new Uint8Array(ct))
        })
        ws.send(frame)
      }

      ws.onerror = (e) => rejectPromise(new Error(`Relay WS error: ${String(e)}`))
      ws.onmessage = async (ev) => {
        try {
          const raw = typeof ev.data === 'string' ? ev.data : new TextDecoder().decode(ev.data)
          if (!handshakeDone) {
            handshakeDone = true
            const hello = JSON.parse(raw) as {
              type: string
              hostId: string
              channelId: string
              hostPublicSpki: string
              ephemeralSpki: string
              signature: string
            }
            expect(hello.type).toBe('e2ee_hello')
            expect(hello.hostPublicSpki).toBe(host1Fleet.publicSpki)

            const hostVerifyKey = await crypto.subtle.importKey(
              'spki',
              fromBase64Url(host1Fleet.publicSpki) as Uint8Array<ArrayBuffer>,
              { name: 'ECDSA', namedCurve: 'P-256' },
              false,
              ['verify']
            )
            const verified = await crypto.subtle.verify(
              { name: 'ECDSA', hash: 'SHA-256' },
              hostVerifyKey,
              fromBase64Url(hello.signature) as Uint8Array<ArrayBuffer>,
              new TextEncoder().encode(
                `troupe-e2ee-v1\n${hello.hostId}\n${hello.channelId}\n${hello.ephemeralSpki}`
              )
            )
            expect(verified).toBe(true)

            const hostEph = await crypto.subtle.importKey(
              'spki',
              fromBase64Url(hello.ephemeralSpki) as Uint8Array<ArrayBuffer>,
              { name: 'ECDH', namedCurve: 'P-256' },
              false,
              []
            )
            const clientEph = await crypto.subtle.generateKey(
              { name: 'ECDH', namedCurve: 'P-256' },
              true,
              ['deriveBits']
            )
            const clientSpki = toBase64Url(
              new Uint8Array(await crypto.subtle.exportKey('spki', clientEph.publicKey))
            )
            const sharedBits = await crypto.subtle.deriveBits(
              { name: 'ECDH', public: hostEph },
              clientEph.privateKey,
              256
            )
            const hkdf = await crypto.subtle.importKey('raw', sharedBits, 'HKDF', false, [
              'deriveKey'
            ])
            const salt = new TextEncoder().encode(hello.channelId)
            c2hKey = await crypto.subtle.deriveKey(
              {
                name: 'HKDF',
                hash: 'SHA-256',
                salt,
                info: new TextEncoder().encode('troupe-e2ee-c2h-v1')
              },
              hkdf,
              { name: 'AES-GCM', length: 256 },
              false,
              ['encrypt']
            )
            h2cKey = await crypto.subtle.deriveKey(
              {
                name: 'HKDF',
                hash: 'SHA-256',
                salt,
                info: new TextEncoder().encode('troupe-e2ee-h2c-v1')
              },
              hkdf,
              { name: 'AES-GCM', length: 256 },
              false,
              ['decrypt']
            )
            ws.send(JSON.stringify({ type: 'e2ee_client', ephemeralSpki: clientSpki }))
            return
          }

          const enc = JSON.parse(raw) as { type: string; seq: number; ct: string }
          expect(enc.type).toBe('e2ee_msg')
          expect(enc.seq).toBe(recvSeq)
          const ptBuf = await crypto.subtle.decrypt(
            { name: 'AES-GCM', iv: makeAesNonce(2, recvSeq++) },
            h2cKey!,
            fromBase64Url(enc.ct) as Uint8Array<ArrayBuffer>
          )
          const msg = JSON.parse(new TextDecoder().decode(ptBuf)) as Record<string, unknown>

          // Unwrap batched or single `authChallenge`
          const events =
            msg.type === 'events' && Array.isArray(msg.events)
              ? (msg.events as Array<Record<string, unknown>>)
              : [msg]
          for (const evItem of events) {
            if (evItem.type === 'authChallenge') {
              const ch = evItem.payload as {
                hostId: string
                carrier: string
                nonce: string
              }
              const grantHash = toBase64Url(
                new Uint8Array(
                  await crypto.subtle.digest('SHA-256', new TextEncoder().encode(connectGrant))
                )
              )
              const spkiHash = toBase64Url(
                new Uint8Array(
                  await crypto.subtle.digest(
                    'SHA-256',
                    new TextEncoder().encode(deviceKeys.publicSpki)
                  )
                )
              )
              const authTranscript = `troupe-auth-v2\n${ch.hostId}\n${ch.carrier}\n${ch.nonce}\n${grantHash}\n${spkiHash}`
              const authSig = await signP256Transcript(deviceKeys.privatePkcs8, authTranscript)

              await sendEncrypted({
                id: 'auth-1',
                type: 'authenticate',
                payload: {
                  version: 2,
                  publicSpki: deviceKeys.publicSpki,
                  signature: authSig,
                  connectGrant,
                  name: 'E2E Browser',
                  platform: 'web',
                  protocolVersion: 7,
                  deviceId: 'dev-e2e-1',
                  clientInstanceId: 'inst-e2e-1'
                }
              })
            }
          }

          if (msg.id === 'auth-1') {
            if (!msg.ok) {
              rejectPromise(new Error(`authenticate failed: ${JSON.stringify(msg)}`))
              ws.close()
              return
            }
            // Authenticated via connectGrant! Now dispatch `projects.ensure_repo` with ephemeral clone token!
            await sendEncrypted({
              id: 'ensure-1',
              type: 'projects.ensure_repo',
              payload: {
                repoFullName: 'octocat/hello-world',
                baseBranch: 'main',
                createWorktree: true,
                ephemeralCloneToken: {
                  token: mintedToken.token,
                  expiresAtMs: mintedToken.expiresAtMs
                },
                cloneBaseUrl: gitServer!.url
              }
            })
          } else if (msg.id === 'ensure-1') {
            if (!msg.ok) {
              rejectPromise(new Error(`ensure_repo failed: ${JSON.stringify(msg)}`))
              ws.close()
              return
            }
            ws.close()
            resolvePromise(
              msg.payload as {
                projectId: string
                projectPath: string
                cloned: boolean
                worktreePath?: string | null
                worktreeBranch?: string | null
              }
            )
          }
        } catch (err) {
          rejectPromise(err)
        }
      }
    })

    // 9. Verify real disk clone + real isolated worktree + ZERO token persistence + ZERO plaintext on relay wire!
    expect(ensureReply.cloned).toBe(true)
    expect(ensureReply.projectPath).toContain(join('Troupe', 'octocat', 'hello-world'))
    expect(existsSync(join(ensureReply.projectPath, 'README.md'))).toBe(true)
    expect(ensureReply.worktreePath).toBeTruthy()
    expect(existsSync(join(ensureReply.worktreePath!, 'README.md'))).toBe(true)
    expect(gitServer.getAuthorizedFetchCount()).toBeGreaterThan(0)

    const gitConfigText = readFileSync(join(ensureReply.projectPath, '.git', 'config'), 'utf8')
    expect(gitConfigText).not.toContain(mintedToken.token)
    expect(gitConfigText).not.toContain('ghs_dev_')
    expect(gitConfigText).not.toContain('x-access-token')

    // Every frame observed on the relay hub MUST have zero application plaintext!
    expect(wireTappedFrames.length).toBeGreaterThan(4)
    const combinedRelayWire = wireTappedFrames.join('\n')
    expect(combinedRelayWire).not.toContain(mintedToken.token)
    expect(combinedRelayWire).not.toContain('projects.ensure_repo')
    expect(combinedRelayWire).not.toContain('octocat/hello-world')
    expect(combinedRelayWire).not.toContain(connectGrant)
  }, 45_000)
})
