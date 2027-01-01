/**
 * Two projects in Code with a chat each or two, for the journey `projects`. The folders are made below
 * `<dir>`, outside of Troupe's own, which no teammate may read.
 *
 *   E2E_PORT=8288 bun apps/rune/e2e/project-chats.ts <dir>
 *
 * Roastery is a git repository on the branch `winter-menu` with AGENTS.md and one changed file. One of
 * its chats ended and one works for a quarter of an hour. Cellar is a plain folder whose chat ended.
 * Prints the ids of the chats as JSON: `{"oven": "...", "labels": "...", "bottles": "..."}`.
 */

import { execFileSync } from 'node:child_process'
import { mkdirSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { Ws } from './server-ws'

type Agent = { id: string } & Record<'name' | 'command' | 'args' | 'env' | 'allowTerminal', unknown>

const dir = process.argv[2]
if (!dir) throw new Error('usage: project-chats.ts <dir>')

const roastery = join(resolve(dir), 'roastery')
const cellar = join(resolve(dir), 'cellar')
mkdirSync(roastery, { recursive: true })
mkdirSync(cellar, { recursive: true })

const git = (...args: string[]) => {
  const who = ['-c', 'user.name=Dina', '-c', 'user.email=dina@shop.example']
  execFileSync('git', [...who, ...args], { cwd: roastery, stdio: 'ignore' })
}
writeFileSync(join(roastery, 'AGENTS.md'), 'Write the prices in rupiah.\n')
writeFileSync(join(roastery, 'menu.md'), 'Gayo 180\n')
git('init')
git('checkout', '-b', 'winter-menu')
git('add', '.')
git('commit', '-m', 'The menu for the winter')
writeFileSync(join(roastery, 'menu.md'), 'Gayo 185\n')

const ws = await Ws.open(Number(process.env.E2E_PORT ?? 8288))
try {
  const add = (id: string, name: string, path: string) =>
    ws.command('add_project', { id, name, path, color: 'green' })
  await add('e2e-roastery', 'Roastery', roastery)
  await add('e2e-cellar', 'Cellar', cellar)

  const agents = await ws.request<{ value?: { data: Agent[] } }>('store_read', {
    key: 'shared/lww/acp/agents'
  })
  const agent = agents.value?.data[0]
  if (!agent) throw new Error(`no agent in ${JSON.stringify(agents)}`)
  const { id: configId, name, command, args, env, allowTerminal } = agent
  const config = { configId, name, command, args, env, allowTerminal }

  /** Begins a chat as Code does, and waits for the end of its first turn unless it `works`. */
  const chat = async (
    projectId: string,
    cwd: string,
    title: string,
    text: string,
    works = false
  ) => {
    const { agentId } = await ws.command<{ agentId: string }>('spawn_agent', { config, projectId })
    const made = { agentId, cwd, projectId, mcpServers: [] }
    const { sessionId } = await ws.command<{ sessionId: string }>('create_session', made)
    const turnId = crypto.randomUUID()
    const sent = ws.request('send_prompt', { agentId, sessionId, text, turnId }, 1_200_000, turnId)
    if (works) {
      sent.catch((error) => console.error(error.message))
      await sleep(3_000)
    } else {
      await sent
    }
    await ws.command('rename_session', { sessionId, title })
    return sessionId
  }
  const oven = await chat('e2e-roastery', roastery, 'Fix the oven page', '[REPLY:40] the oven page')
  const bottles = await chat('e2e-cellar', cellar, 'Count the bottles', '[REPLY:40] the bottles')
  const slow = '[DURATION:900] print the labels'
  const labels = await chat('e2e-roastery', roastery, 'Print the labels', slow, true)
  console.log(JSON.stringify({ oven, labels, bottles }))
} finally {
  ws.close()
}
process.exit(0)
