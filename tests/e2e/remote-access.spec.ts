import type { ChildProcess } from 'node:child_process'
import { spawn } from 'node:child_process'
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { createServer, request as httpRequest, type Server } from 'node:http'
import type { Socket } from 'node:net'
import { createServer as createNetServer, connect as netConnect } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'
import { expect, test } from 'playwright/test'
import { WebSocket as WsSocketCtor } from 'ws'
import { WS_PROTOCOL_VERSION } from '../../src/shared/types/web-protocol.types'
import { E2E_TOKEN, serverBinaryName, waitForHealth } from './helpers'
import { resolveServerBinary, seededServerArgs } from './seeded-server-args'
import { launchOnPort, StartupExit } from './taken-port'

/**
 * Remote access (#2380) end-to-end proof against spawned `troupe-server`s.
 *
 * Every test here owns its server process(es): the remote-access policy is a
 * process-wide startup pin (`TROUPE_REMOTE_POLICY`) and the restart scenario
 * kills the host, so the shared seeded server from global-setup cannot serve
 * them. Remote clients are real protocol clients — a loopback peer that
 * presents `x-forwarded-for` is classified remote by
 * `capabilities::names_a_proxy`, which is also how the policy-off gate is
 * exercised without a second host.
 *
 * The signed-device handshake mirrors `src/renderer/lib/device-credential.ts`:
 * wait for `authChallenge`, then sign
 * `troupe-auth-v2\n<hostId>\n<carrier>\n<nonce>\n<b64url(sha256(secret))>\n<b64url(sha256(publicSpki))>`
 * with the device's fresh P-256 key.
 */

const REPO_ROOT = fileURLToPath(new URL('../..', import.meta.url))
const SERVER_BINARY = resolveServerBinary(REPO_ROOT, serverBinaryName())
const XFF_IP = '198.51.100.23'

type Policy = 'allow' | 'view-only' | 'off'

type Frame = {
  id?: string
  type?: string
  ok?: boolean
  payload?: Record<string, any>
  err?: { code?: string; message?: string }
} & Record<string, any>

/** One `/ws` connection: frames buffered, requests correlated by id. */
class WsClient {
  readonly closed: Promise<{ code: number; reason: string }>
  private readonly socket: InstanceType<typeof WsSocketCtor>
  private readonly frames: Frame[] = []
  private readonly waiters = new Set<{
    pred: (frame: Frame) => boolean
    resolve: (frame: Frame) => void
    timer: NodeJS.Timeout
  }>()
  private nextId = 0

  private constructor(socket: InstanceType<typeof WsSocketCtor>) {
    this.socket = socket
    // A later socket error must not surface as an unhandled 'error' event;
    // assertions observe the close code / reply errors instead.
    socket.on('error', () => {})
    this.closed = new Promise((resolve) => {
      socket.once('close', (code, reason) => resolve({ code, reason: reason.toString() }))
    })
    socket.on('message', (data: unknown) => {
      let frame: Frame
      try {
        frame = JSON.parse(String(data)) as Frame
      } catch {
        return
      }
      // The writer coalesces back-to-back pushed events into one
      // `{"type":"events","events":[…]}` frame — fan each one out so
      // `authChallenge`/`device.revoked`/`watch` waiters see them
      // individually (auth_required + authChallenge ride the same frame).
      if (frame.type === 'events' && Array.isArray(frame.events)) {
        for (const event of frame.events as Frame[]) this.dispatch(event)
        return
      }
      this.dispatch(frame)
    })
  }

  static async open(wsBase: string): Promise<WsClient> {
    const socket: InstanceType<typeof WsSocketCtor> = new WsSocketCtor(`${wsBase}/ws`)
    const client = new WsClient(socket)
    await new Promise<void>((resolve, reject) => {
      socket.once('open', () => resolve())
      socket.once('error', reject)
    })
    return client
  }

  /** Route one inbound frame to the first matching waiter, else buffer it. */
  private dispatch(frame: Frame): void {
    for (const waiter of [...this.waiters]) {
      if (waiter.pred(frame)) {
        this.waiters.delete(waiter)
        clearTimeout(waiter.timer)
        waiter.resolve(frame)
        return
      }
    }
    this.frames.push(frame)
  }

  /** Every buffered frame no waiter claimed — used to prove a socket saw no pushed data. */
  drainFrames(): Frame[] {
    return this.frames.splice(0, this.frames.length)
  }

  /** First buffered-or-future frame matching `pred` (a frame goes to one waiter). */
  waitFrame(pred: (frame: Frame) => boolean, timeoutMs = 15_000): Promise<Frame> {
    const index = this.frames.findIndex(pred)
    if (index >= 0) return Promise.resolve(this.frames.splice(index, 1)[0])
    return new Promise<Frame>((resolve, reject) => {
      const timer = setTimeout(() => {
        this.waiters.delete(waiter)
        reject(new Error('timed out waiting for a /ws frame'))
      }, timeoutMs)
      const waiter = { pred, resolve, timer }
      this.waiters.add(waiter)
    })
  }

  /** A server-pushed event frame by `type` (`authChallenge`, `device.revoked`, …). */
  waitForEvent(type: string, timeoutMs = 15_000): Promise<Frame> {
    return this.waitFrame((frame) => frame.type === type && frame.ok === undefined, timeoutMs)
  }

  /** Send one request and resolve with its payload; rejects with `.code` on refusal. */
  request(
    type: string,
    payload: Record<string, unknown>,
    timeoutMs = 15_000
  ): Promise<Record<string, any>> {
    const id = `req-${++this.nextId}`
    const reply = this.waitFrame((frame) => frame.id === id && frame.ok !== undefined, timeoutMs)
    this.socket.send(JSON.stringify({ id, type, payload }))
    return reply.then((frame) => {
      if (frame.ok) return frame.payload ?? {}
      const error = new Error(frame.err?.message ?? frame.err?.code ?? `${type} refused`)
      ;(error as Error & { code?: string }).code = frame.err?.code
      throw error
    })
  }

  /** `authenticate` is just a request; the reply payload is its auth result. */
  authenticate(payload: Record<string, unknown>): Promise<Record<string, any>> {
    return this.request('authenticate', payload, 20_000)
  }

  close(): void {
    this.socket.close()
  }

  terminate(): void {
    this.socket.terminate()
  }
}

/* ---- device-side signed handshake (mirrors lib/device-credential.ts) ---- */

interface DeviceKey {
  privateKey: CryptoKey
  publicSpki: string
}

function b64url(bytes: ArrayBuffer | Uint8Array): string {
  const view = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes)
  return Buffer.from(view)
    .toString('base64')
    .replaceAll('+', '-')
    .replaceAll('/', '_')
    .replaceAll('=', '')
}

async function deviceDigest(value: string): Promise<string> {
  return b64url(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(value)))
}

async function generateDeviceKey(): Promise<DeviceKey> {
  const pair = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, [
    'sign',
    'verify'
  ])
  return {
    privateKey: pair.privateKey,
    publicSpki: b64url(await crypto.subtle.exportKey('spki', pair.publicKey))
  }
}

async function signDeviceChallenge(
  key: DeviceKey,
  challenge: { hostId: string; carrier: string; nonce: string },
  secret: string
): Promise<string> {
  const transcript = [
    challenge.carrier === 'http' ? 'troupe-http-auth-v1' : 'troupe-auth-v2',
    challenge.hostId,
    challenge.carrier,
    challenge.nonce,
    await deviceDigest(secret),
    await deviceDigest(key.publicSpki)
  ].join('\n')
  const signature = await crypto.subtle.sign(
    { name: 'ECDSA', hash: 'SHA-256' },
    key.privateKey,
    new TextEncoder().encode(transcript)
  )
  if (signature.byteLength !== 64) throw new Error('Invalid device signature length')
  return b64url(signature)
}

/** A paired device: its key, the host-assigned id, and its credential. */
interface PairedDevice {
  key: DeviceKey
  deviceId: string
  credential: string
  authReply: Record<string, any>
}

/**
 * Run the full signed-device authenticate on a fresh socket: wait for the
 * `authChallenge`, sign it with `key`, and send `authenticate` carrying exactly
 * one secret field (`pairingCode`, `credential` or `token` — the host refuses
 * anything else). Returns the `DeviceAuthenticateReply` payload.
 */
async function authenticateDevice(
  socket: WsClient,
  key: DeviceKey,
  secret: { pairingCode?: string; credential?: string; token?: string },
  clientInstanceId: string,
  deviceId?: string
): Promise<Record<string, any>> {
  const challenge = await socket.waitForEvent('authChallenge', 10_000)
  const { hostId, carrier, nonce } = challenge.payload as {
    hostId: string
    carrier: string
    nonce: string
  }
  const signature = await signDeviceChallenge(
    key,
    { hostId, carrier, nonce },
    Object.values(secret)[0] as string
  )
  const auth: Record<string, unknown> = {
    version: 2,
    protocolVersion: WS_PROTOCOL_VERSION,
    clientInstanceId,
    publicSpki: key.publicSpki,
    signature,
    name: clientInstanceId,
    platform: 'e2e',
    ...secret
  }
  if (deviceId) auth.deviceId = deviceId
  return socket.authenticate(auth)
}

/** Pair a fresh device key through `pairingCode`; returns the enrolled device. */
async function pairDevice(
  server: RemoteHost,
  pairingCode: string,
  name: string
): Promise<{ device: PairedDevice; socket: WsClient }> {
  const key = await generateDeviceKey()
  const socket = await WsClient.open(server.wsBase)
  const reply = await authenticateDevice(socket, key, { pairingCode }, name)
  expect(reply?.device?.approval).toBeDefined()
  return {
    device: {
      key,
      deviceId: reply?.device?.id as string,
      credential: (reply?.credential as string | undefined) ?? '',
      authReply: reply
    },
    socket
  }
}

/* ---- spawned troupe-server ---- */

class RemoteHost {
  private child: ChildProcess | null = null
  private boundPort = 0

  private constructor(
    readonly stateDir: string,
    private readonly binary: string
  ) {}

  /** Chosen by the first launch; a restart keeps it, as clients come back to it. */
  get port(): number {
    return this.boundPort
  }

  get baseUrl(): string {
    return `http://127.0.0.1:${this.port}`
  }

  get wsBase(): string {
    return `ws://127.0.0.1:${this.port}`
  }

  static async start(opts: {
    policy: Policy
    requireApproval?: boolean
    projects?: { id: string; name: string; path: string; color: string }[]
  }): Promise<RemoteHost> {
    const stateDir = await mkdtemp(join(tmpdir(), 'termul-remote-e2e-'))
    // An existing host's registry, so the server keeps this choice: a new
    // install would ask before a new device joins.
    const remoteDir = join(stateDir, 'remote')
    await mkdir(remoteDir, { mode: 0o700 })
    await writeFile(
      join(remoteDir, 'devices.json'),
      JSON.stringify({
        version: 1,
        requireApproval: opts.requireApproval === true,
        hostId: '',
        identityGeneration: 0,
        devices: []
      }),
      { mode: 0o600 }
    )
    if (opts.projects) {
      // Seed via the registry file, not POST /projects: under `off`/
      // `view-only` the write guard refuses even a host-local-proven loopback
      // request (this route never reads the proof header), so a boot-time
      // file is the only reliable seed under those policies.
      await writeFile(
        join(stateDir, 'projects.json'),
        JSON.stringify({
          schemaVersion: 4,
          projects: opts.projects.map((p) => ({ ...p, isArchived: false }))
        })
      )
    }
    const host = new RemoteHost(stateDir, SERVER_BINARY)
    try {
      await launchOnPort(
        async () => {
          host.boundPort = await freePort()
          await host.launch(opts.policy)
        },
        { attempts: 5, waitMs: 0 }
      )
    } catch (error) {
      // A child that missed the readiness deadline is still alive: stop it
      // and drop the state dir — no caller got a host to stop.
      await host.stop()
      throw error
    }
    return host
  }

  /** Spawn the server (or respawn after a kill) on the same port + state dir. */
  async launch(policy: Policy): Promise<void> {
    const child = spawn(
      this.binary,
      seededServerArgs({ port: this.port, stateDir: this.stateDir }),
      {
        stdio: ['ignore', 'pipe', 'pipe'],
        env: {
          ...process.env,
          TERMUL_WEB_AUTH_TOKEN: E2E_TOKEN,
          TROUPE_REMOTE_POLICY: policy,
          RUST_LOG: 'termul_manager_lib=info'
        }
      }
    )
    this.child = child
    child.stderr.pipe(process.stderr)
    const listening = new Promise<void>((resolve, reject) => {
      let output = ''
      const onData = (chunk: unknown) => {
        output += String(chunk)
        if (String(chunk).includes('ACP web server listening')) {
          child.stdout.off('data', onData)
          child.stderr.off('data', onData)
          resolve()
        }
      }
      child.stdout.on('data', onData)
      child.stderr.on('data', onData)
      // Not 'exit': the reason it printed may come after that.
      child.once('close', (code) => reject(new StartupExit(code, output)))
    })
    await Promise.race([
      Promise.all([waitForHealth(this.baseUrl, 20_000), listening]).then(() => undefined),
      sleep(30_000).then(() => {
        throw new Error('troupe-server did not report its bind within 30s')
      })
    ])
  }

  /** SIGTERM → SIGKILL → wait for exit, then start again on the same port/state. */
  async restart(policy: Policy): Promise<void> {
    await killAndWait(this.child)
    this.child = null
    await launchOnPort(() => this.launch(policy), { attempts: 10, waitMs: 500 })
  }

  async stop(): Promise<void> {
    await killAndWait(this.child)
    this.child = null
    await rm(this.stateDir, { recursive: true, force: true }).catch(() => {})
  }
}

async function killAndWait(child: ChildProcess | null, termGraceMs = 3_000): Promise<void> {
  if (!child || child.exitCode !== null || child.signalCode !== null) return
  child.kill('SIGTERM')
  const exited = await Promise.race([
    new Promise<boolean>((resolve) => child.once('exit', () => resolve(true))),
    sleep(termGraceMs).then(() => false)
  ])
  if (!exited && child.exitCode === null && child.signalCode === null) {
    child.kill('SIGKILL')
    await new Promise<void>((resolve) => child.once('exit', () => resolve()))
  }
}

async function freePort(): Promise<number> {
  const server = createNetServer()
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve))
  const { port } = server.address() as { port: number }
  await new Promise<void>((resolve) => server.close(() => resolve()))
  return port
}

/**
 * Owner-only operator socket: a legacy-token authenticate carrying the
 * host-local credential from `<stateDir>/host-local.token` on a direct
 * loopback socket resolves to the `HostLocal` principal (listeners_*,
 * pairing.create, devices.*).
 */
async function operatorSocket(server: RemoteHost): Promise<WsClient> {
  const hostLocalToken = (await readFile(join(server.stateDir, 'host-local.token'), 'utf8')).trim()
  const socket = await WsClient.open(server.wsBase)
  await socket.authenticate({
    token: E2E_TOKEN,
    protocolVersion: WS_PROTOCOL_VERSION,
    deviceId: 'e2e-operator',
    clientInstanceId: 'e2e-operator',
    hostLocalToken
  })
  return socket
}

/** `listeners_set_tunnel` external + `pairing.create`; returns the pairing code. */
async function createPairingCode(
  operator: WsClient,
  access: 'full-control' | 'view-only' = 'full-control'
): Promise<string> {
  await operator.request('listeners_set_tunnel', {
    enabled: true,
    tunnelMode: { mode: 'external', url: 'https://remote-access.e2e.test' }
  })
  const reply = await operator.request('pairing.create', { access })
  const url = reply?.url as string
  const code = new URLSearchParams(new URL(url).hash.slice(1)).get('pair')
  if (!code) throw new Error(`pairing.create reply carried no pairing code: ${url}`)
  return code
}

/* ---- x-forwarded-for reverse proxy (a loopback peer presenting XFF is remote) ---- */

interface XffProxy {
  port: number
  baseUrl: string
  wsBase: string
  close: () => Promise<void>
}

async function startXffProxy(targetPort: number): Promise<XffProxy> {
  const upgraded = new Set<Socket>()
  const proxy: Server = createServer((req, res) => {
    const upstream = httpRequest(
      {
        host: '127.0.0.1',
        port: targetPort,
        path: req.url,
        method: req.method,
        headers: { ...req.headers, 'x-forwarded-for': XFF_IP }
      },
      (up) => {
        res.writeHead(up.statusCode ?? 502, up.headers)
        up.pipe(res)
      }
    )
    upstream.on('error', () => {
      res.writeHead(502)
      res.end()
    })
    req.pipe(upstream)
  })
  proxy.on('upgrade', (req, upgraded_socket, head) => {
    const socket = upgraded_socket as Socket
    const upstream = netConnect(targetPort, '127.0.0.1')
    upgraded.add(socket)
    socket.once('close', () => upgraded.delete(socket))
    upstream.once('connect', () => {
      const lines = [`${req.method} ${req.url} HTTP/1.1`]
      for (let i = 0; i < req.rawHeaders.length; i += 2) {
        lines.push(`${req.rawHeaders[i]}: ${req.rawHeaders[i + 1]}`)
      }
      upstream.write(`${lines.join('\r\n')}\r\nx-forwarded-for: ${XFF_IP}\r\n\r\n`)
      if (head?.length) upstream.write(head)
      socket.pipe(upstream)
      upstream.pipe(socket)
    })
    upstream.on('error', () => socket.destroy())
    socket.on('error', () => upstream.destroy())
  })
  const port = await new Promise<number>((resolve) => {
    proxy.listen(0, '127.0.0.1', () => resolve((proxy.address() as { port: number }).port))
  })
  return {
    port,
    baseUrl: `http://127.0.0.1:${port}`,
    wsBase: `ws://127.0.0.1:${port}`,
    close: async () => {
      for (const socket of upgraded) socket.destroy()
      await new Promise<void>((resolve) => proxy.close(() => resolve()))
    }
  }
}

/* --------------------------------- tests --------------------------------- */

test.describe.configure({ mode: 'serial', timeout: 120_000 })

test('two paired devices: revoking one disconnects only it', async () => {
  const server = await RemoteHost.start({ policy: 'allow' })
  let operator: WsClient | null = null
  try {
    operator = await operatorSocket(server)
    // Two devices pair with the operator's full-control grants.
    const pairingA = await createPairingCode(operator)
    const { device: a, socket: socketA } = await pairDevice(server, pairingA, 'e2e-device-a')
    expect(a.authReply?.device?.approval).toBe('approved')
    expect(a.authReply?.device?.access).toBe('full-control')
    const pairingB = await createPairingCode(operator)
    const { device: b, socket: socketB } = await pairDevice(server, pairingB, 'e2e-device-b')
    expect(b.deviceId).not.toBe(a.deviceId)

    const list = (await operator.request('devices.list', {})) as unknown as {
      id: string
      approval: string
    }[]
    expect(list.some((d) => d.id === a.deviceId && d.approval === 'approved')).toBe(true)
    expect(list.some((d) => d.id === b.deviceId && d.approval === 'approved')).toBe(true)

    // B must observe the management event; A's socket closes 4001/DEVICE_REVOKED.
    const revokedEvent = socketB.waitForEvent('device.revoked', 10_000)
    const revoke = await operator.request('devices.revoke', { deviceId: a.deviceId })
    expect(revoke.revoked).toBe(true)
    const closed = await socketA.closed
    expect(closed.code).toBe(4001)
    expect(closed.reason).toBe('DEVICE_REVOKED')
    const event = await revokedEvent
    expect(event.payload?.deviceId).toBe(a.deviceId)

    // B's session is fully usable; A's key can never authenticate again.
    await socketB.request('ping', {})
    const bStatus = await socketB.request('get_auth_status', {})
    expect(bStatus?.approval).toBe('approved')
    const a2 = await WsClient.open(server.wsBase)
    const refusal = await authenticateDevice(
      a2,
      a.key,
      { credential: a.credential },
      'e2e-device-a',
      a.deviceId
    ).catch((error: Error & { code?: string }) => error)
    expect((refusal as Error & { code?: string }).code).toBe('AUTH_REVOKED')
    a2.close()
    socketB.close()
  } finally {
    operator?.close()
    await server.stop()
  }
})

test('a pending device gets no host data until the operator approves', async () => {
  const server = await RemoteHost.start({
    policy: 'allow',
    requireApproval: true,
    projects: [{ id: 'e2e-pending', name: 'proj-remote-pending', path: '/tmp', color: 'blue' }]
  })
  let operator: WsClient | null = null
  try {
    operator = await operatorSocket(server)
    const pairing = await createPairingCode(operator)
    const { device, socket } = await pairDevice(server, pairing, 'e2e-device-pending')
    expect(device.authReply?.device?.approval).toBe('pending')
    expect(device.authReply?.approvalCode).toMatch(/^\d{6}$/)
    expect(device.credential).toBeTruthy()

    // Pre-approval: the approval-only channel refuses project/chat data but
    // still answers get_auth_status so the client can keep polling.
    const pendingWatch = await socket
      .request('watch', { watch: 'projects' })
      .catch((error: Error & { code?: string }) => error)
    expect((pendingWatch as Error & { code?: string }).code).toBe('DEVICE_PENDING')
    const pendingChats = await socket
      .request('list_persisted_sessions', {})
      .catch((error: Error & { code?: string }) => error)
    expect((pendingChats as Error & { code?: string }).code).toBe('DEVICE_PENDING')
    const status = await socket.request('get_auth_status', {})
    expect(status?.approval).toBe('pending')

    // And nothing is pushed to a pending socket either — not even while the
    // operator's own socket is actively fed: inside the window the operator
    // watches `projects` and mutates the registry, and it must see the pushed
    // frames while the pending socket's buffer stays empty (a session event
    // would carry a string `sid`; auth-protocol frames do not).
    await operator.request('watch', { watch: 'projects' })
    const operatorReset = await operator.waitFrame(
      (frame) => frame.type === 'watch' && frame.watch === 'projects' && frame.reset === true,
      10_000
    )
    expect(operatorReset.state?.projects).toContainEqual(
      expect.objectContaining({ id: 'e2e-pending', name: 'proj-remote-pending' })
    )
    const operatorDelta = operator.waitFrame(
      (frame) => frame.type === 'watch' && frame.watch === 'projects' && !frame.reset,
      10_000
    )
    await operator.request('update_project', {
      projectId: 'e2e-pending',
      name: 'proj-remote-pending-renamed'
    })
    const delta = await operatorDelta
    expect(delta.delta?.projects).toContainEqual(
      expect.objectContaining({ id: 'e2e-pending', name: 'proj-remote-pending-renamed' })
    )

    await sleep(250)
    const leaked = socket
      .drainFrames()
      .filter((frame) => frame.type === 'watch' || typeof frame.sid === 'string')
    expect(leaked).toEqual([])

    // Operator approves with the six-digit code the pairing reply carried.
    await operator.request('devices.approve', {
      deviceId: device.deviceId,
      approvalCode: device.authReply?.approvalCode,
      access: 'full-control'
    })

    // The pending socket stays in its approval-only channel; the device
    // reconnects and re-authenticates with its credential (the real client flow).
    socket.terminate()
    const socket2 = await WsClient.open(server.wsBase)
    const reply2 = await authenticateDevice(
      socket2,
      device.key,
      { credential: device.credential },
      'e2e-device-pending',
      device.deviceId
    )
    expect(reply2?.device?.approval).toBe('approved')

    await socket2.request('watch', { watch: 'projects' })
    const reset = await socket2.waitFrame(
      (frame) => frame.type === 'watch' && frame.watch === 'projects',
      10_000
    )
    expect(reset.reset).toBe(true)
    expect(reset.revision?.n).toBeGreaterThan(0)
    expect(reset.state?.projects).toContainEqual(
      expect.objectContaining({ id: 'e2e-pending', name: 'proj-remote-pending-renamed' })
    )
    await socket2.request('list_persisted_sessions', {})
    socket2.close()
  } finally {
    operator?.close()
    await server.stop()
  }
})

for (const restored of ['allow', 'view-only'] as const) {
  test(`remote policy off refuses remote auth; recovers by itself after restore to ${restored}`, async ({
    page
  }) => {
    const server = await RemoteHost.start({
      policy: 'off',
      projects: [{ id: 'e2e-remote', name: 'proj-remote', path: '/tmp', color: 'blue' }]
    })
    const proxy = await startXffProxy(server.port)
    try {
      // The same request through the proxy is refused by policy: HTTP gate…
      const httpRefusal = await fetch(`${proxy.baseUrl}/projects`, {
        headers: { Authorization: `Bearer ${E2E_TOKEN}` }
      })
      expect(httpRefusal.status).toBe(403)
      expect(((await httpRefusal.json()) as { code?: string }).code).toBe('REMOTE_POLICY_OFF')

      // …and the /ws authenticate handshake.
      const proxied = await WsClient.open(proxy.wsBase)
      const refusal = await proxied
        .authenticate({
          token: E2E_TOKEN,
          protocolVersion: WS_PROTOCOL_VERSION,
          deviceId: 'e2e-proxied',
          clientInstanceId: 'e2e-proxied'
        })
        .catch((error: Error & { code?: string }) => error)
      expect((refusal as Error & { code?: string }).code).toBe('REMOTE_POLICY_OFF')
      proxied.terminate()

      // The web client's own boot probe lands on the policy-off screen.
      await page.addInitScript((token) => {
        localStorage.setItem('termul.deviceId', 'e2e-device')
        localStorage.setItem('termul.renameNotice', 'dismissed')
        localStorage.setItem('termul.webAuthToken', token)
      }, E2E_TOKEN)
      await page.goto(`${proxy.baseUrl}/`)
      await expect(
        page.getByRole('heading', { name: 'Turned off by your administrator' })
      ).toBeVisible()
      // "Try again" while the policy still refuses keeps the screen up.
      await page.getByRole('button', { name: 'Try again' }).click()
      await expect(
        page.getByRole('heading', { name: 'Turned off by your administrator' })
      ).toBeVisible()

      await server.restart(restored)
      // No click: the transport's own host-offline `/health` probe (or a /ws
      // retry landing inside the quiet window) must drive the recovery — the
      // workspace appears by itself once access is restored.
      await expect(page.locator('nav[aria-label="Projects"]')).toBeVisible({ timeout: 30_000 })
      await expect(page.locator('[aria-label^="Project: proj-remote"]').first()).toBeVisible()
    } finally {
      await proxy.close()
      await server.stop()
    }
  })
}

test('remote policy off: "Try again" opens the app once access is restored', async ({ page }) => {
  const server = await RemoteHost.start({
    policy: 'off',
    projects: [{ id: 'e2e-remote', name: 'proj-remote', path: '/tmp', color: 'blue' }]
  })
  const proxy = await startXffProxy(server.port)
  try {
    await page.addInitScript((token) => {
      localStorage.setItem('termul.deviceId', 'e2e-device')
      localStorage.setItem('termul.renameNotice', 'dismissed')
      localStorage.setItem('termul.webAuthToken', token)
    }, E2E_TOKEN)
    // Hold the transport's auto-recovery off: it recovers only once a /ws
    // authenticate answers, so refusing every page-side socket keeps the gate
    // screen up across the restore — the explicit retry (a plain GET
    // /projects probe) is then the only way out.
    let blockWs = true
    await page.routeWebSocket(/\/ws$/, (ws) => {
      if (blockWs) {
        void ws.close()
        return
      }
      // connectToServer() forwards messages (and closes) both ways by default.
      ws.connectToServer()
    })
    await page.goto(`${proxy.baseUrl}/`)
    await expect(
      page.getByRole('heading', { name: 'Turned off by your administrator' })
    ).toBeVisible()

    await server.restart('allow')
    // A settled window later no channel could have authenticated: still gated.
    await sleep(2_000)
    await expect(
      page.getByRole('heading', { name: 'Turned off by your administrator' })
    ).toBeVisible()

    // The explicit retry's own /projects probe flips the gate — at that
    // instant no /ws could have authenticated, so the click is provably the
    // driver. Releasing the socket route then lets the workspace load (and
    // the reconnecting transport reload the page onto the restored host).
    await page.getByRole('button', { name: 'Try again' }).click()
    await expect(
      page.getByRole('heading', { name: 'Turned off by your administrator' })
    ).not.toBeVisible()
    blockWs = false
    await expect(page.locator('nav[aria-label="Projects"]')).toBeVisible({ timeout: 30_000 })
    await expect(page.locator('[aria-label^="Project: proj-remote"]').first()).toBeVisible()
  } finally {
    await proxy.close()
    await server.stop()
  }
})

test('a paired device re-authenticates with its device key across three host restarts', async () => {
  const server = await RemoteHost.start({ policy: 'allow' })
  let operator: WsClient | null = null
  try {
    operator = await operatorSocket(server)
    const pairing = await createPairingCode(operator)
    const { device, socket } = await pairDevice(server, pairing, 'e2e-device-restart')
    expect(device.authReply?.device?.approval).toBe('approved')
    // The authenticate reply carries the addresses the host advertises to a
    // paired device — the external tunnel URL `createPairingCode` configured.
    expect(device.authReply?.routes).toContainEqual(
      expect.objectContaining({ url: 'https://remote-access.e2e.test' })
    )
    expect(device.credential).toBeTruthy()
    const hostId = device.authReply?.host?.id as string
    socket.terminate()
    operator.close()
    operator = null

    for (let round = 1; round <= 3; round++) {
      await server.restart('allow')
      const reconnected = await WsClient.open(server.wsBase)
      // The credential alone re-authenticates: no pairing code, no bearer token.
      const reply = await authenticateDevice(
        reconnected,
        device.key,
        { credential: device.credential },
        'e2e-device-restart',
        device.deviceId
      )
      expect(reply?.device?.id).toBe(device.deviceId)
      expect(reply?.device?.approval).toBe('approved')
      expect(reply?.host?.id).toBe(hostId)
      // The reconnected socket is fully usable without re-pairing.
      await reconnected.request('watch', { watch: 'projects' })
      await reconnected.waitFrame(
        (frame) => frame.type === 'watch' && frame.watch === 'projects',
        10_000
      )
      reconnected.terminate()
    }
  } finally {
    operator?.close()
    await server.stop()
  }
})
