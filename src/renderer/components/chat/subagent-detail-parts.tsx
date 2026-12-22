import type { Subagent, SubagentWorkspace } from '@shared/types/subagent'
import { useReducedMotion } from 'framer-motion'
import { type ReactNode, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { Clock, FileDiff, Folder, GitBranch, Info, MessageOff, Square, X } from '@/components/icons'
import { Button } from '@/components/ui/button'
import type { ToolCall } from '@/lib/acp-api'
import type { FilePathResolutionContext } from '@/lib/file-path-links'
import { cn } from '@/lib/utils'
import type { ChatMessage as ChatMessageType } from '@/stores/acp-store'
import { AgentProse } from './chat-agent-prose'
import { buildTimeline, consolidateThoughtGroups } from './chat-timeline'
import { lastSubagentMessage, type SubagentStatus, subagentResultText } from './subagent-strip'
import { useSubagentSurface } from './subagent-surface-context'
import { layoutTurnSteps, TurnSteps, useTurnStepWindow } from './TurnSteps'
import { useEnterTracker } from './use-enter-tracker'
import { useStopSubagent } from './use-stop-subagent'

/*
 * What the subagent detail shows under its header (Wonder "S11 Subagent Detail
 * Running" to "S14 Subagent Detail Failed"): the task as the opening turn, the
 * steps, the result and the footer. The desktop column and the phone sheet
 * share all of it.
 */

/** The 0.5px edge of a card on the chat ground. */
const CARD_EDGE = 'ring-[0.5px] ring-border'

/** A section the agent sent no data for: one muted line in an outlined note saying why. */
export function Note({ children }: { children: ReactNode }): React.JSX.Element {
  return (
    <p
      className={cn(
        'flex w-full items-center gap-2.5 rounded-xl px-3.5 py-3 text-sm leading-[1.42857] text-muted-foreground',
        CARD_EDGE
      )}
    >
      <Info size={16} className="shrink-0" aria-hidden="true" />
      <span className="min-w-0">{children}</span>
    </p>
  )
}

/**
 * A prompt sent to the subagent (either the opening task or a follow-up from
 * the parent agent via `subagent_send`): a tinted bubble on the right. A long
 * prompt is clamped to a few lines until the reader expands it.
 */
export function PromptTurn({
  prompt,
  sender
}: {
  prompt: string
  sender?: string
}): React.JSX.Element {
  const [expanded, setExpanded] = useState(false)
  const [overflows, setOverflows] = useState(false)
  const ref = useRef<HTMLParagraphElement>(null)
  useLayoutEffect(() => {
    // A longer prompt for the same subagent may now overflow the clamp.
    void prompt
    const el = ref.current
    if (el && !expanded) setOverflows(el.scrollHeight > el.clientHeight + 1)
  }, [expanded, prompt])
  return (
    <div className="flex w-full flex-col items-end gap-1">
      {sender && (
        <span data-subagent-sender="" className="px-1 text-xs font-medium text-muted-foreground">
          {sender}
        </span>
      )}
      <div
        data-subagent-prompt=""
        className="flex max-w-[min(35rem,100%)] flex-col items-start gap-1.5 rounded-2xl bg-muted px-3.5 py-2.5 text-foreground"
      >
        <p
          ref={ref}
          className={cn(
            'whitespace-pre-wrap break-words text-[15px] leading-[1.6]',
            !expanded && 'line-clamp-3'
          )}
        >
          {prompt}
        </p>
        {(overflows || expanded) && (
          <button
            type="button"
            className="text-[13px] font-medium text-muted-foreground outline-none transition-colors hover:text-foreground focus-visible:ring-2 focus-visible:ring-focus-ring"
            onClick={() => setExpanded((value) => !value)}
          >
            {expanded ? 'Show less' : 'Show full prompt'}
          </button>
        )}
      </div>
    </div>
  )
}

/**
 * Where an orchestrated run works, on one line: its worktree's branch, base
 * and path, or the chat's own folder.
 */
export function workspaceLine(workspace: SubagentWorkspace | undefined): {
  text: string
  worktree: boolean
} {
  if (!workspace || (!workspace.path && !workspace.branch && !workspace.base)) {
    return { text: "Runs in the chat's own folder.", worktree: false }
  }
  const lead = [workspace.mode === 'worktree' ? 'Worktree' : undefined, workspace.branch]
    .filter(Boolean)
    .join(' ')
  const head = workspace.base ? [lead, `from ${workspace.base}`].filter(Boolean).join(' ') : lead
  return {
    text: [head, workspace.path].filter(Boolean).join(' · '),
    worktree: workspace.mode === 'worktree'
  }
}

/** The header's workspace line: a folder or branch glyph and one truncated line. */
export function WorkspaceRow({ workspace }: { workspace: SubagentWorkspace | undefined }) {
  const { text, worktree } = workspaceLine(workspace)
  const Icon = worktree ? GitBranch : Folder
  return (
    <div
      data-subagent-workspace=""
      className="flex w-full items-center gap-2 text-muted-foreground"
    >
      <span className="flex size-5 shrink-0 items-center justify-center">
        <Icon size={14} aria-hidden="true" />
      </span>
      <span title={text} className="min-w-0 truncate text-[13px]">
        {text}
      </span>
    </div>
  )
}

/** A heading and its content: "Result" under the steps. */
function Section({
  title,
  children
}: {
  title: ReactNode
  children: ReactNode
}): React.JSX.Element {
  return (
    <section className="flex flex-col gap-2 pt-2">
      <h3 className="text-xs font-medium text-muted-foreground">{title}</h3>
      {children}
    </section>
  )
}

/** The phone sheet's Workspace section: the worktree's path, branch and base, or the chat's own folder. */
export function WorkspaceSection({
  workspace
}: {
  workspace: SubagentWorkspace
}): React.JSX.Element {
  return (
    <Section title="Workspace">
      <div className="flex flex-col gap-1.5 text-xs">
        {workspace.path && (
          <div className="flex min-w-0 items-center gap-2 text-muted-foreground">
            <Folder size={14} className="shrink-0" aria-hidden="true" />
            <span className="min-w-0 truncate font-mono text-foreground">{workspace.path}</span>
          </div>
        )}
        {workspace.branch && (
          <div className="flex min-w-0 items-center gap-2 text-muted-foreground">
            <GitBranch size={14} className="shrink-0" aria-hidden="true" />
            <span className="whitespace-nowrap font-mono text-foreground">{workspace.branch}</span>
          </div>
        )}
        {workspace.base && <p className="pl-[22px] text-muted-foreground">{workspace.base}</p>}
        {!workspace.path && !workspace.branch && !workspace.base && (
          <p className="text-muted-foreground">Runs in the chat's own folder.</p>
        )}
      </div>
    </Section>
  )
}

/** "3 files changed, +42 -7" split into its parts; null when the shape is not the host's. */
function diffStatParts(
  diffStat: string
): { files: string; added?: string; removed?: string } | null {
  const match = /^(.*),\s*\+(\d+)(?:\s+-(\d+))?$/.exec(diffStat)
  return match ? { files: match[1], added: match[2], removed: match[3] } : null
}

/**
 * The settled worktree run's changes: the diff stat with its additions and
 * removals in their tones, and the branch the work sits on. Raw text when the
 * stat does not parse into parts.
 */
function DiffSummary({
  diffStat,
  branch
}: {
  diffStat: string
  branch?: string
}): React.JSX.Element {
  const parts = diffStatParts(diffStat)
  return (
    <div className="flex flex-wrap items-center gap-x-3 gap-y-1 rounded-lg border border-border px-3 py-2 text-xs text-muted-foreground">
      {parts ? (
        <>
          <span className="flex items-center gap-1.5">
            <FileDiff size={14} className="shrink-0" aria-hidden="true" />
            <span className="text-foreground">{parts.files}</span>
          </span>
          <span className="tabular-nums">
            <span className="text-success">+{parts.added}</span>
            {parts.removed && <span className="text-destructive"> &minus;{parts.removed}</span>}
          </span>
        </>
      ) : (
        <span className="flex items-center gap-1.5">
          <FileDiff size={14} className="shrink-0" aria-hidden="true" />
          <span className="text-foreground">{diffStat}</span>
        </span>
      )}
      {branch && (
        <span className="flex min-w-0 items-center gap-1.5">
          <GitBranch size={14} className="shrink-0" aria-hidden="true" />
          <span className="truncate font-mono text-foreground">{branch}</span>
        </span>
      )}
    </div>
  )
}

/**
 * Paths a worktree run names resolve in its own checkout, so a relative link
 * never opens the chat's copy of the same file.
 */
function useRecordFilePathContext(
  record: Subagent | undefined
): FilePathResolutionContext | undefined {
  const { filePathContext } = useSubagentSurface()
  const path = record?.workspace?.path
  return useMemo(
    () => (path ? { cwd: path, projectRoot: path } : filePathContext),
    [path, filePathContext]
  )
}

/** The subagent's messages (and parent follow-ups) as chat messages; only the newest agent message streams. */
function subagentChatMessages(toolCall: ToolCall, running: boolean): ChatMessageType[] {
  const messages = toolCall.subagentMessages ?? []
  return messages.map((message, index) => ({
    id: `${toolCall.toolCallId}:${message.seq}`,
    role: message.sender ? 'user' : 'agent',
    blocks: [{ type: 'text', text: message.text }],
    streaming: !message.sender && running && index === messages.length - 1,
    timestamp: message.timestamp,
    seq: message.seq
  }))
}

/**
 * What the subagent did, laid out like the main chat: its messages with its
 * tool calls between them, folded into work runs. Nested subagents are rows of
 * the agents tray, not steps. A muted note says why when the agent reports
 * nothing.
 */
export function Steps({
  toolCall,
  status,
  childCalls,
  agentName,
  sourceName
}: {
  toolCall: ToolCall
  status: SubagentStatus
  childCalls: readonly ToolCall[]
  /** The chat's agent: it sent the task and any follow-up. */
  agentName: string
  /** Who reports the steps: the orchestrated run's own child agent, else the chat's agent. */
  sourceName: string
}): React.JSX.Element | null {
  const filePathContext = useRecordFilePathContext(toolCall.subagent)
  const running = status === 'running'
  const senderById = useMemo(() => {
    const map = new Map<string, string>()
    for (const message of toolCall.subagentMessages ?? []) {
      if (message.sender) {
        map.set(`${toolCall.toolCallId}:${message.seq}`, message.sender)
      }
    }
    return map
  }, [toolCall.toolCallId, toolCall.subagentMessages])
  const items = useMemo(
    () =>
      consolidateThoughtGroups(
        buildTimeline(subagentChatMessages(toolCall, running), [...childCalls])
      ),
    [toolCall, running, childCalls]
  )
  const layout = useMemo(() => layoutTurnSteps(items), [items])
  const stepWindow = useTurnStepWindow(`subagent:${toolCall.toolCallId}`)
  const itemKeys = useMemo(() => items.map((item) => item.key), [items])
  const enter = useEnterTracker(toolCall.toolCallId, itemKeys)
  if (items.length === 0) {
    const transcript = toolCall.subagent?.caps.transcript ?? 'none'
    if (transcript === 'final') {
      return <Note>{sourceName} reports only this subagent's result, not its steps.</Note>
    }
    if (transcript === 'none') {
      return <Note>{sourceName} doesn't report what this subagent does.</Note>
    }
    return running ? <Note>Nothing to show yet.</Note> : null
  }
  return (
    <div data-subagent-steps="" className="flex min-w-0 flex-col">
      <TurnSteps
        items={items}
        layout={layout}
        stepWindow={stepWindow}
        active={running}
        enter={enter}
        filePathContext={filePathContext}
        renderUserMessage={(message) => {
          const text = message.blocks
            .filter((block) => block.type === 'text')
            .map((block) => block.text ?? '')
            .join('')
          return <PromptTurn prompt={text} sender={senderById.get(message.id) ?? agentName} />
        }}
      />
    </div>
  )
}

/**
 * True when the result is the end of what the subagent wrote, so the steps
 * above already show it: its last message, or (an orchestrated run's settle
 * card) every message it wrote, joined as streamed.
 */
function endsTheSteps(toolCall: ToolCall, result: string): boolean {
  const answer = result.trim()
  const written = (toolCall.subagentMessages ?? [])
    .filter((message) => !message.sender)
    .map((message) => message.text)
    .join('')
  return answer.length > 0 && written.trim().endsWith(answer)
}

/** The result in a card on the chat ground (Wonder "Result Card"). */
function ResultCard({ children }: { children: ReactNode }): React.JSX.Element {
  return (
    <div
      data-subagent-result=""
      className={cn('flex w-full flex-col gap-2 rounded-xl bg-card px-4 py-3.5', CARD_EDGE)}
    >
      {children}
    </div>
  )
}

/** The failure in a destructive-soft card with a cross (Wonder "Error Card"). */
function ErrorCard({ children }: { children: string }): React.JSX.Element {
  return (
    <div
      data-subagent-error=""
      className="flex w-full items-start gap-2.5 rounded-xl bg-destructive/12 px-4 py-3.5"
    >
      <X size={16} className="mt-1 shrink-0 text-destructive" aria-hidden="true" />
      <p className="min-w-0 whitespace-pre-wrap break-words text-[15px] leading-[1.6] text-foreground">
        {children}
      </p>
    </div>
  )
}

export function Outcome({
  toolCall,
  status,
  agentName
}: {
  toolCall: ToolCall
  status: SubagentStatus
  agentName: string
}): React.JSX.Element | null {
  const reduced = useReducedMotion() ?? false
  const record = toolCall.subagent
  const filePathContext = useRecordFilePathContext(record)
  const outputFile = record?.background ? record.outputFile : undefined
  const outputLine = outputFile && (
    <p className="break-all font-mono text-xs text-muted-foreground">Output file: {outputFile}</p>
  )

  if (status === 'running') {
    return (
      <>
        {record?.caps.transcript !== 'live' && !lastSubagentMessage(toolCall) && (
          <Note>The result shows here when it finishes.</Note>
        )}
        {outputLine}
      </>
    )
  }

  const result = subagentResultText(toolCall)
  const shown = result && !endsTheSteps(toolCall, result) ? result : undefined
  const error = record?.activity === 'idle' ? record.end.error?.trim() : undefined
  // A settled worktree run keeps its diff summary next to the result; the
  // worktree survives, so the changes are where the user can find them.
  const diff =
    record?.workspace?.mode === 'worktree' && record.workspace.diffStat ? (
      <DiffSummary diffStat={record.workspace.diffStat} branch={record.workspace.branch} />
    ) : null
  if (!result && !error) {
    return (
      <>
        <Note>
          {record?.background && record.source !== 'orchestrated'
            ? `This subagent ran in the background and reported to ${agentName}, not to this chat.`
            : 'The subagent returned no result.'}
        </Note>
        {outputLine}
        {diff}
      </>
    )
  }
  // A failure shows as the error card, and the result below it only when it says more.
  const errorText = error ?? (status === 'failed' ? shown?.trim() : undefined)
  const prose = errorText && shown?.trim() === errorText ? undefined : shown
  if (!prose && !errorText && !outputLine && !diff) return null
  return (
    <Section title="Result">
      {errorText && <ErrorCard>{errorText}</ErrorCard>}
      {prose && (
        <ResultCard>
          <AgentProse
            text={prose}
            streaming={false}
            reduced={reduced}
            filePathContext={filePathContext}
            linkScope={`subagent:${toolCall.toolCallId}`}
            className="text-[15px] leading-[1.6]"
          />
        </ResultCard>
      )}
      {outputLine}
      {diff}
    </Section>
  )
}

/**
 * Stops the subagent at once: the detail is a deliberate view, so no confirm.
 * Shown only when the agent lets Troupe stop it (`caps.stop`). The phone sheet
 * keeps its compact outline button (`sheet`).
 */
export function StopButton({
  toolCall,
  status,
  sheet = false
}: {
  toolCall: ToolCall
  status: SubagentStatus
  sheet?: boolean
}): React.JSX.Element | null {
  const { canStop, stopping, stop } = useStopSubagent(toolCall, status)
  if (!canStop) return null
  return (
    <Button
      type="button"
      variant={sheet ? 'outline' : 'ghost'}
      size="xs"
      className={
        sheet
          ? 'ml-auto shrink-0 pointer-coarse:min-h-11 pointer-coarse:px-3.5'
          : 'h-8 shrink-0 gap-1.5 rounded-lg pl-2.5 pr-3 text-[13px] font-medium text-foreground shadow-[0_0_0_0.5px_var(--popover-edge)] pointer-coarse:min-h-11 pointer-coarse:px-3.5'
      }
      disabled={stopping}
      onClick={stop}
    >
      <Square
        size={sheet ? 10 : 13}
        fill="currentColor"
        strokeWidth={sheet ? 0 : 2}
        aria-hidden="true"
      />
      {stopping ? 'Stopping' : 'Stop'}
    </Button>
  )
}

/**
 * True while the subagent is still going and will report to this chat when it
 * ends: a foreground run, or an orchestrated one (its settle card lands in the
 * chat). A background launch reports to the agent, not to this chat.
 */
export function reportsBackToChat(toolCall: ToolCall, status: SubagentStatus): boolean {
  const record = toolCall.subagent
  return (
    status === 'running' && !!record && (!record.background || record.source === 'orchestrated')
  )
}

/** What the footer says: you cannot message a subagent, and while one runs, where its answer goes. */
const FOOTER_REPORTS = ' It reports back to this chat when it finishes.'

/**
 * The footer that takes the composer's place (Wonder "Subagent Footer"): you
 * cannot message a subagent, and while one runs it says where the answer goes.
 * `card` is the desktop column's 48px popover card; `bar` is the phone sheet's
 * hairline strip.
 */
export function DetailFooter({
  reports,
  onClose,
  variant = 'card',
  className
}: {
  reports: boolean
  onClose: (keyboard: boolean) => void
  variant?: 'card' | 'bar'
  className?: string
}): React.JSX.Element {
  if (variant === 'bar') {
    return (
      <div
        data-subagent-footer=""
        className={cn(
          'flex shrink-0 items-center gap-2 border-t border-border px-4 pt-2 pb-[calc(0.5rem+env(safe-area-inset-bottom,0px))] text-xs text-muted-foreground',
          className
        )}
      >
        <Clock size={14} className="shrink-0" aria-hidden="true" />
        <span className="min-w-0 flex-1">
          You can't message it.
          {reports && FOOTER_REPORTS}
        </span>
        <Button
          type="button"
          variant="ghost"
          size="xs"
          className="shrink-0 pointer-coarse:min-h-11 pointer-coarse:px-3"
          onClick={(event) => onClose(event.detail === 0)}
        >
          Back to chat
        </Button>
      </div>
    )
  }
  return (
    <div
      data-subagent-footer=""
      className={cn(
        'flex min-h-12 w-full items-center gap-2.5 rounded-2xl bg-popover py-1.5 pl-4 pr-2 shadow-control',
        className
      )}
    >
      <MessageOff size={16} className="shrink-0 text-muted-foreground" aria-hidden="true" />
      <span className="min-w-0 flex-1 text-sm leading-[1.42857] text-muted-foreground">
        You can't message it.
        {reports && FOOTER_REPORTS}
      </span>
      <Button
        type="button"
        variant="ghost"
        size="xs"
        className="h-8 shrink-0 rounded-lg bg-muted px-3 text-[13px] font-medium text-foreground shadow-[0_0_0_0.5px_var(--popover-edge)] hover:bg-muted/80 pointer-coarse:min-h-11 pointer-coarse:px-3.5"
        onClick={(event) => onClose(event.detail === 0)}
      >
        Back to chat
      </Button>
    </div>
  )
}
