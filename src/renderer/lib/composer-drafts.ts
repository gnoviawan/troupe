import { PersistenceKeys } from '@shared/types/persistence.types'
import { persistenceApi } from '@/lib/api'

/** Drafts handed to a chat before its composer mounts, by draft key (see {@link seedComposerDraft}). */
export const draftSeeds = new Map<string, string>()

/** What stands in the composers on screen, by session id. */
const shown = new Map<string, { projectId: string; text: string }>()

/**
 * Put an editable, unsent draft into a chat's composer (a GitHub Start card).
 * It is persisted like a typed draft, and also held in memory so a composer
 * that mounts or re-keys before the write lands still opens with it.
 */
export function seedComposerDraft(projectId: string, sessionId: string, text: string): void {
  const key = PersistenceKeys.chatDraft(projectId, sessionId)
  draftSeeds.set(key, text)
  void persistenceApi.write(key, text).catch(() => {})
}

/** The composer of `sessionId` shows `text`. Returns what forgets it again. */
export function noteShownDraft(projectId: string, sessionId: string, text: string): () => void {
  const entry = { projectId, text }
  shown.set(sessionId, entry)
  return () => {
    if (shown.get(sessionId) === entry) shown.delete(sessionId)
  }
}

/**
 * The chats `from` and `to` are both on screen and become one, `to`. Its
 * composer can be a new one, so it is handed the unsent text of both.
 */
export function joinShownDrafts(from: string, to: string): void {
  const left = shown.get(from)
  if (!left?.text) return
  const right = shown.get(to)?.text
  seedComposerDraft(left.projectId, to, right ? `${left.text}\n\n${right}` : left.text)
}
