import { AnimatePresence, motion, useIsPresent, useReducedMotion } from 'framer-motion'
import {
  type ReactNode,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState
} from 'react'
import { Sheet, SheetClose, SheetContent, SheetTitle } from '@/components/ui/sheet'
import { useSheetDrag } from '@/components/ui/use-sheet-gesture'
import { useMobileWebShell } from '@/hooks/use-mobile-web-shell'
import type { ToolCall } from '@/lib/acp-api'
import type { FilePathResolutionContext } from '@/lib/file-path-links'
import { logFrontendError } from '@/lib/log-api'
import { cn } from '@/lib/utils'
import type { ChatMessage } from '@/stores/acp-store/types'
import { useOverlayRegistration } from '@/stores/overlay-stack-store'
import { chatReturn, detailEnter, detailExit, detailLeave } from './chat-motion'
import { type AvatarFlight, SubagentAvatarGhost } from './SubagentAvatarGhost'
import { SUBAGENT_TITLE_CLASS, SubagentPanel } from './SubagentPanel'
import { lastUserBoundary, subagentParentTurn, subagentStatus } from './subagent-strip'
import {
  type SubagentSurface,
  SubagentSurfaceContext,
  useSessionAgentLive
} from './subagent-surface-context'

interface PanelEntry {
  id: string
  siblings: readonly string[]
}

function log(level: 'info' | 'warn', message: string): void {
  void logFrontendError({ level, source: 'chat.subagentPanel', message })
}

/** The element with `data-subagent-row={id}` in `root`: the tray row of that subagent. */
function findRow(root: HTMLElement | null, id: string): HTMLElement | null {
  const rows = root?.querySelectorAll<HTMLElement>('[data-subagent-row]') ?? []
  return Array.from(rows).find((row) => row.getAttribute('data-subagent-row') === id) ?? null
}

/** The x translation `el` carries right now (0 without a transform or before layout). */
function translateX(el: HTMLElement | null): number {
  if (!el || typeof DOMMatrixReadOnly === 'undefined') return 0
  const transform = getComputedStyle(el).transform
  return transform && transform !== 'none' ? new DOMMatrixReadOnly(transform).m41 : 0
}

/** `rect` as it will sit once its tree has finished moving `x` px sideways. */
function settled(rect: DOMRect, x: number): DOMRect {
  return new DOMRect(rect.left - x, rect.top, rect.width, rect.height)
}

/**
 * The detail in the chat column's place: it fades in with a 12px slide from
 * the right, 60ms after the chat starts leaving, and on the way out it fades
 * with a 12px slide to the right while the chat returns. It covers the chat,
 * which stays mounted underneath, so its scroll and its draft are still there
 * on Back. Instant under reduced motion.
 */
function DetailOverlay({ children }: { children: ReactNode }): React.JSX.Element {
  const reduced = useReducedMotion() ?? false
  const present = useIsPresent()
  const enter = detailEnter(reduced)
  const leave = detailLeave(reduced)
  return (
    <motion.div
      data-subagent-detail=""
      initial={enter.initial}
      animate={enter.animate}
      exit={reduced ? undefined : { ...leave.animate, transition: leave.transition }}
      transition={enter.transition}
      {...(present ? {} : { inert: '' })}
      className={cn(
        'absolute inset-0 z-10 flex min-w-0 bg-terminal-bg',
        !present && 'pointer-events-none'
      )}
    >
      {children}
    </motion.div>
  )
}

interface SubagentSurfaceProps {
  sessionId: string
  agentId: string | undefined
  toolCalls: readonly ToolCall[]
  messages: readonly ChatMessage[]
  turnActive: boolean
  filePathContext: FilePathResolutionContext | undefined
  /** False while the chat tab is hidden; closes the panel. */
  isVisible: boolean
  children: ReactNode
}

/**
 * Owns a chat's subagent detail. Rows anywhere in the chat open it through
 * {@link SubagentSurfaceContext}. On desktop and web, at any width, the detail
 * takes the chat column's place (the composer goes with the chat; the detail's
 * footer stands where it was); on the phone it is a full-height bottom sheet.
 */
export function SubagentSurfaceProvider({
  sessionId,
  agentId,
  toolCalls,
  messages,
  turnActive,
  filePathContext,
  isVisible,
  children
}: SubagentSurfaceProps): React.JSX.Element {
  const isMobile = useMobileWebShell()
  const reduced = useReducedMotion() ?? false
  const rootRef = useRef<HTMLDivElement>(null)
  const chatRef = useRef<HTMLDivElement>(null)
  const sheetContentRef = useRef<HTMLDivElement>(null)
  const sheetCloseRef = useRef<HTMLButtonElement>(null)
  const sheetDrag = useSheetDrag(sheetContentRef, sheetCloseRef, reduced)
  const [stack, setStack] = useState<PanelEntry[]>([])
  const top = stack[stack.length - 1] ?? null
  // Which way the last step went: the y of the sibling swap.
  const [direction, setDirection] = useState<1 | -1>(1)
  // Where the clicked row's avatar was: the header avatar grows out of it once
  // (the phone sheet's own morph, or the column's flight). Back, the arrows
  // and close show the next subagent with no morph.
  const [morph, setMorph] = useState<{ id: string; rect: DOMRect } | null>(null)
  // The avatar in flight between a tray row and the header (desktop and web).
  const [flight, setFlight] = useState<AvatarFlight | null>(null)
  const flightKey = useRef(0)
  // The subagent whose tray row takes focus back when the detail closes.
  const returnFocus = useRef<string | null>(null)

  const open = useCallback<SubagentSurface['open']>((id, siblings, options) => {
    setMorph(options?.origin ? { id, rect: options.origin } : null)
    setStack((prev) =>
      options?.nested && prev.length > 0 ? [...prev, { id, siblings }] : [{ id, siblings }]
    )
  }, [])
  const close = useCallback(() => {
    setMorph(null)
    setStack([])
  }, [])

  const toolCall = top ? toolCalls.find((tc) => tc.toolCallId === top.id) : undefined
  const topId = top?.id
  const detailOpen = !isMobile && top !== null && toolCall !== undefined

  /**
   * Back to the chat: the header avatar flies back into its tray row, which
   * takes focus once the chat is live again (the tray header when the row is
   * gone). A close from a hidden tab or another session does neither.
   */
  const leaveDetail = useCallback(() => {
    if (isMobile || !topId) return
    returnFocus.current = topId
    if (reduced || !toolCall) return
    const root = rootRef.current
    const icon = root?.querySelector<HTMLElement>('[data-subagent-header-icon]')
    const avatar = findRow(root, topId)?.querySelector<HTMLElement>('[data-subagent-avatar]')
    if (!icon || !avatar) return
    const from = icon.getBoundingClientRect()
    const to = avatar.getBoundingClientRect()
    if (from.width === 0 || to.width === 0) return
    // The detail is the one that leaves; the avatar flies, the icon stays out of sight.
    icon.style.opacity = '0'
    flightKey.current += 1
    setFlight({
      key: flightKey.current,
      toolCall,
      from,
      to: settled(to, translateX(chatRef.current))
    })
  }, [isMobile, topId, reduced, toolCall])

  const depth = stack.length
  const dismiss = useCallback(
    (_keyboard: boolean) => {
      leaveDetail()
      close()
    },
    [leaveDetail, close]
  )
  const back = useCallback(
    (_keyboard: boolean) => {
      // Back from the last subagent closes the detail.
      if (depth <= 1) leaveDetail()
      setMorph(null)
      setStack((prev) => prev.slice(0, -1))
    },
    [depth, leaveDetail]
  )
  const step = useCallback((delta: -1 | 1) => {
    setMorph(null)
    setDirection(delta)
    setStack((prev) => {
      const current = prev[prev.length - 1]
      if (!current) return prev
      const index = current.siblings.indexOf(current.id) + delta
      const next = current.siblings[index]
      return next ? [...prev.slice(0, -1), { ...current, id: next }] : prev
    })
  }, [])

  useEffect(() => {
    void sessionId
    setStack([])
  }, [sessionId])
  useEffect(() => {
    if (!isVisible) setStack([])
  }, [isVisible])

  const agentLive = useSessionAgentLive(sessionId)
  const missing = top !== null && toolCall === undefined
  useEffect(() => {
    if (!missing) return
    log('warn', `Subagent ${top?.id.slice(0, 128)} left chat ${sessionId}; closed its panel`)
    setStack([])
  }, [missing, top, sessionId])

  const openId = top?.id ?? null
  const loggedId = useRef<string | null>(null)
  useEffect(() => {
    if (openId === loggedId.current) return
    loggedId.current = openId
    log(
      'info',
      openId
        ? `Showing subagent ${openId.slice(0, 128)} in chat ${sessionId}`
        : `Closed the subagent panel in chat ${sessionId}`
    )
  }, [openId, sessionId])

  // Opening: the row's avatar flies to the header icon, which stays hidden
  // until it lands. The detail is still 12px to the right of its place when
  // this measures, so the landing spot is taken from where it will settle.
  useLayoutEffect(() => {
    if (!morph || !detailOpen) return
    setMorph(null)
    if (reduced || !toolCall) return
    const root = rootRef.current
    const icon = root?.querySelector<HTMLElement>('[data-subagent-header-icon]')
    if (!icon) return
    const to = icon.getBoundingClientRect()
    if (to.width === 0 || morph.rect.width === 0) return
    const detail = root?.querySelector<HTMLElement>('[data-subagent-detail]') ?? null
    flightKey.current += 1
    setFlight({
      key: flightKey.current,
      toolCall,
      from: morph.rect,
      to: settled(to, translateX(detail))
    })
  }, [morph, detailOpen, reduced, toolCall])

  // Focus: onto Back when the detail opens, back to the subagent's row (or the
  // tray's header, when the row is gone) when it closes.
  const wasOpen = useRef(false)
  useLayoutEffect(() => {
    if (detailOpen && !wasOpen.current) {
      rootRef.current
        ?.querySelector<HTMLElement>('[data-subagent-back]')
        ?.focus({ preventScroll: true })
    }
    if (!detailOpen && wasOpen.current && returnFocus.current) {
      const root = rootRef.current
      const target =
        findRow(root, returnFocus.current) ??
        root?.querySelector<HTMLElement>('[data-agents-tray-header]')
      target?.focus({ preventScroll: true })
    }
    if (!detailOpen) returnFocus.current = null
    wasOpen.current = detailOpen
  }, [detailOpen])

  useOverlayRegistration('subagent-panel', isMobile && toolCall !== undefined, close)

  const value = useMemo<SubagentSurface>(
    () => ({ sessionId, agentId, filePathContext, openId, opensDialog: isMobile, open }),
    [sessionId, agentId, filePathContext, openId, isMobile, open]
  )

  const panel = (layout: 'column' | 'sheet'): ReactNode => {
    if (!top || !toolCall) return null
    const parentTurn = subagentParentTurn(toolCall, lastUserBoundary(messages), turnActive)
    const index = top.siblings.indexOf(top.id)
    const sheet = layout === 'sheet'
    return (
      <SubagentPanel
        key={sheet ? toolCall.toolCallId : 'column'}
        layout={layout}
        toolCall={toolCall}
        status={subagentStatus(toolCall, parentTurn, agentLive)}
        position={{ index: Math.max(0, index), total: Math.max(1, top.siblings.length) }}
        direction={direction}
        iconHidden={flight !== null}
        onBack={back}
        onClose={dismiss}
        onStep={step}
        morphFrom={sheet && morph?.id === toolCall.toolCallId ? morph.rect : null}
        renderTitle={
          sheet
            ? (title) => <SheetTitle className={SUBAGENT_TITLE_CLASS}>{title}</SheetTitle>
            : undefined
        }
        mobileSheetDrag={sheet ? sheetDrag : undefined}
      />
    )
  }

  const chatOut = detailExit(reduced)
  const chatBack = chatReturn(reduced)
  const endFlight = useCallback(() => setFlight(null), [])

  return (
    <SubagentSurfaceContext.Provider value={value}>
      <div ref={rootRef} className="relative flex h-full min-w-0">
        {/* The chat stays mounted under the detail: its scroll, draft and tray are as they were on Back. */}
        <motion.div
          ref={chatRef}
          data-subagent-chat=""
          initial={false}
          animate={detailOpen ? chatOut.animate : chatBack.animate}
          transition={detailOpen ? chatOut.transition : chatBack.transition}
          aria-hidden={detailOpen ? 'true' : undefined}
          {...(detailOpen ? { inert: '' } : {})}
          className="h-full min-w-0 flex-1"
        >
          {children}
        </motion.div>
        <AnimatePresence initial={false}>
          {detailOpen && <DetailOverlay key="detail">{panel('column')}</DetailOverlay>}
        </AnimatePresence>
      </div>
      {flight && <SubagentAvatarGhost flight={flight} onDone={endFlight} />}
      {isMobile && (
        <Sheet
          open={toolCall !== undefined && top !== null}
          onOpenChange={(next) => !next && close()}
        >
          <SheetContent
            ref={sheetContentRef}
            side="bottom"
            closeButton={false}
            aria-describedby={undefined}
            onOpenAutoFocus={(event) => {
              // Focusing Back would pop its tooltip over the header.
              event.preventDefault()
              ;(event.currentTarget as HTMLElement | null)?.focus()
            }}
            onClick={(event) => {
              // A file link opened the editor, which the sheet would cover.
              const target = event.target as Element
              if (event.defaultPrevented && target.closest('[data-testid="termul-file-path"]')) {
                close()
              }
            }}
            // Pin all four edges (`inset-0`) instead of `bottom-0 h-[100dvh]`:
            // on iOS Safari with the floating toolbar, `bottom-0 h-[100dvh]`
            // can extend above `top: 0` and slice off the top bar + title.
            // Bottom safe-area lives on the panel footer (no double padding).
            className="inset-0 flex h-auto max-h-none flex-col gap-0 overflow-hidden rounded-none border-t-0 bg-card p-0 pt-[env(safe-area-inset-top,0px)] pl-[env(safe-area-inset-left,0px)] pr-[env(safe-area-inset-right,0px)] data-[drag-dismissed]:animate-none!"
          >
            <SheetClose ref={sheetCloseRef} tabIndex={-1} aria-hidden="true" className="hidden" />
            {panel('sheet')}
          </SheetContent>
        </Sheet>
      )}
    </SubagentSurfaceContext.Provider>
  )
}
