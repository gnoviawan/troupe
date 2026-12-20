import { mkdtempSync, readFileSync } from 'node:fs'
import type { AddressInfo } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, describe, expect, it } from 'vitest'
import catalog from '../../infra/telemetry/src/catalog.json'
import { END_MARKER, renderTable, replaceBetweenMarkers, START_MARKER } from './gen-docs-table'
import { eventLines, startIngest } from './mock-ingest'

describe('gen-docs-table', () => {
  it('renders the blessed catalog without the system flag', () => {
    expect(renderTable(catalog)).toBe(
      [
        '| Event | Properties |',
        '| --- | --- |',
        '| `daily_ping` | `arch` (one of `x86_64`, `aarch64`, `other`), `channel` (one of `stable`, `nightly`), `os` (one of `macos`, `windows`, `linux`, `other`), `surface` (one of `desktop`, `server`), `version` (string) |',
        '| `telemetry_opted_out` | none |',
        '',
        'Every event also sets `$process_person_profile: false`, so no person profile is ever created.'
      ].join('\n')
    )
  })

  it('replaces only the text between the markers', () => {
    const doc = `# What Troupe sends\n\n${START_MARKER}\nold table\n${END_MARKER}\n\nMore text.\n`
    expect(replaceBetweenMarkers(doc, 'NEW')).toBe(
      `# What Troupe sends\n\n${START_MARKER}\n\nNEW\n\n${END_MARKER}\n\nMore text.\n`
    )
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
    properties: { os: 'linux', $process_person_profile: false }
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
