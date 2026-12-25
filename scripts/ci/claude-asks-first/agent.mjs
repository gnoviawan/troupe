// The adapter as a child process that speaks ACP over stdio.
import { spawn } from 'node:child_process'
import { createInterface } from 'node:readline'

const LIMIT_MS = 90_000
/** Nobody answers at once, so whatever answers for the user comes first. */
const THINKING_MS = 3000

export class Agent {
  #child
  #nextId = 1
  #waiting = new Map()
  #stderr = ''
  /** Each permission request so far. */
  asked = []
  /** Called for each request, before it is answered. */
  onAsk = () => {}
  /** Whether the user says yes to a tool call. */
  allows = () => false
  /** What the adapter reported of the session, one JSON text for each update. */
  updates = []

  constructor(command, env, cwd) {
    // Only this environment, so that nothing of the runner decides a case.
    this.#child = spawn(command, [], { cwd, env, stdio: ['pipe', 'pipe', 'pipe'] })
    this.#child.stderr.on('data', (chunk) => {
      this.#stderr = (this.#stderr + chunk).slice(-6000)
    })
    this.#child.on('error', (error) => this.#fail(error))
    this.#child.on('exit', (code) => this.#fail(new Error(`the adapter stopped with ${code}`)))
    createInterface({ input: this.#child.stdout }).on('line', (line) => this.#read(line))
  }

  get stderr() {
    return this.#stderr
  }

  request(method, params) {
    const id = this.#nextId++
    return new Promise((resolve, reject) => {
      const timer = setTimeout(
        () => reject(new Error(`${method} took over ${LIMIT_MS / 1000} s`)),
        LIMIT_MS
      )
      const settle = (done) => (value) => {
        clearTimeout(timer)
        this.#waiting.delete(id)
        done(value)
      }
      this.#waiting.set(id, { resolve: settle(resolve), reject: settle(reject) })
      this.#send({ id, method, params })
    })
  }

  stop() {
    this.#child.kill('SIGKILL')
  }

  /** Ends the process in its own time, so that it leaves its session complete. */
  async leave() {
    const gone = new Promise((resolve) => this.#child.on('exit', resolve))
    this.#child.stdin.end()
    await Promise.race([gone, new Promise((resolve) => setTimeout(resolve, 10_000))])
    this.stop()
  }

  #send(message) {
    this.#child.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', ...message })}\n`)
  }

  #fail(error) {
    for (const { reject } of [...this.#waiting.values()]) reject(error)
  }

  #read(line) {
    const message = JSON.parse(line)
    if (message.method === undefined) {
      const waiting = this.#waiting.get(message.id)
      if (message.error) waiting?.reject(new Error(JSON.stringify(message.error)))
      else waiting?.resolve(message.result)
      return
    }
    if (message.id === undefined) {
      this.updates.push(JSON.stringify(message.params))
      return
    }
    if (message.method !== 'session/request_permission') {
      this.#send({ id: message.id, error: { code: -32601, message: 'not supported' } })
      return
    }
    this.asked.push(message.params)
    this.onAsk()
    const kind = this.allows(message.params.toolCall) ? 'allow_once' : 'reject_once'
    const option = message.params.options.find((candidate) => candidate.kind === kind)
    const outcome = option
      ? { outcome: 'selected', optionId: option.optionId }
      : { outcome: 'cancelled' }
    setTimeout(() => this.#send({ id: message.id, result: { outcome } }), THINKING_MS)
  }
}
