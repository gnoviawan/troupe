import { describe, expect, test } from 'bun:test'
import fixture from '../fixtures/daily_ping.json'
import { MAX_EVENTS, parseBatch, parseCatalog } from './validate'

const ID = '0b7c6a52-3f1e-4c8a-9d2b-5e4f3a2b1c0d'
const UUID = '6f1d2c3b-4a59-4e87-b6a5-0c1d2e3f4a5b'
const NOW = Date.parse('2026-12-20T10:00:00Z')
const DAY_MS = 24 * 60 * 60 * 1000

function ping(overrides: Record<string, unknown> = {}, properties: Record<string, unknown> = {}) {
  return {
    event: 'daily_ping',
    distinct_id: ID,
    uuid: UUID,
    timestamp: '2026-12-20T09:30:00Z',
    properties: { version: '0.7.3', os: 'linux', ...properties },
    ...overrides
  }
}

const body = (...events: unknown[]) => JSON.stringify({ batch: events })

describe('parseBatch', () => {
  test('parses the daily_ping fixture into typed events', () => {
    expect(parseBatch(JSON.stringify(fixture), NOW)).toEqual({
      ok: true,
      events: [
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
            surface: 'server'
          }
        }
      ]
    })
  })

  test('lowercases distinct_id and uuid so case variants are one install and one event', () => {
    const result = parseBatch(
      body(ping({ distinct_id: ID.toUpperCase(), uuid: UUID.toUpperCase() })),
      NOW
    )
    expect(result.ok && [result.events[0]?.distinct_id, result.events[0]?.uuid]).toEqual([ID, UUID])
  })

  test('normalizes an ISO 8601 timestamp to UTC milliseconds', () => {
    const timestampOf = (timestamp: string, now = NOW) => {
      const result = parseBatch(body(ping({ timestamp })), now)
      return result.ok ? result.events[0]?.timestamp : result.reason
    }
    expect(timestampOf('2026-12-20T10:00:00Z')).toBe('2026-12-20T10:00:00.000Z')
    expect(timestampOf('2026-12-20T17:00:00.123456789+07:00')).toBe('2026-12-20T10:00:00.123Z')
    expect(timestampOf('2028-02-29T23:30:00-01:00', Date.parse('2028-03-01T01:00:00Z'))).toBe(
      '2028-03-01T00:30:00.000Z'
    )
  })

  test('requires a timestamp within 30 days before and 1 day after the server clock', () => {
    const reasonFor = (timestamp: unknown) => {
      const result = parseBatch(body(ping({ timestamp })), NOW)
      return result.ok ? 'ok' : result.reason
    }
    expect(reasonFor(undefined)).toBe('invalid_shape')
    expect(reasonFor(new Date(NOW - 30 * DAY_MS).toISOString())).toBe('ok')
    expect(reasonFor(new Date(NOW - 30 * DAY_MS - 1).toISOString())).toBe('timestamp_out_of_range')
    expect(reasonFor(new Date(NOW + DAY_MS).toISOString())).toBe('ok')
    expect(reasonFor(new Date(NOW + DAY_MS + 1).toISOString())).toBe('timestamp_out_of_range')
    expect(reasonFor('9999-12-31T23:59:59Z')).toBe('timestamp_out_of_range')
    expect(reasonFor('0000-01-01T00:00:00Z')).toBe('timestamp_out_of_range')
  })

  test('rejects a timestamp that is not strict ISO 8601', () => {
    const reasonFor = (timestamp: unknown) => {
      const result = parseBatch(body(ping({ timestamp })), NOW)
      return result.ok ? 'ok' : result.reason
    }
    expect(reasonFor('yesterday')).toBe('invalid_shape')
    expect(reasonFor('Sun Dec 20 2026 10:00:00 (me@example.com)')).toBe('invalid_shape')
    expect(reasonFor('2026-12-20')).toBe('invalid_shape')
    expect(reasonFor('2026-13-40T10:00:00Z')).toBe('invalid_shape')
    expect(reasonFor('2026-02-30T12:00:00Z')).toBe('invalid_shape')
    expect(reasonFor('2026-04-31T12:00:00+07:00')).toBe('invalid_shape')
    expect(reasonFor('2026-12-19T24:00:00Z')).toBe('invalid_shape')
    expect(reasonFor('2026-12-20T09:60:00Z')).toBe('invalid_shape')
    expect(reasonFor(1766224800000)).toBe('invalid_shape')
  })

  test('accepts release and nightly versions and rejects free text in a semver field', () => {
    const reasonFor = (version: string) => {
      const result = parseBatch(body(ping({}, { version })), NOW)
      return result.ok ? 'ok' : result.reason
    }
    expect(reasonFor('0.7.0')).toBe('ok')
    expect(reasonFor('0.7.12')).toBe('ok')
    expect(reasonFor('1.0.0-rc.2')).toBe('ok')
    expect(reasonFor('0.7.0-my-laptop')).toBe('invalid_property')
    expect(reasonFor('0.7.0+build.host')).toBe('invalid_property')
    expect(reasonFor('/home/me/troupe')).toBe('invalid_property')
  })

  test('rejects an unknown event name', () => {
    expect(parseBatch(body(ping({ event: 'evil' })), NOW)).toEqual({
      ok: false,
      reason: 'unknown_event',
      index: 0
    })
  })

  test('rejects an unknown property key, including PostHog reserved keys', () => {
    expect(parseBatch(body(ping({}, { path: '/home/me' })), NOW)).toEqual({
      ok: false,
      reason: 'unknown_property',
      index: 0
    })
    expect(parseBatch(body(ping({}, { $ip: '1.2.3.4' })), NOW)).toEqual({
      ok: false,
      reason: 'unknown_property',
      index: 0
    })
  })

  test('rejects a string over 512 chars and accepts one at 512', () => {
    const catalog = parseCatalog({ daily_ping: { note: 'string' } })
    const withNote = (note: string) =>
      parseBatch(body(ping({ properties: { note } })), NOW, catalog)
    expect(withNote('x'.repeat(513))).toEqual({ ok: false, reason: 'string_too_long', index: 0 })
    expect(withNote('x'.repeat(512)).ok).toBe(true)
  })

  test('rejects more than 50 events and accepts exactly 50', () => {
    const events = (n: number) => Array.from({ length: n }, () => ping())
    expect(parseBatch(body(...events(MAX_EVENTS + 1)), NOW)).toEqual({
      ok: false,
      reason: 'batch_too_large'
    })
    expect(parseBatch(body(...events(MAX_EVENTS)), NOW).ok).toBe(true)
  })

  test('rejects a value outside the enum and a value of the wrong type', () => {
    expect(parseBatch(body(ping({}, { os: 'plan9' })), NOW)).toEqual({
      ok: false,
      reason: 'invalid_property',
      index: 0
    })
    expect(parseBatch(body(ping({}, { version: 7 })), NOW)).toEqual({
      ok: false,
      reason: 'invalid_property',
      index: 0
    })
  })

  test('checks boolean, integer and number values by type', () => {
    const catalog = parseCatalog({
      daily_ping: { flag: 'boolean', count: 'integer', ratio: 'number' }
    })
    const reasonFor = (properties: Record<string, unknown>) => {
      const result = parseBatch(body(ping({ properties })), NOW, catalog)
      return result.ok ? 'ok' : result.reason
    }
    expect(reasonFor({ flag: false, count: 3, ratio: 0.5 })).toBe('ok')
    expect(reasonFor({ flag: 'yes' })).toBe('invalid_property')
    expect(reasonFor({ count: 1.5 })).toBe('invalid_property')
    expect(reasonFor({ count: '3' })).toBe('invalid_property')
    expect(reasonFor({ ratio: '0.5' })).toBe('invalid_property')
  })

  test('names the index of the first bad event', () => {
    expect(parseBatch(body(ping(), ping({ event: 'evil' })), NOW)).toEqual({
      ok: false,
      reason: 'unknown_event',
      index: 1
    })
  })

  test('rejects broken envelopes', () => {
    expect(parseBatch('{', NOW)).toEqual({ ok: false, reason: 'invalid_json' })
    expect(parseBatch('[]', NOW)).toEqual({ ok: false, reason: 'invalid_shape' })
    expect(parseBatch(JSON.stringify({ batch: [ping()], api_key: 'phc_x' }), NOW)).toEqual({
      ok: false,
      reason: 'invalid_shape'
    })
    expect(parseBatch(body(), NOW)).toEqual({ ok: false, reason: 'empty_batch' })
  })

  test('rejects malformed event fields', () => {
    const reasonFor = (event: unknown) => {
      const result = parseBatch(body(event), NOW)
      return result.ok ? 'ok' : result.reason
    }
    expect(reasonFor(ping({ distinct_id: 'me@example.com' }))).toBe('invalid_shape')
    expect(reasonFor(ping({ uuid: 'not-a-uuid' }))).toBe('invalid_shape')
    expect(reasonFor(ping({ $set: { email: 'a@b.c' } }))).toBe('invalid_shape')
    expect(reasonFor(ping({ properties: ['linux'] }))).toBe('invalid_shape')
  })
})

describe('parseCatalog', () => {
  test('reads scalar and enum types', () => {
    const catalog = parseCatalog({
      app_started: { startup_ms: 'integer', version: 'semver', os: ['linux'] }
    })
    expect(catalog.get('app_started')?.get('startup_ms')).toBe('integer')
    expect(catalog.get('app_started')?.get('version')).toBe('semver')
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
