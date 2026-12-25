/**
 * A linked host whose IPv6 path stops while IPv4 keeps working.
 *
 *   unshare --net --mount bun relay-stops.ts <troupe-server binary> <new out dir> <stops | dead>
 *
 * The network namespace has no way out. It holds a stand-in for Troupe Connect with an IPv4 and an IPv6 address behind
 * one name, and a throwaway host that is linked to it. "stops" drops every IPv6 packet for 42 s, twice. Each stop
 * starts 8.5 s after a pong, as in the loss that #3577 describes. "dead" drops them once and never lets them through again.
 */
import { $ } from 'bun'
import { mkdirSync, writeFileSync } from 'node:fs'
import path from 'node:path'

const [binary, out, mode] = [path.resolve(process.argv[2]), path.resolve(process.argv[3]), process.argv[4]]
const [name, v4, v6, port] = ['connect.test', '198.51.100.7', '2001:db8::7', 8787]
mkdirSync(path.join(out, 'state/remote'), { recursive: true, mode: 0o700 })
writeFileSync(path.join(out, 'hosts'), `127.0.0.1 localhost\n${v4} ${name}\n${v6} ${name}\n`)
await $`ip link set lo up && ip addr add ${v4}/32 dev lo && ip -6 addr add ${v6}/128 dev lo nodad`.quiet()
await $`mount --bind ${path.join(out, 'hosts')} /etc/hosts`.quiet()

const t0 = Date.now()
const now = () => (Date.now() - t0) / 1000
const say = (text: string) => console.log(`[${now().toFixed(1).padStart(6)} s] ${text}`)

type Socket = { data: { family: string }; send(text: string): unknown }
const connects: { at: number; family: string }[] = []
const answers = new Map<string, (answer: string) => void>()
let host: Socket | undefined
let onPing = () => {}

Bun.serve<{ family: string }>({
  hostname: '::',
  port,
  fetch(request, server) {
    if (!new URL(request.url).pathname.endsWith('/host')) return Response.json({})
    const family = server.requestIP(request)?.address.includes('.') ? 'IPv4' : 'IPv6'
    return server.upgrade(request, { data: { family } }) ? undefined : new Response('', { status: 400 })
  },
  websocket: {
    idleTimeout: 960,
    sendPings: false,
    open(socket) {
      host = socket
      connects.push({ at: now(), family: socket.data.family })
      say(`Connect: the host is there, over ${socket.data.family}`)
    },
    ping: () => onPing(),
    message(_, text) {
      const frame = JSON.parse(String(text))
      if (frame.type === 'http_res') answers.get(frame.reqId)?.(`HTTP ${frame.status}`)
    }
  }
})

writeFileSync(
  path.join(out, 'state/remote/connect.json'),
  JSON.stringify({ version: 1, linked: true, connectUrl: `http://${name}:${port}`, hostLinkToken: 'thl_test' }),
  { mode: 0o600 }
)
const env = { PATH: process.env.PATH, HOME: out, RUST_LOG: 'info' }
const child = Bun.spawn([binary, '--state-dir', path.join(out, 'state'), '--port', '8080'], { cwd: out, env, stdout: 'pipe', stderr: 'pipe' })
const log = Bun.file(path.join(out, 'server.log')).writer()
for (const stream of [child.stdout, child.stderr])
  void (async () => {
    let rest = ''
    for await (const chunk of stream.pipeThrough(new TextDecoderStream())) {
      const lines = (rest + chunk).split('\n')
      rest = lines.pop() ?? ''
      for (const colored of lines) {
        const line = Bun.stripANSI(colored)
        log.write(`${line}\n`)
        const relay = line.match(/connect_relay: (.*)/)
        if (relay) say(`host log: ${relay[1]}`)
      }
      log.flush()
    }
  })()

const ask = () =>
  new Promise<string>((resolve) => {
    const reqId = crypto.randomUUID()
    answers.set(reqId, resolve)
    host?.send(JSON.stringify({ type: 'http_req', reqId, method: 'GET', path: '/health', headers: {}, bodyB64: '' }))
    setTimeout(() => resolve('Host relay timed out'), 5_000)
  })
const nextPing = () => new Promise<void>((resolve) => (onPing = resolve))

const rows: string[] = []
const [rounds, stopFor, watchFor] = mode === 'dead' ? [1, 0, 120] : [2, 42, 75]
while (!connects.length) await Bun.sleep(100)
say(`a remote device asks the host: ${await ask()}`)
for (let round = 1; round <= rounds; round++) {
  await nextPing()
  await Bun.sleep(8_500)
  const [start, before] = [now(), connects.length]
  await $`ip6tables -I INPUT -j DROP`.quiet()
  say('IPv6 stops')
  if (stopFor) {
    await Bun.sleep(stopFor * 1000)
    await $`ip6tables -D INPUT -j DROP`.quiet()
    say('IPv6 works again')
  }
  await Bun.sleep(watchFor * 1000 - (now() - start) * 1000)
  const answer = await ask()
  say(`a remote device asks the host: ${answer}`)
  const again = connects[before]
  const effect = again
    ? `lost its connection, back after ${(again.at - start).toFixed(0)} s over ${again.family}`
    : answer.startsWith('HTTP')
      ? `kept its connection over ${connects[before - 1].family}`
      : `lost its connection, not back after ${watchFor} s`
  rows.push(`stop ${round}${stopFor ? ` (${stopFor} s)` : ' (for good)'}: the host ${effect}`)
}
child.kill()
await child.exited
console.log(rows.join('\n'))
process.exit(0)
