import { useEffect, useState } from 'react'
import { toast } from 'sonner'
import { rowId } from '@/components/settings/row-id'
import { SettingsRow } from '@/components/settings/SettingsRow'
import { Button } from '@/components/ui/button'
import { confirmRuneSwitch } from '@/lib/confirm-rune-switch'
import { invoke } from '@/lib/tauri-core'
import { isTauriContext } from '@/lib/tauri-runtime'

export { runeSwitchPrompt } from '@/lib/confirm-rune-switch'

/** How a start goes, as `effective` serializes it (src-tauri/src/rune_handoff/choice.rs). */
export type RuneEffective =
  | { kind: 'rune'; version: string }
  | { kind: 'classic' }
  | { kind: 'classicFetchingRune'; version: string }
  | { kind: 'classicAfterFailure' }

/** `rune_handoff_status` (src-tauri/src/rune_handoff). */
export interface RuneHandoffStatus {
  available: boolean
  client: 'react' | 'rune'
  /** Whether `client` is the user's own choice rather than the default. */
  explicit: boolean
  installedVersion: string | null
  /** How a start would go now (a finished fetch turns `classicFetchingRune` into `rune`). */
  effective: RuneEffective
  /** How this start went, captured before the window opened. */
  startedAs: RuneEffective | null
  /** The background fetch: `none`, `pending`, `running`, `done` or `failed`. */
  fetch: 'none' | 'pending' | 'running' | 'done' | 'failed'
}

/** `rune_handoff_progress`: the install's download so far; `total` is 0 when unknown. */
interface InstallProgress {
  received: number
  total: number
}

/** The button's text while it installs: the download's percent once its size is known. */
export function installingLabel(progress: InstallProgress | null): string {
  if (!progress || progress.total <= 0) return 'Installing Rune…'
  const percent = Math.min(100, Math.floor((progress.received / progress.total) * 100))
  return `Installing Rune… ${percent}%`
}

/**
 * The desktop handoff's status, or `null` on the web, before the answer,
 * and when the command fails.
 */
export function useRuneHandoffStatus(): RuneHandoffStatus | null {
  const [status, setStatus] = useState<RuneHandoffStatus | null>(null)
  useEffect(() => {
    if (!isTauriContext()) return
    let live = true
    // Through a resolved promise: a mocked invoke may return no promise.
    Promise.resolve()
      .then(() => invoke<RuneHandoffStatus>('rune_handoff_status'))
      .then((next) => {
        if (live && next) setStatus(next)
      })
      .catch(() => {})
    return () => {
      live = false
    }
  }, [])
  return status
}

/**
 * "Use Rune on this computer": installs the signed Rune desktop app from this
 * app's release and hands off to it. The choice is this computer's alone;
 * Rune's Settings, About switches back.
 */
export function UseRuneRow({ status }: { status: RuneHandoffStatus }): React.JSX.Element {
  const [busy, setBusy] = useState(false)
  const [progress, setProgress] = useState<InstallProgress | null>(null)

  // The archive is over 100 MB: show how far the download is, so a slow one does not look stuck.
  useEffect(() => {
    if (!busy) return
    setProgress(null)
    const timer = setInterval(() => {
      Promise.resolve()
        .then(() => invoke<InstallProgress>('rune_handoff_progress'))
        .then((next) => {
          if (next) setProgress(next)
        })
        .catch(() => {})
    }, 500)
    return () => clearInterval(timer)
  }, [busy])

  const switchToRune = async (): Promise<void> => {
    const confirmed = await confirmRuneSwitch()
    if (!confirmed) return
    setBusy(true)
    try {
      await invoke<string>('rune_handoff_install')
      await invoke('rune_handoff_switch')
    } catch (error) {
      setBusy(false)
      toast.error('Could not switch to Rune', {
        description: error instanceof Error ? error.message : String(error)
      })
    }
  }

  return (
    <SettingsRow
      id={rowId('use-rune')}
      describes="use-rune"
      label="Use Rune on this computer"
      description={
        status.client === 'rune'
          ? 'This computer is set to open Rune; this window was opened as the classic app. Switch again to open Rune now.'
          : 'Opens the Rune desktop app, the native client in preview, instead of this app on this computer. Rune updates with this app. Rune’s Settings, About switches back.'
      }
    >
      <Button
        type="button"
        size="xs"
        variant="secondary"
        disabled={busy}
        onClick={() => void switchToRune()}
      >
        {busy ? installingLabel(progress) : 'Use Rune'}
      </Button>
    </SettingsRow>
  )
}
