import { confirm } from '@/lib/tauri-dialog'
import { hasActiveTerminalSessions } from '@/lib/tauri-safe-update'
import { useChatActivityStore } from '@/stores/chat-activity-store'

/** Whether a chat turn is streaming on this host. Quitting ends it. */
export function hasStreamingChats(): boolean {
  return Object.values(useChatActivityStore.getState().sessions).some((record) => record.busy)
}

/** Whether quitting now would close work in progress. */
export function hasRunningWork(): boolean {
  return hasActiveTerminalSessions() || hasStreamingChats()
}

/** The confirm text, which names what quitting closes, as the updater's does. */
export function runeSwitchPrompt(terminals: boolean, streams: boolean): string {
  const running =
    terminals && streams
      ? ' Your running terminal sessions close and the chats that are working stop.'
      : terminals
        ? ' Your running terminal sessions close.'
        : streams
          ? ' The chats that are working stop.'
          : ''
  return `Troupe downloads Rune if needed, closes, and opens Rune with the same projects and chats.${running} Continue?`
}

interface ConfirmRuneSwitchOptions {
  /** The dialog's heading; the handoff action it guards. */
  title?: string
  /** The confirm button's label. */
  okLabel?: string
}

/**
 * Ask before a Rune handoff quits, naming the terminals and streaming chats
 * it closes. `Use Rune` and `Restart into Rune` share this prompt.
 */
export async function confirmRuneSwitch({
  title = 'Use Rune on this computer',
  okLabel = 'Switch to Rune'
}: ConfirmRuneSwitchOptions = {}): Promise<boolean> {
  return confirm(runeSwitchPrompt(hasActiveTerminalSessions(), hasStreamingChats()), {
    title,
    kind: 'warning',
    okLabel,
    cancelLabel: 'Not now'
  })
}
