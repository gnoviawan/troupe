#!/usr/bin/env bun
/**
 * Seeds a desktop data dir for the upgrade test (`upgrade-test.sh`) through an
 * older `troupe-server` already running on it: two projects and one chat with
 * one scripted turn (the parity matrix's agent), so the next client must show
 * data an older release wrote. Prints `{ projects, chat }` as JSON on stdout.
 *
 *   bun scripts/rune/upgrade-seed.ts --base-url http://127.0.0.1:<port> --token <t> --root <dir>
 */

import { mkdirSync, writeFileSync } from 'node:fs'
import path from 'node:path'
import { parseArgs } from 'node:util'
import { scopedKey } from '../../src/shared/types/persistence.types'
import { SCRIPT_PROMPTS } from '../../tools/parity/agent/script'
import { AGENT } from '../../tools/parity/world'
import { commandId, connectWs } from '../../tools/parity/ws'

export const SEED_PROJECTS = [
  { id: 'upgrade-alpha', name: 'upgrade-alpha', color: 'blue' },
  { id: 'upgrade-beta', name: 'upgrade-beta', color: 'green' }
] as const

/** The title the seeded chat gets, when the older server can rename it. */
export const SEED_CHAT_TITLE = 'Upgrade seed chat'

const DEVICE = 'upgrade-seed'
const TURN_TIMEOUT_MS = 120_000

async function post(baseUrl: string, token: string, route: string, body: unknown): Promise<void> {
  const res = await fetch(`${baseUrl}${route}`, {
    method: 'POST',
    headers: { Authorization: `Bearer ${token}`, 'content-type': 'application/json' },
    body: JSON.stringify(body)
  })
  if (!res.ok) throw new Error(`POST ${route}: HTTP ${res.status} ${await res.text()}`)
}

async function main(): Promise<void> {
  const { values } = parseArgs({
    options: {
      'base-url': { type: 'string' },
      token: { type: 'string' },
      root: { type: 'string' }
    }
  })
  const baseUrl = values['base-url']
  const token = values.token
  const root = values.root
  if (!baseUrl || !token || !root) throw new Error('--base-url, --token and --root are required')

  const dirs: string[] = []
  for (const project of SEED_PROJECTS) {
    const dir = path.join(root, project.name)
    mkdirSync(dir, { recursive: true })
    writeFileSync(path.join(dir, 'README.md'), `# ${project.name}\n`)
    await post(baseUrl, token, '/projects', { ...project, path: dir })
    dirs.push(dir)
  }

  const ws = await connectWs({ baseUrl, token, deviceId: DEVICE, clientInstanceId: DEVICE })
  try {
    const agentsKey = scopedKey('acp/agents', DEVICE)
    const current = await ws.request<{ revision?: number }>('store_read', { key: agentsKey })
    await ws.request('store_write', {
      key: agentsKey,
      value: { _version: 1, data: [{ id: AGENT.configId, ...AGENT }] },
      baseRevision: current.revision ?? 0
    })
    const projectId = SEED_PROJECTS[0].id
    const { agentId } = await ws.request<{ agentId: string }>(
      'spawn_agent',
      { config: AGENT, projectId },
      { commandId: commandId('spawn') }
    )
    const { sessionId } = await ws.request<{ sessionId: string }>(
      'create_session',
      { agentId, cwd: dirs[0], projectId },
      { commandId: commandId('session') }
    )
    const turnId = commandId('turn')
    await ws.request(
      'send_prompt',
      { agentId, sessionId, text: SCRIPT_PROMPTS[0], turnId },
      { commandId: turnId, timeoutMs: TURN_TIMEOUT_MS }
    )
    let title: string = SCRIPT_PROMPTS[0]
    try {
      await ws.request('rename_session', { sessionId, title: SEED_CHAT_TITLE })
      title = SEED_CHAT_TITLE
    } catch (error) {
      console.error(`[seed] rename_session refused; the chat keeps its own title: ${error}`)
    }
    await ws.request('mark_chat_read', { sessionId, seq: Number.MAX_SAFE_INTEGER }).catch(() => {})
    console.log(
      JSON.stringify({
        projects: SEED_PROJECTS.map((p) => p.name),
        chat: { title, prompt: SCRIPT_PROMPTS[0] }
      })
    )
  } finally {
    ws.close()
  }
}

await main()
