/**
 * Two devices, one chat. A phone runs a turn in a chat that moved to a second agent, and the Rune
 * web client opens the same chat. The React web client opens it too, for comparison.
 *
 *   TROUPE_REPO=<checkout> TROUPE_SERVER=<binary> bun repro.ts <rune bundle dir> <port> <out dir>
 *
 * The host is a throwaway server with a scripted agent. The phone is a plain socket client.
 *
 * `agentsStartedForTheChat` counts the agents that a client started and then asked to reopen the
 * chat. The new-chat page starts one of its own ahead of time, which is not counted.
 */
import { mkdirSync } from 'node:fs'
import path from 'node:path'

const [bundle, port, out] = [process.argv[2], Number(process.argv[3]), process.argv[4]]
const { TROUPE_REPO: repo = '', TROUPE_SERVER: binary = '' } = process.env
for (const k of Object.keys(process.env))
  if (/^(TROUPE|TERMUL|GH_|GITHUB_|CLAUDE|ANTHROPIC|OPENAI|MODAL)/.test(k)) delete process.env[k]
mkdirSync(out, { recursive: true })
process.env.TROUPE_RUNE_WEB_DIR = bundle
process.env.GH_CONFIG_DIR = path.join(out, 'gh')
process.env.DO_NOT_TRACK = '1'

const { chromium } = await import(`${repo}/node_modules/playwright/index.mjs`)
const { createWorld, TOKEN, AGENT, PROJECTS } = await import(`${repo}/tools/parity/world.ts`)
const { commandId } = await import(`${repo}/tools/parity/ws.ts`)
const { HOLD_REPLY } = await import(`${repo}/tools/parity/agent/matrix-agent.ts`)
AGENT.args = [path.join(import.meta.dir, 'resume-agent.ts')]
const closeLog = path.join(out, 'closed.log')
AGENT.env = { TROUPE_REPO: repo, CLOSE_LOG: closeLog }

const t0 = Date.now()
const say = (what: string, value?: unknown) =>
  console.log(`[${((Date.now() - t0) / 1000).toFixed(1)}s] ${what}`, value === undefined ? '' : JSON.stringify(value))

const world = await createWorld({ port, root: path.join(out, 'world'), binary })
const browser = await chromium.launch({ executablePath: '/usr/bin/google-chrome' })
const phone = world.ws
const chat = world.chat
const results: Record<string, unknown> = {}

const agents = async () => {
  const list = (await phone.request('list_agents', {})) as { id: string; ownsSession: string[] }[]
  return { running: list.length, owningTheChat: list.filter((a) => a.ownsSession.includes(chat.sessionId)).length }
}
const metadata = async () =>
  ((await phone.request('get_session_payload_tail', { sessionId: chat.sessionId, limit: 5 })) as any).metadata
/** How often the host told an agent to close this chat. */
const closes = async () => ((await Bun.file(closeLog).exists()) ? (await Bun.file(closeLog).text()).split('\n').filter((l) => l.endsWith(chat.sessionId)).length : 0)
const until = async (what: string, ms: number, test: () => Promise<boolean>) => {
  for (const end = Date.now() + ms; Date.now() < end; await Bun.sleep(120)) if (await test()) return true
  say(`TIMEOUT waiting for ${what}`)
  return false
}

/** A fresh Rune web client. `missOwner` empties the first owner listing it asks for after `open`. */
async function device(id: string, missOwner = false) {
  const ctx = await browser.newContext({
    viewport: { width: 1180, height: 760 }, deviceScaleFactor: 1.5, colorScheme: 'dark', reducedMotion: 'reduce', serviceWorkers: 'block'
  })
  await ctx.addInitScript(
    (e: Record<string, string>) => { for (const [k, v] of Object.entries(e)) localStorage.setItem(k, v) },
    { 'termul.webAuthToken': TOKEN, 'termul.deviceId': id }
  )
  const page = await ctx.newPage()
  const sent: string[] = []
  const unanswered = new Set<string>()
  const starts = new Set<string>()
  const startedAgents = new Set<string>()
  const startedForTheChat = new Set<string>()
  let opened = false
  let emptied: string | undefined
  await page.routeWebSocket(/\/ws(\?|$)/, (client: any) => {
    const host = client.connectToServer()
    client.onMessage((m: string | Buffer) => {
      try {
        const frame = JSON.parse(String(m))
        if (opened) sent.push(frame.type)
        if (frame.type === 'spawn_agent') starts.add(frame.id)
        const { agentId, sessionId } = frame.payload ?? {}
        if (/^(resume|load)_session$/.test(frame.type) && sessionId === chat.sessionId && startedAgents.has(agentId)) startedForTheChat.add(agentId)
        if (opened && /^(list_agents|spawn_agent|resume_session|load_session)$/.test(frame.type)) unanswered.add(frame.id)
        if (opened && missOwner && !emptied && frame.type === 'list_agents') emptied = frame.id
      } catch {}
      host.send(m)
    })
    host.onMessage((m: string | Buffer) => {
      if (unanswered.size || starts.size)
        try {
          const { id: answered, payload } = JSON.parse(String(m))
          unanswered.delete(answered)
          if (starts.delete(answered) && payload?.agentId) startedAgents.add(payload.agentId)
        } catch {}
      if (emptied && String(m).includes(emptied)) {
        const frame = JSON.parse(String(m))
        if (frame.id === emptied && Array.isArray(frame.payload)) return client.send(JSON.stringify({ ...frame, payload: [] }))
      }
      client.send(m)
    })
  })
  const text = () => page.evaluate(() => (document.querySelector('[data-rune-a11y]') as HTMLElement)?.innerText ?? document.body.innerText)
  const press = async (re: string) => {
    const box = await page.evaluate((re: string) => {
      const r = new RegExp(re)
      const e = [...document.querySelectorAll('[data-rune-a11y] *')].find((e) => r.test(e.ariaLabel ?? '') || r.test((e.textContent ?? '').trim()))
      const b = e?.getBoundingClientRect()
      return b ? { x: b.x + b.width / 2, y: b.y + b.height / 2 } : null
    }, re)
    if (box) await page.mouse.click(box.x, box.y)
    return box !== null
  }
  /** `counted` counts the calls from the load on: the page can open its last chat by itself. */
  const load = async (counted = false) => {
    opened = counted
    sent.length = 0
    startedForTheChat.clear()
    await page.goto(`${world.server.baseUrl}/rune/`)
    await until(`${id} to load`, 30_000, async () => /alpha/.test(await text()))
    await page.waitForTimeout(700)
  }
  const count = (type: string) => sent.filter((t) => t === type).length
  return {
    page, text, press, load, count,
    open: () => {
      if (!opened) {
        sent.length = 0
        startedForTheChat.clear()
      }
      opened = true
      return page.evaluate((h: string) => { location.hash = h }, `#/c/${chat.sessionId}`)
    },
    stopped: async () => /This chat stopped/.test(await text()),
    /** Nothing was sent for `ms`, and the host answered every start and resume. */
    quiet: async (ms: number) => {
      let [seen, since] = [-1, Date.now()]
      await until(`${id} to go quiet`, 25_000, async () => {
        if (sent.length !== seen || unanswered.size) [seen, since] = [sent.length, Date.now()]
        return Date.now() - since > ms
      })
    },
    shot: (name: string) => page.screenshot({ path: path.join(out, `${name}.png`) }),
    asked: () => ({
      list_agents: count('list_agents'), resume_session: count('resume_session'), agentsStartedForTheChat: startedForTheChat.size
    })
  }
}
/** The React web client of the same server. */
async function reactClient() {
  const ctx = await browser.newContext({
    viewport: { width: 1180, height: 760 }, deviceScaleFactor: 1.5, colorScheme: 'dark', reducedMotion: 'reduce', serviceWorkers: 'block'
  })
  await ctx.addInitScript(
    (e: Record<string, string>) => { for (const [k, v] of Object.entries(e)) localStorage.setItem(k, v) },
    { 'termul.webAuthToken': TOKEN, 'termul.deviceId': 'react', 'termul.renameNotice': 'dismissed' }
  )
  const page = await ctx.newPage()
  const row = page.getByText('How does the web client').first()
  const text = () => page.evaluate(() => document.body.innerText)
  return {
    load: async () => { await page.goto(`${world.server.baseUrl}/?ui=react`); await row.waitFor({ timeout: 25_000 }) },
    open: async () => { await row.click(); await until('React to show the turn', 10_000, async () => (await text()).includes(HOLD_REPLY)) },
    show: async () => ({ stoppedCard: /This chat stopped/.test(await text()), runningReplyOnScreen: (await text()).includes(HOLD_REPLY) }),
    shot: (name: string) => page.screenshot({ path: path.join(out, `${name}.png`) })
  }
}
const show = async (d: Awaited<ReturnType<typeof device>>) => ({
  stoppedCard: await d.stopped(),
  runningReplyOnScreen: (await d.text()).includes(HOLD_REPLY),
  reason: (await d.text()).split('\n').find((l) => /OWNED_BY_OTHER/.test(l))?.trim(),
  asked: d.asked()
})

try {
  // The chat moves to a second agent, as at an account limit. The stored agent id stays.
  const created = chat.agentId
  const { agentId: moved } = (await phone.request(
    'spawn_agent', { config: AGENT, projectId: PROJECTS.alpha.id }, { commandId: commandId('spawn') })) as { agentId: string }
  await phone.request('resume_session', { agentId: moved, sessionId: chat.sessionId, cwd: world.dirs.alpha }, { commandId: commandId('resume') })
  await phone.request('kill_agent', { agentId: created })
  chat.agentId = moved
  results.moved = { storedAgentIdIsTheStoppedAgent: (await metadata()).agentId === created, ...(await agents()) }
  say('the chat moved to a second agent', results.moved)

  const [desktop, late, react] = await Promise.all([device('desktop'), device('late', true), reactClient()])
  await Promise.all([desktop.load(), late.load(), react.load()])
  say('two Rune clients and the React client loaded')

  const turnId = commandId('turn')
  void phone.request('send_prompt', { ...chat, text: 'matrix hold', turnId }, { commandId: turnId, timeoutMs: 60_000 }).catch(() => {})
  await until('the turn of the phone to run', 10_000, async () => (await metadata()).turnActive === true)

  await Promise.all([desktop.open(), late.open(), react.open()])
  await Promise.all([desktop.quiet(3_000), late.quiet(3_000)])
  results.running = { phoneTurnRuns: (await metadata()).turnActive === true, ...(await show(desktop)) }
  say('1. opened while the phone runs a turn', results.running)
  results.race = { phoneTurnRuns: (await metadata()).turnActive === true, ...(await show(late)) }
  say('2. same, and the first owner listing misses the owner', results.race)
  results.react = await react.show()
  say('   the React client in case 1', results.react)
  await Promise.all([desktop.shot('1-running'), late.shot('2-race'), react.shot('1-running-react')])

  if (await desktop.stopped()) {
    const before = desktop.asked()
    for (let i = 0; i < 2; i++) {
      const resumes = desktop.count('resume_session')
      await desktop.press('^Resume chat$')
      await until('the resume to be asked', 8_000, async () => desktop.count('resume_session') > resumes)
      await until('the card to come back', 5_000, desktop.stopped)
    }
    const after = desktop.asked()
    results.resumeClicks = {
      clicks: 2, agentsStartedForTheChat: after.agentsStartedForTheChat - before.agentsStartedForTheChat, resumesAsked: after.resume_session - before.resume_session,
      phoneTurnRuns: (await metadata()).turnActive === true,
      stoppedCard: await desktop.stopped()
    }
    say('   two presses of Resume chat', results.resumeClicks)
  }

  await phone.request('cancel_prompt', { ...chat }, { commandId: commandId('cancel') })
  await until('the turn to end', 10_000, async () => !(await metadata()).turnActive)
  if (!(await desktop.stopped())) {
    const before = desktop.asked()
    await until('the composer', 8_000, async () => desktop.press('^Message$'))
    await desktop.page.keyboard.type('matrix plan')
    await desktop.page.waitForTimeout(300)
    if (!(await desktop.press('^Send message$'))) await desktop.page.keyboard.press('Enter')
    const answered = await until('the reply', 12_000, async () => (await desktop.text()).includes('Here is the plan for the router work.'))
    await until('that turn to end', 10_000, async () => !(await metadata()).turnActive)
    results.goesOn = { answered, agentsStartedForTheChat: desktop.asked().agentsStartedForTheChat - before.agentsStartedForTheChat, stoppedCard: await desktop.stopped() }
    say('3. the desktop sends the next prompt', results.goesOn)
    await desktop.shot('3-next-prompt')
  }

  const closedBefore = await closes()
  await desktop.load(true)
  await desktop.open()
  await until('the idle chat to show', 15_000, async () => /Where else is the chat route parsed/.test(await desktop.text()))
  await desktop.quiet(2_500)
  results.idle = { ...(await show(desktop)), runningReplyOnScreen: undefined, agentsToldToCloseTheChat: (await closes()) - closedBefore }
  say('4. opened again while nothing runs', results.idle)
  await desktop.shot('4-idle')
  results.end = await agents()
  say('agents at the end', results.end)
} finally {
  await Bun.write(path.join(out, 'result.json'), JSON.stringify(results, null, 2))
  await browser.close()
  phone.close()
  await world.server.stop()
  say('done')
}
process.exit(0)
