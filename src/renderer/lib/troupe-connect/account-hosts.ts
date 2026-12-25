/**
 * Keeps this device's saved computers in step with the signed-in Connect account:
 * computers the account lists are saved, and ones that left it are forgotten (#3460).
 */

import { toast } from 'sonner'
import { fillCopy } from '@/components/settings/remote-access/remote-access-copy'
import { getActiveHostId, switchHost } from '@/lib/host-context'
import { LOCAL_HOST_ID, removeSavedHostData } from '@/lib/host-management'
import { logFrontendError } from '@/lib/log-api'
import { type SavedHost, savedHostsStore } from '@/lib/saved-hosts'
import type { FleetHostRecord } from './client'

/** Name of the computer that left while it was on screen, kept across the page reload. */
const LEFT_WHILE_SHOWN_KEY = 'troupe.connect.leftWhileShown.v1'

/**
 * The Connect computers to save as remote hosts. On desktop the host switcher
 * already lists this computer as "This computer", so this host's own Connect
 * record is never saved as a remote host: it would list this PC twice and
 * route it to itself through the relay (#2840). A web page served by a host
 * skips that host too: the page reaches it over its own origin. The hosted
 * web app has no page host and saves every computer.
 */
export function fleetHostsToSave(
  hosts: readonly FleetHostRecord[],
  thisHostId: string | null
): FleetHostRecord[] {
  return thisHostId ? hosts.filter((h) => h.hostId !== thisHostId) : [...hosts]
}

export async function syncFleetIntoSavedHosts(
  hosts: readonly FleetHostRecord[],
  thisHostId: string | null
): Promise<void> {
  const store = savedHostsStore()
  const now = Date.now()
  for (const h of fleetHostsToSave(hosts, thisHostId)) {
    try {
      await store.upsertHost(
        {
          id: h.hostId,
          displayName: h.displayName,
          publicSpki: h.publicSpki,
          generation: 1
        },
        h.routes,
        now
      )
    } catch {
      // Ignore pinned key mismatch on stale entries; surfaced at connect time.
    }
  }
}

function announceLeft(name: string): void {
  toast.info(fillCopy('computers.left', { name }))
}

/** After the reload that left a removed computer: say why the window changed. */
export function announceComputerLeftWhileShown(): void {
  try {
    const name = globalThis.sessionStorage?.getItem(LEFT_WHILE_SHOWN_KEY)
    if (!name) return
    globalThis.sessionStorage.removeItem(LEFT_WHILE_SHOWN_KEY)
    announceLeft(name)
  } catch {
    // Without session storage the window changes with no message.
  }
}

/** Computers being forgotten now, so overlapping reads neither repeat nor announce it twice. */
const forgetting = new Set<string>()

/**
 * Forget the saved computers that came from the Connect server at `connectUrl` and are no
 * longer in `hosts`, a fleet read that succeeded. Each one goes the way Remove takes it:
 * cached chats, device key, then the record. A computer whose cleanup fails is kept, and
 * the next read tries again.
 */
export async function forgetHostsOffAccount(
  connectUrl: string,
  hosts: readonly FleetHostRecord[],
  thisHostId: string | null
): Promise<void> {
  const listed = new Set(hosts.map((h) => h.hostId))
  if (thisHostId) listed.add(thisHostId)
  const shownId = getActiveHostId()
  let left: SavedHost[]
  try {
    left = await savedHostsStore().hostsOffAccount(connectUrl, listed)
  } catch (err) {
    // The account was read; only this device's own list could not be. The next read retries.
    void logFrontendError({
      level: 'warn',
      source: 'troupe-connect.accountHosts',
      message: `could not list the saved computers: ${String(err)}`
    })
    return
  }
  for (const host of left) {
    if (forgetting.has(host.id)) continue
    forgetting.add(host.id)
    try {
      await removeSavedHostData(host.id)
      void logFrontendError({
        level: 'info',
        source: 'troupe-connect.accountHosts',
        message: `forgot ${host.id}: it left the Connect account`
      })
      if (host.id !== shownId) {
        announceLeft(host.displayName)
        continue
      }
      try {
        globalThis.sessionStorage?.setItem(LEFT_WHILE_SHOWN_KEY, host.displayName)
      } catch {
        // The switch matters more than the message.
      }
      switchHost(LOCAL_HOST_ID)
    } catch {
      // removeSavedHostData logged the step that failed.
    } finally {
      forgetting.delete(host.id)
    }
  }
}
