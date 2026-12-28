const usage =
  'usage: POSTHOG_PROJECT_KEY=phc_... bun scripts/latency.ts <worker-base-url> [rounds=100]'
const base = process.argv[2]
const apiKey = process.env.POSTHOG_PROJECT_KEY
if (!base || !apiKey) throw new Error(usage)
const rounds = Number(process.argv[3] ?? 100)
if (!Number.isSafeInteger(rounds) || rounds < 1) throw new Error(usage)
const BUDGET_MS = 150

function batch(extra: Record<string, unknown> = {}) {
  return [
    {
      event: 'daily_ping',
      distinct_id: crypto.randomUUID(),
      uuid: crypto.randomUUID(),
      timestamp: new Date().toISOString(),
      properties: { version: '0.0.0-dev', os: 'linux', ...extra }
    }
  ]
}

const AS_THE_WORKER_FORWARDS = { $geoip_disable: true, $process_person_profile: false }

async function timed(url: string, body: unknown): Promise<number> {
  const start = performance.now()
  const response = await fetch(url, { method: 'POST', body: JSON.stringify(body) })
  await response.text()
  if (!response.ok) throw new Error(`${url} returned ${response.status}`)
  return performance.now() - start
}

function p95(samples: number[]): number {
  const sorted = [...samples].sort((a, b) => a - b)
  return sorted[Math.ceil(sorted.length * 0.95) - 1] ?? Number.NaN
}

const worker: number[] = []
const direct: number[] = []
for (let i = 0; i < rounds; i++) {
  direct.push(
    await timed('https://eu.i.posthog.com/batch/', {
      api_key: apiKey,
      batch: batch(AS_THE_WORKER_FORWARDS)
    })
  )
  worker.push(await timed(`${base.replace(/\/$/, '')}/batch`, { batch: batch() }))
}
const added = p95(worker) - p95(direct)
console.log(
  JSON.stringify({
    rounds,
    direct_p95_ms: p95(direct),
    worker_p95_ms: p95(worker),
    added_ms: added
  })
)
process.exit(added > BUDGET_MS ? 1 : 0)
