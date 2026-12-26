// "This computer": a project with its own skill and branch, on the server the desktop app started.
import { mkdirSync, writeFileSync, readFileSync } from 'node:fs'
import path from 'node:path'
const WT = '/tmp/troupe', R = '/tmp/two-computers'
const { WS_PROTOCOL_VERSION } = await import(`${WT}/src/shared/types/web-protocol.types.ts`)
const { scopedKey } = await import(`${WT}/src/shared/types/persistence.types.ts`)
const TOKEN = readFileSync(`${R}/desk/troupe-rune/server-token`, 'utf8').trim()
const PORT = readFileSync(`${R}/desk/troupe-rune/last-port`, 'utf8').trim()
const DEVICE = '11111111-1111-4111-8111-111111111111'
const proj = `${R}/desk-projects/laptop-app`
const write = (f: string, t: string) => { mkdirSync(path.dirname(f), { recursive: true }); writeFileSync(f, t) }
write(`${R}/home-desk/.claude/skills/laptop-only/SKILL.md`, `---\nname: laptop-only\ndescription: A skill that only this computer has.\n---\n\nx\n`)
write(`${proj}/README.md`, '# laptop\n')
const git = (...a: string[]) => { const p = Bun.spawnSync(['git', '-c', 'user.name=t', '-c', 'user.email=t@example.invalid', ...a], { cwd: proj }); if (p.exitCode) console.log(p.stderr.toString()) }
git('init', '-q', '-b', 'laptop-main'); git('add', '.'); git('commit', '-q', '-m', 'init')
const base = `http://127.0.0.1:${PORT}`
const x = await fetch(`${base}/projects`, { method: 'POST', headers: { authorization: `Bearer ${TOKEN}`, 'content-type': 'application/json' }, body: JSON.stringify({ id: 'a-laptop', name: 'laptop-app', path: proj, color: 'green' }) })
console.log('project', x.status)
const s = new WebSocket(`${base.replace('http', 'ws')}/ws`); const pend = new Map<string, any>(); let n = 0
s.onmessage = (e) => { const f = JSON.parse(String(e.data)); const w = pend.get(f.id); if (w) { pend.delete(f.id); f.ok ? w[0](f.payload) : w[1](new Error(JSON.stringify(f.err))) } }
const req = (type: string, payload: unknown) => new Promise<any>((ok, no) => { const id = `r${n++}`; pend.set(id, [ok, no]); s.send(JSON.stringify({ id, type, payload })) })
await new Promise((ok) => (s.onopen = ok))
await req('authenticate', { protocolVersion: WS_PROTOCOL_VERSION, deviceId: DEVICE, clientInstanceId: 'seed-a', token: TOKEN, hostLocalToken: readFileSync(`${R}/desk/host-local.token`, 'utf8').trim() })
const agent = { id: 'laptop-agent', configId: 'laptop-agent', name: 'Laptop Agent', command: 'bun', args: [`${WT}/tools/parity/agent/matrix-agent.ts`], env: {}, allowTerminal: false }
for (const [k, data] of [['acp/agents', [agent]], ['agents/last-selected', { mode: 'acp', agentId: agent.configId }]] as const) {
  const key = scopedKey(k, DEVICE); const cur = await req('store_read', { key })
  await req('store_write', { key, value: { _version: 1, data }, baseRevision: cur.revision ?? 0 })
}
await req('set_default_project', { projectId: 'a-laptop' }).catch((e) => console.log(e.message))
console.log('seeded'); process.exit(0)
