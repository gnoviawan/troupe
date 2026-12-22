import { readdirSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import catalog from '../../infra/telemetry/src/catalog.json'
import {
  type Existing,
  type ExistingInsight,
  insightFields,
  MAX_DESCRIPTION,
  planChanges,
  queryText,
  run
} from './dashboards'
import type { Catalog } from './gen-docs-table'
import { downloadEvents, SCRIPT_EVENTS } from './github-downloads'
import { DASHBOARDS, INSIGHTS } from './insights'
import { catalogProblems } from './query-check'
import { EXPECTED, seedEvents } from './seed-staging'

/** Loaded by path: the Worker is a TypeScript project of its own, which this one cannot import from. */
const { parseBatch } = (await import(
  new URL('../../infra/telemetry/src/validate.ts', import.meta.url).href
)) as { parseBatch: (body: string, now: number) => { ok: boolean } }

const known: Catalog = { ...catalog, ...SCRIPT_EVENTS }
const byKey = (key: string) => {
  const spec = INSIGHTS.find((insight) => insight.key === key)
  if (!spec) throw new Error(key)
  return spec
}

describe('queries', () => {
  it.each(
    INSIGHTS.map((insight) => insight.key)
  )('%s names only events and properties of the catalog', (key) => {
    expect(catalogProblems(queryText(key), known)).toEqual([])
  })

  it.each([
    ["SELECT count() FROM events WHERE event = 'app_opened'", ['unknown event app_opened']],
    ["SELECT 1 FROM events WHERE event IN ('daily_ping', 'gone')", ['unknown event gone']],
    [
      "SELECT properties.version FROM events WHERE event = 'app_started'",
      ['unknown property version']
    ],
    [
      "SELECT 1 FROM events WHERE event = 'onboarding_step' AND properties.step = 'projects'",
      ['step is never projects']
    ],
    [
      "SELECT JSONExtractString(properties, 'version') FROM events WHERE event = 'daily_ping'",
      ['reads properties without naming one']
    ],
    ['SELECT count() FROM events', ['names no event']]
  ])('reports what is wrong with %s', (sql, problems) => {
    expect(catalogProblems(sql, known)).toEqual(problems)
  })

  it('has one file per insight and one insight per file', () => {
    const files = readdirSync(new URL('./queries', import.meta.url)).sort()
    expect(files).toEqual(INSIGHTS.map((insight) => `${insight.key}.sql`).sort())
  })

  it.each(
    INSIGHTS.map((insight) => insight.key)
  )('%s sets a LIMIT, because PostHog cuts a query without one at 100 rows', (key) => {
    expect(queryText(key)).toMatch(/\nLIMIT \d+$/)
  })

  it('never adds thinking tokens, which Codex already counts in its output', () => {
    const readers = INSIGHTS.filter(({ key }) => queryText(key).includes('thought_tokens'))
    expect(readers).toEqual([])
  })

  it('keeps every description within the length PostHog stores', () => {
    const tooLong = INSIGHTS.filter(
      (spec) => String(insightFields(spec).description).length > MAX_DESCRIPTION
    )
    expect(tooLong.map((spec) => spec.key)).toEqual([])
  })
})

describe('planChanges', () => {
  const desired = {
    dashboards: DASHBOARDS.filter(({ key }) => key === 'growth' || key === 'health'),
    insights: [byKey('retention'), byKey('people'), byKey('opt-out'), byKey('crash-spike')],
    alerts: [
      { insight: 'crash-spike', name: 'Troupe: crashes doubled', column: 'spike', label: 'client' }
    ]
  }
  const growth = {
    id: 7,
    tags: ['troupe-telemetry:dashboard:growth'],
    name: 'Troupe: Growth',
    description: DASHBOARDS[0].description
  }
  const stored = (key: string, id: number, more: object = {}): ExistingInsight => ({
    ...insightFields(byKey(key)),
    id,
    short_id: `short${id}`,
    tags: [`troupe-telemetry:insight:${key}`],
    dashboard_tiles: [{ dashboard_id: 7 }],
    ...more
  })

  it('names every object to create, update, keep or leave alone', () => {
    const existing: Existing = {
      dashboards: [growth, { id: 1, name: 'Your starter dashboard', tags: [] }],
      insights: [
        stored('retention', 20),
        stored('people', 21, { name: 'Renamed by hand', dashboard_tiles: [] }),
        stored('retention', 30),
        { id: 2, short_id: 'x', name: 'Someone else', tags: ['weekly'] }
      ],
      alerts: []
    }
    const plan = planChanges(desired, existing)
    expect(plan.map(({ write, ...change }) => change)).toEqual([
      { kind: 'dashboard', key: 'growth', action: 'unchanged', fields: [] },
      { kind: 'dashboard', key: 'health', action: 'create', fields: [] },
      { kind: 'insight', key: 'retention', action: 'unchanged', fields: [] },
      { kind: 'insight', key: 'people', action: 'update', fields: ['name', 'dashboards'] },
      { kind: 'insight', key: 'opt-out', action: 'create', fields: [] },
      { kind: 'insight', key: 'crash-spike', action: 'create', fields: [] },
      { kind: 'alert', key: 'crash-spike', action: 'create', fields: [] },
      {
        kind: 'insight',
        key: 'troupe-telemetry:insight:retention #30',
        action: 'left alone',
        fields: []
      }
    ])
  })

  it('keeps an insight on the dashboards that someone else put it on', () => {
    const existing: Existing = {
      dashboards: [growth],
      insights: [stored('people', 21, { dashboard_tiles: [{ dashboard_id: 99 }] })],
      alerts: []
    }
    const change = planChanges(desired, existing).find(({ key }) => key === 'people')
    expect(change?.write).toMatchObject({ id: 21, body: { dashboards: [99, 7] } })
  })
})

/** The part of the PostHog API the script uses, with the defaults PostHog adds on its own. */
function fakePostHog(options: { scopes?: string[]; timezone?: string; keepTags?: boolean } = {}) {
  const store: Record<string, Record<string, unknown>[]> = {
    dashboards: [],
    insights: [],
    alerts: []
  }
  const writes: string[] = []
  let nextId = 100
  const save = (kind: string, item: Record<string, unknown>, body: Record<string, unknown>) => {
    const { dashboards, insight, ...rest } = body
    Object.assign(item, rest)
    if (options.keepTags === false) item.tags = []
    if (body.query) {
      const query = body.query as { source: object }
      item.query = { ...query, version: 1, source: { ...query.source, filters: null } }
    }
    if (dashboards) {
      item.dashboard_tiles = (dashboards as number[]).map((dashboard_id) => ({ dashboard_id }))
    }
    if (insight) {
      item.insight_short_id = store.insights.find(({ id }) => id === insight)?.short_id
    }
    writes.push(`${kind} ${item.id}`)
  }
  const fetch = async (url: string, init?: RequestInit): Promise<Response> => {
    const { pathname, searchParams } = new URL(url)
    const body = init?.body ? JSON.parse(String(init.body)) : undefined
    if (pathname === '/api/projects/42/') {
      return Response.json({ api_token: 'phc_staging', timezone: options.timezone ?? 'UTC' })
    }
    if (pathname === '/api/personal_api_keys/@current/') {
      return Response.json({ scopes: options.scopes ?? ['*'] })
    }
    const [, kind, id] = /^\/api\/projects\/42\/(\w+)\/(?:(\w+)\/)?$/.exec(pathname) ?? []
    const items = store[kind]
    if (!items) return Response.json({ detail: 'Not found.' }, { status: 404 })
    if (init?.method === 'GET') {
      const offset = Number(searchParams.get('offset'))
      const results = items.slice(offset, offset + 10)
      return Response.json({ results, next: offset + 10 < items.length ? 'more' : null })
    }
    const created = { id: nextId, short_id: `s${nextId}`, created_at: '2026-12-22T00:00:00Z' }
    const item = id ? items.find((candidate) => String(candidate.id) === id) : created
    if (!item) return Response.json({ detail: 'Not found.' }, { status: 404 })
    if (!id) {
      nextId += 1
      items.push(item)
    }
    save(kind, item, body)
    return Response.json(item)
  }
  const apply = async (...argv: string[]): Promise<string[]> => {
    const lines: string[] = []
    await run(['--project', '42', ...argv], {
      fetch,
      secrets: () => ({ POSTHOG_STAGING_KEY: 'phc_staging', POSTHOG_PERSONAL_API_KEY: 'phx_test' }),
      log: (line) => lines.push(line)
    })
    return lines
  }
  return { store, writes, apply }
}

describe('dashboards.ts', () => {
  const total = DASHBOARDS.length + INSIGHTS.length + 2

  it('writes nothing without --apply', async () => {
    const { apply, writes } = fakePostHog()
    expect((await apply()).at(-1)).toBe(`${total} to create, 0 to update, 0 unchanged`)
    expect(writes).toEqual([])
  })

  it('prints four dashboard links, and creates nothing the second time', async () => {
    const { apply, store, writes } = fakePostHog()
    const first = await apply('--apply')
    expect(first).toContain(`${total} created, 0 updated, 0 unchanged`)
    expect(first.slice(-4)).toEqual([
      'Troupe: Growth: https://eu.posthog.com/project/42/dashboard/100',
      'Troupe: Agents and models: https://eu.posthog.com/project/42/dashboard/101',
      'Troupe: Feature adoption: https://eu.posthog.com/project/42/dashboard/102',
      'Troupe: App health: https://eu.posthog.com/project/42/dashboard/103'
    ])
    expect(store.insights).toHaveLength(INSIGHTS.length)

    writes.length = 0
    expect((await apply('--apply'))[0]).toBe(`0 created, 0 updated, ${total} unchanged`)
    expect(writes).toEqual([])
  })

  it('restores an insight that someone renamed, and touches nothing else', async () => {
    const { apply, store, writes } = fakePostHog()
    await apply('--apply')
    writes.length = 0
    const insight = store.insights[2]
    const name = insight.name
    insight.name = 'My own name'
    expect((await apply('--apply')).slice(0, 2)).toEqual([
      'update insight retention (name)',
      `0 created, 1 updated, ${total - 1} unchanged`
    ])
    expect(insight.name).toBe(name)
    expect(writes).toEqual([`insights ${insight.id}`])
  })

  it('creates alerts turned off and never turns one off that the operator turned on', async () => {
    const { apply, store } = fakePostHog()
    await apply('--apply')
    expect(
      store.alerts.map(({ enabled, subscribed_users }) => [enabled, subscribed_users])
    ).toEqual([
      [false, []],
      [false, []]
    ])
    Object.assign(store.alerts[0], { enabled: true, subscribed_users: [{ id: 5 }], name: 'Mine' })
    await apply('--apply')
    expect(store.alerts).toHaveLength(2)
    expect(store.alerts[0]).toMatchObject({
      enabled: true,
      subscribed_users: [{ id: 5 }],
      name: 'Troupe: crashes doubled'
    })
  })

  it.each([
    [
      'a key without write access',
      { scopes: ['insight:read', 'dashboard:write'] },
      [],
      'no permission for insight:write, alert:write. Nothing was changed.'
    ],
    [
      'a project in another time zone',
      { timezone: 'Europe/Berlin' },
      [],
      'Set it to UTC, because Troupe'
    ],
    [
      'another project than the target',
      {},
      ['--target', 'production'],
      'POSTHOG_PROD_KEY is not set in the secrets file'
    ]
  ])('refuses %s before it writes', async (_, options, argv, message) => {
    const { apply, writes } = fakePostHog(options)
    await expect(apply('--apply', ...argv)).rejects.toThrow(message)
    expect(writes).toEqual([])
  })

  it('refuses a project whose key is not the one of the target', async () => {
    const { writes } = fakePostHog()
    const answer = async () => Response.json({ api_token: 'phc_other', timezone: 'UTC' })
    const running = run(['--project', '43', '--apply'], {
      fetch: answer,
      secrets: () => ({ POSTHOG_STAGING_KEY: 'phc_staging', POSTHOG_PERSONAL_API_KEY: 'phx_test' }),
      log: () => {}
    })
    await expect(running).rejects.toThrow('Project 43 is not the staging project')
    expect(writes).toEqual([])
  })

  it('stops when PostHog drops the tag that a rerun needs to find its objects', async () => {
    const { apply, writes } = fakePostHog({ keepTags: false })
    await expect(apply('--apply')).rejects.toThrow(
      'PostHog did not keep the tag on dashboard growth'
    )
    expect(writes).toHaveLength(1)
  })
})

describe('seed-staging', () => {
  it('sends only events that the ingest Worker accepts', () => {
    const rejected = seedEvents().filter(
      (event) => !parseBatch(JSON.stringify({ batch: [event] }), Date.parse(event.timestamp)).ok
    )
    expect(rejected).toEqual([])
  })

  it('has expected rows for every insight that reads Troupe events', () => {
    const unseeded = INSIGHTS.filter(({ key }) => !EXPECTED[key]).map(({ key }) => key)
    expect(unseeded).toEqual(['release-downloads'])
  })
})

describe('github-downloads', () => {
  const asset = (name: string, download_count: number) => ({ name, download_count })
  const release = {
    tag_name: 'v0.7.0',
    draft: false,
    prerelease: false,
    published_at: '2026-12-07T18:42:42Z',
    assets: [
      asset('Troupe_0.7.0_aarch64.dmg', 135),
      asset('Troupe_0.7.0_x64.dmg', 10),
      asset('Troupe_aarch64.app.tar.gz', 42),
      asset('Troupe_0.7.0_x64-setup.exe', 305),
      asset('Troupe_0.7.0_x64-setup.exe.sig', 3),
      asset('Troupe_0.7.0_amd64.AppImage', 101),
      asset('troupe-server', 24),
      asset('troupe-server-linux-aarch64', 7),
      asset('latest.json', 2082)
    ]
  }
  const morning = new Date('2026-12-22T08:00:00Z')

  it('counts installers per platform and leaves out signatures, manifests and mac updates', () => {
    const counts = downloadEvents([release], morning).map(({ properties }) => [
      properties.platform,
      properties.downloads
    ])
    expect(counts).toEqual([
      ['macos', 145],
      ['windows', 305],
      ['linux', 101],
      ['server', 31]
    ])
  })

  it('leaves out drafts and pre-releases, whose files are replaced', () => {
    const others = [
      { ...release, draft: true },
      { ...release, prerelease: true }
    ]
    expect(downloadEvents(others, morning)).toEqual([])
  })

  it('gives a second run on the same day the same event IDs, and the next day new ones', () => {
    const ids = (now: Date) => downloadEvents([release], now).map(({ uuid }) => uuid)
    expect(ids(new Date('2026-12-22T20:00:00Z'))).toEqual(ids(morning))
    expect(ids(new Date('2026-12-23T08:00:00Z'))[0]).not.toBe(ids(morning)[0])
  })

  it('names its event apart from the public catalog', () => {
    expect(Object.keys(SCRIPT_EVENTS).filter((event) => event in catalog)).toEqual([])
  })
})
