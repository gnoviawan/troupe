import { toast } from 'sonner'
import type { ComposerSendResult } from '@/components/chat/ChatInputBar'
import { useAcpStore } from '@/stores/acp-store'
import { switchAccepted } from '@/stores/acp-store/switch-accepted'
import { isAgentDeadError } from '@/stores/prompt-queue-orchestration'

/**
 * Starts a composer send. A plain one counts as sent at once: its bubble and the queue show
 * what becomes of it. With an agent switch armed the message only lands once the new chat
 * exists, so the composer holds the draft until then and keeps it when the switch fails.
 *
 * The store is read here, not in the caller's render: a send can wait for the chats it mentions,
 * and a switch can be armed meanwhile.
 */
export function trackComposerSend(
  sessionId: string,
  send: () => Promise<void>
): ComposerSendResult {
  const armed = useAcpStore.getState().sessions?.[sessionId]?.switching != null
  const accepted = armed ? switchAccepted(sessionId) : null
  const sent = send().then(
    () => undefined,
    (err: unknown): false => {
      if (!isAgentDeadError(err)) toast.error('Could not send your message. Try again.')
      return false
    }
  )
  // The new agent's first turn is not waited for.
  return accepted ? Promise.race([sent, accepted]) : undefined
}
