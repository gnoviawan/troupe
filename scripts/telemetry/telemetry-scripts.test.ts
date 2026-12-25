import { mkdtempSync, readFileSync } from 'node:fs'
import type { AddressInfo } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, describe, expect, it } from 'vitest'
import catalog from '../../infra/telemetry/src/catalog.json'
import eventDocs from './event-docs.json'
import { END_MARKER, renderTable, replaceBetweenMarkers, START_MARKER } from './gen-docs-table'
import { eventLines, startIngest } from './mock-ingest'

describe('gen-docs-table', () => {
  it('renders the blessed catalog and event docs in the docs table shape', () => {
    const rows = renderTable(catalog, eventDocs).split('\n')
    expect(rows.slice(0, 2)).toEqual([
      '| Event | Tier | Sent when | Properties |',
      '| --- | --- | --- | --- |'
    ])
    expect(rows).toHaveLength(2 + Object.keys(catalog).length)
    expect(rows).toContain(
      '| `daily_ping` | Anonymous ping | Once per day (UTC) | `arch` (`x86_64`, `aarch64` or `other`), `channel` (`stable` or `nightly`), `os` (`macos`, `windows`, `linux` or `other`), `surface` (`desktop` or `server`), `version` |'
    )
    expect(rows).toContain(
      '| `acquisition_answered` | Usage stats | Once, if you answer "How did you hear about Troupe?" in onboarding | `source` (`github`, `x`, `youtube`, `friend`, `search`, `newsletter` or `other`) |'
    )
    expect(rows).toContain(
      '| `download_clicked` | Website visits | Each time you click a link to an app download on usetroupe.dev. Links to the releases page do not count | `channel` (`stable` or `nightly`), `os` (`macos`, `windows`, `linux` or `other`), `page` (`home`, `features`, `pricing`, `faq`, `compare`, `privacy`, `terms`, `testimonials` or `other`), `utm_campaign`, `utm_source` |'
    )
    expect(rows).toContain(
      '| `landing_viewed` | Website visits | Each page you open on usetroupe.dev, except the docs | `page` (`home`, `features`, `pricing`, `faq`, `compare`, `privacy`, `terms`, `testimonials` or `other`), `utm_campaign`, `utm_source` |'
    )
    expect(rows).toContain(
      '| `onboarding_step` | Usage stats | Each time you leave an onboarding step forward | `outcome` (`completed` or `skipped`), `step` (`welcome`, `agents`, `privacy` or `project`) |'
    )
    expect(rows).toContain(
      '| `chat_opens_daily` | Usage stats | Once per day (UTC) for each app and app version you opened a chat in, after that day ends | `client` (`react-web`, `react-desktop`, `rune-web` or `rune-desktop`), `opens_0_100ms`, `opens_100_200ms`, `opens_200_400ms`, `opens_400_700ms`, `opens_700_1000ms`, `opens_1000_2000ms`, `opens_2000_5000ms`, `opens_5000ms_up`, `os` (`macos`, `windows`, `linux` or `other`), `surface` (`desktop` or `server`), `version` |'
    )
    expect(rows).toContain(
      '| `connect_host_linked` | Troupe Connect account | Each time you link a computer to your Troupe Connect account | None |'
    )
    expect(rows).toContain(
      '| `connect_relay_session_started` | Troupe Connect account | When you open a computer through the Troupe Connect relay, at most once every 30 minutes per computer | None |'
    )
    expect(rows).toContain(
      '| `connect_signed_up` | Troupe Connect account | Once, when you first sign in to Troupe Connect | None |'
    )
    expect(rows).toContain(
      '| `install_owner_observed` | Usage stats | Once for each link of this computer to Troupe Connect | `owner_hash` |'
    )
    expect(rows).toContain(
      '| `$exception` | Error reports | When Troupe crashes or hits an error, including in the app window | `$debug_images` (build ID, memory address and size of the crashed program), `$exception_list` (error message and stack trace), `client` (`react-web`, `react-desktop`, `rune-web` or `rune-desktop`), `os` (`macos`, `windows`, `linux` or `other`), `surface` (`desktop` or `server`), `version` |'
    )
    expect(rows).toContain(
      '| `agent_failed` | Error reports | When an agent fails to start or stops unexpectedly | `agent` (one of 49 fixed values), `class` (`unavailable`, `start_failed`, `timeout`, `protocol`, `error` or `crashed`), `fingerprint`, `os` (`macos`, `windows`, `linux` or `other`), `stage` (`spawn`, `initialize`, `session_new` or `running`), `surface` (`desktop` or `server`), `version` |'
    )
    expect(rows).toContain(
      '| `update_failed` | Error reports | When troupe-server fails to check for, download or install an update | `os` (`macos`, `windows`, `linux` or `other`), `stage` (`check`, `download` or `install`), `surface` (`desktop` or `server`), `version` |'
    )
    expect(rows).toContain(
      '| `writer_unhealthy` | Error reports | When Troupe can no longer save a chat to disk | `os` (`macos`, `windows`, `linux` or `other`), `reason` (`disk_full`, `io` or `other`), `surface` (`desktop` or `server`), `version` |'
    )
    expect(rows).toContain(
      '| `telemetry_opted_out` | Usage stats | Each time you turn usage stats off after the notice | None |'
    )
    expect(rows).toContain(
      '| `heartbeat` | Usage stats | Once a week | `agents_used`, `chats_7d`, `idle_rss_mb`, `subagents_7d`, `terminals_7d` |'
    )
    expect(rows).toContain(
      '| `agent_usage_daily` | Usage stats | Once per day (UTC) for each agent and model used in a finished turn, after that day ends | `agent` (one of 49 fixed values), `cache_tokens`, `input_tokens`, `model` (one of 103 fixed values), `output_tokens`, `thought_tokens`, `tokens_reported`, `turns` |'
    )
  })

  it('matches the table on the public telemetry page', () => {
    const page = readFileSync(
      new URL('../../website-docs/content/docs/telemetry.mdx', import.meta.url),
      'utf-8'
    )
    expect(replaceBetweenMarkers(page, renderTable(catalog, eventDocs))).toBe(page)
  })

  it('refuses an event without docs and docs without an event', () => {
    expect(() => renderTable({ a: {} }, {})).toThrow('missing docs [a], unknown docs []')
    expect(() => renderTable({}, { b: { tier: 'Usage stats', sent_when: 'never' } })).toThrow(
      'missing docs [], unknown docs [b]'
    )
  })

  it('uses MDX comment markers and replaces only the text between them', () => {
    expect(START_MARKER).toBe('{/* telemetry-events:start */}')
    expect(END_MARKER).toBe('{/* telemetry-events:end */}')
    const doc = `# What Troupe sends\n\n${START_MARKER}\nold table\n${END_MARKER}\n\nMore text.\n`
    expect(replaceBetweenMarkers(doc, 'NEW')).toBe(
      `# What Troupe sends\n\n${START_MARKER}\n\nNEW\n\n${END_MARKER}\n\nMore text.\n`
    )
  })

  it('matches the shipped docs page, which promises to list every event', () => {
    const page = readFileSync(
      join(import.meta.dirname, '../../website-docs/content/docs/telemetry.mdx'),
      'utf-8'
    )
    expect(replaceBetweenMarkers(page, renderTable(catalog, eventDocs))).toBe(page)
  })

  it('refuses a doc without markers', () => {
    expect(() => replaceBetweenMarkers('# no markers', 'NEW')).toThrow(START_MARKER)
  })
})

describe('mock-ingest', () => {
  const servers: { close: () => void }[] = []
  afterEach(() => {
    for (const server of servers.splice(0)) server.close()
  })

  const start = async (status: number) => {
    const out = join(mkdtempSync(join(tmpdir(), 'mock-ingest-')), 'ingest.jsonl')
    const server = startIngest({ port: 0, out, status })
    servers.push(server)
    await new Promise((done) => server.once('listening', done))
    const { port } = server.address() as AddressInfo
    return { out, base: `http://127.0.0.1:${port}` }
  }

  const ping = {
    event: 'daily_ping',
    uuid: 'b5d7a7f0-3f0e-4a57-9a1c-6b2f3f5d8e11',
    distinct_id: '0c8e7f1a-2b3c-4d5e-8f90-a1b2c3d4e5f6',
    properties: { os: 'linux', version: '0.7.0' }
  }

  it('splits a batch into one line per event', () => {
    expect(eventLines(JSON.stringify({ batch: [ping, ping] }))).toEqual([
      JSON.stringify(ping),
      JSON.stringify(ping)
    ])
  })

  it('appends every posted event and lists it on /events', async () => {
    const { out, base } = await start(200)
    const response = await fetch(`${base}/batch`, {
      method: 'POST',
      body: JSON.stringify({ batch: [ping] })
    })
    expect(await response.json()).toEqual({ status: 1 })
    expect(readFileSync(out, 'utf-8')).toBe(`${JSON.stringify(ping)}\n`)
    expect(await (await fetch(`${base}/events`)).json()).toEqual([ping])
    expect(await (await fetch(`${base}/view`)).text()).toContain('daily_ping')
  })

  it('answers the configured failure status and records nothing', async () => {
    const { base } = await start(500)
    const response = await fetch(`${base}/batch`, {
      method: 'POST',
      body: JSON.stringify({ batch: [ping] })
    })
    expect(response.status).toBe(500)
    expect(await (await fetch(`${base}/events`)).json()).toEqual([])
  })
})
