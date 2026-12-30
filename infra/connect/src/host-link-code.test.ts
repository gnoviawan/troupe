import { afterEach, describe, expect, test } from 'bun:test'
import { fromBase64Url, generateP256KeyPair } from './crypto'
import { type RunningConnectServer, startConnectServer } from './server'
import { HOST_LINK_CODE_TTL_MS, HOST_REQUEST_TTL_MS, MAX_HOST_REQUEST_ATTEMPTS } from './types'

const START_MS = 1_800_000_000_000
const SIX_DIGIT_CODE_BITS = Math.log2(1_000_000)

describe('one-click host link codes', () => {
  let srv: RunningConnectServer | null = null
  let now = START_MS

  afterEach(() => {
    srv?.stop()
    srv = null
  })

  async function boot(): Promise<RunningConnectServer> {
    now = START_MS
    srv = await startConnectServer({
      now: () => now,
      config: {
        connectPublicUrl: '',
        appPublicUrl: 'https://app.example.test',
        defaultMaxHosts: 3,
        proMaxHosts: 15,
        teamMaxHosts: 50,
        enableDevAuth: true
      }
    })
    return srv
  }

  async function login(s: RunningConnectServer, devLogin: string, devUserId: number) {
    const res = await fetch(`${s.url}/v1/auth/token-login`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ devLogin, devUserId })
    })
    expect(res.status).toBe(200)
    return ((await res.json()) as { sessionToken: string }).sessionToken
  }

  async function createRequest(
    s: RunningConnectServer,
    hostId: string,
    extra: Record<string, unknown> = {}
  ) {
    const keys = await generateP256KeyPair()
    const res = await fetch(`${s.url}/v1/host-requests`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        hostId,
        displayName: `Box ${hostId}`,
        publicSpki: keys.publicSpki,
        ...extra
      })
    })
    expect(res.status).toBe(200)
    return (await res.json()) as {
      requestId: string
      code: string
      expiresAtMs: number
      linkCode: string
      linkUrl: string
    }
  }

  function call(s: RunningConnectServer, op: 'lookup' | 'redeem', session: string, code: string) {
    return fetch(`${s.url}/v1/host-link-codes/${op}`, {
      method: 'POST',
      headers: { Authorization: `Bearer ${session}`, 'Content-Type': 'application/json' },
      body: JSON.stringify({ code })
    })
  }

  async function poll(s: RunningConnectServer, requestId: string) {
    const res = await fetch(`${s.url}/v1/host-requests/${requestId}`)
    return (await res.json()) as { status: string; hostLinkToken?: string; githubLogin?: string }
  }

  test('an untargeted request returns an app link with a code stronger than the 6-digit code, living 15 minutes', async () => {
    const s = await boot()
    const ticket = await createRequest(s, 'vps-1')
    expect(ticket.linkUrl).toBe(`https://app.example.test/link?code=${ticket.linkCode}`)
    expect(ticket.expiresAtMs).toBe(START_MS + HOST_LINK_CODE_TTL_MS)
    const codeBits = fromBase64Url(ticket.linkCode).length * 8
    expect(codeBits).toBeGreaterThanOrEqual(128)
    expect(codeBits).toBeGreaterThan(SIX_DIGIT_CODE_BITS)
  })

  test('lookup shows the host name without linking; redeem links once and the host claims its token', async () => {
    const s = await boot()
    const session = await login(s, 'octo', 501)
    const ticket = await createRequest(s, 'vps-2')

    const lookup = await call(s, 'lookup', session, ticket.linkCode)
    expect(lookup.status).toBe(200)
    expect(await lookup.json()).toMatchObject({ hostId: 'vps-2', displayName: 'Box vps-2' })
    expect((await poll(s, ticket.requestId)).status).toBe('pending')

    const redeem = await call(s, 'redeem', session, ticket.linkCode)
    expect(redeem.status).toBe(200)
    expect(await redeem.json()).toMatchObject({ ok: true, hostId: 'vps-2' })

    const claimed = await poll(s, ticket.requestId)
    expect(claimed.status).toBe('approved')
    expect(claimed.githubLogin).toBe('octo')
    expect(claimed.hostLinkToken?.startsWith('thl_')).toBe(true)

    const again = await call(s, 'redeem', session, ticket.linkCode)
    expect(again.status).toBe(410)
  })

  test('concurrent redeems of one code produce exactly one approval', async () => {
    const s = await boot()
    const sessionA = await login(s, 'alice', 601)
    const sessionB = await login(s, 'bob', 602)
    const ticket = await createRequest(s, 'vps-3')

    const results = await Promise.all(
      Array.from({ length: 6 }, (_, i) =>
        call(s, 'redeem', i % 2 === 0 ? sessionA : sessionB, ticket.linkCode).then((r) => r.status)
      )
    )
    expect(results.filter((st) => st === 200)).toHaveLength(1)
    expect(results.filter((st) => st === 410)).toHaveLength(5)
  })

  test('an untargeted code expires after 15 minutes', async () => {
    const s = await boot()
    const session = await login(s, 'octo', 501)
    const ticket = await createRequest(s, 'vps-4')
    now = START_MS + HOST_LINK_CODE_TTL_MS + 1
    expect((await call(s, 'lookup', session, ticket.linkCode)).status).toBe(410)
    expect((await call(s, 'redeem', session, ticket.linkCode)).status).toBe(410)
    expect((await poll(s, ticket.requestId)).status).toBe('pending')
  })

  test('with --for, only the named login may redeem; others see the same answer as an unknown code', async () => {
    const s = await boot()
    const owner = await login(s, 'octo', 501)
    const stranger = await login(s, 'mallory', 666)
    const ticket = await createRequest(s, 'vps-5', { targetGithubLogin: '@Octo' })
    expect(ticket.expiresAtMs).toBe(START_MS + HOST_REQUEST_TTL_MS)

    const strangerRedeem = await call(s, 'redeem', stranger, ticket.linkCode)
    const unknownRedeem = await call(s, 'redeem', stranger, 'not-a-real-code')
    expect(strangerRedeem.status).toBe(404)
    expect(await strangerRedeem.json()).toEqual(await unknownRedeem.json())

    expect((await call(s, 'redeem', owner, ticket.linkCode)).status).toBe(200)
    expect((await poll(s, ticket.requestId)).githubLogin).toBe('octo')
  })

  test('an old host CLI (6-digit code approved in the fleet page) keeps working', async () => {
    const s = await boot()
    const owner = await login(s, 'octo', 501)
    const keys = await generateP256KeyPair()
    const created = await fetch(`${s.url}/v1/host-requests`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        targetGithubLogin: 'octo',
        hostId: 'vps-old',
        displayName: 'Old CLI box',
        publicSpki: keys.publicSpki
      })
    })
    const { requestId, code } = (await created.json()) as { requestId: string; code: string }
    const fleet = await fetch(`${s.url}/v1/fleet`, {
      headers: { Authorization: `Bearer ${owner}` }
    })
    const pending = ((await fleet.json()) as { pendingRequests: { requestId: string }[] })
      .pendingRequests
    expect(pending.map((r) => r.requestId)).toEqual([requestId])

    const approve = await fetch(`${s.url}/v1/host-requests/${requestId}/approve`, {
      method: 'POST',
      headers: { Authorization: `Bearer ${owner}`, 'Content-Type': 'application/json' },
      body: JSON.stringify({ code })
    })
    expect(approve.status).toBe(200)
    expect((await poll(s, requestId)).status).toBe('approved')
  })

  test('an untargeted request never shows in a fleet list and cannot be approved by 6-digit code', async () => {
    const s = await boot()
    const owner = await login(s, 'octo', 501)
    const ticket = await createRequest(s, 'vps-6')
    const fleet = await fetch(`${s.url}/v1/fleet`, {
      headers: { Authorization: `Bearer ${owner}` }
    })
    expect(((await fleet.json()) as { pendingRequests: unknown[] }).pendingRequests).toEqual([])
    const approve = await fetch(`${s.url}/v1/host-requests/${ticket.requestId}/approve`, {
      method: 'POST',
      headers: { Authorization: `Bearer ${owner}`, 'Content-Type': 'application/json' },
      body: JSON.stringify({ code: ticket.code })
    })
    expect(approve.status).toBe(404)
  })

  test('wrong codes are throttled per account at the 6-digit attempt budget, then recover', async () => {
    const s = await boot()
    const session = await login(s, 'octo', 501)
    const ticket = await createRequest(s, 'vps-7')
    for (let i = 0; i < MAX_HOST_REQUEST_ATTEMPTS; i++) {
      expect((await call(s, 'lookup', session, `guess-${i}`)).status).toBe(404)
    }
    expect((await call(s, 'redeem', session, ticket.linkCode)).status).toBe(429)
    now = START_MS + HOST_LINK_CODE_TTL_MS - 1
    const otherTicket = await createRequest(s, 'vps-8')
    now += HOST_LINK_CODE_TTL_MS
    expect((await call(s, 'redeem', session, ticket.linkCode)).status).toBe(410)
    expect((await call(s, 'redeem', session, otherTicket.linkCode)).status).toBe(200)
  })

  test('lookup and redeem require a signed-in session', async () => {
    const s = await boot()
    const ticket = await createRequest(s, 'vps-9')
    for (const op of ['lookup', 'redeem'] as const) {
      const res = await fetch(`${s.url}/v1/host-link-codes/${op}`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ code: ticket.linkCode })
      })
      expect(res.status).toBe(401)
    }
  })

  test('the link code is stored only as a hash and never written to the console', async () => {
    const s = await boot()
    const session = await login(s, 'octo', 501)
    const logged: string[] = []
    const original = {
      log: console.log,
      info: console.info,
      warn: console.warn,
      error: console.error
    }
    for (const level of ['log', 'info', 'warn', 'error'] as const) {
      console[level] = (...args: unknown[]) => logged.push(args.map(String).join(' '))
    }
    let ticket: Awaited<ReturnType<typeof createRequest>>
    try {
      ticket = await createRequest(s, 'vps-10')
      await call(s, 'lookup', session, ticket.linkCode)
      await call(s, 'redeem', session, ticket.linkCode)
    } finally {
      Object.assign(console, original)
    }
    expect(logged.some((line) => line.includes('vps-10'))).toBe(true)
    expect(logged.some((line) => line.includes(ticket.linkCode))).toBe(false)
    const stored = s.runtime.store.getHostLinkRequest(ticket.requestId)
    expect(stored?.linkCodeHash).toBeTruthy()
    expect(JSON.stringify(stored)).not.toContain(ticket.linkCode)
  })
})
