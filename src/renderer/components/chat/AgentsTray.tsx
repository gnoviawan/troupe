import { AnimatePresence, motion, useIsPresent, useReducedMotion } from 'framer-motion'
import { forwardRef, useCallback, useId, useRef, useState } from 'react'
import { ChevronDown, ChevronUp } from '@/components/icons'
import { MobileSheetContent } from '@/components/ui/mobile-sheet'
import { Sheet, SheetTrigger } from '@/components/ui/sheet'
import { Spinner } from '@/components/ui/spinner'
import { useMobileWebShell } from '@/hooks/use-mobile-web-shell'
import { cn } from '@/lib/utils'
import { useOverlayRegistration } from '@/stores/overlay-stack-store'
import { AgentsSheetBody } from './AgentsSheet'
import { TrayAvatarStack, TraySummary } from './agents-tray-parts'
import { BackgroundCommandRow } from './BackgroundCommandRow'
import { CHEVRON_TRANSITION, iconPop, trayAppear, trayRowsClose, trayRowsOpen } from './chat-motion'
import { RowReveal } from './RowReveal'
import { SubagentRow } from './SubagentRow'
import { type AgentsTrayData, useAgentsTray } from './use-agents-tray'

/*
 * The agents tray (Wonder "40 Agents Tray Collapsed" to "45 Agents Tray
 * Stopping"): one strip above the composer, as wide as the composer, that
 * holds every subagent and background command of the chat. Collapsed it is
 * 32px: avatars, a spinner while anything runs, the count words and a chevron.
 * Expanded it grows upward over the chat, so the composer below never moves.
 * On the phone it opens the bottom sheet instead. A subagent row opens its
 * detail in place of the chat and leaves the tray as it is, so Back lands on
 * the same open tray with focus on the row; a command row collapses the tray
 * to show its card in the chat.
 */

const TRAY_CLASS =
  'absolute inset-x-0 bottom-1.5 flex flex-col overflow-clip rounded-xl bg-popover shadow-control'

const SECTION_LABEL = 'px-2 pb-1 pt-2 text-xs font-medium leading-[1.33333] text-muted-foreground'

interface TrayHeaderProps extends React.ButtonHTMLAttributes<HTMLButtonElement> {
  tray: AgentsTrayData
  open: boolean
  /** Desktop: the header toggles the rows. The phone's trigger brings its own props. */
  toggles: boolean
  controls: string
}

/**
 * The 32px strip: avatars, spinner, count words and chevron. The whole strip
 * is the toggle (desktop) or the trigger of the sheet (phone).
 */
const TrayHeader = forwardRef<HTMLButtonElement, TrayHeaderProps>(function TrayHeader(
  { tray, open, toggles, controls, className, ...props },
  ref
) {
  const reduced = useReducedMotion() ?? false
  const pop = iconPop(reduced)
  const showHint = open && toggles
  return (
    <button
      ref={ref}
      type="button"
      data-agents-tray-header=""
      aria-expanded={toggles ? open : undefined}
      aria-controls={toggles ? controls : undefined}
      {...props}
      className={cn(
        'group/header relative flex h-8 w-full shrink-0 items-center gap-2 pl-2.5 pr-1 text-left outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-focus-ring',
        // Phone: the 32px strip keeps a 44px touch target.
        "pointer-coarse:after:absolute pointer-coarse:after:-inset-y-1.5 pointer-coarse:after:inset-x-0 pointer-coarse:after:content-['']",
        showHint && 'shadow-[0_0.5px_0_oklch(var(--border))]',
        className
      )}
    >
      <TrayAvatarStack
        subagents={tray.subagents}
        hasCommands={tray.commands.length > 0}
        settled={tray.allSettled}
      />
      <AnimatePresence initial={false}>
        {tray.anyRunning && (
          <motion.span
            key="spinner"
            initial={pop.initial}
            animate={pop.animate}
            exit={pop.exit}
            transition={pop.transition}
            className="flex shrink-0 text-primary"
          >
            <Spinner size={12} decorative keepSpinning />
          </motion.span>
        )}
      </AnimatePresence>
      <TraySummary text={tray.summary} settled={tray.allSettled} />
      <span aria-hidden="true" className="min-w-0 flex-1" />
      {showHint && (
        <span
          aria-hidden="true"
          className="shrink-0 text-xs leading-[1.33333] text-muted-foreground @max-[34rem]:hidden"
        >
          Click a row to open it
        </span>
      )}
      <span
        aria-hidden="true"
        className="flex size-6 shrink-0 items-center justify-center rounded-md text-muted-foreground transition-colors duration-150 group-hover/header:text-foreground motion-reduce:transition-none"
      >
        {reduced ? (
          open ? (
            <ChevronUp size={14} strokeWidth={2} />
          ) : (
            <ChevronDown size={14} strokeWidth={2} />
          )
        ) : (
          <motion.span
            initial={false}
            animate={{ rotate: open ? 180 : 0 }}
            transition={CHEVRON_TRANSITION}
            className="flex"
          >
            <ChevronDown size={14} strokeWidth={2} />
          </motion.span>
        )}
      </span>
    </button>
  )
})

/** The expanded tray's rows: Subagents, then Background with its note. */
function TrayRows({
  tray,
  sessionId,
  onRowOpen
}: {
  tray: AgentsTrayData
  sessionId: string
  /** A command row asks the chat to reveal its card, so the rows get out of its way. */
  onRowOpen: () => void
}): React.JSX.Element {
  const { subagents, statuses, commands, runningCommands } = tray
  const both = subagents.length > 0 && commands.length > 0
  const ids = subagents.map((toolCall) => toolCall.toolCallId)
  return (
    <div className="scroller-thin max-h-[min(28rem,50dvh)] overflow-y-auto overscroll-contain">
      {subagents.length > 0 && (
        <div className="flex flex-col p-1">
          {both && <span className={SECTION_LABEL}>Subagents</span>}
          {subagents.map((toolCall, index) => (
            <RowReveal key={toolCall.toolCallId} animate staggerIndex={index}>
              <SubagentRow
                toolCall={toolCall}
                status={statuses[index] ?? 'stopped'}
                siblings={ids}
              />
            </RowReveal>
          ))}
        </div>
      )}
      {commands.length > 0 && (
        <div
          className={cn(
            'flex flex-col p-1',
            subagents.length > 0 && 'shadow-[0_-0.5px_0_oklch(var(--border))]'
          )}
        >
          {(both || runningCommands > 0) && (
            <div className="flex items-center gap-2 px-2 pb-1 pt-2 text-xs leading-[1.33333] text-muted-foreground">
              {both && <span className="font-medium">Background</span>}
              {runningCommands > 0 && (
                <span>{both ? '· ' : ''}The agent gets each result when the command ends.</span>
              )}
            </div>
          )}
          {commands.map((command, index) => (
            <RowReveal key={command.toolCallId} animate staggerIndex={subagents.length + index}>
              <BackgroundCommandRow sessionId={sessionId} command={command} onOpen={onRowOpen} />
            </RowReveal>
          ))}
        </div>
      )}
    </div>
  )
}

/**
 * The tray itself. It holds a 38px slot in the composer stack (32px strip and
 * the 6px gap) and the strip sits on the slot's bottom edge: opening grows the
 * tray upward over the chat. The slot clips only while it appears or leaves.
 */
function TrayShell({
  tray,
  sessionId,
  open,
  onOpenChange,
  isMobile
}: {
  tray: AgentsTrayData
  sessionId: string
  open: boolean
  onOpenChange: (open: boolean) => void
  isMobile: boolean
}): React.JSX.Element {
  const reduced = useReducedMotion() ?? false
  const present = useIsPresent()
  const rowsId = useId()
  const headerRef = useRef<HTMLButtonElement>(null)
  const appear = trayAppear(reduced)

  // The rows stay mounted until the close finishes, so they do not vanish
  // before the rows area has shrunk.
  const [rowsMounted, setRowsMounted] = useState(false)
  if (open && !isMobile && !rowsMounted) setRowsMounted(true)
  const area = open ? trayRowsOpen(reduced) : trayRowsClose(reduced)

  const collapse = useCallback(() => onOpenChange(false), [onOpenChange])

  const header = isMobile ? (
    <SheetTrigger asChild>
      <TrayHeader ref={headerRef} tray={tray} open={open} toggles={false} controls={rowsId} />
    </SheetTrigger>
  ) : (
    <TrayHeader
      ref={headerRef}
      tray={tray}
      open={open}
      toggles
      controls={rowsId}
      onClick={() => onOpenChange(!open)}
    />
  )

  return (
    <motion.div
      data-agents-tray={tray.allSettled ? 'settled' : 'live'}
      className="grid"
      initial={appear.initial}
      animate={appear.animate}
      exit={appear.exit}
      transition={appear.transition}
    >
      {/* Clips while the tray appears, leaves or is collapsed; open, the rows overflow upward over the chat. The 2px inset keeps the strip's edge ring inside the clip. */}
      <div
        className={cn('-mx-0.5 min-h-0 px-0.5', (!rowsMounted || !present) && 'overflow-hidden')}
      >
        <div className="relative z-20 h-[38px]">
          {/* biome-ignore lint/a11y/noStaticElementInteractions: Escape only observes bubbled key events from the header and rows; the toggle is the accessible control */}
          <div
            className={TRAY_CLASS}
            onKeyDown={(event) => {
              if (event.key !== 'Escape' || !open || isMobile) return
              event.stopPropagation()
              collapse()
              headerRef.current?.focus()
            }}
          >
            {header}
            {!isMobile && (
              <motion.div
                id={rowsId}
                initial={false}
                animate={area.animate}
                transition={area.transition}
                onAnimationComplete={() => {
                  if (!open) setRowsMounted(false)
                }}
                aria-hidden={open ? undefined : true}
                {...(open ? {} : { inert: '' })}
                className="grid"
              >
                <div className="min-h-0 overflow-hidden">
                  {rowsMounted && (
                    <TrayRows tray={tray} sessionId={sessionId} onRowOpen={collapse} />
                  )}
                </div>
              </motion.div>
            )}
          </div>
        </div>
      </div>
    </motion.div>
  )
}

interface AgentsTrayProps {
  sessionId: string
  /** The chat's `activeTurn`: a subagent with no status yet counts as running while true. */
  turnActive: boolean
  /** False while the chat tab is hidden (tabs stay mounted); collapses the tray. */
  isVisible?: boolean
}

/**
 * The agents tray above the composer. Hidden while the chat has no subagent
 * and no background command; it appears with the first and leaves when the
 * next prompt starts and the host drops them.
 */
export function AgentsTray({
  sessionId,
  turnActive,
  isVisible = true
}: AgentsTrayProps): React.JSX.Element {
  const tray = useAgentsTray(sessionId, turnActive, isVisible)
  const isMobile = useMobileWebShell()
  const [open, setOpen] = useState(false)
  const visible = tray.subagents.length + tray.commands.length > 0
  const showing = visible && isVisible
  // Closes with the tray (adjusted during render, so it does not reopen when it returns).
  if (open && !showing) setOpen(false)

  const close = useCallback(() => setOpen(false), [])
  useOverlayRegistration('chat-agents-sheet', isMobile && open, close)

  const shell = visible && (
    <TrayShell
      key="tray"
      tray={tray}
      sessionId={sessionId}
      open={open}
      onOpenChange={setOpen}
      isMobile={isMobile}
    />
  )

  return (
    <>
      <span aria-live="polite" className="sr-only">
        {visible ? tray.liveText : ''}
      </span>
      {isMobile ? (
        <Sheet open={open} onOpenChange={setOpen}>
          <AnimatePresence initial={false}>{shell}</AnimatePresence>
          <MobileSheetContent
            title={tray.summary}
            aria-describedby={undefined}
            bodyClassName="gap-0 px-4 pb-[max(0.5rem,env(safe-area-inset-bottom))] pt-0"
          >
            <AgentsSheetBody
              sessionId={sessionId}
              subagents={tray.subagents}
              statuses={tray.statuses}
              commands={tray.commands}
              runningCommands={tray.runningCommands}
              onRowOpen={close}
            />
          </MobileSheetContent>
        </Sheet>
      ) : (
        <AnimatePresence initial={false}>{shell}</AnimatePresence>
      )}
    </>
  )
}
