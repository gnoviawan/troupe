import { toast } from 'sonner'
import type { ComposerSendResult } from '@/components/chat/ChatInputBar'
import { isAgentDeadError } from '@/stores/prompt-queue-orchestration'

/**
 * Starts a composer send. A plain one counts as sent at once: its bubble and the queue show
 * what becomes of it. With an agent switch armed the message only lands once the new chat
 * exists, so the composer holds the draft until then and keeps it when the switch fails.
 */
export function trackComposerSend(
  switchArmed: boolean,
  send: () => Promise<void>
): ComposerSendResult {
  const sent = send().then(
    () => undefined,
    (err: unknown): false => {
      if (!isAgentDeadError(err)) toast.error('Could not send your message. Try again.')
      return false
    }
  )
  return switchArmed ? sent : undefined
}
