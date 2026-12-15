import { WsAcpTransport } from '../../../../src/renderer/lib/acp-transport/ws-transport'
import type { Scenario, StoreRecorder, VectorEvent } from '../record'
import { type Api, routesRecorder } from './git-routes'

/**
 * The HTTP request the web transport sends for each settings call: method, path, JSON body
 * and whether it carries `X-Command-Id`. `tests/settings/mod.rs` checks `Request::route`.
 */
export function settingsRoutesRecorder(): StoreRecorder {
  const transport = new WsAcpTransport({ url: 'ws://capture.invalid/ws' })
  const api: Api = {
    getAgentIdleWindow: () => transport.getAgentIdleWindow(),
    setAgentIdleWindow: (secs) => transport.setAgentIdleWindow(secs as number | null),
    getTimeLimits: () => transport.getTimeLimits(),
    setTurnTimeout: (secs) => transport.setTurnTimeout(secs as number | null),
    setTurnIdleTimeout: (secs) => transport.setTurnIdleTimeout(secs as number | null),
    setSessionNewTimeout: (secs) => transport.setSessionNewTimeout(secs as number | null),
    setSessionReopenTimeout: (secs) => transport.setSessionReopenTimeout(secs as number | null)
  }
  return routesRecorder(
    'settings-routes',
    ['src/renderer/lib/acp-transport/ws-transport.ts', 'src/renderer/lib/ipc/http.ts'],
    api
  )
}

const ev = (action: string, ...args: unknown[]): VectorEvent => ({ action, args })

export const settingsRoutesScenarios: Scenario[] = [
  {
    name: 'idle_window',
    steps: [
      ev('getAgentIdleWindow'),
      ev('setAgentIdleWindow', 3600),
      ev('setAgentIdleWindow', null)
    ]
  },
  {
    name: 'acp_time_limits',
    steps: [
      ev('getTimeLimits'),
      ev('setTurnTimeout', 7200),
      ev('setTurnIdleTimeout', 600),
      ev('setSessionNewTimeout', 120),
      ev('setSessionReopenTimeout', 300),
      ev('setTurnTimeout', null)
    ]
  }
]
