import { useReducedMotion } from 'framer-motion'
import { type ReactNode, useLayoutEffect, useRef } from 'react'
import { ArrowLeft, ChevronLeft, ChevronRight, X } from '@/components/icons'
import { IconActionButton } from '@/components/ui/icon-action-button'
import { SHEET_DRAG_IGNORE_ATTR } from '@/components/ui/use-sheet-gesture'
import type { ToolCall } from '@/lib/acp-api'
import { cn } from '@/lib/utils'
import { useAgentIdentity } from '@/stores/acp-store'
import { SubagentDetail } from './SubagentDetail'
import { isSubagentWaiting, SubagentAvatar, SubagentStatusLabel } from './SubagentRow'
import {
  DetailFooter,
  Note,
  Outcome,
  PromptTurn,
  reportsBackToChat,
  Steps,
  StopButton,
  WorkspaceSection
} from './subagent-detail-parts'
import {
  formatTokens,
  type SubagentStatus,
  subagentTitle,
  subagentToolCount,
  subagentType
} from './subagent-strip'
import { useSubagentChildCalls, useSubagentSurface } from './subagent-surface-context'
import { SubagentElapsed } from './subagent-time'

export interface SubagentPanelProps {
  toolCall: ToolCall
  status: SubagentStatus
  /** Place in the list the panel opened from. */
  position: { index: number; total: number }
  /** Which way the last step went (+1 forward, -1 back): the y of the sibling swap. */
  direction?: 1 | -1
  /** `keyboard`: the close came from a key (Esc, or Enter/Space on a button) and plays no exit. */
  onBack: (keyboard: boolean) => void
  onClose: (keyboard: boolean) => void
  /** Step to the previous (-1) or next (+1) sibling. */
  onStep: (delta: -1 | 1) => void
  /**
   * `column`: the detail takes the chat column's place (desktop, web, any
   * width). `sheet`: the phone's full-height bottom sheet.
   */
  layout?: 'column' | 'sheet'
  /** The avatar is in flight to the header icon (column), which stays hidden until it lands. */
  iconHidden?: boolean
  /** Renders the title (a sheet needs its own accessible title element). */
  renderTitle?: (title: string) => ReactNode
  /** Where the clicked row's avatar was: the sheet's header avatar grows out of it. */
  morphFrom?: DOMRect | null
  /** Mobile full-screen sheet drag-to-dismiss handlers attached to the header. */
  mobileSheetDrag?: {
    onPointerDown: (event: React.PointerEvent<HTMLDivElement>) => void
    onClickCapture: (event: React.MouseEvent<HTMLDivElement>) => void
  }
}

export const SUBAGENT_TITLE_CLASS = 'line-clamp-2 break-words text-sm font-semibold text-foreground'

/** The avatar's travel from the row into the sheet's header: the eye follows it across. */
const AVATAR_MORPH_MS = 340

/**
 * Shared-element morph (FLIP) of the sheet's header avatar: it starts on the
 * row's avatar and settles in place, with transform only. No morph under
 * reduced motion or before layout (jsdom). Unmount cancels it.
 */
function useAvatarMorph(
  ref: React.RefObject<HTMLElement | null>,
  from: DOMRect | null | undefined,
  reduced: boolean
): void {
  useLayoutEffect(() => {
    const el = ref.current
    if (!el || !from || reduced || typeof el.animate !== 'function') return
    const to = el.getBoundingClientRect()
    if (to.width === 0 || from.width === 0) return
    const dx = from.left + from.width / 2 - (to.left + to.width / 2)
    const dy = from.top + from.height / 2 - (to.top + to.height / 2)
    const scale = from.width / to.width
    const animation = el.animate(
      [
        { transform: `translate(${dx}px, ${dy}px) scale(${scale})` },
        { transform: 'translate(0, 0) scale(1)' }
      ],
      { duration: AVATAR_MORPH_MS, easing: 'cubic-bezier(0.23, 1, 0.32, 1)' }
    )
    return () => animation.cancel()
  }, [ref, from, reduced])
}

/**
 * The phone's bottom sheet: the same detail as the column, under the sheet's
 * own header. A drag handle (drag down to dismiss), Back with "Subagent of
 * this chat · i of n", Previous and Next, and Close; then the agent's avatar,
 * its title, and its status.
 */
function SubagentSheet({
  toolCall,
  status,
  position,
  onBack,
  onClose,
  onStep,
  renderTitle,
  morphFrom,
  mobileSheetDrag
}: SubagentPanelProps): React.JSX.Element {
  const avatarRef = useRef<HTMLSpanElement>(null)
  useAvatarMorph(avatarRef, morphFrom, useReducedMotion() ?? false)
  const { agentId } = useSubagentSurface()
  const childCalls = useSubagentChildCalls(toolCall.toolCallId)
  const record = toolCall.subagent
  const title = subagentTitle(toolCall)
  const agentName = useAgentIdentity(agentId ?? null).name || 'The agent'
  const toolCount = subagentToolCount(toolCall, childCalls)
  const totalTokens = record?.usage?.totalTokens
  const meta = [
    // An orchestrated run leads with its child agent ("Codex"), a reported
    // record with its role or stated purpose.
    record?.agent?.name ?? subagentType(toolCall),
    record?.model,
    toolCount ? `${toolCount} ${toolCount === 1 ? 'tool' : 'tools'}` : undefined,
    totalTokens !== undefined ? formatTokens(totalTokens) : undefined
  ].filter(Boolean)

  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: arrow keys step siblings from anywhere inside; every control inside stays its own focus target
    <div
      data-testid="subagent-panel"
      className="@container flex h-full min-h-0 flex-col"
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
      <div
        className={cn('shrink-0', mobileSheetDrag && 'touch-none select-none')}
        onPointerDown={mobileSheetDrag?.onPointerDown}
        onClickCapture={mobileSheetDrag?.onClickCapture}
      >
        {mobileSheetDrag ? (
          <div className="flex h-5 items-center justify-center pt-1" aria-hidden="true">
            <span className="h-[5px] w-9 rounded-full bg-muted shadow-control" />
          </div>
        ) : null}
        <div className="flex min-h-11 items-center gap-1 px-1.5 pt-1">
          <span {...(mobileSheetDrag ? { [SHEET_DRAG_IGNORE_ATTR]: '' } : {})}>
            <IconActionButton label="Back" onClick={(event) => onBack(event.detail === 0)}>
              <ArrowLeft />
            </IconActionButton>
          </span>
          <span className="min-w-0 flex-1 truncate text-xs text-muted-foreground tabular-nums">
            Subagent of this chat
            {position.total > 1 && ` · ${position.index + 1} of ${position.total}`}
          </span>
          {mobileSheetDrag && position.total > 1 ? (
            <div className="flex shrink-0 items-center" {...{ [SHEET_DRAG_IGNORE_ATTR]: '' }}>
              <IconActionButton
                label="Previous subagent"
                disabled={position.index <= 0}
                onClick={() => onStep(-1)}
              >
                <ChevronLeft />
              </IconActionButton>
              <IconActionButton
                label="Next subagent"
                disabled={position.index >= position.total - 1}
                onClick={() => onStep(1)}
              >
                <ChevronRight />
              </IconActionButton>
            </div>
          ) : null}
          <span {...(mobileSheetDrag ? { [SHEET_DRAG_IGNORE_ATTR]: '' } : {})}>
            <IconActionButton label="Close" onClick={(event) => onClose(event.detail === 0)}>
              <X />
            </IconActionButton>
          </span>
        </div>
      </div>
      <div className="grid shrink-0 grid-cols-[auto_minmax(0,1fr)_auto] items-center gap-x-3 gap-y-2 border-b border-border px-4 pb-3 pt-1">
        <span ref={avatarRef} data-subagent-morph="" className="relative z-10 inline-flex shrink-0">
          <SubagentAvatar
            agent={record?.agent}
            status={status}
            waiting={isSubagentWaiting(toolCall, status)}
          />
        </span>
        <div className="col-span-2 flex min-w-0 flex-col @[28rem]:col-span-1">
          {renderTitle ? renderTitle(title) : <h2 className={SUBAGENT_TITLE_CLASS}>{title}</h2>}
          {meta.length > 0 && (
            <p className="truncate text-xs tabular-nums text-muted-foreground">
              {meta.join(' · ')}
            </p>
          )}
        </div>
        <div
          data-slot="subagent-actions"
          className="col-span-2 col-start-2 flex min-w-0 flex-wrap items-center gap-2 @[28rem]:col-span-1 @[28rem]:col-start-3 @[28rem]:row-start-1"
        >
          <SubagentStatusLabel toolCall={toolCall} status={status} />
          <SubagentElapsed
            toolCall={toolCall}
            status={status}
            className="before:mr-2 before:content-['·'] @[28rem]:before:content-none"
          />
          <StopButton toolCall={toolCall} status={status} sheet />
        </div>
      </div>
      <div
        data-subagent-panel-body
        className="scroller-thin flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto overscroll-contain px-4 py-4"
      >
        {record?.workspace && <WorkspaceSection workspace={record.workspace} />}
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
      <DetailFooter variant="bar" reports={reportsBackToChat(toolCall, status)} onClose={onClose} />
    </div>
  )
}

/**
 * The detail view of one subagent: who it is and how it stands, then its
 * work read like a chat: the task it was given as the opening user turn, the
 * messages it wrote with its tool calls between them, and the result when it
 * adds something. A section the agent did not report is one muted note saying
 * why. On desktop and web it takes the chat column's place; on the phone it is
 * the full-height sheet.
 */
export function SubagentPanel(props: SubagentPanelProps): React.JSX.Element {
  if (props.layout === 'sheet') return <SubagentSheet {...props} />
  return (
    <SubagentDetail
      toolCall={props.toolCall}
      status={props.status}
      position={props.position}
      direction={props.direction ?? 1}
      iconHidden={props.iconHidden ?? false}
      onBack={props.onBack}
      onClose={props.onClose}
      onStep={props.onStep}
    />
  )
}
