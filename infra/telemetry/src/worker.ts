import { handle, type RateLimiter } from './ingest'
import { CATALOG } from './validate'

interface WorkerEnv {
  POSTHOG_PROJECT_KEY?: string
  INSTALL_LIMITER: RateLimiter
  IP_LIMITER: RateLimiter
}

export default {
  fetch(request: Request, env: WorkerEnv): Promise<Response> {
    return handle(request, {
      postHogKey: env.POSTHOG_PROJECT_KEY,
      catalog: CATALOG,
      installLimiter: env.INSTALL_LIMITER,
      ipLimiter: env.IP_LIMITER,
      now: Date.now,
      fetch: (url, init) => fetch(url, init),
      log: (entry) => console.log(JSON.stringify(entry))
    })
  }
}
