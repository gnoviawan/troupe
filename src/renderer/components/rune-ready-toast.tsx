import { type MouseEvent, useEffect } from 'react'
import { toast } from 'sonner'
import { confirmRuneSwitch, hasRunningWork } from '@/lib/confirm-rune-switch'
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
 * How many status calls in a row may fail before the notice gives up instead
 * of polling an unreachable host forever.
 */
export const RUNE_READY_MAX_STATUS_ERRORS = 10

/**
 * Set once Later is pressed, so a webview reload does not show "Rune is ready"
 * again in the same session. A new window clears it with the session.
 */
export const RUNE_READY_LATER_KEY = 'troupe.rune-ready.later'

function laterWasPressed(): boolean {
  try {
    return sessionStorage.getItem(RUNE_READY_LATER_KEY) === '1'
  } catch {
    return false
  }
}

function rememberLater(): void {
  try {
    sessionStorage.setItem(RUNE_READY_LATER_KEY, '1')
  } catch {
    // Storage can be unavailable; the next reload may show the toast again.
  }
}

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
export function showRuneReadyToast(
  onRestart: (event?: MouseEvent<HTMLButtonElement>) => void
): void {
  toast.success('Rune is ready', {
    id: RUNE_READY_TOAST_ID,
    description:
      'Restart into Rune now, or keep using the classic app. Your next start opens Rune.',
    duration: Number.POSITIVE_INFINITY,
    classNames: RUNE_TOAST_TWO_BUTTON_CLASS_NAMES,
    action: {
      label: 'Restart into Rune',
      onClick: (event) => onRestart(event)
    },
    cancel: {
      label: 'Later',
      onClick: () => {
        rememberLater()
        toast.dismiss(RUNE_READY_TOAST_ID)
      }
    }
  })
}

/**
 * Whether this classic start is the one that fetches Rune for the first time.
 * Only how the window actually started counts: a `--classic` start can still
 * resolve to `classicFetchingRune` for the next start without fetching now.
 */
function isFirstStartFetch(status: RuneHandoffStatus): boolean {
  return status.startedAs?.kind === 'classicFetchingRune'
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
    let statusErrors = 0
    let timer: ReturnType<typeof setTimeout> | null = null

    const restart = async (event?: MouseEvent<HTMLButtonElement>): Promise<void> => {
      // Every other quit-to-restart path warns before it closes running work.
      if (hasRunningWork()) {
        // Sonner closes a toast after an action click; keep it up while the
        // confirm is open so declining leaves Restart into Rune reachable.
        event?.preventDefault()
        let confirmed = false
        try {
          confirmed = await confirmRuneSwitch({
            title: 'Restart into Rune',
            okLabel: 'Restart into Rune'
          })
        } catch (error) {
          console.warn('[rune-ready] restart confirm failed', error)
          return
        }
        if (!confirmed) return
      }
      try {
        await invoke('rune_handoff_restart')
      } catch (error) {
        finished = true
        toast.dismiss(RUNE_READY_TOAST_ID)
        toast.error('Could not restart into Rune', {
          description: error instanceof Error ? error.message : String(error)
        })
      }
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
        statusErrors = 0
        // A Rune start, or classic by choice, has nothing to fetch: stay quiet.
        if (!isFirstStartFetch(status)) return
        if (status.effective.kind === 'rune') {
          finished = true
          // A reload after Later stays quiet until the next session.
          if (laterWasPressed()) {
            toast.dismiss(RUNE_READY_TOAST_ID)
            return
          }
          showRuneReadyToast(restart)
          return
        }
        // Nothing was fetched (`none`: a --classic start, for example), the
        // fetch failed, or it finished: take the spinner down instead of
        // leaving it up forever.
        if (status.fetch === 'none' || status.fetch === 'done' || status.fetch === 'failed') {
          finished = true
          if (status.fetch === 'failed') {
            // Replace the spinner in place: a dismiss first would mark this id
            // for removal and take the error down with it.
            toast.error('Could not get Rune ready. Troupe tries again next start.', {
              id: RUNE_READY_TOAST_ID,
              // Sonner merges into the spinner's options: clear its progress
              // text and its endless duration.
              description: undefined,
              duration: 8000
            })
          } else {
            toast.dismiss(RUNE_READY_TOAST_ID)
          }
          return
        }
        const progress = await invoke<InstallProgress>('rune_handoff_progress')
        if (!live || finished) return
        showRuneProgressToast(progress ?? null)
      } catch {
        // Best effort: a failed status leaves the classic app fully usable.
        statusErrors += 1
        if (statusErrors >= RUNE_READY_MAX_STATUS_ERRORS) {
          finished = true
          // An already-shown spinner must not outlive the polling that updates it.
          toast.dismiss(RUNE_READY_TOAST_ID)
          return
        }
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
