import { createHash } from 'node:crypto'
import { resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { queryText } from './dashboards'
import { HEALTH_FIELDS } from './fragments'
import { INSIGHTS } from './insights'
import { type CapturedEvent, PostHogProject, parseTarget, readSecrets } from './posthog'

/** Marks every seeded event. An event's ID comes from its position, so add new ones at the end. If an
 * old one has to change, change this value too. */
export const SEED = 'test-data-2026-12-22'
/** The seed is written for this moment, a Tuesday, and so are the expected rows. */
const SEED_NOW = '2026-12-22 22:00:00'
const FIRST_HOUR = 10

type Properties = Record<string, unknown>
type Cell = string | number | null

const hex64 = (letter: string): string => letter.repeat(64)
const install = (cohort: string, index: number): string =>
  `7e57da7a-${cohort.repeat(4)}-4000-8000-${String(index).padStart(12, '0')}`
const range = (count: number): number[] => [...Array(count).keys()]

const BUILD_ONE = '7e57da7a-0000-4000-8000-00000000000a'
const BUILD_TWO = '7e57da7a-0000-4000-8000-00000000000b'

export function seedEvents(): CapturedEvent[] {
  const events: CapturedEvent[] = []
  const add = (
    event: string,
    who: string,
    day: string,
    properties: Properties = {},
    hour = FIRST_HOUR
  ): void => {
    const digest = createHash('sha256').update(`${SEED} ${events.length}`).digest('hex')
    events.push({
      event,
      distinct_id: who,
      uuid: `${digest.slice(0, 8)}-${digest.slice(8, 12)}-4${digest.slice(13, 16)}-8${digest.slice(17, 20)}-${digest.slice(20, 32)}`,
      timestamp: `${day}T${String(hour).padStart(2, '0')}:00:00.000Z`,
      properties
    })
  }
  const sendAgain = (): void => {
    const last = events.at(-1)
    if (last) events.push({ ...last })
  }
  const a = (index: number) => install('a', index)
  const b = (index: number) => install('b', index)
  const c = (index: number) => install('c', index)
  const visit = (index: number) => install('d', index)

  for (const i of range(10)) {
    const day = i < 5 ? '2026-10-12' : '2026-10-14'
    add('install_first_seen', a(i), day, { first_version: '0.6.0' })
    if (i < 8) add('first_chat', a(i), day)
    if (i < 9) add('chat_started', a(i), day, { agent: 'claude-acp' })
    if (i < 7) add('first_turn', a(i), day)
    if (i < 8) add('active_day', a(i), day)
  }
  add('install_first_seen', a(0), '2026-10-14', { first_version: '0.6.0' })
  const laterDays: [number, string[]][] = [
    [0, ['2026-10-19', '2026-10-26', '2026-11-02', '2026-11-09']],
    [1, ['2026-10-25', '2026-11-01', '2026-11-08']],
    [2, ['2026-10-20', '2026-10-27', '2026-11-03']],
    [3, ['2026-10-21', '2026-10-28']],
    [4, ['2026-10-22']]
  ]
  for (const [i, days] of laterDays) for (const day of days) add('active_day', a(i), day)
  add('telemetry_opted_out', a(8), '2026-10-15')
  add('telemetry_opted_out', a(9), '2026-10-15')
  add('telemetry_opted_out', a(9), '2026-10-16')
  add('crew_member_hired', a(0), '2026-10-20')

  for (const i of range(4)) {
    add('install_first_seen', b(i), '2026-11-30', { first_version: '0.6.0' })
    add('chat_started', b(i), '2026-11-30', { agent: 'opencode' })
    add('active_day', b(i), '2026-11-30')
  }
  add('active_day', b(0), '2026-12-07')
  add('active_day', b(1), '2026-12-13')
  add('mcp_installed', b(0), '2026-12-01', { source: 'registry' })
  add('mcp_installed', b(1), '2026-12-01', { source: 'custom' })
  const heartbeats = [
    { chats_7d: 10, subagents_7d: 2, terminals_7d: 3, idle_rss_mb: 120 },
    { chats_7d: 2, subagents_7d: 0, terminals_7d: 1, idle_rss_mb: 200 },
    { chats_7d: 0, subagents_7d: 0, terminals_7d: 0, idle_rss_mb: 160 },
    { chats_7d: 4, subagents_7d: 0, terminals_7d: 0 }
  ]
  heartbeats.forEach((week, i) => {
    add('heartbeat', b(i), '2026-12-07', { ...week, agents_used: 'opencode' })
  })
  add('update_failed', b(0), '2026-12-08', { stage: 'download', surface: 'server' })

  for (const i of range(5)) {
    add('install_first_seen', c(i), '2026-12-15', { first_version: i < 4 ? '0.7.0' : '0.7.576' })
    add('active_day', c(i), '2026-12-15')
  }
  for (const i of range(3)) add('active_day', c(i), '2026-12-21')
  add('active_day', c(0), '2026-12-22')
  for (const [i, agent] of [
    [0, 'claude-acp'],
    [0, 'claude-acp'],
    [1, 'codex-acp'],
    [2, 'custom']
  ] as const) {
    add('chat_started', c(i), '2026-12-15', { agent })
  }
  add('telemetry_opted_out', c(4), '2026-12-16')

  const owned: [string, string, string][] = [
    [b(0), '2026-12-01', hex64('a')],
    [c(0), '2026-12-15', hex64('a')],
    [c(1), '2026-12-15', hex64('a')],
    [c(2), '2026-12-15', hex64('c')],
    [c(2), '2026-12-16', hex64('b')]
  ]
  for (const [who, day, owner_hash] of owned)
    add('install_owner_observed', who, day, { owner_hash })
  add('connect_linked', c(3), '2026-12-15')
  add('device_paired', c(0), '2026-12-15')
  add('crew_member_hired', c(1), '2026-12-15')
  add('crew_member_hired', c(1), '2026-12-16')
  for (const _ of range(3)) add('automation_run', c(0), '2026-12-15')
  for (const owner of ['a', 'b']) add('connect_signed_up', hex64(owner), '2026-12-15')
  for (const _ of range(2)) add('connect_host_linked', hex64('a'), '2026-12-15')
  for (const owner of ['a', 'a', 'b']) {
    add('connect_relay_session_started', hex64(owner), '2026-12-15')
  }

  for (const i of range(3)) add('acquisition_answered', a(i), '2026-10-12', { source: 'github' })
  add('acquisition_answered', a(3), '2026-10-12', { source: 'youtube' })
  add('acquisition_answered', b(0), '2026-11-30', { source: 'x' })
  add('acquisition_answered', c(0), '2026-12-15', { source: 'friend' })
  add('acquisition_answered', c(0), '2026-12-16', { source: 'github' })
  add('onboarding_step', c(0), '2026-12-15', { step: 'project', outcome: 'completed' })
  add('onboarding_step', c(1), '2026-12-15', { step: 'project', outcome: 'skipped' })
  add('onboarding_step', c(2), '2026-12-15', { step: 'project', outcome: 'skipped' })
  add('onboarding_step', c(2), '2026-12-15', { step: 'project', outcome: 'completed' }, 11)
  add('onboarding_step', c(3), '2026-12-15', { step: 'privacy', outcome: 'completed' })

  const campaign = { utm_source: 'test-data', utm_campaign: 'test-launch' }
  for (const i of range(6)) {
    add('landing_viewed', visit(i), '2026-12-10', { page: 'home', ...campaign })
  }
  sendAgain()
  for (const i of range(4)) add('landing_viewed', visit(10 + i), '2026-12-10', { page: 'pricing' })
  const macos = { page: 'home', os: 'macos', channel: 'stable' }
  add('download_clicked', visit(0), '2026-12-10', { ...macos, ...campaign })
  add('download_clicked', visit(1), '2026-12-10', { ...macos, ...campaign })
  add('download_clicked', visit(10), '2026-12-10', {
    page: 'home',
    os: 'windows',
    channel: 'nightly'
  })

  const ping = (index: number, day: string, properties: Properties) =>
    add('daily_ping', install('e', index), day, { arch: 'x86_64', ...properties })
  const stable = { channel: 'stable', version: '0.7.0', surface: 'desktop' }
  const nightly = { channel: 'nightly', surface: 'server', os: 'linux' }
  for (const i of range(3)) ping(i, '2026-12-21', { ...stable, os: 'macos' })
  for (const i of range(2)) ping(3 + i, '2026-12-21', { ...nightly, version: '0.7.576' })
  ping(5, '2026-12-21', { ...nightly, version: '0.7.577' })
  for (const i of range(4)) ping(6 + i, '2026-12-22', { ...stable, os: 'windows' })

  const usage = (
    who: string,
    day: string,
    [agent, model]: [string, string],
    turns: number,
    tokens?: [input: number, output: number, cache: number],
    thought?: number
  ) =>
    add(
      'agent_usage_daily',
      who,
      day,
      {
        agent,
        model,
        turns,
        tokens_reported: tokens !== undefined,
        ...(tokens && {
          input_tokens: tokens[0],
          output_tokens: tokens[1],
          cache_tokens: tokens[2]
        }),
        ...(thought && { thought_tokens: thought })
      },
      12
    )
  const opus: [string, string] = ['claude-acp', 'claude-opus-5-6']
  const sol: [string, string] = ['codex-acp', 'gpt-6-sol']
  usage(b(0), '2026-12-07', sol, 3, [10, 20, 30])
  usage(c(0), '2026-12-15', opus, 10, [1000, 2000, 30000])
  usage(c(0), '2026-12-15', ['claude-acp', 'claude-haiku-4-5'], 0, [100, 200, 700])
  usage(c(1), '2026-12-16', sol, 5, [500, 900, 4000], 300)
  usage(c(2), '2026-12-16', ['cursor', 'custom'], 4)
  usage(c(1), '2026-12-21', opus, 2, [50, 60, 100])
  usage(c(0), '2026-12-21', opus, 6, [600, 1200, 9000])
  sendAgain()

  const exception = (
    who: string,
    day: string,
    [type, value]: [string, string],
    extra: Properties = {}
  ) =>
    add('$exception', who, day, {
      $exception_list: [
        { type, value: `TEST DATA ${value}`, mechanism: { handled: false, synthetic: false } }
      ],
      ...extra
    })
  const build = (debug_id: string) => ({
    $debug_images: [{ debug_id, image_addr: '0x1000', image_size: 4096 }]
  })
  const outOfBounds: [string, string] = ['panic', 'index out of bounds']
  exception(c(0), '2026-12-20', outOfBounds, build(BUILD_ONE))
  exception(c(0), '2026-12-21', outOfBounds, build(BUILD_ONE))
  exception(c(0), '2026-12-21', outOfBounds, build(BUILD_ONE))
  exception(c(1), '2026-12-21', outOfBounds, build(BUILD_ONE))
  exception(c(2), '2026-12-21', outOfBounds, build(BUILD_TWO))
  for (const _ of range(2)) {
    exception(c(3), '2026-12-21', ['TypeError', 'undefined is not a function'], {
      client: 'react-web'
    })
  }
  exception(c(4), '2026-12-18', ['panic', 'unwrap on a None value'], { client: 'rune-web' })

  const failed = (who: string, day: string, agent: string, stage: string, failure: string) =>
    add('agent_failed', who, day, {
      agent,
      stage,
      class: failure,
      fingerprint: `${agent}:${failure}:${stage}`
    })
  failed(c(0), '2026-12-20', 'claude-acp', 'running', 'crashed')
  for (const i of [0, 0, 0, 1, 2]) {
    failed(c(i), '2026-12-21', 'claude-acp', 'running', 'crashed')
  }
  failed(b(0), '2026-12-21', 'codex-acp', 'spawn', 'unavailable')
  for (const i of [0, 0, 0, 0, 0, 1]) {
    add('writer_unhealthy', c(i), '2026-12-16', { reason: 'disk_full' })
  }

  const started = (who: string, day: string, startup_ms: number) =>
    add('app_started', who, day, { startup_ms }, 11)
  started(c(0), '2026-12-15', 100)
  started(c(1), '2026-12-15', 200)
  started(c(2), '2026-12-15', 300)
  started(c(0), '2026-12-17', 900)
  started(c(3), '2026-12-21', 400)
  const opened = (who: string, day: string, client: string, latency_ms: number) =>
    add('chat_opened', who, day, { client, latency_ms }, 11)
  opened(c(0), '2026-12-15', 'react-web', 50)
  opened(c(0), '2026-12-15', 'react-web', 100)
  opened(c(1), '2026-12-15', 'rune-web', 250)
  opened(c(1), '2026-12-18', 'rune-web', 1000)

  // Two releases in November, before the 28-day windows. The events above have no version, as from a
  // build that does not send one.
  const f = (index: number) => install('f', index)
  const about = (version: string) => ({
    [HEALTH_FIELDS.version]: version,
    os: 'linux',
    surface: 'server'
  })
  const good = about('0.6.1')
  const bad = about('0.6.2')
  const boot = (i: number, day: string, build: Properties, startup_ms: number, reports: boolean) =>
    add('app_started', f(i), day, {
      startup_ms,
      [HEALTH_FIELDS.errorReports]: reports,
      ...build
    })
  boot(0, '2026-11-16', good, 100, true)
  boot(0, '2026-11-17', good, 120, true)
  boot(1, '2026-11-16', good, 200, true)
  boot(2, '2026-11-16', good, 300, true)
  boot(3, '2026-11-16', good, 400, true)
  boot(4, '2026-11-16', good, 500, false)
  boot(0, '2026-11-18', bad, 1000, true)
  boot(1, '2026-11-18', bad, 1100, true)
  boot(2, '2026-11-18', bad, 1200, false)
  boot(5, '2026-11-18', bad, 1300, true)
  boot(6, '2026-11-18', bad, 1400, true)
  boot(7, '2026-11-18', bad, 1500, true)

  for (const i of [1, 3, 3, 4]) exception(f(i), '2026-11-17', outOfBounds, good)
  for (const i of [0, 2]) exception(f(i), '2026-11-19', outOfBounds, bad)
  exception(f(5), '2026-11-19', outOfBounds)
  exception(f(5), '2026-11-19', outOfBounds, { client: 'rune-desktop', ...bad })
  exception(f(6), '2026-11-19', ['TypeError', 'undefined is not a function'], {
    client: 'react-web',
    ...bad
  })

  const failedOn = (i: number, build: Properties, agent: string) =>
    add('agent_failed', f(i), '2026-11-19', {
      agent,
      stage: 'running',
      class: 'crashed',
      fingerprint: `${agent}:crashed:running`,
      ...build
    })
  for (const i of [0, 0, 4]) failedOn(i, good, 'claude-acp')
  for (const i of [1, 6]) failedOn(i, bad, 'claude-acp')
  failedOn(5, bad, 'codex-acp')

  const showed = (i: number, client: string, latency_ms: number, build: Properties = {}) =>
    add('chat_opened', f(i), '2026-11-19', { client, latency_ms, ...build })
  showed(0, 'react-web', 50, good)
  showed(1, 'react-web', 100, good)
  showed(2, 'react-web', 150, good)
  showed(0, 'react-web', 200, bad)
  showed(1, 'rune-web', 300, bad)
  showed(0, 'react-web', 800)

  // Newer than 0.6.2 by number, older by text.
  boot(8, '2026-11-18', about('0.6.10-nightly'), 700, true)
  return events
}

/** Worked out by hand from the seed, never copied from a query result. A long daily series lists only
 * the days that decide something. */
export const EXPECTED: Record<string, Cell[][]> = {
  'active-installs': [
    ['2026-12-15', 5, 6, 9],
    ['2026-12-22', 1, 3, 9]
  ],
  people: [
    ['2026-10-12', 8, 0, 0],
    ['2026-10-19', 5, 0, 0],
    ['2026-10-26', 4, 0, 0],
    ['2026-11-02', 3, 0, 0],
    ['2026-11-09', 1, 0, 0],
    ['2026-11-30', 4, 1, 1],
    ['2026-12-07', 2, 1, 1],
    ['2026-12-14', 5, 3, 2],
    ['2026-12-21', 3, 3, 2]
  ],
  retention: [
    ['2026-10-12', 10, 50, 40, 30, 10, 0, 0, 0],
    ['2026-11-30', 4, 50, null, null, null, null, null, null],
    ['2026-12-14', 5, null, null, null, null, null, null, null]
  ],
  'activation-funnel': [
    ['1. Installed', 10, 100],
    ['2. Started a chat', 9, 90],
    ['3. Sent a prompt', 8, 80],
    ['4. Active in week 2', 5, 50],
    ['5. Active in week 4', 3, 30]
  ],
  acquisition: [
    ['no answer', 13, 68.4],
    ['github', 4, 21.1],
    ['x', 1, 5.3],
    ['youtube', 1, 5.3]
  ],
  'website-sources': [
    ['test-data', 'test-launch', 6, 2],
    ['none', 'none', 4, 1]
  ],
  'download-clicks': [
    ['2026-12-07', 'macos stable', 2],
    ['2026-12-07', 'windows nightly', 1]
  ],
  'pings-by-version': [
    ['2026-12-21', '0.7.0', 3],
    ['2026-12-21', 'nightly 0.7', 3],
    ['2026-12-22', '0.7.0', 4]
  ],
  'pings-by-platform': [
    ['2026-12-21', 'linux server', 3],
    ['2026-12-21', 'macos desktop', 3],
    ['2026-12-22', 'windows desktop', 4]
  ],
  'ping-coverage': [
    ['2026-12-21', 6, 4],
    ['2026-12-22', 4, 1]
  ],
  'opt-out': [
    ['2026-10-12', 10, 2, 20],
    ['2026-11-30', 4, 0, 0],
    ['2026-12-14', 5, 1, 20]
  ],
  'turns-by-agent': [
    ['2026-12-07', 'codex-acp', 3],
    ['2026-12-14', 'claude-acp', 10],
    ['2026-12-14', 'codex-acp', 5],
    ['2026-12-14', 'cursor', 4],
    ['2026-12-21', 'claude-acp', 8]
  ],
  'turns-by-model': [
    ['2026-12-07', 'gpt-6-sol', 3],
    ['2026-12-14', 'claude-opus-5-6', 10],
    ['2026-12-14', 'custom', 4],
    ['2026-12-14', 'gpt-6-sol', 5],
    ['2026-12-21', 'claude-opus-5-6', 8]
  ],
  'tokens-by-model': [
    ['2026-12-07', 'gpt-6-sol', 60],
    ['2026-12-14', 'claude-haiku-4-5', 1000],
    ['2026-12-14', 'claude-opus-5-6', 33000],
    ['2026-12-14', 'gpt-6-sol', 5400],
    ['2026-12-21', 'claude-opus-5-6', 11010]
  ],
  'agent-model-usage': [
    ['claude-acp', 'claude-opus-5-6', 2, 18, 1650, 3260, 39100, 100],
    ['codex-acp', 'gpt-6-sol', 2, 8, 510, 920, 4030, 100],
    ['cursor', 'custom', 1, 4, 0, 0, 0, 0],
    ['claude-acp', 'claude-haiku-4-5', 1, 0, 100, 200, 700, null]
  ],
  'agent-share': [
    ['claude-acp', 2, 22.2],
    ['codex-acp', 2, 22.2],
    ['cursor', 1, 11.1]
  ],
  'chats-by-agent': [
    ['2026-10-12', 'claude-acp', 9],
    ['2026-11-30', 'opencode', 4],
    ['2026-12-14', 'claude-acp', 2],
    ['2026-12-14', 'codex-acp', 1],
    ['2026-12-14', 'custom', 1]
  ],
  'feature-share': [
    ['Troupe Connect', 5, 55.6],
    ['MCP server', 2, 22.2],
    ['Terminals', 2, 22.2],
    ['Automations', 1, 11.1],
    ['Crew', 1, 11.1],
    ['Paired device', 1, 11.1],
    ['Sub-agents', 1, 11.1]
  ],
  'connect-people': [['2026-12-14', 2, 1, 2]],
  'weekly-intensity': [['2026-12-07', 4, 10]],
  'onboarding-project': [
    ['picked a project', 2],
    ['skipped', 1]
  ],
  'crash-installs': [
    ['2026-11-17', 'host crash', 3],
    ['2026-11-19', 'host crash', 3],
    ['2026-11-19', 'react-web error', 1],
    ['2026-11-19', 'rune-desktop crash', 1],
    ['2026-12-18', 'rune-web crash', 1],
    ['2026-12-20', 'host crash', 1],
    ['2026-12-21', 'host crash', 3],
    ['2026-12-21', 'react-web error', 1]
  ],
  'crash-free-by-version': [
    ['0.6.10-nightly', 1, 0, 100, 0],
    ['0.6.2', 5, 1, 80, 1],
    ['0.6.1', 4, 2, 50, 1],
    ['unknown', 0, 0, null, 4]
  ],
  'crashes-by-version': [
    ['0.6.2', 'host', 2, 0, '2026-11-19'],
    ['0.6.2', 'rune-desktop', 1, 0, '2026-11-19'],
    ['0.6.2', 'react-web', 0, 1, '2026-11-19'],
    ['0.6.1', 'host', 3, 0, '2026-11-17'],
    ['unknown', 'host', 4, 0, '2026-12-21'],
    ['unknown', 'rune-web', 1, 0, '2026-12-18'],
    ['unknown', 'react-web', 0, 1, '2026-12-21']
  ],
  'agent-failures-by-version': [
    ['0.6.2', 'claude-acp', 5, 2, 40, 0],
    ['0.6.2', 'codex-acp', 5, 1, 20, 0],
    ['0.6.1', 'claude-acp', 4, 1, 25, 1],
    ['unknown', 'claude-acp', 0, 0, null, 3],
    ['unknown', 'codex-acp', 0, 0, null, 1]
  ],
  'top-errors': [
    ['host', 'panic', 'TEST DATA index out of bounds', 3, 5, '2026-12-21'],
    ['react-web', 'TypeError', 'TEST DATA undefined is not a function', 1, 2, '2026-12-21'],
    ['rune-web', 'panic', 'TEST DATA unwrap on a None value', 1, 1, '2026-12-18']
  ],
  'agent-failures': [
    ['claude-acp', 'running', 'crashed', 3],
    ['codex-acp', 'spawn', 'unavailable', 1]
  ],
  'save-and-update-failures': [
    ['2026-12-07', 'update failed, download', 1],
    ['2026-12-14', 'save failed, disk_full', 2]
  ],
  speed: [
    ['2026-11-16', 700, 1500, 200, 800],
    ['2026-12-14', 300, 900, 250, 1000],
    ['2026-12-21', 400, 400, null, null]
  ],
  'speed-by-version': [
    ['0.6.10-nightly', 1, 1, 700, 700, 0, null, null],
    ['0.6.2', 6, 6, 1300, 1500, 2, 300, 300],
    ['0.6.1', 5, 6, 300, 500, 3, 100, 150],
    ['unknown', 5, 5, 300, 900, 5, 250, 1000]
  ],
  'chat-open-by-client': [
    ['react-web', 1, 2, 100, 100],
    ['rune-web', 1, 2, 1000, 1000]
  ],
  memory: [['2026-12-07', 160, 200]],
  'crash-spike': [['host', 3, 1, 1]],
  'agent-failure-spike': [
    ['claude-acp', 3, 1, 1],
    ['codex-acp', 1, 0, 0]
  ]
}

/** The shipped query, limited to the seed and answered as of the seed's own moment. */
export function onSeed(sql: string): string {
  return sql
    .replaceAll(
      'FROM events',
      `FROM (SELECT uuid, event, distinct_id, timestamp, properties FROM events WHERE properties.troupe_seed = '${SEED}') AS events`
    )
    .replaceAll('now()', `toDateTime('${SEED_NOW}')`)
}

const COMPARED_BY_DAY = new Set(['active-installs', 'ping-coverage'])

async function check(project: PostHogProject): Promise<number> {
  let failures = 0
  for (const { key } of INSIGHTS) {
    const expected = EXPECTED[key]
    if (!expected) {
      console.log(`skip ${key}: not seeded`)
      continue
    }
    const { rows } = await project.query(onSeed(queryText(key)))
    const compared = COMPARED_BY_DAY.has(key)
      ? rows.filter(([day]) => expected.some(([wanted]) => wanted === day))
      : rows
    const same = JSON.stringify(compared) === JSON.stringify(expected)
    if (!same) failures += 1
    console.log(`${same ? 'ok  ' : 'FAIL'} ${key}`)
    if (!same)
      console.log(`  expected ${JSON.stringify(expected)}\n  got      ${JSON.stringify(compared)}`)
  }
  return failures
}

async function main(argv: readonly string[]): Promise<void> {
  const target = parseTarget(argv)
  if (target.target !== 'staging') throw new Error('Test data goes to staging only')
  const project = await PostHogProject.open(target, readSecrets(), fetch)
  if (argv.includes('--check')) {
    const failures = await check(project)
    if (failures > 0) throw new Error(`${failures} insights do not match the seed`)
    return
  }
  const events = seedEvents().map((event) => ({
    ...event,
    properties: { ...event.properties, troupe_seed: SEED }
  }))
  if (!argv.includes('--apply')) {
    console.log(
      `${events.length} test events for project ${project.id}. Nothing is sent without --apply.`
    )
    return
  }
  await project.capture(events)
  console.log(`${events.length} test events sent to project ${project.id}`)
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).catch((error) => {
    console.error(error instanceof Error ? error.message : error)
    process.exit(1)
  })
}
