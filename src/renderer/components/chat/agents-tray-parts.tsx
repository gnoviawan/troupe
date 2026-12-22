import { AnimatePresence, motion, useReducedMotion } from 'framer-motion'
import { useEffect, useState } from 'react'
import { Check, TerminalSquare, X } from '@/components/icons'
import { Spinner } from '@/components/ui/spinner'
import type { ToolCall } from '@/lib/acp-api'
import { cn } from '@/lib/utils'
import { useAgentIcon, useAgentTemplateId } from '@/stores/acp-store'
import { AgentGlyph } from './AgentGlyph'
import { CHAT_SPRING, countRoll, iconPop, settledDim } from './chat-motion'
import {
  formatTokens,
  lastSubagentMessage,
  type SubagentStatus,
  subagentResultText,
  subagentToolCount
} from './subagent-strip'
import { useSubagentSurface } from './subagent-surface-context'
import { describeToolCall } from './tool-call-summary'

/*
 * The small pieces the agents tray and its phone sheet share (Wonder
 * "40 Agents Tray Collapsed" to "45 Agents Tray Stopping", "P5"): agent
 * glyphs, the status mark on an avatar corner, the avatar stack and the
 * rolling summary.
 */

/** Longest avatar stack before "+N". */
export const TRAY_STACK_MAX = 3

/** What the mark on an avatar corner says. */
export type TrayMarkKind = 'running' | 'waiting' | 'done' | 'failed' | 'stopped'

/** A subagent's mark: a running one that waits on the user shows the warning dot. */
export function subagentMarkKind(status: SubagentStatus, waiting: boolean): TrayMarkKind {
  return status === 'running' && waiting ? 'waiting' : status
}

/**
 * An agent's glyph from its persisted config (`configId`, else the config
 * behind the live `agentId`): its custom icon, else the bundled `acp:`
 * catalog icon. The same catalog the rest of the chat uses.
 */
function AgentIcon({
  agentId,
  configId,
  size
}: {
  agentId: string | null
  configId?: string
  size: number
}): React.JSX.Element {
  const templateId = useAgentTemplateId(agentId, configId)
  const icon = useAgentIcon(agentId, configId)
  return <AgentGlyph templateId={templateId} icon={icon} size={size} />
}

/**
 * The glyph of the agent that runs a subagent: an orchestrated run's own child
 * agent, else the chat's agent (it runs the subagent natively).
 */
export function SubagentGlyph({
  toolCall,
  size
}: {
  toolCall: ToolCall
  size: number
}): React.JSX.Element {
  const { agentId } = useSubagentSurface()
  const agent = toolCall.subagent?.agent
  return agent ? (
    <AgentIcon agentId={agent.agentId} configId={agent.configId} size={size} />
  ) : (
    <AgentIcon agentId={agentId ?? null} size={size} />
  )
}

/** The ink (and, for a settled mark, the fill) of each mark. */
const MARK_CLASS: Record<TrayMarkKind, string> = {
  running: 'text-primary',
  waiting: '',
  done: 'bg-success text-background ring-2',
  failed: 'bg-destructive text-primary-foreground ring-2',
  stopped: 'bg-muted-foreground text-popover ring-2'
}

/**
 * The mark on an avatar's bottom-right corner. It swaps with `iconPop` (opacity
 * and a 0.96 scale) when the state changes; the spinner is the only loop, and
 * a subagent that waits on the user shows a still warning dot. `ground` is the
 * surface behind the avatar: the popover desktop tray, or the phone sheet's
 * grouped card.
 */
export function TrayStatusMark({
  kind,
  ground = 'popover'
}: {
  kind: TrayMarkKind | null
  ground?: 'popover' | 'muted'
}): React.JSX.Element {
  const reduced = useReducedMotion() ?? false
  const pop = iconPop(reduced)
  const size = ground === 'muted' ? 'size-4' : 'size-3.5'
  const surface = ground === 'muted' ? 'bg-muted ring-muted' : 'bg-popover ring-popover'
  return (
    <span
      aria-hidden="true"
      data-status-mark={kind ?? 'none'}
      className={cn('absolute -bottom-1 -right-1 grid', size)}
    >
      <AnimatePresence initial={false}>
        {kind && (
          <motion.span
            key={kind}
            initial={pop.initial}
            animate={pop.animate}
            exit={pop.exit}
            transition={pop.transition}
            className={cn(
              'flex items-center justify-center rounded-full [grid-area:1/1]',
              size,
              // A settled mark brings its own fill and rings it with the surface.
              kind === 'done' || kind === 'failed' || kind === 'stopped'
                ? cn(MARK_CLASS[kind], ground === 'muted' ? 'ring-muted' : 'ring-popover')
                : cn(surface, MARK_CLASS[kind])
            )}
          >
            {kind === 'running' && <Spinner size={12} decorative keepSpinning />}
            {kind === 'waiting' && <span className="size-2 rounded-full bg-warning" />}
            {kind === 'done' && <Check size={10} strokeWidth={2} />}
            {kind === 'failed' && <X size={10} strokeWidth={2} />}
            {kind === 'stopped' && <span className="size-1.5 rounded-[1px] bg-popover" />}
          </motion.span>
        )}
      </AnimatePresence>
    </span>
  )
}

const STACK_AVATAR =
  'flex size-4 shrink-0 items-center justify-center rounded-sm bg-muted shadow-[0_0_0_1.5px_oklch(var(--popover))]'

/** The newest avatar pops once per this long; the rest just appear. */
const STACK_POP_GAP_MS = 250
let lastStackPop = 0

/**
 * One avatar of the stack. One that joins a stack that is already on screen
 * pops in (`CHAT_SPRING`, 0.96 → 1); the stack's first paint and a burst of
 * joiners inside 250ms do not.
 */
function StackAvatar({
  joining,
  overlap,
  children
}: {
  joining: boolean
  overlap: boolean
  children: React.ReactNode
}): React.JSX.Element {
  const reduced = useReducedMotion() ?? false
  const [pop] = useState(() => {
    if (!joining || reduced) return false
    const now = Date.now()
    if (now - lastStackPop < STACK_POP_GAP_MS) return false
    lastStackPop = now
    return true
  })
  return (
    <motion.span
      data-stack-avatar=""
      initial={pop ? { opacity: 0, scale: 0.96 } : false}
      animate={{ opacity: 1, scale: 1 }}
      transition={CHAT_SPRING}
      className={cn(STACK_AVATAR, overlap && '-ml-[3px]')}
    >
      {children}
    </motion.span>
  )
}

/**
 * The tray header's avatar stack: each subagent's own agent icon (three at
 * most, then "+N"), then a terminal glyph when background commands exist.
 * Settled, it dims to 60% (`settledDim`).
 */
export function TrayAvatarStack({
  subagents,
  hasCommands,
  settled
}: {
  subagents: readonly ToolCall[]
  hasCommands: boolean
  settled: boolean
}): React.JSX.Element {
  const reduced = useReducedMotion() ?? false
  const dim = settledDim(settled, reduced)
  // False through the first paint, so only avatars that join later pop in.
  const [joining, setJoining] = useState(false)
  useEffect(() => setJoining(true), [])
  const shown = subagents.slice(0, TRAY_STACK_MAX)
  const more = subagents.length - shown.length
  let index = 0
  const next = (): boolean => index++ > 0
  return (
    <motion.span
      aria-hidden="true"
      data-avatar-stack={settled ? 'settled' : 'live'}
      initial={dim.initial}
      animate={dim.animate}
      transition={dim.transition}
      className="flex items-center"
    >
      {shown.map((toolCall) => (
        <StackAvatar key={toolCall.toolCallId} joining={joining} overlap={next()}>
          <SubagentGlyph toolCall={toolCall} size={10} />
        </StackAvatar>
      ))}
      {more > 0 && (
        <span
          className={cn(
            STACK_AVATAR,
            'h-4 w-auto px-1 text-xs leading-none tabular-nums text-muted-foreground',
            next() && '-ml-[3px]'
          )}
        >
          +{more}
        </span>
      )}
      {hasCommands && (
        <StackAvatar joining={joining} overlap={next()}>
          <TerminalSquare size={10} strokeWidth={2} className="text-muted-foreground" />
        </StackAvatar>
      )}
    </motion.span>
  )
}

/**
 * The summary words. A change of count rolls: the old text rises 4px and
 * fades out while the new one comes in from 4px below (`countRoll`).
 */
export function TraySummary({
  text,
  settled
}: {
  text: string
  settled: boolean
}): React.JSX.Element {
  const reduced = useReducedMotion() ?? false
  const roll = countRoll(reduced)
  return (
    <span
      className={cn(
        'relative grid min-w-0 text-xs font-medium leading-[1.33333] tabular-nums transition-colors duration-[350ms] ease-[var(--ease-in-out)] motion-reduce:transition-none',
        settled ? 'text-muted-foreground' : 'text-foreground'
      )}
    >
      <AnimatePresence initial={false}>
        <motion.span
          key={text}
          initial={roll.initial}
          animate={roll.animate}
          exit={roll.exit}
          transition={roll.transition}
          className="truncate [grid-area:1/1]"
        >
          {text}
        </motion.span>
      </AnimatePresence>
    </span>
  )
}

/*
 * What an agents tray row says under its title. Lives here, not in
 * `subagent-strip.ts`, which the Rune store vectors hash: this is row copy, not
 * transcript state.
 */

function firstLine(text: string | undefined): string | undefined {
  return text
    ?.split('\n')
    .map((part) => part.trim())
    .find((part) => part.length > 0)
}

function lastLine(text: string | undefined): string | undefined {
  const lines = text?.split('\n').map((part) => part.trim()) ?? []
  for (let i = lines.length - 1; i >= 0; i--) if (lines[i]) return lines[i]
  return undefined
}

/** "14 tools" and "48.2k tok": the work a subagent has reported so far. Empty when it reported none. */
export function subagentUsageParts(toolCall: ToolCall, childCalls: readonly ToolCall[]): string[] {
  const count = subagentToolCount(toolCall, childCalls)
  const tokens = toolCall.subagent?.usage?.totalTokens
  return [
    count ? `${count} ${count === 1 ? 'tool' : 'tools'}` : undefined,
    tokens !== undefined && tokens > 0 ? formatTokens(tokens) : undefined
  ].filter((part): part is string => part !== undefined)
}

/**
 * The row's one detail line: what the subagent is doing. While running that
 * is its newest tool call, else its newest line of text, then its tool and
 * token counts; once settled it is the error or first line of the result. The
 * agent's own icon says who runs it, so the line does not. A running subagent
 * that is being stopped drops the progress and keeps the counts. Undefined when
 * the agent reported nothing to show.
 */
export function subagentRowDetail(
  toolCall: ToolCall,
  status: SubagentStatus,
  childCalls: readonly ToolCall[],
  { stopping = false }: { stopping?: boolean } = {}
): string | undefined {
  const record = toolCall.subagent
  if (status === 'running') {
    const latest = childCalls[childCalls.length - 1]
    const progress = latest
      ? (() => {
          const { verb, primary } = describeToolCall(latest)
          return `${verb} ${primary}`.trim()
        })()
      : lastLine(lastSubagentMessage(toolCall))
    const text = [...(stopping ? [] : [progress]), ...subagentUsageParts(toolCall, childCalls)]
      .filter(Boolean)
      .join(' · ')
    return text || undefined
  }
  if (status === 'failed') {
    const error = record?.activity === 'idle' ? firstLine(record.end.error) : undefined
    return error ?? firstLine(subagentResultText(toolCall))
  }
  return firstLine(subagentResultText(toolCall))
}
