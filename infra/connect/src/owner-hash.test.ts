import { Database } from 'bun:sqlite'
import { afterEach, describe, expect, test } from 'bun:test'
import { createHash } from 'node:crypto'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { parseBatch } from '../../telemetry/src/validate'
import {
  generateP256KeyPair,
  hostAttestationTranscript,
  type SerializedP256KeyPair,
  signP256Transcript
} from './crypto'
import { ownerHash } from './owner-hash'
import { type RunningConnectServer, startConnectServer } from './server'
import { SqliteConnectStore } from './store'
import { RELAY_SESSION_GAP_MS, recordRelayOpened } from './telemetry'
import type { ConnectConfig } from './types'
import workerEntry, { ControlPlaneRoom, type WorkerEnv } from './worker'

const SECRET = 'owner-hash-test-secret'
const HASH_OF_101 = 'f7ab1f73ea104718594d2c5da8bdc42d356ad0ceda539689e7695d6d96f94de9'
const HASH_OF_202 = '05009c9295b926a619d001a799645b7e0789f2e38c00a8b37eb1e1519001437d'

describe('ownerHash', () => {
  test('is the HMAC-SHA256 hex of the decimal GitHub user id', async () => {
    expect<string>(await ownerHash(SECRET, 72639723)).toBe(
      'e8b5ccd8f759e670a6a02f3af87562b87bdf7cad7daf682419fbfce574c38af9'
    )
    expect<string>(await ownerHash(SECRET, 101)).toBe(HASH_OF_101)
  })

  test('changes with the secret, so nobody without it can enumerate ids into hashes', async () => {
    expect<string>(await ownerHash('another-secret', 72639723)).toBe(
      '4dbe98aa333e0e2f2280fd1a81f2be4f7f4c6636f8c9952fd635c9073dd29dc0'
    )
    const plain = createHash('sha256').update('72639723').digest('hex')
    expect(plain).toBe('5b3c787b420839019995ed19f863a80051a684b470799fad28fdd77f0119b42b')
    expect<string>(await ownerHash(SECRET, 72639723)).not.toBe(plain)
  })
})

interface IngestBatch {
  batch: Array<{ event: string; distinct_id: string; properties: Record<string, unknown> }>
}

function startIngest(status = 200) {
  const bodies: string[] = []
  const server = Bun.serve({
    port: 0,
    hostname: '127.0.0.1',
    async fetch(request) {
      bodies.push(await request.text())
      return new Response('{"status":1}', { status })
    }
  })
  return {
    url: `http://127.0.0.1:${server.port}/batch`,
    bodies,
    // By name and account: each is a request of its own in the background, so they can arrive in
    // any order.
    events: () => {
      const key = (e: IngestBatch['batch'][number]) => `${e.event} ${e.distinct_id}`
      return bodies
        .flatMap((body) => (JSON.parse(body) as IngestBatch).batch)
        .sort((a, b) => key(a).localeCompare(key(b)))
    },
    stop: () => server.stop(true)
  }
}

async function until(check: () => boolean, what: string): Promise<void> {
  const deadline = Date.now() + 2_000
  while (!check()) {
    if (Date.now() > deadline) throw new Error(`timed out waiting for ${what}`)
    await Bun.sleep(10)
  }
}

describe('Connect owner link and telemetry', () => {
  let srv: RunningConnectServer | null = null
  let ingest: ReturnType<typeof startIngest> | null = null

  afterEach(() => {
    srv?.stop()
    srv = null
    ingest?.stop()
    ingest = null
  })

  async function boot(overrides: Partial<ConnectConfig>) {
    srv = await startConnectServer({
      config: {
        connectPublicUrl: '',
        appPublicUrl: 'http://localhost:5173',
        defaultMaxHosts: 3,
        proMaxHosts: 15,
        teamMaxHosts: 50,
        enableDevAuth: true,
        ...overrides
      }
    })
    return srv
  }

  async function login(s: RunningConnectServer, devUserId: number) {
    const res = await fetch(`${s.url}/v1/auth/token-login`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ devLogin: `user${devUserId}`, devUserId })
    })
    expect(res.status).toBe(200)
    return ((await res.json()) as { sessionToken: string }).sessionToken
  }

  async function linkHost(
    s: RunningConnectServer,
    session: string,
    uid: number,
    hostId: string,
    keys: SerializedP256KeyPair | null = null
  ) {
    keys ??= await generateP256KeyPair()
    const timestampMs = Date.now()
    const res = await fetch(`${s.url}/v1/hosts/link`, {
      method: 'POST',
      headers: { Authorization: `Bearer ${session}`, 'Content-Type': 'application/json' },
      body: JSON.stringify({
        hostId,
        displayName: hostId,
        publicSpki: keys.publicSpki,
        timestampMs,
        signature: await signP256Transcript(
          keys.privatePkcs8,
          hostAttestationTranscript(hostId, uid, timestampMs)
        )
      })
    })
    expect(res.status).toBe(200)
    const reply = (await res.json()) as { ownerHash: string | null; hostLinkToken: string }
    return { ...reply, keys }
  }

  async function heartbeat(s: RunningConnectServer, hostId: string, hostLinkToken: string) {
    const res = await fetch(`${s.url}/v1/hosts/heartbeat`, {
      method: 'POST',
      headers: { Authorization: `Bearer ${hostLinkToken}`, 'Content-Type': 'application/json' },
      body: JSON.stringify({ hostId })
    })
    return { status: res.status, body: (await res.json()) as Record<string, unknown> }
  }

  test('signup, /v1/me and host links carry the owner hash and post events the ingest accepts', async () => {
    ingest = startIngest()
    const s = await boot({ ownerHashSecret: SECRET, telemetryEndpoint: ingest.url })

    const session = await login(s, 101)
    await login(s, 101)
    await until(() => ingest!.events().length === 1, 'the signup event')

    const me = (await (
      await fetch(`${s.url}/v1/me`, { headers: { Authorization: `Bearer ${session}` } })
    ).json()) as Record<string, unknown>
    expect(me.ownerHash).toBe(HASH_OF_101)
    expect(JSON.stringify(me)).not.toContain('@')

    const boxA = await linkHost(s, session, 101, 'box-a')
    expect(boxA.ownerHash).toBe(HASH_OF_101)
    expect((await linkHost(s, session, 101, 'box-b')).ownerHash).toBe(HASH_OF_101)
    expect((await linkHost(s, session, 101, 'box-a', boxA.keys)).ownerHash).toBe(HASH_OF_101)

    const other = await login(s, 202)
    expect((await linkHost(s, other, 202, 'box-c')).ownerHash).toBe(HASH_OF_202)

    await until(() => ingest!.events().length === 6, 'six events')
    expect(ingest.events().map((e) => [e.event, e.distinct_id, e.properties])).toEqual([
      ['connect_host_linked', HASH_OF_202, {}],
      ['connect_host_linked', HASH_OF_101, {}],
      ['connect_host_linked', HASH_OF_101, {}],
      ['connect_host_linked', HASH_OF_101, {}],
      ['connect_signed_up', HASH_OF_202, {}],
      ['connect_signed_up', HASH_OF_101, {}]
    ])
    for (const body of ingest.bodies) {
      expect(parseBatch(body, Date.now()).ok).toBe(true)
      expect(body).not.toContain('user101')
      expect(body).not.toContain('box-')
    }
  })

  test('a heartbeat hands an already linked host its owner hash, only for its own link token', async () => {
    const s = await boot({ ownerHashSecret: SECRET })
    const boxA = await linkHost(s, await login(s, 101), 101, 'box-a')
    const boxC = await linkHost(s, await login(s, 202), 202, 'box-c')

    expect(await heartbeat(s, 'box-a', boxA.hostLinkToken)).toMatchObject({
      status: 200,
      body: { ownerHash: HASH_OF_101 }
    })
    expect(await heartbeat(s, 'box-c', boxC.hostLinkToken)).toMatchObject({
      status: 200,
      body: { ownerHash: HASH_OF_202 }
    })
    const foreign = await heartbeat(s, 'box-a', boxC.hostLinkToken)
    expect(foreign.status).toBe(401)
    expect(foreign.body).not.toHaveProperty('ownerHash')
  })

  test('the headless approval hands the host its owner hash', async () => {
    ingest = startIngest()
    const s = await boot({ ownerHashSecret: SECRET, telemetryEndpoint: ingest.url })
    const session = await login(s, 101)
    const keys = await generateP256KeyPair()
    const created = (await (
      await fetch(`${s.url}/v1/host-requests`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          targetGithubLogin: 'user101',
          hostId: 'headless-box',
          displayName: 'Headless box',
          publicSpki: keys.publicSpki
        })
      })
    ).json()) as { requestId: string; code: string }
    const approved = await fetch(`${s.url}/v1/host-requests/${created.requestId}/approve`, {
      method: 'POST',
      headers: { Authorization: `Bearer ${session}`, 'Content-Type': 'application/json' },
      body: JSON.stringify({ code: created.code })
    })
    expect(approved.status).toBe(200)

    const poll = (await (
      await fetch(`${s.url}/v1/host-requests/${created.requestId}`)
    ).json()) as Record<string, unknown>
    expect([poll.status, poll.ownerHash]).toEqual(['approved', HASH_OF_101])
    await until(() => ingest!.events().length === 2, 'signup and link events')
    expect(ingest.events().map((e) => e.event)).toEqual([
      'connect_host_linked',
      'connect_signed_up'
    ])
  })

  test('without the secret the hash is null and nothing is posted', async () => {
    ingest = startIngest()
    const s = await boot({ telemetryEndpoint: ingest.url })
    const session = await login(s, 101)
    const me = (await (
      await fetch(`${s.url}/v1/me`, { headers: { Authorization: `Bearer ${session}` } })
    ).json()) as Record<string, unknown>
    expect(me.ownerHash).toBeNull()
    expect((await linkHost(s, session, 101, 'box-a')).ownerHash).toBeNull()
    await Bun.sleep(50)
    expect(ingest.bodies).toEqual([])
  })

  test('sign-in and linking do not wait on a telemetry endpoint that never answers', async () => {
    const blackHole = Bun.serve({
      port: 0,
      hostname: '127.0.0.1',
      fetch: () => new Promise<Response>(() => {})
    })
    try {
      const s = await boot({
        ownerHashSecret: SECRET,
        telemetryEndpoint: `http://127.0.0.1:${blackHole.port}/batch`
      })
      const started = performance.now()
      const session = await login(s, 101)
      await linkHost(s, session, 101, 'box-a')
      expect(performance.now() - started).toBeLessThan(1_000)
    } finally {
      blackHole.stop(true)
    }
  })

  test('only an admitted owner main socket counts, and a reconnect is the same relay session even after the control plane was evicted', async () => {
    ingest = startIngest()
    const pending: Promise<unknown>[] = []
    const db = new Database(':memory:')
    const env = {
      ENABLE_DEV_AUTH: 'true',
      CONNECT_PUBLIC_URL: 'https://connect.example',
      TOKEN_ENCRYPTION_SECRET: 'test-at-rest-secret',
      OWNER_HASH_SECRET: SECRET,
      TELEMETRY_ENDPOINT: ingest.url
    } as WorkerEnv
    const startControlPlane = () =>
      new ControlPlaneRoom(
        {
          id: { toString: () => 'global' },
          waitUntil: (work) => pending.push(work),
          storage: {
            sql: {
              exec: (q: string, ...bindings: unknown[]) => {
                const stmt = db.query(q)
                const upper = q.trimStart().toUpperCase()
                if (upper.startsWith('SELECT') || upper.startsWith('PRAGMA')) {
                  const rows = stmt.all(...(bindings as never[])) as Record<string, unknown>[]
                  return { toArray: () => rows }
                }
                const res = stmt.run(...(bindings as never[]))
                return { rowsWritten: res.changes, toArray: () => [] }
              }
            },
            transactionSync: <T>(fn: () => T) =>
              db.inTransaction ? db.transaction(fn)() : db.transaction(fn).immediate()
          }
        },
        env
      )
    let room = startControlPlane()
    const call = (path: string, body: unknown, session?: string) =>
      room.fetch(
        new Request(`https://connect.example${path}`, {
          method: 'POST',
          headers: {
            'Content-Type': 'application/json',
            ...(session ? { Authorization: `Bearer ${session}` } : {})
          },
          body: JSON.stringify(body)
        })
      )

    const { sessionToken } = (await (
      await call('/v1/auth/token-login', { devLogin: 'user101', devUserId: 101 })
    ).json()) as { sessionToken: string }
    const keys = await generateP256KeyPair()
    const timestampMs = Date.now()
    const signature = await signP256Transcript(
      keys.privatePkcs8,
      hostAttestationTranscript('relay-box', 101, timestampMs)
    )
    const linked = await call(
      '/v1/hosts/link',
      {
        hostId: 'relay-box',
        displayName: 'Relay box',
        publicSpki: keys.publicSpki,
        timestampMs,
        signature
      },
      sessionToken
    )
    expect(linked.status).toBe(200)

    let roomStatus = 503
    Object.assign(env, {
      CONTROL_PLANE: { idFromName: (n: string) => n, get: () => room },
      RELAY_ROOMS: {
        idFromName: (n: string) => n,
        // Bun cannot build a 101 Response; the edge only reads the status.
        get: () => ({ fetch: async () => ({ status: roomStatus }) as Response })
      }
    })
    const open = async (path: string, token: string) => {
      const res = await workerEntry.fetch(
        new Request(`https://connect.example/v1/relay/relay-box${path}`, {
          headers: { Upgrade: 'websocket', 'X-Troupe-Connect-Authorization': `Bearer ${token}` }
        }),
        env,
        { waitUntil: (work) => pending.push(work) }
      )
      return res.status
    }
    expect(await open('/ws', sessionToken)).toBe(503)
    roomStatus = 101
    expect(await open('/ws', 'tcs_not_a_session')).toBe(101)
    expect(await open('/terminal/ws', sessionToken)).toBe(101)
    await Promise.all(pending)
    expect(ingest.events().map((e) => e.event)).not.toContain('connect_relay_session_started')
    expect(await open('/ws', sessionToken)).toBe(101)
    await Promise.all(pending)
    room = startControlPlane()
    expect(await open('/ws', sessionToken)).toBe(101)

    await until(() => ingest!.events().length >= 3, 'the relay session event')
    await Promise.all(pending)
    expect(ingest.events().map((e) => [e.event, e.distinct_id])).toEqual([
      ['connect_host_linked', HASH_OF_101],
      ['connect_relay_session_started', HASH_OF_101],
      ['connect_signed_up', HASH_OF_101]
    ])
    db.close()
  })

  function storedHost(store: SqliteConnectStore, hostId: string, githubUserId: number) {
    return store.linkHostWithCapacity({
      hostId,
      githubUserId,
      displayName: hostId,
      publicSpki: `spki-${hostId}`,
      hostLinkTokenHash: `hash-${hostId}`,
      e2eeOnly: false,
      routes: [],
      repos: [],
      nowMs: 0,
      defaultMaxHosts: 3
    })
  }

  test('a relay open is a new session only when the last one is a full gap old, and each computer counts on its own', async () => {
    ingest = startIngest()
    const store = new SqliteConnectStore(':memory:')
    const rt = { store, config: { ownerHashSecret: SECRET, telemetryEndpoint: ingest.url } }
    const boxA = storedHost(store, 'box-a', 101)
    recordRelayOpened(rt, boxA, 0)
    recordRelayOpened(rt, boxA, RELAY_SESSION_GAP_MS - 1)
    recordRelayOpened(rt, boxA, 2 * RELAY_SESSION_GAP_MS - 1)
    recordRelayOpened(rt, storedHost(store, 'box-c', 202), 0)
    await until(() => ingest!.events().length >= 3, 'three relay sessions')
    expect(
      ingest
        .events()
        .map((e) => e.distinct_id)
        .sort()
    ).toEqual([HASH_OF_202, HASH_OF_101, HASH_OF_101])
    store.close()
  })

  test('a Connect database from before relay times were stored keeps its hosts and starts storing them', () => {
    const dir = mkdtempSync(join(tmpdir(), 'connect-relay-migration-'))
    const path = join(dir, 'connect.sqlite')
    try {
      const before = new SqliteConnectStore(path)
      const host = storedHost(before, 'box-a', 101)
      before.db.exec('ALTER TABLE hosts DROP COLUMN last_relay_opened_at_ms')
      before.close()

      const migrated = new SqliteConnectStore(path)
      expect(migrated.getHost('box-a')).toEqual(host)
      expect(migrated.stampRelayOpened('box-a', 1_000)).toBeNull()
      migrated.close()

      const reopened = new SqliteConnectStore(path)
      expect(reopened.stampRelayOpened('box-a', 2_000)).toBe(1_000)
      reopened.close()
    } finally {
      rmSync(dir, { recursive: true, force: true })
    }
  })
})
