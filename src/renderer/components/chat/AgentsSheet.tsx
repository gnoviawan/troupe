import { memo } from 'react'
import { TerminalSquare } from '@/components/icons'
import type { BackgroundCommand, ToolCall } from '@/lib/acp-api'
import { cn } from '@/lib/utils'
import { useToolCallRevealStore } from '@/stores/tool-call-reveal-store'
import {
  SubagentGlyph,
  subagentMarkKind,
  subagentRowDetail,
  subagentUsageParts,
  TrayStatusMark
} from './agents-tray-parts'
import { isSubagentWaiting, SUBAGENT_STATUS_WORD } from './SubagentRow'
import { SubagentRowStop } from './SubagentRowStop'
import { type SubagentStatus, subagentTitle, subagentWorkspaceChip } from './subagent-strip'
import { useSubagentChildCalls, useSubagentSurface } from './subagent-surface-context'
import { BackgroundCommandElapsed, SubagentElapsed } from './subagent-time'
import { TrayAvatar } from './TrayRow'

/*
 * The agents tray on the phone (Wonder "P5 Phone Agents Sheet"): the existing
 * bottom sheet with the tray's sections as grouped cards. Rows are 36px
 * avatars, 15px titles and a 13px detail line that leads with the elapsed time.
 */

const GROUP_CLASS =
  'flex flex-col rounded-xl bg-muted shadow-[0_0_0_0.5px_var(--popover-edge)] [&>*:not(:last-child)]:shadow-[0_0.5px_0_oklch(var(--border))]'
const ROW_CLASS = 'flex w-full items-center gap-3 py-2.5 pl-3 pr-2'
const OPEN_CLASS =
  '-my-2.5 flex min-w-0 flex-1 items-center gap-3 rounded-lg py-2.5 text-left outline-none focus-visible:ring-2 focus-visible:ring-focus-ring'
const TITLE_CLASS = 'min-w-0 truncate text-[15px] font-medium leading-normal text-foreground'
const DETAIL_CLASS =
  'flex min-w-0 items-center gap-1 text-[13px] leading-normal text-muted-foreground'

function SheetSubagentRowComponent({
  toolCall,
  status,
  siblings,
  onOpen
}: {
  toolCall: ToolCall
  status: SubagentStatus
  siblings: readonly string[]
  onOpen: () => void
}): React.JSX.Element {
  const { open } = useSubagentSurface()
  const childCalls = useSubagentChildCalls(toolCall.toolCallId)
  const waiting = isSubagentWaiting(toolCall, status)
  const detail = subagentRowDetail(toolCall, status, childCalls)
  const workspace = subagentWorkspaceChip(toolCall)
  // A running row says how long and how much (the progress line is the
  // desktop tray's); a settled one leads with its elapsed time, then its result.
  const rest =
    status === 'running' ? [...subagentUsageParts(toolCall, childCalls), workspace] : [detail]
  const words = rest.filter(Boolean).join(' · ')
  return (
    <div className={ROW_CLASS}>
      <button
        type="button"
        data-subagent-row={toolCall.toolCallId}
        onClick={() => {
          onOpen()
          open(toolCall.toolCallId, siblings, { nested: false, origin: null })
        }}
        className={OPEN_CLASS}
      >
        <TrayAvatar phone>
          <SubagentGlyph toolCall={toolCall} size={18} />
          <TrayStatusMark kind={subagentMarkKind(status, waiting)} ground="muted" />
        </TrayAvatar>
        <span className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className={TITLE_CLASS}>{subagentTitle(toolCall)}</span>
          {/* The mark is decoration: say the state of a row that shows no word for it. */}
          {!waiting && status !== 'failed' && (
            <span className="sr-only">{SUBAGENT_STATUS_WORD[status]}</span>
          )}
          {waiting ? (
            <span className={cn(DETAIL_CLASS, 'font-medium text-warning')}>Needs input</span>
          ) : (
            <span className={DETAIL_CLASS}>
              {status === 'failed' && (
                <span className={'shrink-0 font-medium text-destructive'}>
                  {SUBAGENT_STATUS_WORD.failed}
                </span>
              )}
              <SubagentElapsed
                toolCall={toolCall}
                status={status}
                className="text-left text-[13px]"
              />
              {words && <span className="min-w-0 truncate">· {words}</span>}
            </span>
          )}
        </span>
      </button>
      <SubagentRowStop toolCall={toolCall} status={status} />
    </div>
  )
}

const SheetSubagentRow = memo(SheetSubagentRowComponent)

function SheetCommandRow({
  sessionId,
  command,
  onOpen
}: {
  sessionId: string
  command: BackgroundCommand
  onOpen: () => void
}): React.JSX.Element {
  const running = command.state === 'running'
  return (
    <div className={ROW_CLASS}>
      <button
        type="button"
        data-background-command-row={command.toolCallId}
        onClick={() => {
          onOpen()
          useToolCallRevealStore.getState().reveal(sessionId, command.toolCallId)
        }}
        className={OPEN_CLASS}
      >
        <TrayAvatar phone muted={!running}>
          <TerminalSquare size={18} className={running ? 'text-muted-foreground' : undefined} />
          <TrayStatusMark kind={running ? 'running' : null} ground="muted" />
        </TrayAvatar>
        <span className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className={cn(TITLE_CLASS, !running && 'text-muted-foreground')}>
            {command.title || command.command || 'Command'}
          </span>
          <span className="flex min-w-0 items-center gap-1 font-mono text-xs leading-[1.33333] text-muted-foreground">
            {command.command && <span className="min-w-0 truncate">{command.command} ·</span>}
            <BackgroundCommandElapsed command={command} className="text-left" />
            {!running && <span className="sr-only">Ended</span>}
          </span>
        </span>
      </button>
    </div>
  )
}

const SECTION_LABEL = 'px-1 text-[13px] font-medium leading-normal text-muted-foreground'
const NOTE_CLASS = 'px-1 text-[13px] leading-normal text-muted-foreground'

/**
 * The sheet's body: Subagents, then Background with its note. The labels
 * name the sections only when both are there.
 */
export function AgentsSheetBody({
  sessionId,
  subagents,
  statuses,
  commands,
  runningCommands,
  onRowOpen
}: {
  sessionId: string
  subagents: readonly ToolCall[]
  statuses: readonly SubagentStatus[]
  commands: readonly BackgroundCommand[]
  runningCommands: number
  /** Runs before a row opens its surface (the sheet closes). */
  onRowOpen: () => void
}): React.JSX.Element {
  const both = subagents.length > 0 && commands.length > 0
  const ids = subagents.map((toolCall) => toolCall.toolCallId)
  return (
    <div className="flex flex-col gap-3">
      {subagents.length > 0 && (
        <section className="flex flex-col gap-1.5">
          {both && <h3 className={SECTION_LABEL}>Subagents</h3>}
          <div className={GROUP_CLASS}>
            {subagents.map((toolCall, index) => (
              <SheetSubagentRow
                key={toolCall.toolCallId}
                toolCall={toolCall}
                status={statuses[index] ?? 'stopped'}
                siblings={ids}
                onOpen={onRowOpen}
              />
            ))}
          </div>
        </section>
      )}
      {commands.length > 0 && (
        <section className="flex flex-col gap-1.5">
          {both && <h3 className={SECTION_LABEL}>Background</h3>}
          <div className={GROUP_CLASS}>
            {commands.map((command) => (
              <SheetCommandRow
                key={command.toolCallId}
                sessionId={sessionId}
                command={command}
                onOpen={onRowOpen}
              />
            ))}
          </div>
          {runningCommands > 0 && (
            <p className={NOTE_CLASS}>The agent gets each result when the command ends.</p>
          )}
        </section>
      )}
    </div>
  )
}
