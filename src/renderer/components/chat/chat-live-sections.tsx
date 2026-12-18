import { type ReactNode, useDeferredValue, useMemo } from 'react'
import { useAcpStoreVisible } from '@/hooks/use-acp-visible-store'
import type { ContentBlock, SessionId, ToolCall } from '@/lib/acp-api'
import type { AgentSwitchRecord } from '@/lib/acp-history-persistence'
import type { SelectionContext } from '@/lib/composer/selection-context'
import type { FilePathResolutionContext } from '@/lib/file-path-links'
import { isPlanToolCall } from '@/lib/plan-session'
import { type AcpState, type ChatMessage, useAcpStore } from '@/stores/acp-store'
import { ChatMessageList } from './ChatMessageList'
import { ChatStatusChips } from './ChatStatusChips'
import { buildTimeline, consolidateThoughtGroups, spliceReloadMarker } from './chat-timeline'
import { SubagentSurfaceProvider } from './SubagentSurface'

/*
 * The parts of a chat that read its transcript (messages, tool calls, switch
 * markers). Each subscribes on its own, so a stream flush re-renders the
 * message list, the status rail and the subagent surface, and never the whole
 * AgentChatPanel with its composer. Every selector is visibility-gated: a
 * hidden chat's flushes cost these nothing until its tab shows again.
 */

const EMPTY_MESSAGES: ChatMessage[] = []
const EMPTY_TOOL_CALLS: ToolCall[] = []
const EMPTY_AGENT_SWITCHES: AgentSwitchRecord[] = []

function useLiveTranscript(
  sessionId: SessionId,
  isVisible: boolean
): { messages: ChatMessage[]; toolCalls: ToolCall[] } {
  const messages = useAcpStoreVisible((s) => s.messages[sessionId] ?? EMPTY_MESSAGES, isVisible)
  const toolCalls = useAcpStoreVisible((s) => s.toolCalls[sessionId] ?? EMPTY_TOOL_CALLS, isVisible)
  return { messages, toolCalls }
}

/** Whether `buildTimeline` would yield any row (kept in step with its filters). */
function transcriptHasRows(
  messages: readonly ChatMessage[],
  toolCalls: readonly ToolCall[],
  switches: readonly AgentSwitchRecord[]
): boolean {
  if (messages.length > 0 || switches.length > 0) return true
  if (toolCalls.length === 0) return false
  const callIds = new Set(toolCalls.map((tool) => tool.toolCallId))
  return toolCalls.some(
    (tool) =>
      tool.restoredSummary !== true &&
      !isPlanToolCall(tool) &&
      !(tool.parentToolCallId && callIds.has(tool.parentToolCallId))
  )
}

/**
 * True while the chat's timeline has no rows: the start screen. A boolean
 * selector, so the panel re-renders only when it flips, not per flush.
 */
export function useChatTimelineEmpty(
  sessionId: SessionId,
  isVisible: boolean,
  worktreeProgressId: string | null | undefined
): boolean {
  return useAcpStoreVisible(
    (s: AcpState) =>
      !worktreeProgressId &&
      !s.agentReloadMarks?.[sessionId] &&
      !transcriptHasRows(
        s.messages?.[sessionId] ?? EMPTY_MESSAGES,
        s.toolCalls?.[sessionId] ?? EMPTY_TOOL_CALLS,
        s.agentSwitches?.[sessionId] ?? EMPTY_AGENT_SWITCHES
      ),
    isVisible
  )
}

/**
 * The blocks of the latest user turn (drives Retry), as the same array the
 * store holds, so the panel re-renders only when the latest user turn changes.
 * A steered message joined a running turn rather than opening one, so Retry
 * re-sends the prompt that opened the turn.
 */
export function useLastUserBlocks(sessionId: SessionId, isVisible: boolean): ContentBlock[] | null {
  return useAcpStoreVisible((s) => {
    const messages = s.messages?.[sessionId] ?? EMPTY_MESSAGES
    for (let i = messages.length - 1; i >= 0; i--) {
      const message = messages[i]
      if (message.role === 'user' && !message.subagentUpdate && !message.steered) {
        return message.blocks
      }
    }
    return null
  }, isVisible)
}

interface ChatTimelineViewProps {
  sessionId: SessionId
  isVisible: boolean
  worktreeProgressId: string | null | undefined
  showRunningIndicator: boolean
  filePathContext?: FilePathResolutionContext
  onEditMessage?: (text: string) => void
  onAddSelectionContext?: (context: SelectionContext) => void
  onRetry?: () => void
}

/** The transcript timeline: builds the rows from the store and renders the list. */
export function ChatTimelineView({
  sessionId,
  isVisible,
  worktreeProgressId,
  showRunningIndicator,
  filePathContext,
  onEditMessage,
  onAddSelectionContext,
  onRetry
}: ChatTimelineViewProps): React.JSX.Element {
  const { messages, toolCalls } = useLiveTranscript(sessionId, isVisible)
  // Durable agent-switch markers (CAP-2): feed the timeline so the borderless
  // separator renders at its seq position.
  const agentSwitches = useAcpStoreVisible(
    (s) => s.agentSwitches[sessionId] ?? EMPTY_AGENT_SWITCHES,
    isVisible
  )
  const reloadMark = useAcpStore((s) => s.agentReloadMarks?.[sessionId] ?? null)
  // The transcript renders at low priority: a flush (or a replay's burst of
  // updates) first commits nothing here, then React builds the timeline and
  // the list in an interruptible background render. Typing, clicks and tab
  // switches cut in ahead of it, and a newer flush restarts it instead of
  // queueing behind it. On mount the values are not deferred, so a chat opens
  // with its transcript on the first frame.
  const deferredMessages = useDeferredValue(messages)
  const deferredToolCalls = useDeferredValue(toolCalls)
  const deferredSwitches = useDeferredValue(agentSwitches)
  const timeline = useMemo(() => {
    const items = consolidateThoughtGroups(
      buildTimeline(deferredMessages, deferredToolCalls, deferredSwitches)
    )
    // The worktree-creation progress row is a first-class timeline item
    // injected right after the FIRST user message (index 0 when no user
    // message exists — restart-without-prompt launches). `groupTurnActivity`
    // emits it top-level like a switch marker. The row lives for the
    // session's lifetime: `worktreeProgressId` and the op record are
    // deliberately retained (never persisted) so the done row keeps rendering.
    if (worktreeProgressId) {
      const firstUser = items.findIndex(
        (item) =>
          item.kind === 'message' && item.message.role === 'user' && !item.message.subagentUpdate
      )
      items.splice(firstUser >= 0 ? firstUser + 1 : 0, 0, {
        kind: 'worktree',
        key: `worktree:${worktreeProgressId}`,
        progressId: worktreeProgressId
      })
    }
    if (reloadMark) {
      spliceReloadMarker(
        items,
        reloadMark,
        `reload:${sessionId}:${reloadMark.afterMessageId ?? 'start'}`
      )
    }
    return items
  }, [
    deferredMessages,
    deferredToolCalls,
    deferredSwitches,
    worktreeProgressId,
    reloadMark,
    sessionId
  ])

  // The same element while nothing it reads changed, so the urgent render of
  // a flush stops here and only the background render reaches the list.
  return useMemo(
    () => (
      <ChatMessageList
        items={timeline}
        sessionId={sessionId}
        showRunningIndicator={showRunningIndicator}
        filePathContext={filePathContext}
        onEditMessage={onEditMessage}
        onAddSelectionContext={onAddSelectionContext}
        onRetry={onRetry}
      />
    ),
    [
      timeline,
      sessionId,
      showRunningIndicator,
      filePathContext,
      onEditMessage,
      onAddSelectionContext,
      onRetry
    ]
  )
}

type StatusChipsProps = Omit<React.ComponentProps<typeof ChatStatusChips>, 'toolCalls' | 'messages'>

/** The status rail (subagents, background commands, changes) fed from the live transcript. */
export function LiveChatStatusChips(props: StatusChipsProps): React.JSX.Element | null {
  const { messages, toolCalls } = useLiveTranscript(props.sessionId, props.isVisible ?? true)
  return <ChatStatusChips {...props} toolCalls={toolCalls} messages={messages} />
}

type SubagentSurfaceProps = Omit<
  React.ComponentProps<typeof SubagentSurfaceProvider>,
  'toolCalls' | 'messages'
> & { children: ReactNode }

/**
 * The subagent surface fed from the live transcript. Its `children` (the whole
 * chat) is an element the panel built, so a flush re-rendering this provider
 * leaves the chat tree alone; only surface consumers update.
 */
export function LiveSubagentSurface({
  children,
  ...props
}: SubagentSurfaceProps): React.JSX.Element {
  const { messages, toolCalls } = useLiveTranscript(props.sessionId, props.isVisible ?? true)
  return (
    <SubagentSurfaceProvider {...props} toolCalls={toolCalls} messages={messages}>
      {children}
    </SubagentSurfaceProvider>
  )
}
