import { describe, expect, test } from 'bun:test'
import fixture from '../fixtures/daily_ping.json'
import { MAX_EVENTS, parseBatch, parseCatalog } from './validate'

const ID = '0b7c6a52-3f1e-4c8a-9d2b-5e4f3a2b1c0d'
const UUID = '6f1d2c3b-4a59-4e87-b6a5-0c1d2e3f4a5b'

function ping(overrides: Record<string, unknown> = {}, properties: Record<string, unknown> = {}) {
  return {
    event: 'daily_ping',
    distinct_id: ID,
    uuid: UUID,
    properties: { version: '0.7.3', os: 'linux', ...properties },
    ...overrides
  }
}

const body = (...events: unknown[]) => JSON.stringify({ batch: events })

describe('parseBatch', () => {
  test('parses the daily_ping fixture into typed events', () => {
    expect(parseBatch(JSON.stringify(fixture))).toEqual({
      ok: true,
      events: [
        {
          event: 'daily_ping',
          distinct_id: '0b7c6a52-3f1e-4c8a-9d2b-5e4f3a2b1c0d',
          uuid: '6f1d2c3b-4a59-4e87-b6a5-0c1d2e3f4a5b',
          properties: {
            version: '0.7.3',
            os: 'linux',
            arch: 'x86_64',
            channel: 'nightly',
            surface: 'server'
          }
        }
      ]
    })
  })

  test('keeps a valid timestamp', () => {
    const result = parseBatch(body(ping({ timestamp: '2026-12-20T10:00:00Z' })))
    expect(result.ok && result.events[0]?.timestamp).toBe('2026-12-20T10:00:00Z')
  })

  test('rejects an unknown event name', () => {
    expect(parseBatch(body(ping({ event: 'evil' })))).toEqual({
      ok: false,
      reason: 'unknown_event',
      index: 0
    })
  })

  test('rejects an unknown property key, including PostHog reserved keys', () => {
    expect(parseBatch(body(ping({}, { path: '/home/me' })))).toEqual({
      ok: false,
      reason: 'unknown_property',
      index: 0
    })
    expect(parseBatch(body(ping({}, { $ip: '1.2.3.4' })))).toEqual({
      ok: false,
      reason: 'unknown_property',
      index: 0
    })
  })

  test('rejects a string over 512 chars and accepts one at 512', () => {
    expect(parseBatch(body(ping({}, { version: 'x'.repeat(513) })))).toEqual({
      ok: false,
      reason: 'string_too_long',
      index: 0
    })
    expect(parseBatch(body(ping({}, { version: 'x'.repeat(512) }))).ok).toBe(true)
  })

  test('rejects more than 50 events and accepts exactly 50', () => {
    const events = (n: number) => Array.from({ length: n }, () => ping())
    expect(parseBatch(body(...events(MAX_EVENTS + 1)))).toEqual({
      ok: false,
      reason: 'batch_too_large'
    })
    expect(parseBatch(body(...events(MAX_EVENTS))).ok).toBe(true)
  })

  test('rejects a value outside the enum and a value of the wrong type', () => {
    expect(parseBatch(body(ping({}, { os: 'plan9' })))).toEqual({
      ok: false,
      reason: 'invalid_property',
      index: 0
    })
    expect(parseBatch(body(ping({}, { version: 7 })))).toEqual({
      ok: false,
      reason: 'invalid_property',
      index: 0
    })
  })

  test('names the index of the first bad event', () => {
    expect(parseBatch(body(ping(), ping({ event: 'evil' })))).toEqual({
      ok: false,
      reason: 'unknown_event',
      index: 1
    })
  })

  test('rejects broken envelopes', () => {
    expect(parseBatch('{')).toEqual({ ok: false, reason: 'invalid_json' })
    expect(parseBatch('[]')).toEqual({ ok: false, reason: 'invalid_shape' })
    expect(parseBatch(JSON.stringify({ batch: [ping()], api_key: 'phc_x' }))).toEqual({
      ok: false,
      reason: 'invalid_shape'
    })
    expect(parseBatch(body())).toEqual({ ok: false, reason: 'empty_batch' })
  })

  test('rejects malformed event fields', () => {
    const reasonFor = (event: unknown) => {
      const result = parseBatch(body(event))
      return result.ok ? 'ok' : result.reason
    }
    expect(reasonFor(ping({ distinct_id: 'me@example.com' }))).toBe('invalid_shape')
    expect(reasonFor(ping({ uuid: 'not-a-uuid' }))).toBe('invalid_shape')
    expect(reasonFor(ping({ timestamp: 'yesterday' }))).toBe('invalid_shape')
    expect(reasonFor(ping({ $set: { email: 'a@b.c' } }))).toBe('invalid_shape')
    expect(reasonFor(ping({ properties: ['linux'] }))).toBe('invalid_shape')
  })
})

describe('parseCatalog', () => {
  test('reads scalar and enum types', () => {
    const catalog = parseCatalog({ app_started: { startup_ms: 'integer', os: ['linux'] } })
    expect(catalog.get('app_started')?.get('startup_ms')).toBe('integer')
    expect(catalog.get('app_started')?.get('os')).toEqual(['linux'])
  })

  test('throws on an unknown type so a bad regenerated catalog fails at load', () => {
    expect(() => parseCatalog({ daily_ping: { version: 'text' } })).toThrow(
      'catalog: daily_ping.version has an invalid type'
    )
    expect(() => parseCatalog({ daily_ping: { os: [] } })).toThrow(
      'catalog: daily_ping.os has an invalid type'
    )
  })
})
