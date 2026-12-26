// The cloud side of the lab: the repository's own Connect service (sign-in, fleet, relay), a server
// linked to it ("Cloud Box"), and a decoy that logs whatever reaches an address that is not the server.
import { appendFileSync, existsSync, mkdirSync, openSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import path from 'node:path'
const WT = '/tmp/troupe', R = '/tmp/two-computers', APP = '/tmp/troupe-app'
const { seededServerArgs } = await import(`${WT}/tests/e2e/seeded-server-args.ts`)
const { WS_PROTOCOL_VERSION } = await import(`${WT}/src/shared/types/web-protocol.types.ts`)
const { scopedKey } = await import(`${WT}/src/shared/types/persistence.types.ts`)
const { startConnectServer } = await import(`${WT}/infra/connect/src/server.ts`)
const PORT = 8291, CONNECT = 8292, DECOY = 8293, TOKEN = 'lab-cloud-token'
const DEVICE = '11111111-1111-4111-8111-111111111111'
const state = `${R}/cloud`, home = `${R}/home-cloud`, proj = `${R}/cloud-projects/cloud-api`
for (const d of [state, home, `${R}/cloud-projects`]) rmSync(d, { recursive: true, force: true })
mkdirSync(state, { recursive: true }); mkdirSync(home, { recursive: true })
const write = (f: string, t: string) => { mkdirSync(path.dirname(f), { recursive: true }); writeFileSync(f, t) }
for (const [n, d] of [['cloud-deploy', 'Deploy from the cloud computer.'], ['cloud-review', 'Review a change on the cloud computer.']])
  write(`${home}/.claude/skills/${n}/SKILL.md`, `---\nname: ${n}\ndescription: ${d}\n---\n\n${d}\n`)
write(`${proj}/README.md`, '# cloud-api\n')
const git = (...a: string[]) => { const p = Bun.spawnSync(['git', '-c', 'user.name=t', '-c', 'user.email=t@example.invalid', ...a], { cwd: proj }); if (p.exitCode) throw new Error(p.stderr.toString()) }
git('init', '-q', '-b', 'main'); git('add', '.'); git('commit', '-q', '-m', 'init'); git('branch', 'feature/remote')

const connect = await startConnectServer({ port: CONNECT, hostname: '127.0.0.1', config: {
  connectPublicUrl: `http://127.0.0.1:${CONNECT}`, appPublicUrl: 'http://127.0.0.1:5173', defaultMaxHosts: 3, proMaxHosts: 15, teamMaxHosts: 50, enableDevAuth: true,
  devRepos: [{ fullName: 'octocat/hello-world', defaultBranch: 'main', isPrivate: false }] } })
const login = await (await fetch(`${connect.url}/v1/auth/token-login`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ devLogin: 'octocat', devUserId: 1001 }) })).json() as any
const env = { PATH: process.env.PATH!, HOME: home, LANG: 'C.UTF-8', SHELL: '/bin/bash', USER: 'root', GH_CONFIG_DIR: `${home}/gh`,
  XDG_CONFIG_HOME: `${home}/.config`, XDG_DATA_HOME: `${home}/.local/share`, XDG_STATE_HOME: `${home}/.local/state`, XDG_CACHE_HOME: `${home}/.cache`,
  TROUPE_WEB_AUTH_TOKEN: TOKEN, RUST_LOG: 'termul_manager_lib=info,termul=info', DO_NOT_TRACK: '1', ...(process.env.LAB_RUNE_WEB && { TROUPE_RUNE_WEB_DIR: process.env.LAB_RUNE_WEB }) }
const link = Bun.spawn([`${APP}/troupe-server`, 'connect', 'link', '--token', login.sessionToken, '--url', connect.url, '--name', 'Cloud Box', '--state-dir', state], { env, stdout: 'pipe', stderr: 'pipe' })
console.log('link', await link.exited, (await new Response(link.stderr).text()).slice(0, 300))
const log = openSync(`${R}/cloud.log`, 'w')
const child = Bun.spawn([`${APP}/troupe-server`, ...seededServerArgs({ port: PORT, stateDir: state, desktop: true }), '--no-browser-host'], { env, stdout: log, stderr: log })
writeFileSync(`${R}/cloud-server.pid`, String(child.pid))
const base = `http://127.0.0.1:${PORT}`
for (let i = 0; i < 150; i++) { try { if ((await fetch(`${base}/health`)).ok) break } catch {} await Bun.sleep(200); if (child.exitCode !== null) throw new Error('the cloud server died') }
const local = () => readFileSync(`${state}/host-local.token`, 'utf8').trim()
const p = await fetch(`${base}/projects`, { method: 'POST', headers: { authorization: `Bearer ${TOKEN}`, 'content-type': 'application/json', 'x-troupe-host-local': local() }, body: JSON.stringify({ id: 'cloud-api', name: 'cloud-api', path: proj, color: 'blue' }) })
console.log('project', p.status)
function ws(deviceId: string, hostLocal?: string) {
  const s = new WebSocket(`${base.replace('http', 'ws')}/ws`); const pend = new Map<string, any>(); let n = 0
  s.onmessage = (e) => { const f = JSON.parse(String(e.data)); const w = pend.get(f.id); if (w) { pend.delete(f.id); f.ok ? w[0](f.payload) : w[1](new Error(JSON.stringify(f.err))) } }
  const req = (type: string, payload: unknown) => new Promise<any>((ok, no) => { const id = `r${n++}`; pend.set(id, [ok, no]); s.send(JSON.stringify({ id, type, payload })) })
  return new Promise<{ req: typeof req; close(): void }>((ok, no) => { s.onerror = () => no(new Error('ws')); s.onopen = async () => { try { await req('authenticate', { protocolVersion: WS_PROTOCOL_VERSION, deviceId, clientInstanceId: `seed-${deviceId}`, token: TOKEN, ...(hostLocal && { hostLocalToken: hostLocal }) }); ok({ req, close: () => s.close() }) } catch (e) { no(e) } } })
}
const agent = { id: 'lab-agent', configId: 'lab-agent', name: 'Cloud Agent', command: 'bun', args: [`${WT}/tools/parity/agent/matrix-agent.ts`], env: {}, allowTerminal: false }
const c = await ws(DEVICE)
for (const [k, data] of [['acp/agents', [agent]], ['agents/last-selected', { mode: 'acp', agentId: agent.configId }]] as const) {
  const key = scopedKey(k, DEVICE); const cur = await c.req('store_read', { key })
  await c.req('store_write', { key, value: { _version: 1, data }, baseRevision: cur.revision ?? 0 })
}
c.close()
const op = await ws('operator', local())
await op.req('set_default_project', { projectId: 'cloud-api' }).catch((e) => console.log('default project', e.message)); op.close()
writeFileSync(`${R}/decoy.log`, '')
Bun.serve({ hostname: '127.0.0.1', port: DECOY, fetch(req) { const u = new URL(req.url); appendFileSync(`${R}/decoy.log`, `${new Date().toISOString()} ${req.method} ${u.pathname}${req.headers.get('upgrade') ? ' [upgrade]' : ''}\n`); return Response.json({ error: 'Not found' }, { status: 404 }) } })
write(`${R}/desk/troupe-rune/remote/connect-session.json`, ''); Bun.spawnSync(['chmod', '700', `${R}/desk/troupe-rune/remote`])
writeFileSync(`${R}/desk/troupe-rune/remote/connect-session.json`, JSON.stringify({ connectUrl: connect.url, sessionToken: login.sessionToken, issuerPublicSpki: login.issuerPublicSpki, user: { githubUserId: 1001, githubLogin: 'octocat' } }), { mode: 0o600 })
Bun.spawnSync(['chmod', '600', `${R}/desk/troupe-rune/remote/connect-session.json`])
for (let i = 0; i < 60; i++) {
  const fleet = await (await fetch(`${connect.url}/v1/fleet`, { headers: { authorization: `Bearer ${login.sessionToken}` } })).json() as any
  const h = (fleet.hosts ?? fleet.data?.hosts)?.[0]
  if (h?.relayConnected || i === 59) { console.log('fleet', JSON.stringify({ name: h?.displayName, relay: h?.relayConnected, routes: h?.routes })); break }
  await Bun.sleep(500)
}
console.log('ready'); writeFileSync(`${R}/cloud.ready`, 'ok')
process.on('SIGTERM', () => { child.kill(); connect.stop(); process.exit(0) })
await child.exited
