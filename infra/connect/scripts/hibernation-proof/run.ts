/**
 * Proves on real workerd that an idle relay room leaves memory while its
 * sockets stay open, and that the woken room keeps relaying.
 *
 *   cd infra/connect/scripts/hibernation-proof
 *   bun build worker.ts --target=browser --outdir dist
 *   bunx workerd serve config.capnp &
 *   bun run.ts
 */
import {
  INTERNAL_CLIENT_ADDRESS_HEADER,
  INTERNAL_CLIENT_CLASS_HEADER
} from '../../src/relay-client-auth'

const base = process.argv[2] ?? 'http://127.0.0.1:8799'
const IDLE_MS = 14_000
const PING_EVERY_MS = 3_000

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms))
let failed = false
function check(name: string, ok: boolean, detail = '') {
  if (!ok) failed = true
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`)
}

function dial(room: string, path: string, headers: Record<string, string>) {
  const ws = new WebSocket(`${base.replace('http', 'ws')}/v1/relay/h${path}?room=${room}`, {
    headers
  } as unknown as string[])
  const got: string[] = []
  const closed: number[] = []
  ws.onmessage = (ev) => got.push(String(ev.data))
  ws.onclose = (ev) => closed.push(ev.code)
  const opened = new Promise<void>((res, rej) => {
    ws.onopen = () => res()
    ws.onerror = () => rej(new Error(`${path} refused`))
  })
  return { ws, got, closed, opened }
}
const instance = async (room: string) => (await fetch(`${base}/instance?room=${room}`)).text()
const anonymous = (address: string) => ({
  [INTERNAL_CLIENT_CLASS_HEADER]: 'anonymous',
  [INTERNAL_CLIENT_ADDRESS_HEADER]: address
})

async function connect(room: string) {
  const host = dial(room, '/host', { 'x-troupe-host-spki': 'k' })
  await host.opened
  const client = dial(room, '/ws', anonymous('203.0.113.5'))
  await client.opened
  await sleep(200)
  const channelId = (JSON.parse(host.got[0]!) as { channelId: string }).channelId
  return { host, client, channelId }
}

async function relays() {
  const { host, client, channelId } = await connect('relays')
  const before = await instance('relays')
  const pings = setInterval(() => (host.ws as unknown as { ping(): void }).ping(), PING_EVERY_MS)
  await sleep(IDLE_MS)
  clearInterval(pings)
  client.ws.send('after-sleep')
  await sleep(300)
  host.ws.send(JSON.stringify({ type: 'ws_frame', channelId, data: 'reply' }))
  await sleep(300)
  check(
    'idle room left memory although the host kept pinging',
    before !== (await instance('relays'))
  )
  check('both sockets stayed open', host.closed.length + client.closed.length === 0)
  check(
    'client frame reached the host',
    host.got.some((f) => f.includes('after-sleep'))
  )
  check('host frame reached the client', client.got.includes('reply'))
  host.ws.close(1000)
  await sleep(500)
  check('host close ends its clients', client.closed[0] === 1012, String(client.closed))
}

async function wokenByClose(side: 'host' | 'client') {
  const room = `close-${side}`
  const { host, client, channelId } = await connect(room)
  await sleep(IDLE_MS)
  if (side === 'host') (host.ws as unknown as { terminate(): void }).terminate()
  else client.ws.close(1000)
  await sleep(1_000)
  if (side === 'host')
    check(
      'lost host wakes the room and ends its clients',
      client.closed[0] === 1012,
      String(client.closed)
    )
  else
    check(
      'client close wakes the room and tells the host',
      host.got.some((f) => f === JSON.stringify({ type: 'ws_close', channelId }))
    )
}

async function fullBudgets() {
  const host = dial('full', '/host', { 'x-troupe-host-spki': 'k' })
  await host.opened
  const v6 = (n: number) => `2001:0db8:ffff:ffff:ffff:ffff:ffff:${n.toString(16).padStart(4, '0')}`
  let admitted = 0
  const open = async (headers: Record<string, string>) => {
    const c = dial('full', '/ws', headers)
    await c.opened.then(() => admitted++).catch(() => null)
    c.ws.close()
  }
  for (let i = 0; i < 60; i += 10) {
    await Promise.all(Array.from({ length: 10 }, (_, k) => open(anonymous(v6(i + k)))))
  }
  for (let i = 0; i < 120; i += 20) {
    await Promise.all(
      Array.from({ length: 20 }, () =>
        open({ [INTERNAL_CLIENT_CLASS_HEADER]: 'session', [INTERNAL_CLIENT_ADDRESS_HEADER]: v6(0) })
      )
    )
  }
  check(
    'a full rate window fits the host attachment',
    admitted === 180 && host.closed.length === 0,
    `${admitted} opens`
  )
}

await Promise.all([relays(), wokenByClose('host'), wokenByClose('client'), fullBudgets()])
process.exit(failed ? 1 : 0)
