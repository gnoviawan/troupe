// A stand-in for the telemetry ingest Worker. Appends every event of every
// `POST /batch` to a JSONL file and shows them at `GET /view`.
//
//   bun scripts/telemetry/mock-ingest.ts --port 8799 --out /tmp/ingest.jsonl [--status 500]
//
// Point a host at it with TROUPE_TELEMETRY_ENDPOINT=http://127.0.0.1:8799/batch.

import { appendFileSync, existsSync, mkdirSync, readFileSync } from 'node:fs'
import { createServer, type Server } from 'node:http'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

export interface IngestOptions {
  port: number
  out: string
  status: number
}

export function parseArgs(argv: string[]): IngestOptions {
  const value = (flag: string): string | undefined => {
    const index = argv.indexOf(flag)
    return index === -1 ? undefined : argv[index + 1]
  }
  const out = value('--out')
  if (!out) throw new Error('--out <file> is required')
  return {
    port: Number(value('--port') ?? 8799),
    out: resolve(out),
    status: Number(value('--status') ?? 200)
  }
}

/** One JSONL line per event in a PostHog `/batch` body. */
export function eventLines(body: string): string[] {
  const parsed = JSON.parse(body) as { batch?: unknown }
  if (!Array.isArray(parsed.batch)) throw new Error('body has no batch array')
  return parsed.batch.map((event) => JSON.stringify(event))
}

function readEvents(out: string): Record<string, unknown>[] {
  if (!existsSync(out)) return []
  return readFileSync(out, 'utf-8')
    .split('\n')
    .filter((line) => line.trim() !== '')
    .map((line) => JSON.parse(line) as Record<string, unknown>)
}

const escapeHtml = (text: string): string =>
  text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')

export function renderView(events: Record<string, unknown>[]): string {
  const rows = events
    .map(
      (event) =>
        `<tr><td>${escapeHtml(String(event.timestamp ?? ''))}</td><td>${escapeHtml(String(event.event ?? ''))}</td><td>${escapeHtml(String(event.distinct_id ?? ''))}</td><td><code>${escapeHtml(JSON.stringify(event.properties ?? {}))}</code></td></tr>`
    )
    .join('\n')
  return `<!doctype html>
<html><head><meta charset="utf-8"><meta http-equiv="refresh" content="2"><title>Mock telemetry ingest</title>
<style>body{font:14px system-ui;margin:24px}table{border-collapse:collapse}td,th{border:1px solid #888;padding:4px 8px;text-align:left}</style>
</head><body><h1>Mock telemetry ingest</h1><p>${events.length} event(s)</p>
<table><thead><tr><th>timestamp</th><th>event</th><th>distinct_id</th><th>properties</th></tr></thead>
<tbody>
${rows}
</tbody></table></body></html>`
}

export function startIngest(options: IngestOptions): Server {
  mkdirSync(dirname(options.out), { recursive: true })
  const server = createServer((request, response) => {
    const url = new URL(request.url ?? '/', 'http://localhost')
    if (request.method === 'POST' && url.pathname === '/batch') {
      const chunks: Buffer[] = []
      request.on('data', (chunk: Buffer) => chunks.push(chunk))
      request.on('end', () => {
        if (options.status < 200 || options.status > 299) {
          response.writeHead(options.status).end()
          return
        }
        try {
          const lines = eventLines(Buffer.concat(chunks).toString('utf-8'))
          if (lines.length > 0) appendFileSync(options.out, `${lines.join('\n')}\n`)
          response.writeHead(200, { 'content-type': 'application/json' }).end('{"status":1}')
        } catch (error) {
          response.writeHead(400).end(String(error))
        }
      })
      return
    }
    if (request.method === 'GET' && url.pathname === '/view') {
      response
        .writeHead(200, { 'content-type': 'text/html; charset=utf-8' })
        .end(renderView(readEvents(options.out)))
      return
    }
    if (request.method === 'GET' && url.pathname === '/events') {
      response
        .writeHead(200, { 'content-type': 'application/json' })
        .end(JSON.stringify(readEvents(options.out)))
      return
    }
    response.writeHead(404).end()
  })
  return server.listen(options.port, '127.0.0.1')
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const options = parseArgs(process.argv.slice(2))
  startIngest(options).on('listening', () => {
    console.log(
      `mock ingest on http://127.0.0.1:${options.port}/batch -> ${options.out} (view: /view)`
    )
  })
}
