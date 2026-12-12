import { useEffect } from 'react'
import { toast } from 'sonner'
import { invoke } from '@/lib/tauri-core'
import { isTauriContext } from '@/lib/tauri-runtime'
import type { RuneHandoffStatus } from '@/pages/app-preferences/use-rune-row'

/** `rune_handoff_progress`: the install's download so far; `total` is 0 when unknown. */
interface InstallProgress {
  received: number
  total: number
}

/**
 * One stable id, so the progress toast turns into the ready toast in place
 * instead of stacking two.
 */
export const RUNE_READY_TOAST_ID = 'rune-ready'

/** How often the notice asks the handoff how the first-start fetch is going. */
export const RUNE_READY_POLL_MS = 750

/**
 * The progress toast's description: the download's percent once its size is
 * known, as the Use Rune row's installing label does.
 */
export function runeProgressDescription(progress: InstallProgress | null): string {
  if (!progress || progress.total <= 0) return 'Downloading Rune…'
  const percent = Math.min(100, Math.floor((progress.received / progress.total) * 100))
  return `Downloading Rune… ${percent}%`
}

/**
 * Sonner lays out icon, text and buttons in one row; two buttons leave the
 * text about 30px wide. Wrap so the text keeps the full width (the basis
 * leaves room for the 16px icon and its margins) and the buttons take their
 * own row, as the update toasts do.
 */
const RUNE_TOAST_CLASS_NAMES = {
  toast: 'flex-wrap content-start',
  content: 'min-w-0 grow basis-[calc(100%-28px)]',
  description: '[overflow-wrap:anywhere]'
}

/** With a cancel button, the action sits 8px after it instead of taking the other auto margin. */
const RUNE_TOAST_TWO_BUTTON_CLASS_NAMES = {
  ...RUNE_TOAST_CLASS_NAMES,
  actionButton: 'ml-2!'
}

/** "Getting Rune ready", with the download so far while it runs. */
export function showRuneProgressToast(progress: InstallProgress | null): void {
  toast.loading('Getting Rune ready', {
    id: RUNE_READY_TOAST_ID,
    description: runeProgressDescription(progress),
    // The fetch may run for minutes; the toast changes to "Rune is ready" or goes away.
    duration: Number.POSITIVE_INFINITY,
    classNames: RUNE_TOAST_CLASS_NAMES
  })
}

/**
 * "Rune is ready": restart now, or keep working and let the next start hand
 * off. The download never restarts the app on its own.
 */
export function showRuneReadyToast(onRestart: () => void): void {
  toast.success('Rune is ready', {
    id: RUNE_READY_TOAST_ID,
    description:
      'Restart into Rune now, or keep using the classic app. Your next start opens Rune.',
    duration: Number.POSITIVE_INFINITY,
    classNames: RUNE_TOAST_TWO_BUTTON_CLASS_NAMES,
    action: {
      label: 'Restart into Rune',
      onClick: onRestart
    },
    cancel: {
      label: 'Later',
      onClick: () => toast.dismiss(RUNE_READY_TOAST_ID)
    }
  })
}

/** Whether this classic start is the one that fetches Rune for the first time. */
function isFirstStartFetch(status: RuneHandoffStatus): boolean {
  return (
    status.startedAs?.kind === 'classicFetchingRune' ||
    status.effective?.kind === 'classicFetchingRune'
  )
}

/**
 * The first start after installing or upgrading opens classic because Rune is
 * not installed yet (U1's `classicFetchingRune`), and fetches it in the
 * background. This shows "Getting Rune ready" with the download, then "Rune is
 * ready" with Restart into Rune and Later. Desktop classic window only: the web
 * client has no handoff. Mounted once at the app root.
 */
export function useRuneReadyToast(): void {
  useEffect(() => {
    if (!isTauriContext()) return
    let live = true
    let finished = false
    let timer: ReturnType<typeof setTimeout> | null = null

    const restart = (): void => {
      // Through a resolved promise: a mocked invoke may return no promise.
      Promise.resolve()
        .then(() => invoke('rune_handoff_restart'))
        .catch((error) => {
          finished = true
          toast.dismiss(RUNE_READY_TOAST_ID)
          toast.error('Could not restart into Rune', {
            description: error instanceof Error ? error.message : String(error)
          })
        })
    }

    const schedule = (): void => {
      if (!live || finished) return
      timer = setTimeout(() => {
        void poll()
      }, RUNE_READY_POLL_MS)
    }

    const poll = async (): Promise<void> => {
      try {
        const status = await invoke<RuneHandoffStatus>('rune_handoff_status')
        if (!live || finished || !status) return
        // A Rune start, or classic by choice, has nothing to fetch: stay quiet.
        if (!isFirstStartFetch(status)) return
        if (status.effective.kind === 'rune') {
          finished = true
          showRuneReadyToast(restart)
          return
        }
        // Nothing was fetched (the channel offered another version) or the fetch failed:
        // take the spinner down instead of leaving it up forever.
        if (status.fetch === 'failed' || status.fetch === 'done') {
          finished = true
          toast.dismiss(RUNE_READY_TOAST_ID)
          return
        }
        const progress = await invoke<InstallProgress>('rune_handoff_progress')
        if (!live || finished) return
        showRuneProgressToast(progress ?? null)
      } catch {
        // Best effort: a failed status leaves the classic app fully usable.
      }
      schedule()
    }

    void poll()
    return () => {
      live = false
      if (timer) clearTimeout(timer)
    }
  }, [])
}
