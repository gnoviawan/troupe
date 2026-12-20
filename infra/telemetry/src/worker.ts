import { handle, type RateLimiter } from './ingest'

interface WorkerEnv {
  POSTHOG_PROJECT_KEY?: string
  EVENTS_LIMITER: RateLimiter
}

export default {
  fetch(request: Request, env: WorkerEnv): Promise<Response> {
    return handle(request, {
      postHogKey: env.POSTHOG_PROJECT_KEY,
      limiter: env.EVENTS_LIMITER,
      fetch: (url, init) => fetch(url, init),
      log: (entry) => console.log(JSON.stringify(entry))
    })
  }
}
