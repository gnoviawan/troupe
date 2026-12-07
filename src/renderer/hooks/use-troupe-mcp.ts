/**
 * Settings → Troupe MCP state: the host's status, refreshed while the page is
 * open so new connections and calls show up, and the changes the page makes.
 */

import type { IpcResult } from '@shared/types/ipc.types'
import type { TroupeMcpSettingsChange, TroupeMcpStatus } from '@shared/types/troupe-mcp.types'
import { useCallback, useEffect, useRef, useState } from 'react'
import { describeTroupeMcpError } from '@/components/settings/troupe-mcp/troupe-mcp-copy'
import { logFrontendError } from '@/lib/log-api'
import { troupeMcpApi } from '@/lib/troupe-mcp-api'

/** How often the open page refreshes the connected list. */
export const TROUPE_MCP_REFRESH_MS = 5000

export interface TroupeMcpState {
  status: TroupeMcpStatus | null
  /** The last failure to load or change, in words that say what to do. */
  error: string | null
  /** The latest read (or change) could not reach the host: endpoint status is stale. */
  unreachable: boolean
  /** A change is being saved. */
  saving: boolean
  /** This device may look but not change anything (a remote viewer). */
  viewOnly: boolean
  update(change: TroupeMcpSettingsChange): Promise<void>
  forget(clientId: string): Promise<void>
  reload(): Promise<void>
}

/**
 * `visible`: the page is showing. A hidden page loads once and stops
 * refreshing until it shows again.
 */
export function useTroupeMcp(visible = true): TroupeMcpState {
  const [status, setStatus] = useState<TroupeMcpStatus | null>(null)
  // A read failure clears on the next good read; a change failure stays
  // until the next change, so a background refresh does not hide it.
  const [loadError, setLoadError] = useState<string | null>(null)
  const [changeError, setChangeError] = useState<string | null>(null)
  const [changeUnreachable, setChangeUnreachable] = useState(false)
  // Changes in flight; saving while any is.
  const [pending, setPending] = useState(0)
  const [viewOnly, setViewOnly] = useState(false)
  const mounted = useRef(true)
  // Reads are numbered so a read sent before a refused change cannot lift
  // the view-only latch that change set.
  const readSeq = useRef(0)
  const refusedAfter = useRef(-1)

  const take = useCallback((result: IpcResult<TroupeMcpStatus>, isChange: boolean, seq = -1) => {
    if (!mounted.current) return
    if (result.success) {
      setStatus(result.data)
      // The host lets this device change things again (say, an admin lifted
      // view-only): drop the latch a refused change set.
      if (result.data.canChange && (isChange || seq > refusedAfter.current)) setViewOnly(false)
      if (isChange) {
        setChangeError(null)
        setChangeUnreachable(false)
      } else {
        setLoadError(null)
        setChangeUnreachable(false)
      }
      return
    }
    if (isChange && result.code === 'FORBIDDEN') {
      refusedAfter.current = readSeq.current
      setViewOnly(true)
      setChangeError(null)
      setChangeUnreachable(false)
      return
    }
    const message = describeTroupeMcpError(result)
    if (isChange) {
      setChangeError(message)
      setChangeUnreachable(result.code === 'NETWORK_ERROR')
      return
    }
    setLoadError((previous) => {
      // One log line when reads start failing, not one per refresh.
      if (previous === null) {
        void logFrontendError({
          level: 'warn',
          source: 'troupe-mcp-api',
          message: `read status failed: code=${result.code}`
        })
      }
      return message
    })
  }, [])

  const reload = useCallback(async () => {
    readSeq.current += 1
    const seq = readSeq.current
    take(await troupeMcpApi.getStatus(), false, seq)
  }, [take])

  useEffect(() => {
    mounted.current = true
    return () => {
      mounted.current = false
    }
  }, [])

  useEffect(() => {
    void reload()
    if (!visible) return
    const timer = window.setInterval(() => void reload(), TROUPE_MCP_REFRESH_MS)
    return () => window.clearInterval(timer)
  }, [reload, visible])

  const change = useCallback(
    async (run: () => Promise<IpcResult<TroupeMcpStatus>>) => {
      setPending((count) => count + 1)
      try {
        take(await run(), true)
      } finally {
        if (mounted.current) setPending((count) => count - 1)
      }
    },
    [take]
  )

  const update = useCallback(
    (settings: TroupeMcpSettingsChange) => change(() => troupeMcpApi.updateSettings(settings)),
    [change]
  )
  const forget = useCallback(
    (clientId: string) => change(() => troupeMcpApi.forgetClient(clientId)),
    [change]
  )

  return {
    status,
    error: changeError ?? loadError,
    unreachable: loadError !== null || changeUnreachable,
    saving: pending > 0,
    viewOnly: viewOnly || status?.canChange === false,
    update,
    forget,
    reload
  }
}
