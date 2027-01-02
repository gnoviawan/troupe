// The adapter as a child process that speaks ACP over stdio.
import { spawn } from 'node:child_process'
import { createInterface } from 'node:readline'
import { setTimeout as sleep } from 'node:timers/promises'

const LIMIT_MS = 60_000

export const text = (value) => [{ type: 'text', text: value }]

export class Agent {
  #child
  #nextId = 1
  #waiting = new Map()
  #stderr = ''
  /** Each notification so far. */
  notes = []
  /** Each request of the adapter so far. */
  asked = []
  /** The kind of option the user picks. */
  picks = 'allow_once'

  constructor(command, env, cwd) {
    // Only this environment, so that nothing of the runner decides a case.
    this.#child = spawn(command, [], { cwd, env, detached: true, stdio: ['pipe', 'pipe', 'pipe'] })
    this.#child.stderr.on('data', (chunk) => {
      this.#stderr = (this.#stderr + chunk).slice(-4000)
    })
    this.#child.stdin.on('error', () => {})
    this.#child.on('error', (error) => this.#fail(error))
    this.#child.on('exit', (code) => this.#fail(new Error(`the adapter stopped with ${code}`)))
    createInterface({ input: this.#child.stdout }).on('line', (line) => this.#read(line))
  }

  get stderr() {
    return this.#stderr
  }

  /** The whole reply, `{ result }` or `{ error }`. `pending.id` names the request. */
  send(method, params) {
    const id = this.#nextId++
    const pending = new Promise((resolve, reject) => {
      const timer = setTimeout(
        () => reject(new Error(`${method} took over ${LIMIT_MS / 1000} s\n${this.#stderr}`)),
        LIMIT_MS
      )
      this.#waiting.set(id, {
        resolve: (value) => {
          clearTimeout(timer)
          resolve(value)
        },
        reject: (error) => {
          clearTimeout(timer)
          reject(error)
        }
      })
      this.#write({ id, method, params })
    })
    pending.id = id
    return pending
  }

  async request(method, params) {
    const reply = await this.send(method, params)
    if (reply.error) throw new Error(`${method}: ${JSON.stringify(reply.error)}\n${this.#stderr}`)
    return reply.result
  }

  notify(method, params) {
    this.#write({ method, params })
  }

  prompt(sessionId, value) {
    return this.request('session/prompt', { sessionId, prompt: text(value) })
  }

  updates(kind, sessionId) {
    return this.notes
      .filter((note) => note.method === 'session/update')
      .filter((note) => !sessionId || note.params.sessionId === sessionId)
      .map((note) => note.params.update)
      .filter((update) => !kind || update.sessionUpdate === kind)
  }

  /** Waits until `found` returns something. */
  async until(what, found, limit = 15_000) {
    const end = Date.now() + limit
    for (;;) {
      const value = found()
      if (value) return value
      if (Date.now() > end) throw new Error(`no ${what} within ${limit / 1000} s\n${this.#stderr}`)
      await sleep(50)
    }
  }

  async stop() {
    const gone = new Promise((resolve) => {
      if (this.#child.exitCode !== null || this.#child.signalCode !== null) resolve()
      this.#child.on('exit', resolve)
    })
    try {
      process.kill(-this.#child.pid, 'SIGKILL')
    } catch {
      // Gone already.
    }
    await gone
  }

  #write(message) {
    this.#child.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', ...message })}\n`)
  }

  #fail(error) {
    for (const { reject } of this.#waiting.values()) reject(error)
    this.#waiting.clear()
  }

  #read(line) {
    let message
    try {
      message = JSON.parse(line)
    } catch {
      return
    }
    if (message.method === undefined) {
      this.#waiting.get(message.id)?.resolve(message)
      this.#waiting.delete(message.id)
      return
    }
    if (message.id === undefined) {
      this.notes.push(message)
      return
    }
    this.asked.push(message)
    // Forms stay open.
    if (message.method === 'elicitation/create') return
    if (message.method !== 'session/request_permission') {
      this.#write({ id: message.id, error: { code: -32601, message: 'not supported' } })
      return
    }
    const option = message.params.options.find((candidate) => candidate.kind === this.picks)
    const outcome = option
      ? { outcome: 'selected', optionId: option.optionId }
      : { outcome: 'cancelled' }
    this.#write({ id: message.id, result: { outcome } })
  }
}
