import fixture from '../fixtures/daily_ping.json'

const usage = 'usage: bun scripts/smoke.ts <base-url> [--no-key]'
const base = process.argv[2]
if (!base) throw new Error(usage)
const noKey = process.argv.includes('--no-key')
const url = `${base.replace(/\/$/, '')}/batch`

function ping(distinctId: string, properties: Record<string, unknown> = { os: 'linux' }) {
  return { event: 'daily_ping', distinct_id: distinctId, uuid: crypto.randomUUID(), properties }
}

async function send(body: string, init: RequestInit = {}) {
  const response = await fetch(url, { method: 'POST', body, ...init })
  return { status: response.status, headers: response.headers, text: await response.text() }
}

type Lane = { name: string; run: () => Promise<string | null> }

const expectError = (name: string, body: () => string, status: number, code: string): Lane => ({
  name,
  run: async () => {
    const res = await send(body())
    const want = JSON.stringify({ error: code })
    const got = res.text.replace(/,"index":\d+/, '')
    return res.status === status && got === want ? null : `${res.status} ${res.text}`
  }
})

const lanes: Lane[] = noKey
  ? [expectError('no_key', () => JSON.stringify(fixture), 503, 'posthog_key_missing')]
  : [
      {
        name: 'ping',
        run: async () => {
          const res = await send(JSON.stringify(fixture))
          return res.status === 200 && res.text === '{"status":1}'
            ? null
            : `${res.status} ${res.text}`
        }
      },
      expectError(
        'unknown_event',
        () => JSON.stringify({ batch: [{ ...ping(crypto.randomUUID()), event: 'evil' }] }),
        400,
        'unknown_event'
      ),
      expectError(
        'unknown_property',
        () => JSON.stringify({ batch: [ping(crypto.randomUUID(), { path: '/home/me' })] }),
        400,
        'unknown_property'
      ),
      expectError(
        'batch_too_large',
        () => {
          const id = crypto.randomUUID()
          return JSON.stringify({ batch: Array.from({ length: 51 }, () => ping(id)) })
        },
        400,
        'batch_too_large'
      ),
      expectError('body_too_large', () => 'x'.repeat(300 * 1024), 413, 'body_too_large'),
      {
        name: 'methods_and_cors',
        run: async () => {
          const get = await fetch(url)
          const preflight = (origin: string) =>
            fetch(url, {
              method: 'OPTIONS',
              headers: { Origin: origin, 'Access-Control-Request-Method': 'POST' }
            })
          const landing = (await preflight('https://usetroupe.dev')).headers
          const evil = (await preflight('https://evil.example')).headers
          const seen = [
            get.status,
            landing.get('Access-Control-Allow-Origin'),
            evil.get('Access-Control-Allow-Origin')
          ]
          const want = [405, 'https://usetroupe.dev', null]
          return JSON.stringify(seen) === JSON.stringify(want) ? null : JSON.stringify(seen)
        }
      },
      {
        name: 'rate_limit',
        run: async () => {
          const id = crypto.randomUUID()
          const batch = () => JSON.stringify({ batch: Array.from({ length: 50 }, () => ping(id)) })
          const statuses: number[] = []
          for (let i = 0; i < 4; i++) statuses.push((await send(batch())).status)
          const other = (await send(JSON.stringify({ batch: [ping(crypto.randomUUID())] }))).status
          const pass = statuses[0] === 200 && statuses[1] === 200 && statuses[3] === 429
          return pass && other === 200 ? null : `id ${statuses.join(',')} other ${other}`
        }
      }
    ]

let failed = 0
for (const lane of lanes) {
  const problem = await lane.run()
  if (problem) failed++
  console.log(`${problem ? 'FAIL' : 'PASS'} ${lane.name}${problem ? ` (${problem})` : ''}`)
}
process.exit(failed === 0 ? 0 : 1)
