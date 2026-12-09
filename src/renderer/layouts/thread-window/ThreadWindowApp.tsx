import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { MotionConfig } from 'framer-motion'
import { useCallback, useState } from 'react'
import { BrowserAuthDialogHost } from '@/components/agents/BrowserAuthDialog'
import { ErrorBoundary } from '@/components/ErrorBoundary'
import { ExternalLinkConfirmHost } from '@/components/external-link/ExternalLinkConfirm'
import { GlobalContextMenu } from '@/components/GlobalContextMenu'
import { Toaster } from '@/components/ui/sonner'
import { TooltipProvider } from '@/components/ui/tooltip'
import { logFrontendError } from '@/lib/log-api'
import { useAcpStore } from '@/stores/acp-store'
import { type ThreadWindowHistoryIndex, ThreadWindowView } from './ThreadWindowView'
import { useThreadWindowEffects } from './use-thread-window-effects'

const queryClient = new QueryClient()

function ThreadWindowRoot({ sessionId }: { sessionId: string }): React.JSX.Element {
  const [historyIndex, setHistoryIndex] = useState<ThreadWindowHistoryIndex>('pending')
  const onHistoryLoaded = useCallback((outcome: { ok: boolean }) => {
    setHistoryIndex(outcome.ok ? 'ok' : 'error')
  }, [])
  useThreadWindowEffects(sessionId, { onHistoryLoaded })
  const loadSessionIndex = useAcpStore((s) => s.loadSessionIndex)
  const retryHistory = useCallback(() => {
    setHistoryIndex('pending')
    void loadSessionIndex()
      .then(() => setHistoryIndex('ok'))
      .catch((err) => {
        void logFrontendError({
          level: 'warn',
          source: 'thread-window',
          message: `[thread-window] history index retry failed: ${String(err)}`
        })
        setHistoryIndex('error')
      })
  }, [loadSessionIndex])
  return (
    <ThreadWindowView
      sessionId={sessionId}
      historyIndex={historyIndex}
      onRetryHistory={retryHistory}
    />
  )
}

/**
 * Root of a thread window (#2476), rendered by `main.tsx` instead of the
 * workspace app when the page loads at `#/popout/c/<sessionId>`. One chat,
 * live, with its composer; no Rail, tool strip, explorer, tabs or router.
 * The providers match the workspace root's (App.tsx) so the chat panel and
 * its popovers behave the same.
 */
export function ThreadWindowApp({ sessionId }: { sessionId: string }): React.JSX.Element {
  return (
    <QueryClientProvider client={queryClient}>
      <MotionConfig reducedMotion="user">
        <TooltipProvider delayDuration={80} skipDelayDuration={300}>
          <GlobalContextMenu>
            <ErrorBoundary context="Thread Window">
              <ExternalLinkConfirmHost />
              {/* The composer can start agent sign-in. The opener may already
                  be closed, so this window hosts the paste-back dialog too. */}
              <BrowserAuthDialogHost />
              <ThreadWindowRoot sessionId={sessionId} />
            </ErrorBoundary>
            <Toaster />
          </GlobalContextMenu>
        </TooltipProvider>
      </MotionConfig>
    </QueryClientProvider>
  )
}
