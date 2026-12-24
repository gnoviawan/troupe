import { useEffect } from 'react'
import { reportChatsOpened } from './telemetry-api'

/** Quick opens in a row travel in one request. */
export const REPORT_AFTER_MS = 30_000
/** Longer than any open that worked: the chat failed first, or the computer slept. */
const MAX_LATENCY_MS = 60_000

const onScreen = new Set<string>()
let asked: { sessionId: string; at: number } | null = null
let latencies: number[] = []

/** The chat whose link loaded this page. A reload or a restored browser tab has none. */
let linked = linkedChat()

function linkedChat(): string | undefined {
  const [load] = (performance.getEntriesByType?.('navigation') ??
    []) as PerformanceNavigationTiming[]
  if (load?.type !== 'navigate') return undefined
  return globalThis.location?.hash.match(/^#\/c\/([^?#]+)/)?.[1]
}

/** The user asked for this chat. A chat that is already on screen has nothing to open. */
export function chatOpenAsked(sessionId: string, at = performance.now()): void {
  if (!onScreen.has(sessionId)) asked = { sessionId, at }
}

/** The first chat route of this page: an open when a link led to it. */
export function chatRouteLoaded(sessionId: string): void {
  if (sessionId === linked) chatOpenAsked(sessionId)
  linked = undefined
}

function report(): void {
  const batch = latencies
  latencies = []
  reportChatsOpened(batch)
}

function chatShown(sessionId: string): void {
  if (asked?.sessionId !== sessionId) return
  const latency = performance.now() - asked.at
  asked = null
  if (latency > MAX_LATENCY_MS) return
  latencies.push(Math.round(latency))
  if (latencies.length === 1) window.setTimeout(report, REPORT_AFTER_MS)
}

/** Ends the timing that {@link chatOpenAsked} began, once the chat's messages are on screen. */
export function useChatOpenTiming(sessionId: string, showsChat: boolean): void {
  useEffect(() => {
    if (!showsChat) return
    onScreen.add(sessionId)
    const frame = requestAnimationFrame(() => chatShown(sessionId))
    return () => {
      cancelAnimationFrame(frame)
      onScreen.delete(sessionId)
    }
  }, [sessionId, showsChat])
}
