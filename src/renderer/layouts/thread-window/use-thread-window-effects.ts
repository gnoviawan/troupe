import { useEffect } from 'react'
import { useAcpAgents } from '@/hooks/use-acp-agents'
import { useAcpHistory } from '@/hooks/use-acp-history'
import { useAcpListeners } from '@/hooks/use-acp-listeners'
import { useAgentOverlayLoader } from '@/hooks/use-agent-overlay'
import { useAppSettingsLoader } from '@/hooks/use-app-settings'
import { useAppliedColorThemeSync } from '@/hooks/use-color-theme'
import { useKeyboardShortcutsLoader } from '@/hooks/use-keyboard-shortcuts'
import { usePersistenceErrorToasts } from '@/hooks/use-persistence-error-toasts'
import { usePreventFileDropNavigation } from '@/hooks/use-prevent-file-drop-navigation'
import { usePreventNativeContextMenu } from '@/hooks/use-prevent-native-context-menu'
import { useSmoothWheelScroll } from '@/hooks/use-smooth-wheel-scroll'
import { useAppliedUiZoomSync } from '@/hooks/use-ui-zoom'
import { logFrontendError } from '@/lib/log-api'
import { primeServerCapability } from '@/lib/tauri-runtime'
import { rememberThreadWindowBounds } from '@/lib/thread-window'
import { checkWebAuthGate } from '@/lib/web-auth-gate'
import { ensureClientIdentity } from '@/lib/web-client-identity'
import { setTabFocusedSessionId } from '@/lib/web-tab-session'
import { useAcpStore } from '@/stores/acp-store'
import { useKeepComposerFocusAcrossLayouts } from './use-keep-composer-focus'
import { useThreadWindowProjects } from './use-thread-window-projects'

/** Resizes and moves are saved this long after the last one. */
const BOUNDS_SAVE_DEBOUNCE_MS = 300

/**
 * The app-level effects of a thread window (#2476): the subset of the
 * workspace root's `AppEffects` (App.tsx) a single chat needs, and nothing
 * that owns shared state.
 *
 * Runs: the client identity and auth gate, theme, zoom, agent overlay,
 * settings and shortcuts, the read-only project list, the ACP event wiring,
 * agent configs (a browser client never prewarms), the chat-history index
 * and the MCP registry (no probe pass), plus the page guards (file drop,
 * native menu, smooth wheel), and composer focus across a resize that
 * switches between the desktop and phone layouts.
 *
 * Left to the main window: terminal restore, auto-save and crash recovery,
 * git watchers, layout hydration, project-prefs saves, chat resume on boot,
 * notifications, account limit actions, automation proposals and update
 * checks. Running them here would repeat a notification or race the main
 * window's writes.
 */
export function useThreadWindowEffects(
  sessionId: string,
  { onHistoryLoaded }: { onHistoryLoaded: (outcome: { ok: boolean }) => void }
): void {
  useEffect(() => {
    ensureClientIdentity()
    primeServerCapability()
    checkWebAuthGate()
  }, [])

  // This window shows one chat: it is this tab's focus.
  useEffect(() => {
    setTabFocusedSessionId(sessionId)
  }, [sessionId])

  useEffect(() => {
    void logFrontendError({
      level: 'info',
      source: 'thread-window',
      message: `[thread-window] window for session ${sessionId} booted`
    })
  }, [sessionId])

  useAgentOverlayLoader()
  usePersistenceErrorToasts()
  useAppSettingsLoader()
  useAppliedColorThemeSync()
  useAppliedUiZoomSync()
  useKeyboardShortcutsLoader()
  useThreadWindowProjects()
  useAcpListeners()
  useAcpAgents()
  useAcpHistory({ onInitialLoad: onHistoryLoaded })

  const loadMcpServers = useAcpStore((s) => s.loadMcpServers)
  useEffect(() => {
    loadMcpServers().catch((error: unknown) => {
      void logFrontendError({
        level: 'warn',
        source: 'thread-window',
        message: `[thread-window] MCP registry load rejected: ${String(error)}`
      })
    })
  }, [loadMcpServers])

  usePreventFileDropNavigation()
  usePreventNativeContextMenu()
  useSmoothWheelScroll()
  useKeepComposerFocusAcrossLayouts()

  // The next thread window opens where and as large as this one was.
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined
    const save = (): void => rememberThreadWindowBounds()
    const onResize = (): void => {
      if (timer) clearTimeout(timer)
      timer = setTimeout(save, BOUNDS_SAVE_DEBOUNCE_MS)
    }
    window.addEventListener('resize', onResize)
    window.addEventListener('pagehide', save)
    return () => {
      if (timer) clearTimeout(timer)
      window.removeEventListener('resize', onResize)
      window.removeEventListener('pagehide', save)
    }
  }, [])
}
