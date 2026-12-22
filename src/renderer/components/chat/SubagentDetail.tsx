import { AnimatePresence, motion, useReducedMotion } from 'framer-motion'
import type { ReactNode } from 'react'
import { ArrowLeft, Check, X } from '@/components/icons'
import { Spinner } from '@/components/ui/spinner'
import type { ToolCall } from '@/lib/acp-api'
import { cn } from '@/lib/utils'
import { useAcpStore, useAgentIdentity } from '@/stores/acp-store'
import { SubagentGlyph } from './agents-tray-parts'
import { siblingSwitch } from './chat-motion'
import { isSubagentWaiting, SUBAGENT_STATUS_WORD } from './SubagentRow'
import {
  DetailFooter,
  Note,
  Outcome,
  PromptTurn,
  reportsBackToChat,
  Steps,
  StopButton,
  WorkspaceRow
} from './subagent-detail-parts'
import {
  formatTokens,
  type SubagentStatus,
  subagentTitle,
  subagentToolCount,
  subagentType
} from './subagent-strip'
import { useSubagentChildCalls, useSubagentSurface } from './subagent-surface-context'
import { useSubagentElapsedText } from './subagent-time'

/*
 * The subagent detail on desktop and web (Wonder "S11 Subagent Detail
 * Running" to "S14 Subagent Detail Failed"): it takes the chat column's place.
 * A 768px column holds the header (Back, "chat / subagent", "i of n", Stop,
 * the agent line and the workspace line), the task and its steps, and a footer
 * where the composer was. Stepping to a sibling swaps the title, the agent
 * and workspace lines and the body with a y +-8 crossfade; the header frame
 * and the footer stay put.
 */

/** The column every part of the detail sits in: the chat's own 768px with 20px gutters. */
const COLUMN = 'mx-auto flex w-full max-w-3xl flex-col px-5'

/** The status mark of the agent line: a 14px spinner, or a filled disc with its glyph. */
function DetailStatusMark({
  status,
  waiting
}: {
  status: SubagentStatus
  waiting: boolean
}): React.JSX.Element {
  if (status === 'running' && !waiting) {
    return <Spinner size={14} decorative keepSpinning className="shrink-0 text-primary" />
  }
  const disc = 'flex size-3.5 shrink-0 items-center justify-center rounded-full'
  if (waiting) {
    return (
      <span data-status-mark="waiting" className={disc}>
        <span className="size-2 rounded-full bg-warning" />
      </span>
    )
  }
  if (status === 'done') {
    return (
      <span data-status-mark="done" className={cn(disc, 'bg-success text-background')}>
        <Check size={10} strokeWidth={2} aria-hidden="true" />
      </span>
    )
  }
  if (status === 'failed') {
    return (
      <span
        data-status-mark="failed"
        className={cn(disc, 'bg-destructive text-primary-foreground')}
      >
        <X size={10} strokeWidth={2} aria-hidden="true" />
      </span>
    )
  }
  return (
    <span data-status-mark="stopped" className={cn(disc, 'bg-muted-foreground text-background')}>
      <span className="size-1.5 rounded-[1px] bg-background" />
    </span>
  )
}

/**
 * The agent line: the agent's icon in a 20px well, the status (mark and word),
 * then "· elapsed · agent · role · model · N tools · tokens", each only when
 * present. The icon is the target of the avatar morph.
 */
function AgentLine({
  toolCall,
  status,
  childCalls,
  iconHidden
}: {
  toolCall: ToolCall
  status: SubagentStatus
  childCalls: readonly ToolCall[]
  iconHidden: boolean
}): React.JSX.Element {
  const record = toolCall.subagent
  const waiting = isSubagentWaiting(toolCall, status)
  const chatAgent = useAgentIdentity(useSubagentSurface().agentId ?? null).name
  const elapsed = useSubagentElapsedText(toolCall, status)
  const toolCount = subagentToolCount(toolCall, childCalls)
  const totalTokens = record?.usage?.totalTokens
  const agent = record?.agent?.name ?? (chatAgent || undefined)
  const role = subagentType(toolCall)
  const meta = [
    elapsed,
    agent,
    role !== agent ? role : undefined,
    record?.model,
    toolCount ? `${toolCount} ${toolCount === 1 ? 'tool' : 'tools'}` : undefined,
    totalTokens !== undefined ? formatTokens(totalTokens) : undefined
  ].filter(Boolean)
  const word = waiting ? 'Needs input' : SUBAGENT_STATUS_WORD[status]
  return (
    <div className="flex w-full items-center gap-2">
      <span
        data-subagent-header-icon=""
        className={cn(
          'flex size-5 shrink-0 items-center justify-center rounded-md bg-muted',
          iconHidden && 'opacity-0'
        )}
      >
        <SubagentGlyph toolCall={toolCall} size={12} />
      </span>
      <span className="flex shrink-0 items-center gap-1.5">
        <DetailStatusMark status={status} waiting={waiting} />
        <span
          data-subagent-status={status}
          className={cn(
            'text-[13px] font-medium',
            waiting
              ? 'text-warning'
              : status === 'failed'
                ? 'text-destructive'
                : status === 'stopped'
                  ? 'text-muted-foreground'
                  : 'text-foreground'
          )}
        >
          {word}
        </span>
      </span>
      {meta.length > 0 && (
        <span className="min-w-0 truncate text-[13px] text-muted-foreground">
          {`· ${meta.join(' · ')}`}
        </span>
      )}
    </div>
  )
}

/** The chat's title for the breadcrumb: as its tab shows it. */
function useChatTitle(): string {
  const { sessionId, agentId } = useSubagentSurface()
  const title = useAcpStore((s) =>
    sessionId
      ? (s.sessions[sessionId]?.title ??
        s.sessionIndex.find((entry) => entry.id === sessionId)?.title)
      : undefined
  )
  const agentName = useAgentIdentity(agentId ?? null).name
  return title || agentName || 'Agent Chat'
}

export interface SubagentDetailProps {
  toolCall: ToolCall
  status: SubagentStatus
  /** Place in the list the detail opened from. */
  position: { index: number; total: number }
  /** Which way the last step went: +1 forward, -1 back (the y of the swap). */
  direction: 1 | -1
  /** The avatar is in flight to the header icon, which stays hidden until it lands. */
  iconHidden: boolean
  /** `keyboard`: the close came from a key (Esc, or Enter/Space on a button). */
  onBack: (keyboard: boolean) => void
  onClose: (keyboard: boolean) => void
  /** Step to the previous (-1) or next (+1) sibling. */
  onStep: (delta: -1 | 1) => void
}

/** A part of the detail that swaps with the sibling: it crossfades with y +-8 in the direction of travel. */
function Swap({
  id,
  direction,
  className,
  mode = 'sync',
  children
}: {
  id: string
  direction: 1 | -1
  className?: string
  mode?: 'sync' | 'popLayout'
  children: ReactNode
}): React.JSX.Element {
  const reduced = useReducedMotion() ?? false
  const swap = siblingSwitch(direction, reduced)
  return (
    <AnimatePresence initial={false} mode={mode} custom={direction}>
      <motion.div
        key={id}
        custom={direction}
        variants={{
          enter: (dir: 1 | -1) => siblingSwitch(dir, reduced).initial,
          center: swap.animate,
          leave: (dir: 1 | -1) => siblingSwitch(dir, reduced).exit
        }}
        initial="enter"
        animate="center"
        exit={reduced ? undefined : 'leave'}
        transition={swap.transition}
        className={className}
      >
        {children}
      </motion.div>
    </AnimatePresence>
  )
}

/** The detail of one subagent, in the chat column's place. */
export function SubagentDetail({
  toolCall,
  status,
  position,
  direction,
  iconHidden,
  onBack,
  onClose,
  onStep
}: SubagentDetailProps): React.JSX.Element {
  const reduced = useReducedMotion() ?? false
  const id = toolCall.toolCallId
  const childCalls = useSubagentChildCalls(id)
  const chatTitle = useChatTitle()
  const record = toolCall.subagent
  const title = subagentTitle(toolCall)
  const agentName = useAgentIdentity(useSubagentSurface().agentId ?? null).name || 'The agent'
  const swap = siblingSwitch(direction, reduced)

  return (
    <section
      data-testid="subagent-panel"
      aria-label="Subagent"
      tabIndex={-1}
      className="@container flex h-full min-h-0 w-full flex-col outline-none"
      onKeyDown={(event) => {
        if (event.key === 'Escape') {
          event.stopPropagation()
          onClose(true)
        } else if (
          position.total > 1 &&
          (event.key === 'ArrowUp' || event.key === 'ArrowDown') &&
          !(event.target as Element).closest('[data-subagent-panel-body]')
        ) {
          event.preventDefault()
          onStep(event.key === 'ArrowUp' ? -1 : 1)
        }
      }}
    >
      <header className="shrink-0 shadow-[0_0.5px_0_oklch(var(--border))]">
        <div className={cn(COLUMN, 'gap-2 pb-3.5 pt-4')}>
          <div className="flex w-full items-center gap-2">
            <button
              type="button"
              aria-label="Back"
              data-subagent-back=""
              onClick={(event) => onBack(event.detail === 0)}
              className="-ml-2 relative flex size-8 shrink-0 cursor-pointer items-center justify-center rounded-lg text-muted-foreground outline-none transition-colors duration-150 hover:text-foreground focus-visible:ring-2 focus-visible:ring-focus-ring pointer-coarse:after:absolute pointer-coarse:after:-inset-1.5 pointer-coarse:after:content-['']"
            >
              <ArrowLeft size={16} />
            </button>
            <div className="relative flex min-w-0 flex-1 items-center gap-1.5 text-[15px]">
              <span className="max-w-[45%] shrink-0 truncate text-muted-foreground">
                {chatTitle}
              </span>
              <span aria-hidden="true" className="shrink-0 text-muted-foreground">
                /
              </span>
              <AnimatePresence initial={false} mode="popLayout" custom={direction}>
                <motion.h2
                  key={id}
                  custom={direction}
                  variants={{
                    enter: (dir: 1 | -1) => siblingSwitch(dir, reduced).initial,
                    center: swap.animate,
                    leave: (dir: 1 | -1) => siblingSwitch(dir, reduced).exit
                  }}
                  initial="enter"
                  animate="center"
                  exit={reduced ? undefined : 'leave'}
                  transition={swap.transition}
                  className="min-w-0 truncate font-medium text-foreground"
                >
                  {title}
                </motion.h2>
              </AnimatePresence>
            </div>
            {position.total > 1 && (
              <span
                data-subagent-position=""
                className="shrink-0 text-xs tabular-nums leading-[1.33333] text-muted-foreground"
              >
                {`${position.index + 1} of ${position.total} · ↑↓`}
              </span>
            )}
            <StopButton toolCall={toolCall} status={status} />
          </div>
          <Swap id={id} direction={direction} mode="popLayout" className="flex flex-col gap-2">
            <AgentLine
              toolCall={toolCall}
              status={status}
              childCalls={childCalls}
              iconHidden={iconHidden}
            />
            <WorkspaceRow workspace={record?.workspace} />
          </Swap>
        </div>
      </header>
      <div className="relative min-h-0 flex-1">
        <Swap id={id} direction={direction} className="absolute inset-0">
          <div
            data-subagent-panel-body=""
            className="scroller-thin h-full overflow-y-auto overscroll-contain"
          >
            <div className={cn(COLUMN, 'min-h-full gap-4 pb-6 pt-6')}>
              {record?.prompt?.trim() ? (
                <PromptTurn prompt={record.prompt} />
              ) : (
                <Note>{agentName} did not share the task it gave this subagent.</Note>
              )}
              <Steps
                toolCall={toolCall}
                status={status}
                childCalls={childCalls}
                agentName={agentName}
                sourceName={record?.agent?.name ?? agentName}
              />
              <Outcome toolCall={toolCall} status={status} agentName={agentName} />
            </div>
          </div>
        </Swap>
      </div>
      <div className={cn(COLUMN, 'shrink-0 pb-6 pt-3')}>
        <DetailFooter reports={reportsBackToChat(toolCall, status)} onClose={onClose} />
      </div>
    </section>
  )
}
