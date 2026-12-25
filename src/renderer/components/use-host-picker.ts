import { useCallback, useEffect, useMemo, useState } from 'react'
import type { DisplayHost, HostReachability } from '@/components/HostSwitcherRow'
import { getActiveHostId, switchHost } from '@/lib/host-context'
import {
  LOCAL_HOST_ID,
  LOCAL_HOST_LABEL,
  selectBestRouteForDesktopBrowser
} from '@/lib/host-management'
import { useHostsNeedingPairing } from '@/lib/host-pairing-needed'
import { logFrontendError } from '@/lib/log-api'
import {
  type SavedHost,
  type SavedHostsStore,
  savedHostLastSeenAt,
  savedHostsStore
} from '@/lib/saved-hosts'
import { openerApi } from '@/lib/tauri-opener-api'
import { isTauriContext } from '@/lib/tauri-runtime'
import type { FleetHostRecord } from '@/lib/troupe-connect/client'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import {
  type ConnectionChannelState,
  useShownConnectionStore
} from '@/stores/connection-status-store'

/** Injectable seams for tests; production defaults to the singletons. */
export interface HostPickerOptions {
  hostsStore?: SavedHostsStore
  selectDesktopRoute?: (host: SavedHost) => Promise<string | null>
  activeHostId?: string
  isDesktop?: boolean
  /** This computer's host id (Troupe Connect link status); a saved host with it is hidden on desktop. */
  thisHostId?: string | null
  hostStatuses?: Readonly<Record<string, HostReachability>>
  onSwitchHost?: (hostId: string) => void
  now?: number
}

function channelToReachability(channel: ConnectionChannelState): HostReachability {
  switch (channel) {
    case 'connected':
      return 'online'
    case 'connecting':
    case 'reconnecting':
      return 'reconnecting'
    case 'host-offline':
    case 'disconnected':
      return 'offline'
  }
}

export function currentOriginLabel(): string {
  try {
    return typeof window !== 'undefined' && window.location.host
      ? window.location.host
      : 'Current server'
  } catch {
    return 'Current server'
  }
}

/** How often an open picker re-reads the Troupe Connect fleet. */
export const PICKER_FLEET_REFRESH_MS = 30_000

/** Online and connecting computers sort before offline ones (spec section 6). */
function reachabilityRank(status: HostReachability): number {
  return status === 'online' || status === 'reconnecting' ? 0 : 1
}

/** Picker order: online A–Z, then offline A–Z. The local row stays first. */
export function sortPickerHosts(hosts: readonly DisplayHost[]): DisplayHost[] {
  return [...hosts].sort(
    (a, b) =>
      reachabilityRank(a.status) - reachabilityRank(b.status) ||
      a.displayName.localeCompare(b.displayName, undefined, { sensitivity: 'base' })
  )
}

/**
 * Drop saved copies of this computer (#2840 spec section 6, D11): delete them
 * from the saved hosts so they stop routing this PC to itself, and return the
 * rest.
 */
export async function dropSavedSelf(
  hosts: readonly SavedHost[],
  thisHostId: string | null,
  store: Pick<SavedHostsStore, 'removeHost'>
): Promise<SavedHost[]> {
  if (!thisHostId) return [...hosts]
  for (const host of hosts) {
    if (host.id !== thisHostId) continue
    try {
      await store.removeHost(host.id)
      void logFrontendError({
        level: 'info',
        source: 'HostSwitcher',
        message: `[host-switcher] dropped saved host ${host.id}: it is this computer`
      })
    } catch (error) {
      void logFrontendError({
        level: 'warn',
        source: 'HostSwitcher',
        message: `[host-switcher] could not drop saved host ${host.id}: ${
          error instanceof Error ? error.message : String(error)
        }`
      })
    }
  }
  return hosts.filter((host) => host.id !== thisHostId)
}

/** What selecting a computer asks of the surface that lists it. */
export interface SelectHandlers {
  /** The computer opened (or was already this window): the list may close. */
  close: () => void
  /** A desktop saved host with no reachable route: show its saved chats. */
  inspectOffline?: (hostId: string) => void
}

/**
 * The computers a picker lists (#2840 spec section 6): this computer once
 * under its one name ("This computer" on desktop, "This window" on web), then
 * saved hosts online A–Z, then offline A–Z, with statuses from the one
 * vocabulary. Shared by the host picker and the Remote popover's Open another
 * computer list. While `open`, the fleet is re-read every 30 s.
 */
export function useHostPicker(open: boolean, options: HostPickerOptions = {}) {
  const { hostsStore, selectDesktopRoute, hostStatuses, onSwitchHost, now } = options
  const desktop = options.isDesktop ?? isTauriContext()
  const activeId = options.activeHostId ?? getActiveHostId()
  const connectThisHostId = useTroupeConnectStore((state) => state.hostStatus?.hostId || null)
  const thisHostId = options.thisHostId !== undefined ? options.thisHostId : connectThisHostId
  // The one name (spec section 5.1) and the lock for this computer.
  const thisName = useTroupeConnectStore((state) => state.hostStatus?.displayName?.trim() || null)
  const thisE2eeOnly = useTroupeConnectStore((state) => Boolean(state.hostStatus?.e2eeOnly))
  const fleetHosts = useTroupeConnectStore((state) => state.fleetHosts)
  const controlChannel = useShownConnectionStore((state) => state.controlChannel)
  const hostsNeedingPairing = useHostsNeedingPairing()
  const store = hostsStore ?? savedHostsStore()

  const [hosts, setHosts] = useState<SavedHost[]>([])
  const [actionError, setActionError] = useState<string | null>(null)
  const [openingDesktopHostId, setOpeningDesktopHostId] = useState<string | null>(null)

  const refreshHosts = useCallback(async () => {
    try {
      const list = await store.listHosts(now)
      setHosts(desktop ? await dropSavedSelf(list, thisHostId, store) : list)
    } catch (error) {
      void logFrontendError({
        level: 'warn',
        source: 'HostSwitcher',
        message: `Failed to load saved hosts: ${
          error instanceof Error ? error.message : String(error)
        }`
      })
    }
  }, [store, now, desktop, thisHostId])

  // A fleet read can save or forget computers, so each one lists them again.
  // biome-ignore lint/correctness/useExhaustiveDependencies: fleetHosts is the trigger.
  useEffect(() => {
    if (!open && activeId === LOCAL_HOST_ID) return
    let cancelled = false
    void store
      .listHosts(now)
      .then((list) => (desktop ? dropSavedSelf(list, thisHostId, store) : list))
      .then((list) => {
        if (!cancelled) setHosts(list)
      })
      .catch((error) => {
        if (cancelled) return
        void logFrontendError({
          level: 'warn',
          source: 'HostSwitcher',
          message: `Failed to load saved hosts: ${
            error instanceof Error ? error.message : String(error)
          }`
        })
      })
    return () => {
      cancelled = true
    }
  }, [open, activeId, store, now, desktop, thisHostId, fleetHosts])

  useEffect(() => {
    if (!open) setActionError(null)
  }, [open])

  // Fleet status goes stale after boot: re-read it when the picker opens and
  // every 30 s while it stays open, so a stopped computer turns Offline.
  useEffect(() => {
    if (!open) return
    const refresh = (): void => {
      const connect = useTroupeConnectStore.getState()
      if (connect.session) void connect.refresh()
    }
    refresh()
    const id = window.setInterval(refresh, PICKER_FLEET_REFRESH_MS)
    return () => window.clearInterval(id)
  }, [open])

  const fleetById = useMemo(() => {
    const map = new Map<string, FleetHostRecord>()
    for (const record of fleetHosts) map.set(record.hostId, record)
    return map
  }, [fleetHosts])

  const resolveStatus = useCallback(
    (hostId: string, isLocal: boolean): HostReachability => {
      if (hostStatuses && hostId in hostStatuses) return hostStatuses[hostId]
      if (isLocal && desktop) return 'online'
      if (!isLocal && hostsNeedingPairing.includes(hostId)) return 'needs-pairing'
      if (hostId === activeId) return channelToReachability(controlChannel)
      // Troupe Connect knows whether the account's computers are online.
      const fleet = fleetById.get(hostId)
      if (fleet) return fleet.online ? 'online' : 'offline'
      return 'unknown'
    },
    [hostStatuses, desktop, activeId, controlChannel, fleetById, hostsNeedingPairing]
  )

  const { visibleHosts, archivedHosts } = useMemo(() => {
    const local: DisplayHost[] = []
    const visible: DisplayHost[] = []
    const archived: DisplayHost[] = []

    if (desktop) {
      // This computer, once, under its one name with a "This computer" tag.
      local.push({
        id: LOCAL_HOST_ID,
        displayName: thisName ?? LOCAL_HOST_LABEL,
        isLocal: true,
        archived: false,
        lastSeenAt: null,
        status: resolveStatus(LOCAL_HOST_ID, true),
        tag: thisName ? 'this-computer' : null,
        e2eeOnly: thisE2eeOnly
      })
    } else if (activeId === LOCAL_HOST_ID) {
      // Web: the host serving this page carries the "This window" tag.
      local.push({
        id: LOCAL_HOST_ID,
        displayName: thisName ?? currentOriginLabel(),
        isLocal: true,
        archived: false,
        lastSeenAt: null,
        status: resolveStatus(LOCAL_HOST_ID, false),
        tag: 'this-window',
        e2eeOnly: thisE2eeOnly
      })
    }

    for (const host of hosts) {
      // This PC is listed once: a saved copy of its own Connect record would
      // route it to itself through the relay (#2840). On web the same id is
      // the host serving the page, already listed as "This window".
      if (thisHostId && host.id === thisHostId && local.length > 0) continue
      const fleet = fleetById.get(host.id)
      const savedSeen = savedHostLastSeenAt(host)
      const item: DisplayHost = {
        id: host.id,
        displayName: host.displayName,
        isLocal: false,
        archived: host.archived,
        lastSeenAt:
          fleet && fleet.lastSeenAtMs > 0
            ? Math.max(savedSeen ?? 0, fleet.lastSeenAtMs)
            : savedSeen,
        status: resolveStatus(host.id, false),
        e2eeOnly: fleet?.e2eeOnly ?? false
      }
      if (host.archived) archived.push(item)
      else visible.push(item)
    }

    return { visibleHosts: [...local, ...sortPickerHosts(visible)], archivedHosts: archived }
  }, [desktop, hosts, activeId, resolveStatus, thisHostId, thisName, thisE2eeOnly, fleetById])

  const allDisplayHosts = useMemo(
    () => [...visibleHosts, ...archivedHosts],
    [visibleHosts, archivedHosts]
  )

  const activeHost = useMemo(
    () => allDisplayHosts.find((host) => host.id === activeId) ?? visibleHosts[0] ?? null,
    [allDisplayHosts, activeId, visibleHosts]
  )

  const activeHostLabel =
    activeHost?.displayName ?? (desktop ? LOCAL_HOST_LABEL : currentOriginLabel())

  /**
   * Open `host` in this window (web), or in the system browser on its best
   * route (desktop, which keeps This computer in the app).
   */
  const selectHost = async (host: DisplayHost, handlers: SelectHandlers): Promise<void> => {
    setActionError(null)
    if (host.id === activeId) {
      if (host.status !== 'offline') handlers.close()
      return
    }
    if (onSwitchHost) {
      handlers.close()
      onSwitchHost(host.id)
      return
    }
    if (desktop && !host.isLocal) {
      const savedRecord = hosts.find((entry) => entry.id === host.id)
      if (!savedRecord) return
      if (savedRecord.routes.length === 0) {
        handlers.inspectOffline?.(host.id)
        return
      }
      if (openingDesktopHostId) return
      setOpeningDesktopHostId(host.id)
      try {
        const pickRoute =
          selectDesktopRoute ??
          ((record: SavedHost) => selectBestRouteForDesktopBrowser(record, { hostsStore: store }))
        const bestUrl = await pickRoute(savedRecord)
        if (!bestUrl) {
          handlers.inspectOffline?.(host.id)
          return
        }
        const opened = await openerApi.openUrlWithSystemBrowser(bestUrl)
        if (!opened.success) {
          setActionError(opened.error || 'Could not open this host in your browser.')
          return
        }
        handlers.close()
      } catch (error) {
        void logFrontendError({
          level: 'warn',
          source: 'HostSwitcher',
          message: `Failed to select route for desktop browser open: ${
            error instanceof Error ? error.message : String(error)
          }`
        })
        setActionError('Could not reach a saved address for this host.')
      } finally {
        setOpeningDesktopHostId(null)
      }
      return
    }
    handlers.close()
    switchHost(host.id)
  }

  return {
    desktop,
    activeId,
    store,
    hosts,
    refreshHosts,
    visibleHosts,
    archivedHosts,
    allDisplayHosts,
    activeHost,
    activeHostLabel,
    actionError,
    setActionError,
    openingDesktopHostId,
    selectHost
  }
}
