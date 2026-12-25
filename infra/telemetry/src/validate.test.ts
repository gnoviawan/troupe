import { describe, expect, test } from 'bun:test'
import fixture from '../fixtures/daily_ping.json'
import {
  CATALOG,
  MAX_EVENTS,
  MAX_EXCEPTION_LIST_BYTES,
  MAX_EXCEPTIONS,
  MAX_FRAMES,
  OWNER_KEYED_EVENTS,
  parseBatch,
  parseCatalog
} from './validate'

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

  test('accepts a campaign slug and rejects an email, a dotted hostname, a path or a long token', () => {
    const view = (utm_source: string) => ({
      event: 'landing_viewed',
      distinct_id: ID,
      uuid: UUID,
      timestamp: '2026-12-20T09:30:00Z',
      properties: { page: 'home', utm_source }
    })
    const reasonFor = (utm_source: string) => {
      const result = parseBatch(body(view(utm_source)), NOW)
      return result.ok ? 'ok' : result.reason
    }
    expect(reasonFor('x')).toBe('ok')
    expect(reasonFor('launch_2026-12')).toBe('ok')
    expect(reasonFor('a'.repeat(40))).toBe('ok')
    expect(reasonFor('a'.repeat(41))).toBe('invalid_property')
    expect(reasonFor('')).toBe('invalid_property')
    expect(reasonFor('me@example.com')).toBe('invalid_property')
    expect(reasonFor('news.ycombinator.com')).toBe('invalid_property')
    expect(reasonFor('/home/me')).toBe('invalid_property')
    expect(reasonFor('Launch')).toBe('invalid_property')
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

  test('accepts only a closed source for mcp_installed, never a server name', () => {
    const install = (source: string) =>
      parseBatch(body(ping({ event: 'mcp_installed', properties: { source } })), NOW)
    expect(install('registry').ok).toBe(true)
    expect(install('custom').ok).toBe(true)
    expect(install('io.github.someone/tool')).toEqual({
      ok: false,
      reason: 'invalid_property',
      index: 0
    })
  })

  test('accepts a heartbeat agent list only when every item is a listed agent', () => {
    const heartbeat = (agents_used: string) =>
      parseBatch(body(ping({ event: 'heartbeat', properties: { agents_used } })), NOW)
    expect(heartbeat('claude-acp,codex-acp,custom').ok).toBe(true)
    expect(heartbeat('').ok).toBe(true)
    for (const agents of ['claude-acp,/usr/bin/foo', 'claude-acp,,custom', 'free text']) {
      expect(heartbeat(agents)).toEqual({ ok: false, reason: 'invalid_property', index: 0 })
    }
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

  test('accepts only 64 lowercase hex characters in a hex64 field', () => {
    const catalog = parseCatalog({ daily_ping: { owner_hash: 'hex64' } })
    const reasonFor = (owner_hash: unknown) => {
      const result = parseBatch(body(ping({ properties: { owner_hash } })), NOW, catalog)
      return result.ok ? 'ok' : result.reason
    }
    expect(reasonFor('a'.repeat(64))).toBe('ok')
    expect(reasonFor('0123456789abcdef'.repeat(4))).toBe('ok')
    expect(reasonFor('A'.repeat(64))).toBe('invalid_property')
    expect(reasonFor('a'.repeat(63))).toBe('invalid_property')
    expect(reasonFor('a'.repeat(65))).toBe('invalid_property')
    expect(reasonFor('g'.repeat(64))).toBe('invalid_property')
    expect(reasonFor('72639723')).toBe('invalid_property')
    expect(reasonFor('me@example.com')).toBe('invalid_property')
  })

  test('Connect events are keyed by an owner hash and every other event by a UUID', () => {
    const hash = '0123456789abcdef'.repeat(4)
    const reasonFor = (event: string, distinct_id: string) => {
      const result = parseBatch(body(ping({ event, distinct_id, properties: {} })), NOW)
      return result.ok ? result.events[0]?.distinct_id : result.reason
    }
    for (const event of OWNER_KEYED_EVENTS) {
      expect(reasonFor(event, hash)).toBe(hash)
      expect(reasonFor(event, ID)).toBe('invalid_shape')
      expect(reasonFor(event, hash.slice(1))).toBe('invalid_shape')
      expect(reasonFor(event, '72639723')).toBe('invalid_shape')
    }
    expect(reasonFor('daily_ping', hash)).toBe('invalid_shape')
    expect(reasonFor('install_owner_observed', hash)).toBe('invalid_shape')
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

describe('exception_list properties', () => {
  const frame = (overrides: Record<string, unknown> = {}) => ({
    platform: 'custom',
    lang: 'rust',
    function: 'termul_manager_lib::telemetry::crash::record',
    filename: 'src/telemetry/crash.rs',
    lineno: 42,
    colno: 9,
    resolved: true,
    in_app: true,
    ...overrides
  })
  const exception = (overrides: Record<string, unknown> = {}) => ({
    type: 'panic',
    value: 'byte index 3 is out of bounds',
    mechanism: { handled: false, synthetic: false },
    stacktrace: { type: 'raw', frames: [frame()] },
    ...overrides
  })
  const crash = (list: unknown) => ({
    event: '$exception',
    distinct_id: ID,
    uuid: UUID,
    timestamp: '2026-12-20T09:30:00Z',
    properties: { $exception_list: list }
  })
  const reasonFor = (list: unknown) => {
    const result = parseBatch(body(crash(list)), NOW)
    return result.ok ? 'ok' : result.reason
  }

  test('passes a host $exception through to the forwarded event unchanged', () => {
    const list = [exception()]
    expect(parseBatch(body(crash(list)), NOW)).toEqual({
      ok: true,
      events: [
        {
          event: '$exception',
          distinct_id: ID,
          uuid: UUID,
          timestamp: '2026-12-20T09:30:00.000Z',
          properties: {
            $exception_list: [
              {
                type: 'panic',
                value: 'byte index 3 is out of bounds',
                mechanism: { handled: false, synthetic: false },
                stacktrace: {
                  type: 'raw',
                  frames: [
                    {
                      platform: 'custom',
                      lang: 'rust',
                      function: 'termul_manager_lib::telemetry::crash::record',
                      filename: 'src/telemetry/crash.rs',
                      lineno: 42,
                      colno: 9,
                      resolved: true,
                      in_app: true
                    }
                  ]
                }
              }
            ]
          }
        }
      ]
    })
  })

  test('accepts an exception with no stack trace and a frame with only the required keys', () => {
    expect(reasonFor([{ type: 'Error', value: 'render failed' }])).toBe('ok')
    expect(
      reasonFor([
        exception({
          stacktrace: {
            type: 'raw',
            frames: [{ platform: 'custom', lang: 'javascript', function: 'onClick' }]
          }
        })
      ])
    ).toBe('ok')
  })

  test('rejects a key outside the schema at every level', () => {
    expect(reasonFor([exception({ module: '/home/alice/app' })])).toBe('invalid_property')
    expect(
      reasonFor([exception({ mechanism: { handled: true, synthetic: false, data: {} } })])
    ).toBe('invalid_property')
    expect(
      reasonFor([exception({ stacktrace: { type: 'raw', frames: [frame({ vars: { a: 1 } })] } })])
    ).toBe('invalid_property')
    expect(
      reasonFor([exception({ stacktrace: { type: 'raw', frames: [frame()], registers: {} } })])
    ).toBe('invalid_property')
  })

  test('rejects wrong value types, unknown enum values and missing required keys', () => {
    expect(reasonFor('panic')).toBe('invalid_property')
    expect(reasonFor([])).toBe('invalid_property')
    expect(reasonFor([exception({ value: 7 })])).toBe('invalid_property')
    expect(reasonFor([{ type: 'panic' }])).toBe('invalid_property')
    expect(reasonFor([exception({ mechanism: { handled: 'no' } })])).toBe('invalid_property')
    expect(reasonFor([exception({ stacktrace: { type: 'resolved', frames: [frame()] } })])).toBe(
      'invalid_property'
    )
    expect(reasonFor([exception({ stacktrace: { type: 'raw', frames: [] } })])).toBe(
      'invalid_property'
    )
    const withFrame = (overrides: Record<string, unknown>) =>
      reasonFor([exception({ stacktrace: { type: 'raw', frames: [frame(overrides)] } })])
    expect(withFrame({ lang: 'python' })).toBe('invalid_property')
    expect(withFrame({ platform: 'node' })).toBe('invalid_property')
    expect(withFrame({ lineno: -1 })).toBe('invalid_property')
    expect(withFrame({ colno: 1.5 })).toBe('invalid_property')
    expect(withFrame({ function: undefined })).toBe('invalid_property')
  })

  test('caps every string at 512 chars', () => {
    expect(reasonFor([exception({ value: 'x'.repeat(512) })])).toBe('ok')
    expect(reasonFor([exception({ value: 'x'.repeat(513) })])).toBe('string_too_long')
    expect(
      reasonFor([
        exception({ stacktrace: { type: 'raw', frames: [frame({ filename: 'x'.repeat(513) })] } })
      ])
    ).toBe('string_too_long')
  })

  test('caps the number of exceptions and frames', () => {
    const frames = (n: number) => Array.from({ length: n }, () => frame())
    const exceptions = (n: number) => Array.from({ length: n }, () => exception())
    expect(MAX_EXCEPTIONS).toBe(4)
    expect(MAX_FRAMES).toBe(50)
    expect(reasonFor(exceptions(4))).toBe('ok')
    expect(reasonFor(exceptions(5))).toBe('invalid_property')
    expect(reasonFor([exception({ stacktrace: { type: 'raw', frames: frames(50) } })])).toBe('ok')
    expect(reasonFor([exception({ stacktrace: { type: 'raw', frames: frames(51) } })])).toBe(
      'invalid_property'
    )
  })

  test('rejects a list over 64 KiB that is otherwise within every per-field cap', () => {
    const wide = frame({ function: 'f'.repeat(512), filename: 'p'.repeat(512) })
    const list = Array.from({ length: 2 }, () =>
      exception({ stacktrace: { type: 'raw', frames: Array.from({ length: 50 }, () => wide) } })
    )
    expect(new TextEncoder().encode(JSON.stringify(list)).length).toBeGreaterThan(
      MAX_EXCEPTION_LIST_BYTES
    )
    expect(MAX_EXCEPTION_LIST_BYTES).toBe(65_536)
    expect(reasonFor(list)).toBe('property_too_large')
    expect(reasonFor(list.slice(0, 1))).toBe('ok')
  })

  test('the bundled catalog types $exception_list as exception_list', () => {
    expect(CATALOG.get('$exception')?.get('$exception_list')).toBe('exception_list')
  })

  test('accepts an exception and daily chat opens only from a client in the catalog', () => {
    const accepts = (event: string, properties: Record<string, unknown>) =>
      parseBatch(body({ ...crash([exception()]), event, properties }), NOW).ok
    for (const client of ['react-web', 'react-desktop', 'rune-web', 'rune-desktop']) {
      expect(accepts('$exception', { $exception_list: [exception()], client })).toBe(true)
      expect(accepts('chat_opens_daily', { client, opens_200_400ms: 12, opens_5000ms_up: 0 })).toBe(
        true
      )
    }
    expect(accepts('$exception', { $exception_list: [exception()], client: '/home/me' })).toBe(
      false
    )
    const client = 'rune-web'
    expect(accepts('chat_opens_daily', { client, opens_200_400ms: 1.5 })).toBe(false)
    expect(accepts('chat_opens_daily', { client, opens_300_400ms: 1 })).toBe(false)
    expect(accepts('chat_opens_daily', { client, chat: 'x' })).toBe(false)
  })
})

describe('the program an event is about', () => {
  const program = { version: '0.8.0', os: 'linux', surface: 'server' }
  const events: Record<string, Record<string, unknown>> = {
    $exception: { $exception_list: [{ type: 'panic', value: 'boom' }] },
    agent_failed: { agent: 'claude-acp', class: 'timeout', stage: 'initialize' },
    writer_unhealthy: { reason: 'io' },
    update_failed: { stage: 'check' },
    app_started: { startup_ms: 420, error_reports: true },
    chat_opens_daily: { opens_200_400ms: 3, client: 'rune-desktop' }
  }
  const accepts = (event: string, properties: Record<string, unknown>) =>
    parseBatch(body(ping({ event, properties })), NOW).ok

  test.each(Object.entries(events))('%s takes it, whole or in part', (event, properties) => {
    expect(accepts(event, { ...properties, ...program })).toBe(true)
    expect(accepts(event, properties)).toBe(true)
    for (const [key, value] of Object.entries(program)) {
      expect(accepts(event, { ...properties, [key]: value })).toBe(true)
      expect(accepts(event, { ...properties, ...program, [key]: '/home/me' })).toBe(false)
    }
  })

  test('error_reports is true or false', () => {
    expect(accepts('app_started', { error_reports: false })).toBe(true)
    expect(accepts('app_started', { error_reports: 'granted' })).toBe(false)
  })
})

describe('frames that PostHog symbolicates', () => {
  const native = {
    platform: 'native',
    instruction_addr: '0x5939a3fc13b5',
    lang: 'rust',
    function: 'termul_manager_lib::acp::open_project',
    resolved: false,
    in_app: true
  }
  const script = {
    platform: 'web:javascript',
    chunk_id: 'assets/highlighted-body-KQOG7T2V-k9TE3lth.js',
    lang: 'javascript',
    function: 't',
    filename: 'assets/<token>.js',
    lineno: 1,
    colno: 2048,
    resolved: false,
    in_app: true
  }
  const image = {
    debug_id: 'eec1180a-1c32-ec49-8790-5d1c135c457e',
    image_addr: '0x5939a3fa7000',
    image_size: 415_402
  }
  const crash = (frames: unknown[], images?: unknown) =>
    parseBatch(
      body({
        event: '$exception',
        distinct_id: ID,
        uuid: UUID,
        timestamp: '2026-12-20T09:30:00Z',
        properties: {
          $exception_list: [{ type: 'panic', value: 'boom', stacktrace: { type: 'raw', frames } }],
          ...(images === undefined ? {} : { $debug_images: images })
        }
      }),
      NOW
    )
  const reasonFor = (frames: unknown[], images?: unknown) => {
    const result = crash(frames, images)
    return result.ok ? 'ok' : result.reason
  }

  test('passes a native frame and its debug image through unchanged', () => {
    const result = crash([native], [image])
    expect(result.ok && result.events[0]?.properties).toEqual({
      $exception_list: [
        { type: 'panic', value: 'boom', stacktrace: { type: 'raw', frames: [native] } }
      ],
      $debug_images: [image]
    })
  })

  test('passes a script frame through with its chunk id', () => {
    const result = crash([script])
    expect(result.ok && result.events[0]?.properties).toEqual({
      $exception_list: [
        { type: 'panic', value: 'boom', stacktrace: { type: 'raw', frames: [script] } }
      ]
    })
  })

  test('accepts only a hex instruction address', () => {
    expect(reasonFor([{ ...native, instruction_addr: '0xffffffffffffffff' }])).toBe('ok')
    for (const instruction_addr of [
      '5939a3fc13b5',
      '0x',
      '0xABC',
      '0x10000000000000000',
      '0x1f /home/alice',
      42
    ]) {
      expect(reasonFor([{ ...native, instruction_addr }])).toBe('invalid_property')
    }
  })

  test('accepts only the path of a built script as a chunk id', () => {
    for (const chunk_id of [
      'https://host.internal/assets/index.js',
      '/home/alice/assets/index.js',
      'assets/sub/index.js',
      'assets/my notes.js',
      'assets/index.css',
      'assets/.js',
      'assets/index.js\n',
      `assets/${'a'.repeat(201)}.js`
    ]) {
      expect(reasonFor([{ ...script, chunk_id }])).toBe('invalid_property')
    }
  })

  test('accepts an ELF id in lower case and a Mach-O id in upper case', () => {
    expect(reasonFor([native], [{ ...image, debug_id: image.debug_id.toUpperCase() }])).toBe('ok')
    for (const debug_id of [
      'EEC1180a-1c32-ec49-8790-5d1c135c457e',
      'eec1180a1c32ec4987905d1c135c457e',
      '/usr/bin/troupe-server',
      ''
    ]) {
      expect(reasonFor([native], [{ ...image, debug_id }])).toBe('invalid_property')
    }
  })

  test('takes one debug image, with no path and nothing but its three keys', () => {
    expect(reasonFor([native], [image, image])).toBe('invalid_property')
    expect(reasonFor([native], [])).toBe('invalid_property')
    expect(reasonFor([native], image)).toBe('invalid_property')
    expect(reasonFor([native], [{ ...image, code_file: '/home/alice/troupe-server' }])).toBe(
      'invalid_property'
    )
    expect(reasonFor([native], [{ ...image, image_size: -1 }])).toBe('invalid_property')
    expect(reasonFor([native], [{ debug_id: image.debug_id }])).toBe('invalid_property')
  })

  test('the bundled catalog gives debug images to exceptions only', () => {
    const events = [...CATALOG].filter(([, properties]) => properties.has('$debug_images'))
    expect(events.map(([event]) => event)).toEqual(['$exception'])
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

  test('accepts daily agent usage only for a listed agent and a listed model', () => {
    const usage = (properties: Record<string, unknown>) =>
      parseBatch(
        body(
          ping({
            event: 'agent_usage_daily',
            properties: {
              agent: 'claude-acp',
              model: 'claude-opus-5-5',
              turns: 3,
              tokens_reported: false,
              ...properties
            }
          })
        ),
        NOW
      )
    expect(usage({}).ok).toBe(true)
    expect(
      usage({
        model: 'custom',
        tokens_reported: true,
        input_tokens: 101,
        output_tokens: 42,
        cache_tokens: 1150,
        thought_tokens: Number.MAX_SAFE_INTEGER
      }).ok
    ).toBe(true)
    for (const bad of [
      { model: 'acme/secret-finetune' },
      { agent: '/usr/bin/my-agent' },
      { turns: '3' },
      { tokens_reported: 'yes' }
    ]) {
      expect(usage(bad)).toEqual({ ok: false, reason: 'invalid_property', index: 0 })
    }
  })

  test('reads a list type and rejects an empty or malformed one', () => {
    const catalog = parseCatalog({ heartbeat: { agents_used: { list: ['gemini'] } } })
    expect(catalog.get('heartbeat')?.get('agents_used')).toEqual({ list: ['gemini'] })
    expect(() => parseCatalog({ heartbeat: { agents_used: { list: [] } } })).toThrow(
      'catalog: heartbeat.agents_used has an invalid type'
    )
    expect(() => parseCatalog({ heartbeat: { agents_used: { list: ['a'], extra: 1 } } })).toThrow(
      'catalog: heartbeat.agents_used has an invalid type'
    )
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
