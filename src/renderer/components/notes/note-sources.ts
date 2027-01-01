import { useEffect, useMemo } from 'react'
import { toast } from 'sonner'
import { useShallow } from 'zustand/shallow'
import { activeChatSessionIds } from '@/hooks/use-shell-unread-tracker'
import { logFrontendError } from '@/lib/log-api'
import { SWITCH_SPLICE_ID_PREFIX } from '@/lib/session-chain'
import {
  type NoteSourceState,
  resolveNoteSource,
  type ThreadNote
} from '@/lib/thread-notes/note-model'
import { type ChatMessage, type LoadOlderResult, useAcpStore } from '@/stores/acp-store'
import { isHistoryHeadLoaded } from '@/stores/acp-store/history-head'
import { useQuickChatOpen, useQuickChatSessionId } from '@/stores/quick-chat-store'
import { useThreadNotesStore } from '@/stores/thread-notes-store'
import { findPaneById, useWorkspaceStore } from '@/stores/workspace-store'

const NO_MESSAGES: ChatMessage[] = []

/**
 * Whether the loaded messages start at the head of the whole conversation. A chat
 * that goes on from another one has that one's messages before its own first.
 */
function isConversationLoaded(chatId: string, messages: readonly ChatMessage[]): boolean {
  if (!isHistoryHeadLoaded(chatId, messages)) return false
  const switches = useAcpStore.getState().agentSwitches[chatId] ?? []
  const goesOn = switches.some((marker) => marker.newSessionId === chatId)
  return !goesOn || (messages[0]?.id.startsWith(SWITCH_SPLICE_ID_PREFIX) ?? false)
}

/**
 * Where each note's source is in the chat's loaded messages. A note whose
 * stored id no longer matches but whose excerpt is found is re-anchored in
 * the store. A note is shown as gone only when the loaded window provably
 * starts at the chat's head (a whole-history reopen, or a scroll-back that
 * found nothing older), or a jump already proved it (`sourceGone`). A short
 * window is not proof: a reopen shows only the chat's tail.
 */
export function useNoteSources(
  chatId: string | null,
  notes: readonly ThreadNote[]
): ReadonlyMap<string, NoteSourceState> {
  // A chat without notes has nothing to resolve: subscribing to its messages
  // anyway re-rendered the whole message list (and the notes panel) on every
  // stream flush, including while its tab was hidden.
  const watchMessages = chatId !== null && notes.length > 0
  const messages = useAcpStore((s) =>
    watchMessages ? (s.messages?.[chatId] ?? NO_MESSAGES) : NO_MESSAGES
  )
  const sources = useMemo(() => {
    const historyComplete = chatId !== null && isConversationLoaded(chatId, messages)
    const out = new Map<string, NoteSourceState>()
    for (const note of notes) {
      const shownIn = chatId ?? undefined
      out.set(note.id, resolveNoteSource(note, messages, historyComplete, shownIn))
    }
    return out
  }, [chatId, notes, messages])

  useEffect(() => {
    if (!chatId) return
    const { setNoteSource } = useThreadNotesStore.getState()
    for (const note of notes) {
      // A note from before an agent switch keeps the message id its own chat has.
      if (note.chatId !== chatId) continue
      const source = sources.get(note.id)
      if (source?.status === 'live' && source.messageId !== note.sourceMessageId) {
        setNoteSource(chatId, note.id, { messageId: source.messageId })
      }
    }
  }, [chatId, notes, sources])

  return sources
}

/** Older messages pulled per step while looking for a note's source. */
const PAGE = 100
/** Steps before giving up (the user can click again to keep going). */
const MAX_PAGES = 20

/**
 * Scroll the chat `chatId` shows to a note's excerpt. A source older than the loaded window
 * is looked for by loading older history. The note is marked "Source gone"
 * only when the loader reports the chat's head was reached and the source is
 * still missing; a load that could not run (a failed read) leaves it alone.
 */
export async function jumpToNote(note: ThreadNote, chatId = note.chatId): Promise<void> {
  const notes = useThreadNotesStore.getState()
  const messagesOf = (): readonly ChatMessage[] => useAcpStore.getState().messages[chatId] ?? []
  const own = note.chatId === chatId

  const land = (messageId: string): void => {
    if (own && messageId !== note.sourceMessageId) {
      notes.setNoteSource(chatId, note.id, { messageId })
    }
    notes.requestJump(chatId, note.id)
  }
  const gone = (): void => {
    if (own) notes.setNoteSource(chatId, note.id, { gone: true })
    void logFrontendError({
      level: 'info',
      source: 'threadNotes',
      message: 'Note jump: the whole history is loaded and the source is not in it'
    })
    toast('The message this note came from is no longer in the chat.')
  }
  const couldNotLoad = (reason: string): void => {
    void logFrontendError({
      level: 'warn',
      source: 'threadNotes',
      message: `Note jump: loading older messages failed: ${reason}`
    })
    toast.error('Could not load older messages to find that excerpt.')
  }

  let state = resolveNoteSource(note, messagesOf(), false, chatId)
  if (state.status === 'live') return land(state.messageId)
  if (state.status !== 'unloaded') return
  if (isConversationLoaded(chatId, messagesOf())) return gone()

  for (let page = 0; page < MAX_PAGES; page++) {
    let result: LoadOlderResult
    try {
      result = await useAcpStore.getState().loadOlderMessages(chatId, PAGE)
    } catch (err) {
      return couldNotLoad(err instanceof Error ? err.message : String(err))
    }
    state = resolveNoteSource(note, messagesOf(), false, chatId)
    if (state.status === 'live') return land(state.messageId)
    if (result === 'head') return gone()
    if (result === 'failed') return couldNotLoad('the history could not be read')
  }
  toast('That excerpt is far back in the chat. Click again to keep looking.')
}

/**
 * The chat the Notes panel follows: the focused pane's chat when it shows
 * one, else the first chat on screen. Only chats of `projectId` count (the
 * right panel belongs to that project). While the quick chat view covers the
 * panes, its chat. Null when no such chat is shown.
 */
export function useActiveNotesChat(projectId: string): string | null {
  const quickOpen = useQuickChatOpen()
  const quickChatId = useQuickChatSessionId()
  const candidates = useWorkspaceStore(
    useShallow((state) => {
      const ids = activeChatSessionIds(state, false)
      const focused = state.activePaneId ? findPaneById(state.root, state.activePaneId) : null
      if (focused?.type !== 'leaf') return ids
      const tab = focused.tabs.find((t) => t.id === focused.activeTabId)
      if (tab?.type !== 'agent-chat') return ids
      return [tab.sessionId, ...ids.filter((id) => id !== tab.sessionId)]
    })
  )
  const projectChatId = useAcpStore(
    (s) => candidates.find((id) => s.sessions[id]?.projectId === projectId) ?? null
  )
  return quickOpen ? quickChatId : projectChatId
}
