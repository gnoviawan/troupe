import { toast } from 'sonner'
import { acpRenameChat } from '@/lib/acp-api'
import { logFrontendError } from '@/lib/log-api'
import { useAcpStore } from '@/stores/acp-store'

/**
 * Set a chat title in the index and in the open session record. `alias`
 * says whether the index entry's title is the user's own (`localAlias`): a
 * chain fold shows such a title even when it reads like "Untitled Chat N".
 */
function setChatTitle(sessionId: string, title: string, alias: boolean): void {
  useAcpStore.setState((state) => ({
    sessionIndex: state.sessionIndex.map((entry) => {
      if (entry.id !== sessionId) return entry
      const { localAlias: _drop, ...rest } = entry
      return alias ? { ...rest, title, localAlias: true as const } : { ...rest, title }
    }),
    sessions: state.sessions[sessionId]
      ? { ...state.sessions, [sessionId]: { ...state.sessions[sessionId], title } }
      : state.sessions
  }))
}

/** The newest rename request per chat. An older request never rolls back. */
const latestRequest = new Map<string, number>()
/**
 * The last title the host stored per chat, and whether it was the user's
 * own, for the rollback of a failed rename.
 */
const confirmedTitle = new Map<string, { title: string; alias: boolean }>()

function isLocalAlias(sessionId: string): boolean {
  return (
    useAcpStore.getState().sessionIndex.find((entry) => entry.id === sessionId)?.localAlias === true
  )
}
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
  if (!latestRequest.has(sessionId)) {
    confirmedTitle.set(sessionId, { title: previous, alias: isLocalAlias(sessionId) })
  }
  const request = ++requestSeq
  latestRequest.set(sessionId, request)
  // Provisionally the user's own, so a folded chain shows it at once.
  setChatTitle(sessionId, title, true)
  void logFrontendError({
    level: 'info',
    source: 'chat.rename',
    message: `Renaming chat ${sessionId}`
  })
  void acpRenameChat(sessionId, title)
    .then((stored) => {
      const canonical = stored ?? title
      // Every stored request is the user's own title, also one a newer
      // request supersedes: a refusal of the newer one goes back to it.
      confirmedTitle.set(sessionId, { title: canonical, alias: true })
      if (latestRequest.get(sessionId) === request) {
        // Always, even when unchanged: it repairs a list refresh that landed
        // between the request and its answer.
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
      const confirmed = confirmedTitle.get(sessionId) ?? { title: previous, alias: false }
      setChatTitle(sessionId, confirmed.title, confirmed.alias)
      latestRequest.delete(sessionId)
      confirmedTitle.delete(sessionId)
    })
}
