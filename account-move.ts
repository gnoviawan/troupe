/**
 * A phone goes on with a chat on its old agent while a desktop moves the chat to another account.
 *
 *   TROUPE_REPO=<checkout> TROUPE_SERVER=<binary> bun account-move.ts <rune bundle dir> <port> <out dir> project|chat <times>
 *
 * `project`: the desktop picks the account for the project. `chat`: it picks it for the chat.
 * `times`: how often the phone goes on with the chat while it moves. With 0, the chat is alone on
 * its agent, which the desktop stops as it leaves.
 *
 * OWN_ACCOUNT=1 gives the chat an account of its own before the desktop opens it.
 * SLOW_KILL=<ms> holds the answer to each `kill_agent` back, as an agent that takes long to exit does.
 * SLOW_CLOSE=<ms> holds the answer to the first close of the chat back. The desktop waits 20 seconds for it.
 * SLOW_CLOSES=<n> does so for the first n closes.
 *
 * At the end the desktop sends a prompt. The agent that gets it is the one the chat runs on.
 *
 * The host is a throwaway server. Its agent is scripted, and a stand-in for the Claude CLI says that
 * every account is signed in. The phone is a plain socket client.
 */
import { mkdirSync, writeFileSync } from 'node:fs'
import path from 'node:path'

const [bundle, port, out, mode, times] = [process.argv[2], Number(process.argv[3]), process.argv[4], process.argv[5], Number(process.argv[6])]
const { TROUPE_REPO: repo = '', TROUPE_SERVER: binary = '', SLOW_KILL: slowKill = '0', SLOW_CLOSE: slowClose = '0', SLOW_CLOSES: slowCloses = '1', OWN_ACCOUNT: ownAccount = '' } = process.env
const file = `${mode}-${times}${Number(slowClose) ? '-late-close' : ''}${Number(slowCloses) > 1 ? '-twice' : ''}`
for (const k of Object.keys(process.env))
  if (/^(TROUPE|TERMUL|GH_|GITHUB_|CLAUDE|ANTHROPIC|OPENAI|MODAL)/.test(k)) delete process.env[k]
mkdirSync(out, { recursive: true })
process.env.TROUPE_RUNE_WEB_DIR = bundle
process.env.GH_CONFIG_DIR = path.join(out, 'gh')
process.env.DO_NOT_TRACK = '1'
const bin = path.resolve(out, 'bin')
mkdirSync(bin, { recursive: true })
writeFileSync(path.join(bin, 'claude'), '#!/bin/sh\n[ "$1 $2" = "auth status" ]\n', { mode: 0o755 })
process.env.PATH = `${bin}:${process.env.PATH}`

const { chromium } = await import(`${repo}/node_modules/playwright/index.mjs`)
const { createWorld, TOKEN, AGENT, PROJECTS } = await import(`${repo}/tools/parity/world.ts`)
const { commandId } = await import(`${repo}/tools/parity/ws.ts`)
const { HOLD_REPLY } = await import(`${repo}/tools/parity/agent/matrix-agent.ts`)
// The client shows accounts for this agent id. The host starts the command below all the same.
AGENT.configId = 'acp-registry:claude-acp'
AGENT.name = 'Claude Code'
AGENT.args = [path.join(import.meta.dir, 'resume-agent.ts')]
AGENT.env = { TROUPE_REPO: repo }

const t0 = Date.now()
const say = (what: string, value?: unknown) =>
  console.log(`[${((Date.now() - t0) / 1000).toFixed(1)}s] ${what}`, value === undefined ? '' : JSON.stringify(value))
const until = async (what: string, ms: number, test: () => Promise<boolean>) => {
  for (const end = Date.now() + ms; Date.now() < end; await Bun.sleep(100)) if (await test()) return true
  say(`TIMEOUT waiting for ${what}`)
  return false
}

const world = await createWorld({ port, root: path.join(out, 'world'), binary })
const browser = await chromium.launch({ executablePath: '/usr/bin/google-chrome' })
const phone = world.ws
const chat = world.chat.sessionId
const old = world.chat.agentId
const results: Record<string, unknown> = { accountPickedFor: mode, phoneGoesOn: times }
const names = new Map<string, string>([[old, 'old agent']])
const nameOf = (id?: string) => {
  if (id && !names.has(id)) names.set(id, `new agent ${names.size}`)
  return id ? names.get(id) : 'nobody'
}
const owners = async () => {
  const list = (await phone.request('list_agents', {})) as { id: string; ownsSession: string[] }[]
  return list.filter((a) => a.ownsSession.includes(chat)).map((a) => nameOf(a.id))
}
const turnRuns = async () =>
  ((await phone.request('get_session_payload_tail', { sessionId: chat, limit: 5 })) as any).metadata.turnActive === true

/** The phone opens the chat again on the agent it knows, and sends a prompt that runs until it is stopped. */
const goOn = async () => {
  await phone.request('resume_session', { agentId: old, sessionId: chat, cwd: world.dirs.alpha }, { commandId: commandId('resume') })
  const turnId = commandId('turn')
  void phone.request('send_prompt', { agentId: old, sessionId: chat, text: 'matrix hold', turnId }, { commandId: turnId, timeoutMs: 120_000 }).catch(() => {})
  await until('the turn of the phone', 10_000, turnRuns)
  say('the phone went on with the chat on the old agent')
}

try {
  await phone.request('add_claude_account', { name: 'Work' }, { commandId: commandId('account') })
  if (ownAccount) {
    const added = (await phone.request('add_claude_account', { name: 'Side' }, { commandId: commandId('account') })) as any
    const { accounts } = (await phone.request('list_claude_accounts', {})) as { accounts: { id: string; name: string }[] }
    const side = accounts.find((a) => a.name === 'Side')?.id ?? added.id
    say('the chat gets the account Side', await phone.request('set_chat_claude_account', { projectId: PROJECTS.alpha.id, sessionId: chat, accountId: side }, { commandId: commandId('pick') }))
  }
  // A second open chat keeps the old agent alive when the first one leaves.
  const { sessionId: other } = (await phone.request(
    'create_session', { agentId: old, cwd: world.dirs.alpha, projectId: PROJECTS.alpha.id }, { commandId: commandId('session') })) as { sessionId: string }
  const turnId = commandId('turn')
  await phone.request('send_prompt', { agentId: old, sessionId: other, text: 'matrix plan', turnId }, { commandId: turnId, timeoutMs: 60_000 })

  const ctx = await browser.newContext({
    viewport: { width: 1180, height: 760 }, deviceScaleFactor: 1.5, colorScheme: 'dark', reducedMotion: 'reduce', serviceWorkers: 'block'
  })
  await ctx.addInitScript(
    (e: Record<string, string>) => { for (const [k, v] of Object.entries(e)) localStorage.setItem(k, v) },
    { 'termul.webAuthToken': TOKEN, 'termul.deviceId': 'desktop' }
  )
  const page = await ctx.newPage()
  let left = times
  let phoneTurn: Promise<void> | undefined
  const closes = new Set<string>()
  const slow = new Map<string, number>()
  let closesHeldBack = Number(slowClose) ? Number(slowCloses) : 0
  let closesSent = 0
  const refused: string[] = []
  const asks = new Map<string, string>()
  let promptedAgent: string | undefined
  await page.routeWebSocket(/\/ws(\?|$)/, (client: any) => {
    const host = client.connectToServer()
    client.onMessage(async (m: string | Buffer) => {
      let frame: any
      try { frame = JSON.parse(String(m)) } catch {}
      const p = frame?.payload ?? {}
      if (/^(spawn_agent|resume_session|load_session|close_session|kill_agent)$/.test(frame?.type) || /_claude_account$/.test(frame?.type ?? ''))
        say(`   desktop -> ${frame.type}`, { chat: p.sessionId && (p.sessionId === chat ? 'the chat' : 'the other chat'), agent: p.agentId && nameOf(p.agentId) })
      if (/^(close_session|kill_agent)$/.test(frame?.type)) asks.set(frame.id, frame.type)
      if (frame?.type === 'send_prompt' && p.sessionId === chat) promptedAgent = nameOf(p.agentId)
      if (frame?.type === 'close_session' && p.sessionId === chat) { closes.add(frame.id); closesSent++ }
      if (frame?.type === 'kill_agent' && Number(slowKill)) slow.set(frame.id, Number(slowKill))
      if (frame?.type === 'close_session' && p.sessionId === chat && closesHeldBack-- > 0) slow.set(frame.id, Number(slowClose))
      // The new agent asks for the chat only when the phone's turn runs, as on a slow line.
      if (/^(resume|load)_session$/.test(frame?.type) && p.sessionId === chat && phoneTurn) await phoneTurn
      host.send(m)
    })
    host.onMessage((m: string | Buffer) => {
      const s = String(m)
      const answered = [...asks.keys()].find((id) => s.includes(id))
      if (answered) {
        if (/"ok":false|"(error|err)":\{/.test(s)) say(`   the host refused ${asks.get(answered)}`, s.slice(0, 300))
        asks.delete(answered)
      }
      if (closes.size || s.includes('OWNED_BY_OTHER'))
        try {
          const frame = JSON.parse(s)
          if (closes.delete(frame.id)) phoneTurn = left-- > 0 ? goOn() : undefined
          if (s.includes('OWNED_BY_OTHER')) { refused.push(s); say('   the host refused the new agent') }
        } catch {}
      const held = [...slow].find(([id]) => s.includes(id))
      if (!held) return client.send(m)
      slow.delete(held[0])
      setTimeout(() => client.send(m), held[1])
    })
  })
  const text = () => page.evaluate(() => (document.querySelector('[data-rune-a11y]') as HTMLElement)?.innerText ?? document.body.innerText)
  const find = (re: string) =>
    page.evaluate((re: string) => {
      const r = new RegExp(re)
      // The new-chat page lies over the chat, so its button is the last one.
      const e = [...document.querySelectorAll('[data-rune-a11y] *')].findLast((e) => r.test((e as any).ariaLabel ?? '') || r.test((e.textContent ?? '').trim()))
      const b = e?.getBoundingClientRect()
      return b ? { x: b.x + b.width / 2, y: b.y + b.height / 2 } : null
    }, re)
  const press = async (re: string) => {
    let box: Awaited<ReturnType<typeof find>> = null
    await until(`something to press for ${re}`, 10_000, async () => (box = await find(re)) !== null)
    await page.waitForTimeout(250)
    box = (await find(re)) ?? box
    if (box) await page.mouse.click(box.x, box.y)
    await page.waitForTimeout(500)
    return box !== null
  }
  const go = (id: string) => page.evaluate((h: string) => { location.hash = h }, `#/c/${id}`)
  const said: string[] = []
  const listen = setInterval(async () => {
    try {
      const shown = await page.evaluate(() => document.querySelector('[data-rune-a11y] [aria-label=Notifications]')?.textContent ?? '')
      for (const [line] of shown.matchAll(/This (chat|project) (now uses|moves to) Work|Could not restart this chat on Work/g))
        if (!said.includes(line)) {
          said.push(line)
          say(`   the desktop says "${line}"`)
        }
    } catch {}
  }, 150)

  await page.goto(`${world.server.baseUrl}/rune/`)
  await until('the desktop to load', 30_000, async () => /alpha/.test(await text()))
  await page.waitForTimeout(1_000)
  if (times) {
    await go(other)
    await page.waitForTimeout(2_000)
  }
  await go(chat)
  await page.waitForTimeout(6_000)
  say(`the desktop has ${times ? 'both chats' : 'the chat'} open; the chat runs on`, await owners())

  if (mode === 'project') await press('^New chat in alpha$')
  await press('^Agent and model')
  await press('^Claude account')
  await page.screenshot({ path: path.join(out, `${file}-pick.png`) })
  await press('^Work, Signed in$')
  // Closes the menu, and the new-chat page behind it.
  for (let i = 0; i < 2; i++) await page.keyboard.press('Escape').then(() => page.waitForTimeout(300))
  if (times) await until('the refusal', 25_000 + Number(slowClose), async () => refused.length > 0)
  if (times) await until('the running reply on the desktop', 10_000, async () => (await text()).includes(HOLD_REPLY))
  if (times) results.whileThePhoneRunsATurn = { agentsThatHoldTheChat: await owners(), runningReplyOnScreen: (await text()).includes(HOLD_REPLY), stoppedCard: /This chat stopped/.test(await text()), said: [...said] }
  if (times) say('the phone runs a turn', results.whileThePhoneRunsATurn)
  await page.screenshot({ path: path.join(out, `${file}-1-turn.png`) })

  const seen = refused.length
  const stopTurn = async () => {
    await phone.request('cancel_prompt', { agentId: old, sessionId: chat }, { commandId: commandId('cancel') })
    say('the turn of the phone ends')
  }
  if (times) await stopTurn()
  if (times === 2 && (await until('the second refusal', 12_000 + Number(slowClose), async () => refused.length > seen))) {
    await until('the second turn on the desktop', 10_000, async () => (await text()).split(HOLD_REPLY).length > 2)
    await stopTurn()
  }
  await page.waitForTimeout(9_000)
  const held = await owners()
  await press('^Message$')
  await page.keyboard.type('matrix plan')
  await page.waitForTimeout(300)
  if (!(await press('^Send message$'))) await page.keyboard.press('Enter')
  const answered = await until('the reply', 12_000, async () => (await text()).includes('Here is the plan for the router work.'))
  results.end = { agentsThatHoldTheChat: held, nextPromptRunsOn: promptedAgent ?? 'nobody', answered, stoppedCard: /This chat stopped/.test(await text()), refusals: refused.length, closesOfTheChat: closesSent, said }
  say('at the end', results.end)
  await page.screenshot({ path: path.join(out, `${file}-2-end.png`) })
  clearInterval(listen)
} finally {
  await Bun.write(path.join(out, `${file}.json`), JSON.stringify(results, null, 2))
  await browser.close()
  phone.close()
  await world.server.stop()
  say('done')
}
process.exit(0)
