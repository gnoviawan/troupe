import { describe, expect, test } from 'bun:test'
import fixture from '../fixtures/daily_ping.json'
import { type Deps, handle, type RateLimiter } from './ingest'
import { CATALOG, parseCatalog } from './validate'

const ID_A = '0b7c6a52-3f1e-4c8a-9d2b-5e4f3a2b1c0d'
const ID_B = '1c8d7b63-4a2f-4d9b-8e3c-6f5a4b3c2d1e'
const NOW = Date.parse('2026-12-20T10:00:00Z')

function windowLimiter(limit: number): RateLimiter {
  const counts = new Map<string, number>()
  return {
    async limit({ key }) {
      const next = (counts.get(key) ?? 0) + 1
      counts.set(key, next)
      return { success: next <= limit }
    }
  }
}

interface Sent {
  url: string
  headers: Record<string, string>
  body: unknown
}

function harness(overrides: Partial<Deps> = {}) {
  const sent: Sent[] = []
  const logs: Record<string, unknown>[] = []
  const deps: Deps = {
    postHogKey: 'phc_test',
    catalog: CATALOG,
    installLimiter: windowLimiter(120),
    ipLimiter: windowLimiter(600),
    now: () => NOW,
    fetch: async (url, init) => {
      sent.push({
        url,
        headers: init.headers as Record<string, string>,
        body: JSON.parse(String(init.body))
      })
      return new Response('{"status":1}', { status: 200 })
    },
    log: (entry) => logs.push(entry),
    ...overrides
  }
  return { deps, sent, logs }
}

function post(body: string, headers: Record<string, string> = {}, cf?: { country: string }) {
  const request = new Request('https://t.usetroupe.dev/batch', { method: 'POST', body, headers })
  if (cf) Object.defineProperty(request, 'cf', { value: cf })
  return request
}

function pingsFor(distinctId: string, count: number): string {
  return JSON.stringify({
    batch: Array.from({ length: count }, (_, i) => ({
      event: 'daily_ping',
      distinct_id: distinctId,
      uuid: `6f1d2c3b-4a59-4e87-b6a5-${String(i).padStart(12, '0')}`,
      timestamp: '2026-12-20T09:30:00Z',
      properties: { os: 'linux' }
    }))
  })
}

async function errorOf(response: Response) {
  return { status: response.status, body: await response.json() }
}

describe('POST /batch', () => {
  test('forwards the fixture with the server key, country and no client IP', async () => {
    const { deps, sent } = harness()
    const response = await handle(
      post(
        JSON.stringify(fixture),
        { 'X-Forwarded-For': '1.2.3.4', 'CF-Connecting-IP': '1.2.3.4' },
        { country: 'ID' }
      ),
      deps
    )
    expect(await errorOf(response)).toEqual({ status: 200, body: { status: 1 } })
    expect(sent).toEqual([
      {
        url: 'https://eu.i.posthog.com/batch/',
        headers: { 'Content-Type': 'application/json' },
        body: {
          api_key: 'phc_test',
          batch: [
            {
              event: 'daily_ping',
              distinct_id: '0b7c6a52-3f1e-4c8a-9d2b-5e4f3a2b1c0d',
              uuid: '6f1d2c3b-4a59-4e87-b6a5-0c1d2e3f4a5b',
              timestamp: '2026-12-20T09:30:00.000Z',
              properties: {
                version: '0.7.3',
                os: 'linux',
                arch: 'x86_64',
                channel: 'nightly',
                surface: 'server',
                $geoip_country_code: 'ID',
                $geoip_disable: true,
                $process_person_profile: false
              }
            }
          ]
        }
      }
    ])
  })

  test('forwards a repeated event with the same uuid and timestamp so PostHog dedupes it', async () => {
    const { deps, sent } = harness()
    for (let i = 0; i < 2; i++) {
      expect((await handle(post(JSON.stringify(fixture)), deps)).status).toBe(200)
    }
    const identity = sent.map((s) => {
      const [event] = (s.body as { batch: { uuid: string; timestamp: string }[] }).batch
      return [event?.uuid, event?.timestamp]
    })
    expect(identity).toEqual([
      ['6f1d2c3b-4a59-4e87-b6a5-0c1d2e3f4a5b', '2026-12-20T09:30:00.000Z'],
      ['6f1d2c3b-4a59-4e87-b6a5-0c1d2e3f4a5b', '2026-12-20T09:30:00.000Z']
    ])
  })

  test('forces the person-profile and geoip flags even when the catalog lets a client send them', async () => {
    const catalog = parseCatalog({
      daily_ping: { os: ['linux'], $process_person_profile: 'boolean', $geoip_disable: 'boolean' }
    })
    const { deps, sent } = harness({ catalog })
    const optIn = pingsFor(ID_A, 1).replace(
      '"os":"linux"',
      '"os":"linux","$process_person_profile":true,"$geoip_disable":false'
    )
    expect((await handle(post(optIn), deps)).status).toBe(200)
    expect((sent[0]?.body as { batch: { properties: unknown }[] }).batch[0]?.properties).toEqual({
      os: 'linux',
      $geoip_disable: true,
      $process_person_profile: false
    })
  })

  test('drops Cloudflare codes that are not countries', async () => {
    const { deps, sent } = harness()
    for (const country of ['XX', 'T1']) {
      expect((await handle(post(pingsFor(ID_A, 1), {}, { country }), deps)).status).toBe(200)
    }
    expect(
      sent.map((s) => (s.body as { batch: { properties: unknown }[] }).batch[0]?.properties)
    ).toEqual([
      { os: 'linux', $geoip_disable: true, $process_person_profile: false },
      { os: 'linux', $geoip_disable: true, $process_person_profile: false }
    ])
  })

  test('rejects an unknown event with 400 unknown_event and forwards nothing', async () => {
    const { deps, sent } = harness()
    const evil = pingsFor(ID_A, 1).replace('daily_ping', 'evil')
    expect(await errorOf(await handle(post(evil), deps))).toEqual({
      status: 400,
      body: { error: 'unknown_event', index: 0 }
    })
    expect(sent).toHaveLength(0)
  })

  test('rejects a body over 256 KB with 413, by header and by actual size', async () => {
    const { deps, sent } = harness()
    const big = 'x'.repeat(300 * 1024)
    expect(await errorOf(await handle(post(big), deps))).toEqual({
      status: 413,
      body: { error: 'body_too_large' }
    })
    const lying = post(big, { 'Content-Length': '10' })
    expect((await handle(lying, deps)).status).toBe(413)
    let pulled = 0
    const endless = new ReadableStream<Uint8Array>({
      pull(controller) {
        pulled++
        controller.enqueue(new Uint8Array(64 * 1024))
      }
    })
    const chunked = new Request('https://t.usetroupe.dev/batch', {
      method: 'POST',
      body: endless,
      duplex: 'half'
    } as RequestInit)
    expect((await handle(chunked, deps)).status).toBe(413)
    expect(pulled).toBeLessThan(10)
    expect(sent).toHaveLength(0)
  })

  test('returns 503 posthog_key_missing without logging the body', async () => {
    const { deps, logs } = harness({ postHogKey: undefined })
    expect(await errorOf(await handle(post(JSON.stringify(fixture)), deps))).toEqual({
      status: 503,
      body: { error: 'posthog_key_missing' }
    })
    expect(logs).toEqual([{ msg: 'ingest_rejected', code: 'posthog_key_missing', status: 503 }])
  })

  test('limits each distinct_id to 120 events, in any letter case, and leaves other ids alone', async () => {
    const { deps, sent } = harness()
    const statuses: number[] = []
    for (let i = 0; i < 4; i++) {
      statuses.push((await handle(post(pingsFor(ID_A, 50)), deps)).status)
    }
    expect(statuses).toEqual([200, 200, 429, 429])
    const limited = await handle(post(pingsFor(ID_A.toUpperCase(), 1)), deps)
    expect([limited.status, limited.headers.get('Retry-After')]).toEqual([429, '60'])
    expect((await handle(post(pingsFor(ID_B, 50)), deps)).status).toBe(200)
    expect(sent).toHaveLength(3)
  })

  test('limits each client IP to 600 events across fresh distinct_ids', async () => {
    const { deps, sent, logs } = harness()
    const fromIp = (ip: string) =>
      handle(post(pingsFor(crypto.randomUUID(), 50), { 'CF-Connecting-IP': ip }), deps)
    const statuses: number[] = []
    for (let i = 0; i < 13; i++) statuses.push((await fromIp('203.0.113.7')).status)
    expect(statuses).toEqual([...Array(12).fill(200), 429])
    expect((await fromIp('198.51.100.9')).status).toBe(200)
    expect(sent).toHaveLength(13)
    expect(JSON.stringify(logs)).not.toContain('203.0.113.7')
  })

  test('counts an IPv6 client by its /64 prefix, however the address is written', async () => {
    const { deps } = harness({ ipLimiter: windowLimiter(1) })
    const statusFrom = async (ip: string) =>
      (await handle(post(pingsFor(crypto.randomUUID(), 1), { 'CF-Connecting-IP': ip }), deps))
        .status
    expect(await statusFrom('2001:db8:0:1::1')).toBe(200)
    expect(await statusFrom('2001:0DB8:0000:0001:ffff:ffff:ffff:fffe')).toBe(429)
    expect(await statusFrom('2001:db8:0:2::1')).toBe(200)
    expect(await statusFrom('2001:db8::1')).toBe(200)
    expect(await statusFrom('2001:db8:0:0:9::')).toBe(429)
    expect(await statusFrom('192.0.2.1')).toBe(200)
    expect(await statusFrom('192.0.2.2')).toBe(200)
  })

  test('returns 502 when PostHog refuses the batch', async () => {
    const { deps, logs } = harness({
      fetch: async () => new Response('{"type":"authentication_error"}', { status: 401 })
    })
    expect(await errorOf(await handle(post(JSON.stringify(fixture)), deps))).toEqual({
      status: 502,
      body: { error: 'upstream_error' }
    })
    expect(logs[0]).toEqual({ msg: 'upstream_failed', upstream_status: 401 })
  })
})

describe('routing and CORS', () => {
  test('GET /batch is 405 and other paths are 404', async () => {
    const { deps } = harness()
    const get = await handle(new Request('https://t.usetroupe.dev/batch'), deps)
    expect(get.status).toBe(405)
    expect(get.headers.get('Allow')).toBe('POST, OPTIONS')
    expect((await handle(new Request('https://t.usetroupe.dev/'), deps)).status).toBe(404)
  })

  test('preflight answers landing origins and ignores others', async () => {
    const { deps } = harness()
    const preflight = (origin: string) =>
      handle(
        new Request('https://t.usetroupe.dev/batch', {
          method: 'OPTIONS',
          headers: { Origin: origin, 'Access-Control-Request-Method': 'POST' }
        }),
        deps
      )
    const allowed = [
      'https://usetroupe.dev',
      'https://www.usetroupe.dev',
      'https://termul-landing.pages.dev',
      'https://3f2a1b4c.termul-landing.pages.dev'
    ]
    for (const origin of allowed) {
      expect((await preflight(origin)).headers.get('Access-Control-Allow-Origin')).toBe(origin)
    }
    const denied = [
      'https://evil.example',
      'http://usetroupe.dev',
      'https://usetroupe.dev.evil.example',
      'https://evil-termul-landing.pages.dev'
    ]
    for (const origin of denied) {
      expect((await preflight(origin)).headers.get('Access-Control-Allow-Origin')).toBeNull()
    }
  })

  test('a landing POST carries the CORS header on the response', async () => {
    const { deps } = harness()
    const response = await handle(
      post(JSON.stringify(fixture), { Origin: 'https://usetroupe.dev' }),
      deps
    )
    expect(response.headers.get('Access-Control-Allow-Origin')).toBe('https://usetroupe.dev')
  })
})
