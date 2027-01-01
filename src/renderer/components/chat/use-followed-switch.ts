import { useEffect } from 'react'
import { isThreadWindow } from '@/lib/thread-window'
import { useAcpStore } from '@/stores/acp-store'
import { switchedElsewhere } from '@/stores/acp-store/followed-switches'
import { useIsPaneProjectActive } from '@/stores/workspace-store/pane-context'

/**
 * An open chat whose agent another window switched goes on as the new session,
 * once a running turn has ended. In a project that is not on screen it waits
 * until the project shows: only the shown project's tabs can move. A chat's own
 * window is tied to its session (its address, name and opener), so it stays on
 * the chat it was opened for.
 */
export function useFollowedSwitch(sessionId: string): void {
  const goesOn = useAcpStore((s) => switchedElsewhere(s, sessionId))
  const shown = useIsPaneProjectActive()
  useEffect(() => {
    if (goesOn && shown && !isThreadWindow())
      void useAcpStore.getState().followAgentSwitch(sessionId)
  }, [goesOn, shown, sessionId])
}
