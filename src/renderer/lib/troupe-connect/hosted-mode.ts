import { getActiveHostId } from '@/lib/host-context'
import { isTauriContext } from '@/lib/tauri-runtime'

/**
 * True when this web bundle is deployed as a standalone hosted SPA
 * (`app.usetroupe.dev` / `app-dev.usetroupe.dev`) with no co-located
 * `troupe-server` on `window.location.origin`.
 */
export function isHostedWebClient(): boolean {
  if (isTauriContext()) return false
  const flag = import.meta.env?.VITE_TROUPE_HOSTED_WEB as string | boolean | undefined
  return flag === true || flag === 'true' || flag === '1'
}

/**
 * True when running on the hosted web origin before a specific linked computer
 * has been selected (`activeHostId === 'local'`).
 */
export function isHostedFleetLobbyActive(): boolean {
  return isHostedWebClient() && getActiveHostId() === 'local'
}
