import { useEffect, useMemo } from 'react'
import { useShallow } from 'zustand/shallow'
import { conversationMemberIds } from '@/lib/session-chain'
import type { ThreadNote } from '@/lib/thread-notes/note-model'
import { useAcpStore } from '@/stores/acp-store'
import { liveSwitchSources } from '@/stores/acp-store/shared-state'
import {
  hydrateThreadNotes,
  noteEndedChats,
  useThreadNotesStore
} from '@/stores/thread-notes-store'

const EMPTY: readonly ThreadNote[] = Object.freeze([])

/** The ids of the chat's conversation as a JSON list, oldest first: equal while it names the same chats. */
function useConversation(chatId: string | null | undefined): string {
  const index = useAcpStore((s) => s.sessionIndex)
  return useMemo(
    () =>
      JSON.stringify(chatId ? conversationMemberIds(index ?? [], chatId, liveSwitchSources) : []),
    [index, chatId]
  )
}

/**
 * The notes of the chat's whole conversation, top first: its own, then those
 * of the other sessions an agent switch links it with, the newest session
 * first. Each note stays in the record of the chat it was written in
 * (`note.chatId`), so nothing is copied. Shows what `useThreadNotes` has read.
 */
export function useLoadedThreadNotes(chatId: string | null | undefined): readonly ThreadNote[] {
  const conversation = useConversation(chatId)
  const ids = useMemo(() => {
    const oldestFirst: string[] = JSON.parse(conversation)
    return chatId ? [chatId, ...oldestFirst.filter((id) => id !== chatId).reverse()] : []
  }, [conversation, chatId])
  const lists = useThreadNotesStore(useShallow((s) => ids.map((id) => s.byChat[id] ?? EMPTY)))
  return useMemo(() => {
    const filled = lists.filter((notes) => notes.length > 0)
    return filled.length > 1 ? filled.flat() : (filled[0] ?? EMPTY)
  }, [lists])
}

/** {@link useLoadedThreadNotes}, reading each record on first use. */
export function useThreadNotes(chatId: string | null | undefined): readonly ThreadNote[] {
  const conversation = useConversation(chatId)
  useEffect(() => {
    const oldestFirst: string[] = JSON.parse(conversation)
    noteEndedChats(oldestFirst.slice(0, -1))
    for (const id of oldestFirst) void hydrateThreadNotes(id)
  }, [conversation])
  return useLoadedThreadNotes(chatId)
}
