/**
 * The matrix agent, but one that can resume and close a session, as Claude Code's adapter does.
 * A resumed session runs as a new one inside; the proxy keeps the caller's id outside.
 * A `matrix hold` turn ends only at a cancel, so it outlasts a slow machine.
 */
import { spawn } from 'node:child_process'
import { appendFileSync } from 'node:fs'
import { createInterface } from 'node:readline'

const child = spawn('bun', [`${process.env.TROUPE_REPO}/tools/parity/agent/matrix-agent.ts`], {
  stdio: ['pipe', 'pipe', 'inherit']
})
const reopening = new Map<string, { id: unknown; outer: string }>()
const inner = new Map<string, string>()
const outer = new Map<string, string>()
let initialize: unknown
let holding: unknown
let heldBack = ''

void (async () => {
  for await (const line of createInterface({ input: child.stdout })) {
    if (!line.trim()) continue
    const frame = JSON.parse(line)
    const asked = reopening.get(frame.id)
    if (asked) {
      reopening.delete(frame.id)
      inner.set(asked.outer, frame.result.sessionId)
      outer.set(frame.result.sessionId, asked.outer)
      delete frame.result.sessionId
      frame.id = asked.id
    } else if (frame.id === initialize && frame.result?.agentCapabilities) {
      frame.result.agentCapabilities.loadSession = true
      frame.result.agentCapabilities.sessionCapabilities = { resume: {}, close: {} }
    }
    const id = outer.get(frame.params?.sessionId)
    if (id) frame.params.sessionId = id
    const out = `${JSON.stringify(frame)}\n`
    if (holding !== undefined && frame.id === holding) heldBack = out
    else process.stdout.write(out)
  }
})()

for await (const line of createInterface({ input: process.stdin })) {
  if (!line.trim()) continue
  const frame = JSON.parse(line)
  if (frame.method === 'initialize') initialize = frame.id
  if (frame.method === 'session/resume' || frame.method === 'session/load') {
    const id = `reopen-${frame.id}`
    reopening.set(id, { id: frame.id, outer: frame.params.sessionId })
    const params = { cwd: frame.params.cwd, mcpServers: frame.params.mcpServers ?? [] }
    child.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', id, method: 'session/new', params })}\n`)
    continue
  }
  if (frame.method === 'session/close') {
    if (process.env.CLOSE_LOG) appendFileSync(process.env.CLOSE_LOG, `${process.pid} ${frame.params.sessionId}\n`)
    inner.delete(frame.params.sessionId)
    process.stdout.write(`${JSON.stringify({ jsonrpc: '2.0', id: frame.id, result: {} })}\n`)
    continue
  }
  if (frame.method === 'session/prompt' && JSON.stringify(frame.params.prompt).includes('matrix hold')) holding = frame.id
  if (frame.method === 'session/cancel') {
    process.stdout.write(heldBack)
    holding = undefined
    heldBack = ''
  }
  const id = inner.get(frame.params?.sessionId)
  if (id) frame.params.sessionId = id
  child.stdin.write(`${JSON.stringify(frame)}\n`)
}
child.kill()
