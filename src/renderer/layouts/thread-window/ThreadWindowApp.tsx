import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { MotionConfig } from 'framer-motion'
import { useCallback, useState } from 'react'
import { ErrorBoundary } from '@/components/ErrorBoundary'
import { ExternalLinkConfirmHost } from '@/components/external-link/ExternalLinkConfirm'
import { GlobalContextMenu } from '@/components/GlobalContextMenu'
import { Toaster } from '@/components/ui/sonner'
import { TooltipProvider } from '@/components/ui/tooltip'
import { ThreadWindowView } from './ThreadWindowView'
import { useThreadWindowEffects } from './use-thread-window-effects'

const queryClient = new QueryClient()

function ThreadWindowRoot({ sessionId }: { sessionId: string }): React.JSX.Element {
  const [historyLoaded, setHistoryLoaded] = useState(false)
  const onHistoryLoaded = useCallback(() => setHistoryLoaded(true), [])
  useThreadWindowEffects(sessionId, { onHistoryLoaded })
  return <ThreadWindowView sessionId={sessionId} historyLoaded={historyLoaded} />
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
              <ThreadWindowRoot sessionId={sessionId} />
            </ErrorBoundary>
            <Toaster />
          </GlobalContextMenu>
        </TooltipProvider>
      </MotionConfig>
    </QueryClientProvider>
  )
}
