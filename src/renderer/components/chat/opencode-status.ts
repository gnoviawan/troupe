import { useEffect, useState } from 'react'
import type { OpenCodeSessionNotice } from '@/stores/acp-store/types'

/** The longest provider error the status line shows, in characters. */
export const OPENCODE_DETAIL_MAX = 120

/** One line of a provider error: whitespace collapsed, clipped with an ellipsis. */
export function opencodeDetail(text: string | undefined): string | null {
  const line = (text ?? '').replace(/\s+/g, ' ').trim()
  if (!line) return null
  return line.length > OPENCODE_DETAIL_MAX ? `${line.slice(0, OPENCODE_DETAIL_MAX - 1)}…` : line
}

const withDetail = (head: string, detail: string | undefined): string => {
  const line = opencodeDetail(detail)
  return line ? `${head} · ${line}` : head
}

/**
 * One live line for the active turn. Retry wins over compaction. A retry with
 * a known time counts down to it (whole seconds, rounded up); the provider's
 * error follows after a middle dot (#2951).
 */
export function opencodeStatusLine(
  notice: OpenCodeSessionNotice | undefined,
  nowMs: number = Date.now()
): string | null {
  if (!notice) return null
  if (notice.retryAttempt != null) {
    const wait = notice.retryAt != null ? Math.ceil((notice.retryAt - nowMs) / 1000) : 0
    const head =
      wait > 0
        ? `Retrying in ${wait}s, attempt ${notice.retryAttempt}`
        : `Retrying, attempt ${notice.retryAttempt}`
    return withDetail(head, notice.retryError)
  }
  if (notice.compaction === 'started') {
    return notice.compactionReason === 'auto'
      ? 'Compacting context automatically'
      : 'Compacting context'
  }
  if (notice.compaction === 'failed') return withDetail('Compaction failed', notice.compactionError)
  return null
}

/**
 * {@link opencodeStatusLine}, re-rendered each second while a retry counts
 * down. No timer runs without a future retry time. The line always reads the
 * clock at render, so a retry that just arrived never paints a stale countdown;
 * the state is only a tick that asks for the next render.
 */
export function useOpencodeStatusLine(notice: OpenCodeSessionNotice | undefined): string | null {
  const retryAt = notice?.retryAttempt != null ? (notice.retryAt ?? null) : null
  const [, setTick] = useState(0)
  useEffect(() => {
    if (retryAt == null || retryAt <= Date.now()) return
    const timer = setInterval(() => {
      setTick((tick) => tick + 1)
      if (Date.now() >= retryAt) clearInterval(timer)
    }, 1000)
    return () => clearInterval(timer)
  }, [retryAt])
  return opencodeStatusLine(notice, Date.now())
}
