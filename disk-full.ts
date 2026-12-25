/**
 * One chat, and a disk that fills up and is freed again. Then a web client opens the chat.
 *
 *   TROUPE_REPO=<checkout> TROUPE_SERVER=<binary> bun disk-full.ts <rune bundle dir> <port> <small disk> <out dir>
 *
 * <small disk> is an empty directory on a disk of a few MB, such as
 *   mount -t tmpfs -o size=32m tmpfs <small disk>
 * The host is a throwaway server with a scripted agent, and all its data is on that disk.
 */
import { closeSync, mkdirSync, openSync, readdirSync, readFileSync, rmSync, writeSync } from 'node:fs'
import path from 'node:path'

const [bundle, port, disk, out] = [process.argv[2], Number(process.argv[3]), process.argv[4], process.argv[5]]
const { TROUPE_REPO: repo = '', TROUPE_SERVER: binary = '' } = process.env
for (const k of Object.keys(process.env))
  if (/^(TROUPE|TERMUL|GH_|GITHUB_|CLAUDE|ANTHROPIC|OPENAI|MODAL)/.test(k)) delete process.env[k]
mkdirSync(out, { recursive: true })
process.env.TROUPE_RUNE_WEB_DIR = bundle
process.env.GH_CONFIG_DIR = path.join(out, 'gh')

const { chromium } = await import(`${repo}/node_modules/playwright/index.mjs`)
const { createWorld, TOKEN, AGENT } = await import(`${repo}/tools/parity/world.ts`)
const { commandId } = await import(`${repo}/tools/parity/ws.ts`)
AGENT.args = [path.join(import.meta.dir, 'resume-agent.ts')]
AGENT.env = { TROUPE_REPO: repo }

const t0 = Date.now()
const results: Record<string, unknown> = {}
const say = (key: string, value: unknown) => {
  results[key] = value
  console.log(`[${((Date.now() - t0) / 1000).toFixed(1)}s] ${key}`, JSON.stringify(value))
}

const world = await createWorld({ port, root: path.join(disk, 'world'), binary })
const browser = await chromium.launch({ executablePath: '/usr/bin/google-chrome' })
const { ws, chat } = world
const PLAN_REPLY = 'Here is the plan for the router work.'
const LOST_PROMPT = 'A long prompt that no longer fits.'

const until = async (ms: number, test: () => Promise<boolean>) => {
  for (const end = Date.now() + ms; Date.now() < end; await Bun.sleep(120)) if (await test()) return true
  return false
}
const ask = async (command: string, args: object) => {
  try {
    const { messages } = (await ws.request(command, { sessionId: chat.sessionId, ...args })) as { messages: unknown[] }
    const has = (text: string) => JSON.stringify(messages).includes(text)
    return { messages: messages.length, promptSentWhileFull: has(LOST_PROMPT), planReply: has(PLAN_REPLY) }
  } catch (error) {
    return { refused: (error as Error).message }
  }
}
const read = async () => ({ tail: await ask('get_session_payload_tail', { limit: 200 }), full: await ask('get_session_payload', {}) })
const filler = path.join(disk, 'filler')
const fill = () => {
  const file = openSync(filler, 'w')
  for (const size of [1 << 20, 4096])
    try {
      for (;;) writeSync(file, Buffer.alloc(size))
    } catch {}
  closeSync(file)
}

try {
  say('0. the chat, with a healthy disk', await read())

  fill()
  const turnId = commandId('turn')
  const text = `${LOST_PROMPT} ${'x'.repeat(100_000)}`
  const sent = ws.request('send_prompt', { ...chat, text, turnId }, { commandId: turnId, timeoutMs: 15_000 })
  say('1. a prompt while the disk is full', await sent.then(() => 'answered', (error: Error) => error.message.slice(0, 200)))
  say('2. the chat while the disk is full', await read())

  rmSync(filler)
  const freed = Date.now()
  const healed = await until(10_000, async () => !('refused' in (await ask('get_session_payload', {}))))
  say('3. a full read works again, without a new prompt', healed ? `after ${((Date.now() - freed) / 1000).toFixed(1)} s` : 'not within 10 s')
  say('4. the chat once there is space again', await read())

  const planTurn = commandId('turn')
  const plan = ws.request('send_prompt', { ...chat, text: 'matrix plan', turnId: planTurn }, { commandId: planTurn, timeoutMs: 15_000 })
  say('5. the next prompt, from the device that kept the chat open', await plan.then(() => 'answered', (error: Error) => error.message.slice(0, 200)))
  say('6. the chat after that prompt', await read())

  const ctx = await browser.newContext({
    viewport: { width: 1180, height: 760 }, deviceScaleFactor: 1.5, colorScheme: 'dark', reducedMotion: 'reduce', serviceWorkers: 'block'
  })
  await ctx.addInitScript(
    (e: Record<string, string>) => { for (const [k, v] of Object.entries(e)) localStorage.setItem(k, v) },
    { 'termul.webAuthToken': TOKEN, 'termul.deviceId': 'desktop' }
  )
  const page = await ctx.newPage()
  const screen = () => page.evaluate(() => (document.querySelector('[data-rune-a11y]') as HTMLElement)?.innerText ?? document.body.innerText)
  await page.goto(`${world.server.baseUrl}/rune/`)
  await until(30_000, async () => /alpha/.test(await screen()))
  await page.waitForTimeout(700)
  await page.evaluate((h: string) => { location.hash = h }, `#/c/${chat.sessionId}`)
  await until(12_000, async () => /Failed to restore chat/.test(await screen()) || (await screen()).includes(PLAN_REPLY))
  await page.waitForTimeout(1_000)
  await page.screenshot({ path: path.join(out, 'opened.png') })
  const shown = await screen()
  say('7. a web client opens the chat', { failedToRestore: /Failed to restore chat/.test(shown), planReplyOnScreen: shown.includes(PLAN_REPLY) })
} finally {
  await Bun.write(path.join(out, 'result.json'), JSON.stringify(results, null, 2))
  await browser.close()
  ws.close()
  await world.server.stop()
  const logs = readdirSync(disk, { recursive: true }).map(String).filter((f) => f.endsWith('.log'))
  for (const log of logs) await Bun.write(path.join(out, 'logs', path.basename(log)), readFileSync(path.join(disk, log)))
}
process.exit(0)
