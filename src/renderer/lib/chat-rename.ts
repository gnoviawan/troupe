import { toast } from 'sonner'
import { acpRenameChat } from '@/lib/acp-api'
import { logFrontendError } from '@/lib/log-api'
import { useAcpStore } from '@/stores/acp-store'

/**
 * Set a chat title in the index and in the open session record. `alias`
 * marks the index entry as the user's own title once the host stored it.
 */
function setChatTitle(sessionId: string, title: string, alias = false): void {
  useAcpStore.setState((state) => ({
    sessionIndex: state.sessionIndex.map((entry) =>
      entry.id === sessionId
        ? { ...entry, title, ...(alias ? { localAlias: true as const } : {}) }
        : entry
    ),
    sessions: state.sessions[sessionId]
      ? { ...state.sessions, [sessionId]: { ...state.sessions[sessionId], title } }
      : state.sessions
  }))
}

/** The newest rename request per chat. An older request never rolls back. */
const latestRequest = new Map<string, number>()
/** The last title the host stored per chat, for the rollback of a failed rename. */
const confirmedTitle = new Map<string, string>()
let requestSeq = 0

/**
 * Rename a chat, a project chat or a quick chat (a host `LocalAlias`, which
 * later agent titles never replace). The new title shows at once. A blank or
 * unchanged title does nothing. Shared by the desktop Rail (project and quick
 * chat rows) and the phone Recents sheet.
 *
 * `previous` is the title stored on this session, which a refusal puts back.
 * `shown` is the title the row showed (a folded chain shows its root's
 * title), which an unchanged edit leaves alone; it defaults to `previous`.
 * Once the host stores the title, the title it answers with (trimmed and
 * bounded by the host) replaces the typed one.
 *
 * When the host refuses a rename, the title goes back to the last one the
 * host stored, and the user gets a toast. Only the newest request for the
 * chat rolls back: an older request that fails after a newer one started
 * cannot undo the newer title.
 */
export function renameChat(
  sessionId: string,
  nextTitle: string,
  previous: string,
  shown: string = previous
): void {
  const title = nextTitle.trim()
  if (!title || title === shown) return
  if (!latestRequest.has(sessionId)) confirmedTitle.set(sessionId, previous)
  const request = ++requestSeq
  latestRequest.set(sessionId, request)
  setChatTitle(sessionId, title)
  void logFrontendError({
    level: 'info',
    source: 'chat.rename',
    message: `Renaming chat ${sessionId}`
  })
  void acpRenameChat(sessionId, title)
    .then((stored) => {
      const canonical = stored ?? title
      confirmedTitle.set(sessionId, canonical)
      if (latestRequest.get(sessionId) === request) {
        // Always, even when unchanged: it marks the title as the user's own
        // and repairs a list refresh that landed between the two.
        setChatTitle(sessionId, canonical, true)
        latestRequest.delete(sessionId)
        confirmedTitle.delete(sessionId)
      }
    })
    .catch((error: unknown) => {
      void logFrontendError({
        level: 'error',
        source: 'chat.rename',
        message: `Could not rename chat ${sessionId}: ${error instanceof Error ? error.message : String(error)}`
      })
      toast.error('Could not rename the chat. Try again.')
      if (latestRequest.get(sessionId) !== request) return
      setChatTitle(sessionId, confirmedTitle.get(sessionId) ?? previous)
      latestRequest.delete(sessionId)
      confirmedTitle.delete(sessionId)
    })
}
