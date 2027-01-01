import { setTimeout as sleep } from 'node:timers/promises'

/** A server process that ended before it was ready, with everything it printed. */
export class StartupExit extends Error {
  constructor(
    code: number | null,
    readonly output: string
  ) {
    super(`troupe-server exited during startup (${code})`)
  }
}

/** The system's words for a port another process has: Linux, macOS and Windows. */
const PORT_TAKEN = /address already in use|os error (98|48|10048)\b/i

/**
 * Run `launch`, and again while another process has the server's port: nothing can hold a free
 * port for a server that is yet to start. Any other failure is thrown at once.
 */
export async function launchOnPort(
  launch: () => Promise<void>,
  { attempts, waitMs }: { attempts: number; waitMs: number }
): Promise<void> {
  for (let left = attempts - 1; ; left--) {
    try {
      return await launch()
    } catch (error) {
      const taken = error instanceof StartupExit && PORT_TAKEN.test(error.output)
      if (!taken || left <= 0) throw error
      await sleep(waitMs)
    }
  }
}
