import { setTimeout as sleep } from 'node:timers/promises'
import { type RuneElement, type RuneSocket, runeKey } from '../../parity/drivers/rune-socket.ts'
import { PERF_DEVICE_ID } from '../server.ts'
import type { ChatStartPart, ClientDriver, ClientHandle, ClientLaunchOptions } from './client.ts'
import { launchRuneSoak, type RuneSoakHandle } from './rune.ts'

/**
 * The real Rune app (`troupe-rune`, from a release archive or a local build) as a client of the
 * Linux lane: `--clients rune-desktop --rune-bin <path>`. It attaches to the run's server through
 * the byte proxy and is driven through the live driver, so every action is a click or a key in its
 * window. `rune.ts` opens Rune's sample apps instead when no `--rune-bin` is given.
 *
 * Latencies end when the live driver's snapshot shows the result. The driver takes a snapshot each
 * frame, so they include the frame that draws it, and not the time a screen takes to show it.
 */

const READY_MS = 120_000
const ACTION_MS = 60_000

export interface RuneShellHandle extends ClientHandle {
  app: RuneSoakHandle
}

export async function launchRuneShell(
  opts: ClientLaunchOptions & { bin: string; token: string; stateDir: string }
): Promise<RuneShellHandle> {
  const t0 = performance.now()
  const app = await launchRuneSoak({
    bin: opts.bin,
    serverUrl: opts.url,
    serverToken: opts.token,
    deviceId: PERF_DEVICE_ID,
    display: opts.display,
    width: opts.width,
    height: opts.height,
    gl: opts.gl,
    stateDir: opts.stateDir
  })
  return {
    kind: 'rune-desktop',
    rootPid: app.pid,
    launchedMs: performance.now() - t0,
    version: `troupe-rune (${opts.bin})`,
    backend: opts.gl === 'lavapipe' ? 'Vulkan, lavapipe' : 'Vulkan, system driver',
    app,
    close: app.close
  }
}

const shown = (element: RuneElement) => element.rect[2] > 0 && element.rect[3] > 0
/** The part of `key` after `prefix`, when it has that prefix. */
const after = (key: string | null, prefix: string) =>
  key?.startsWith(prefix) ? key.slice(prefix.length) : undefined

export function runeShellDriver(handle: RuneShellHandle, firstProject: string): ClientDriver {
  const parts: ChatStartPart[] = []
  const latencies: Record<string, number[]> = { 'chat.switch': [], 'project.switch': [] }
  /** Session ids in the order the chats started, and the chat each project shows. */
  const chats: string[] = []
  const chatOf = new Map<string, string>()
  let project = firstProject

  const socket = (): Promise<RuneSocket> => handle.app.socket()
  const elements = async () =>
    ((await (await socket()).must({ cmd: 'tree' })).elements as RuneElement[]).filter(shown)
  const press = async (key: string) => (await socket()).must({ cmd: 'click', key })
  const appears = async (key: string, timeout_ms = ACTION_MS) =>
    (await socket()).must({ cmd: 'wait', key, timeout_ms })
  const enter = async (text: string) => {
    const s = await socket()
    await s.must({ cmd: 'type', text })
    await s.must({ cmd: 'key', ...runeKey('enter') })
  }
  /** Presses `key` until it has the keyboard: a pane that just opened can take it a little later. */
  const focus = async (key: string, orInside = key) => {
    const deadline = Date.now() + ACTION_MS
    while (Date.now() < deadline) {
      await press(key)
      for (let n = 0; n < 10; n++) {
        const at = (await elements()).find((element) => element.focused)?.key
        if (at === key || at === orInside) return
        await sleep(50)
      }
    }
    throw new Error(`${key} never took the keyboard`)
  }
  const newest = async (prefix: string, known: ReadonlySet<string>) => {
    const deadline = Date.now() + ACTION_MS
    while (Date.now() < deadline) {
      for (const element of await elements()) {
        const id = after(element.key, prefix)
        if (id !== undefined && !known.has(id)) return id
      }
      await sleep(20)
    }
    throw new Error(`nothing new appeared under ${prefix}`)
  }
  /** Presses `button` and notes how long until `target` is on screen, unless it already is. */
  const timed = async (name: string, button: string, target: string) => {
    if ((await elements()).some((element) => element.key === target)) return
    const t0 = performance.now()
    await press(button)
    await appears(target)
    latencies[name].push(performance.now() - t0)
  }
  const terminals = new Set<string>()
  let terminal = ''

  return {
    handle,
    waitForProjectList: async () => {
      await appears(`project-item-${firstProject}`, READY_MS)
    },
    waitForLauncher: async () => {
      await appears(`composer-launcher-${firstProject}-field`, READY_MS)
    },
    startChat: async (prompt) => {
      const field = `composer-launcher-${project}-field`
      if (!(await elements()).some((element) => element.key === field)) {
        await press(`rail-new-chat-in-${project}`)
        await appears(field)
      }
      await focus(field)
      const t0 = performance.now()
      await enter(prompt)
      const typed = performance.now()
      const session = await newest(
        'chat-scroll-',
        new Set(chats.flatMap((id) => [id, `${id}-scroll-area`]))
      )
      parts.push({ typeMs: typed - t0, openMs: performance.now() - typed })
      const id = session.replace(/-scroll-area$/, '')
      chats.push(id)
      chatOf.set(project, id)
    },
    chatCount: async () => chats.length,
    switchToChat: async (index) => {
      const id = chats[index % chats.length]
      const shows = async (key: string) => (await elements()).some((element) => element.key === key)
      // The sidebar lists only some of a project's chats until asked for the rest.
      if (!(await shows(`rail-chat-${id}`))) {
        await press(`rail-show-more-${project}`)
        await appears(`rail-chat-${id}`)
      }
      await timed('chat.switch', `rail-chat-${id}`, `chat-scroll-${id}`)
      chatOf.set(project, id)
    },
    switchToProject: async (id) => {
      const chat = chatOf.get(id)
      if (chat) await timed('project.switch', `project-item-${id}`, `chat-scroll-${chat}`)
      else {
        await press(`project-item-${id}`)
        await appears(`composer-launcher-${id}-field`)
      }
      project = id
    },
    openTerminal: async () => {
      await press('tool-strip-terminal')
      const id = await newest('terminal-surface-', terminals)
      terminals.add(id)
      terminal = `terminal-surface-${id}`
    },
    runInTerminal: async (command) => {
      // At a prompt the command editor has the keyboard.
      await focus(terminal, terminal.replace('terminal-surface-', 'command-editor-'))
      await enter(command)
    },
    waitForTerminalText: async () => {
      throw new Error('use the terminal probe result file instead')
    },
    chatStartParts: () => parts,
    latencies: () => latencies,
    crashed: async () =>
      handle.app.alive() ? null : `troupe-rune exited, see ${handle.app.logPath}`,
    beginPhase: async () => {},
    endPhase: async () => null,
    census: async () => {
      const all = (await (await socket()).must({ cmd: 'tree' })).elements as RuneElement[]
      const painted = all.filter(shown).length
      return { reachable: all.length, painted, hidden: all.length - painted }
    }
  }
}
