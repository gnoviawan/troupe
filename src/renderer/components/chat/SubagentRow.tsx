import type { SubagentAgent } from '@shared/types/subagent'
import { memo } from 'react'
import { Check, GitBranch, X } from '@/components/icons'
import { Spinner } from '@/components/ui/spinner'
import type { ToolCall } from '@/lib/acp-api'
import { cn } from '@/lib/utils'
import { useAgentIcon, useAgentTemplateId } from '@/stores/acp-store'
import { AgentGlyph } from './AgentGlyph'
import {
  subagentMarkKind,
  subagentRowDetail,
  SubagentGlyph as TrayGlyph,
  TrayStatusMark
} from './agents-tray-parts'
import { type SubagentStatus, subagentTitle, subagentWorkspaceChip } from './subagent-strip'
import { useSubagentChildCalls, useSubagentSurface } from './subagent-surface-context'
import { SubagentElapsed } from './subagent-time'
import { TrayAvatar, TrayDetail, TrayRow, TrayStopButton } from './TrayRow'
import { useStopSubagent } from './use-stop-subagent'

export const SUBAGENT_STATUS_WORD: Record<SubagentStatus, string> = {
  running: 'Working',
  done: 'Done',
  failed: 'Failed',
  stopped: 'Stopped'
}

const STATUS_TONE: Record<SubagentStatus, string> = {
  running: 'text-muted-foreground',
  done: 'text-success',
  failed: 'text-destructive',
  stopped: 'text-muted-foreground'
}

const STATUS_DOT: Record<SubagentStatus, string> = {
  running: 'bg-muted-foreground',
  done: 'bg-success',
  failed: 'bg-destructive',
  stopped: 'bg-muted-foreground'
}

const ICON_CLASS = 'shrink-0'

/** Running is a neutral spinner. A subagent that waits on the user keeps the warning ink. */
export function SubagentStatusIcon({
  status,
  waiting = false,
  className
}: {
  status: SubagentStatus
  waiting?: boolean
  className?: string
}): React.JSX.Element {
  const tone = cn(ICON_CLASS, waiting ? 'text-warning' : STATUS_TONE[status], className)
  if (status === 'running') {
    return <Spinner size={14} decorative className={tone} />
  }
  if (status === 'done') return <Check size={14} className={tone} aria-hidden="true" />
  return <X size={14} className={tone} aria-hidden="true" />
}

/** True when a running subagent waits on the user ("Needs input"). */
export function isSubagentWaiting(toolCall: ToolCall, status: SubagentStatus): boolean {
  return status === 'running' && toolCall.subagent?.activity === 'requires_action'
}

/**
 * The 10px mark on an avatar corner. Running is a neutral spinner, waiting on the
 * user is a warning dot, and the settled states are a dot in their tone.
 */
export function AvatarStatusMark({
  status,
  waiting = false
}: {
  status: SubagentStatus
  waiting?: boolean
}): React.JSX.Element {
  const corner = 'absolute -bottom-0.5 -right-0.5 size-2.5 rounded-full ring-2 ring-card'
  if (status === 'running' && !waiting) {
    return (
      <span className={cn(corner, 'flex items-center justify-center bg-card')}>
        <Spinner size={10} decorative className="text-muted-foreground" />
      </span>
    )
  }
  return <span className={cn(corner, waiting ? 'bg-warning' : STATUS_DOT[status])} />
}

/** Status icon and word in the status tone. A running subagent may be waiting on the user. */
export function SubagentStatusLabel({
  toolCall,
  status,
  wordClassName
}: {
  toolCall: ToolCall
  status: SubagentStatus
  wordClassName?: string
}): React.JSX.Element {
  const waiting = isSubagentWaiting(toolCall, status)
  return (
    <span
      className={cn(
        'flex shrink-0 items-center gap-1 text-xs',
        waiting ? 'text-warning' : STATUS_TONE[status]
      )}
    >
      <SubagentStatusIcon status={status} waiting={waiting} />
      <span className={wordClassName}>
        {waiting ? 'Needs input' : SUBAGENT_STATUS_WORD[status]}
      </span>
    </span>
  )
}

/**
 * An agent's glyph from its persisted config (`configId`, else the config
 * behind the live `agentId`): its custom icon, else the bundled `acp:`
 * catalog icon. Falls back to the generic `Bot` when neither resolves.
 */
function SubagentGlyph({
  agentId,
  configId
}: {
  agentId: string | null
  configId?: string
}): React.JSX.Element {
  const templateId = useAgentTemplateId(agentId, configId)
  const icon = useAgentIcon(agentId, configId)
  return <AgentGlyph templateId={templateId} icon={icon} size={16} />
}

/**
 * The chat's agent icon in a round well, with a status dot when `status` is
 * given. A subagent the chat's own agent runs natively wears the chat's icon;
 * an orchestrated run carries its own child agent, whose icon replaces it.
 */
export function SubagentAvatar({
  agent,
  status,
  waiting = false,
  size = 'md',
  className
}: {
  /** The orchestrated run's child agent, when the record names one. */
  agent?: SubagentAgent
  /** The subagent waits on the user: the dot stays warning. */
  waiting?: boolean
  status?: SubagentStatus
  size?: 'sm' | 'md'
  className?: string
}): React.JSX.Element {
  const { agentId } = useSubagentSurface()
  return (
    <span
      aria-hidden="true"
      data-subagent-avatar=""
      className={cn(
        'relative inline-flex shrink-0 items-center justify-center rounded-full border border-border bg-muted',
        size === 'md' ? 'size-8' : 'size-7',
        className
      )}
    >
      {agent ? (
        <SubagentGlyph agentId={agent.agentId} configId={agent.configId} />
      ) : (
        <SubagentGlyph agentId={agentId ?? null} />
      )}
      {status && <AvatarStatusMark status={status} waiting={waiting} />}
    </span>
  )
}

/** The orchestrated run's workspace ("worktree · rune-fold"): a chip left of the elapsed time. */
function WorkspaceChip({ text }: { text: string }): React.JSX.Element {
  return (
    <span className="flex h-6 shrink-0 items-center gap-1 rounded-md bg-muted px-2 text-xs text-muted-foreground @max-[36rem]:hidden">
      <GitBranch size={12} strokeWidth={2} aria-hidden="true" />
      <span className="truncate">{text}</span>
    </span>
  )
}

/** What a row says before its detail text: the status word and its ink. */
function statusWord(
  status: SubagentStatus,
  waiting: boolean,
  stopping: boolean
): { word: string; className: string } | undefined {
  if (waiting) return { word: 'Needs input', className: 'text-warning' }
  if (stopping) return { word: 'Stopping', className: 'text-muted-foreground' }
  if (status === 'failed')
    return { word: SUBAGENT_STATUS_WORD.failed, className: 'text-destructive' }
  if (status === 'stopped') {
    return { word: SUBAGENT_STATUS_WORD.stopped, className: 'text-muted-foreground' }
  }
  return undefined
}

interface SubagentRowProps {
  toolCall: ToolCall
  status: SubagentStatus
  /** The ids of the list the row sits in, for the panel's "i of n". */
  siblings: readonly string[]
  /** Runs before the panel opens (the tray collapses). */
  onOpen?: () => void
}

/**
 * One subagent in the agents tray: its agent's icon with a status mark, title,
 * one detail line, workspace chip, elapsed time and, where the agent lets
 * Troupe stop it, a Stop button. Opens the chat's subagent panel.
 */
function SubagentRowComponent({
  toolCall,
  status,
  siblings,
  onOpen
}: SubagentRowProps): React.JSX.Element {
  const { open, openId, opensDialog } = useSubagentSurface()
  const childCalls = useSubagentChildCalls(toolCall.toolCallId)
  const { canStop, stopping, stop } = useStopSubagent(toolCall, status)
  const title = subagentTitle(toolCall)
  const waiting = isSubagentWaiting(toolCall, status)
  const detail = subagentRowDetail(toolCall, status, childCalls, { stopping })
  const word = statusWord(status, waiting, stopping)
  const workspace = subagentWorkspaceChip(toolCall)

  return (
    <TrayRow
      attr={{ name: 'data-subagent-row', id: toolCall.toolCallId }}
      selected={openId === toolCall.toolCallId}
      haspopup={opensDialog ? 'dialog' : undefined}
      onOpen={(event) => {
        // Read the avatar before onOpen collapses the tray around this row. A
        // keyboard click (detail 0) opens at once, with no morph.
        const origin =
          event.detail === 0
            ? null
            : (event.currentTarget
                .querySelector('[data-subagent-avatar]')
                ?.getBoundingClientRect() ?? null)
        onOpen?.()
        open(toolCall.toolCallId, siblings, { nested: false, origin })
      }}
      avatar={
        <TrayAvatar>
          <TrayGlyph toolCall={toolCall} size={16} />
          <TrayStatusMark kind={subagentMarkKind(status, waiting)} />
        </TrayAvatar>
      }
      title={title}
      detail={
        <>
          {!word && <span className="sr-only">{SUBAGENT_STATUS_WORD[status]}</span>}
          <TrayDetail
            word={word?.word}
            wordClassName={word?.className}
            text={detail}
            live={status === 'running'}
          />
        </>
      }
      chip={workspace ? <WorkspaceChip text={workspace} /> : undefined}
      elapsed={<SubagentElapsed toolCall={toolCall} status={status} />}
      stop={
        canStop ? (
          <TrayStopButton
            label={`Stop ${title}`}
            id={toolCall.toolCallId}
            stopping={stopping}
            onStop={stop}
          />
        ) : undefined
      }
    />
  )
}

export const SubagentRow = memo(SubagentRowComponent)
