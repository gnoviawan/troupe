import { useCallback, useState } from 'react'
import type { OlderHistoryPhase } from './OlderHistoryBanner'

/**
 * The scroll-up banner for each chat. A read that finishes after the reader
 * switches chats writes the chat that started it, so coming back still shows
 * that chat's loading line or Try again.
 */
export function useOlderHistoryPhase(sessionId: string): {
  phase: OlderHistoryPhase
  setPhase: (phase: OlderHistoryPhase) => void
} {
  const [phases, setPhases] = useState<Readonly<Record<string, OlderHistoryPhase>>>({})
  const setPhase = useCallback(
    (phase: OlderHistoryPhase) => {
      setPhases((current) => {
        if (current[sessionId] === phase) return current
        return { ...current, [sessionId]: phase }
      })
    },
    [sessionId]
  )
  return { phase: phases[sessionId] ?? 'idle', setPhase }
}
