import { create } from 'zustand'
import { logFrontendError } from '@/lib/log-api'

/** The two steps of "Set up remote access": sign in, then connect your phone. */
export type SetupStep = 'sign-in' | 'open'

/** Where the flow was started from, for the boundary log. */
export type SetupSource = 'status-card' | 'popover' | 'first-run' | 'resume'

/**
 * The URL fragment parameter first run adds to the landing URL after the
 * server restarts (`#setup=remote-access`), so the flow opens on the new origin.
 */
export const SETUP_FRAGMENT_KEY = 'setup'
export const SETUP_FRAGMENT_VALUE = 'remote-access'

/**
 * Set while a web GitHub sign-in started from the flow leaves the page, so
 * the flow opens again when the browser comes back signed in.
 */
export const SETUP_RESUME_KEY = 'troupe.remoteAccessSetup.resume'
/** The computer name typed in step 1 before that sign-in left, so the link uses it on return. */
export const SETUP_NAME_KEY = 'troupe.remoteAccessSetup.name'

/**
 * What the Remote access page does once it mounts, asked for by an entry point
 * outside it (the tool-strip popover): open Add a device, or focus a section.
 */
export type RemoteAccessPageIntent = { kind: 'add-device' } | { kind: 'focus'; anchor: string }

interface SetupStore {
  open: boolean
  /** The step to start at; `null` lets the dialog pick from the link state. */
  startStep: SetupStep | null
  source: SetupSource | null
  pageIntent: RemoteAccessPageIntent | null
}

export const useRemoteAccessSetupStore = create<SetupStore>(() => ({
  open: false,
  startStep: null,
  source: null,
  pageIntent: null
}))

/** Ask the Remote access page to open Add a device or focus a section when it mounts. */
export function requestRemoteAccessPageIntent(intent: RemoteAccessPageIntent): void {
  useRemoteAccessSetupStore.setState({ pageIntent: intent })
}

/** The page takes the pending intent once. */
export function takeRemoteAccessPageIntent(): RemoteAccessPageIntent | null {
  const intent = useRemoteAccessSetupStore.getState().pageIntent
  if (intent) useRemoteAccessSetupStore.setState({ pageIntent: null })
  return intent
}

/** Open the guided flow. `startStep: 'open'` jumps to step 2, Connect your phone. */
export function openRemoteAccessSetup(
  source: SetupSource,
  options: { startStep?: SetupStep } = {}
): void {
  void logFrontendError({
    level: 'info',
    source: 'RemoteAccessSetup',
    message: `setup flow opened from ${source}${options.startStep ? ` at ${options.startStep}` : ''}`
  })
  useRemoteAccessSetupStore.setState({
    open: true,
    startStep: options.startStep ?? null,
    source
  })
}

export function closeRemoteAccessSetup(): void {
  forgetSetupResume()
  useRemoteAccessSetupStore.setState({ open: false, startStep: null, source: null })
}

/** Before a web sign-in leaves from the flow: reopen it on return, with the name typed, if any. */
export function rememberSetupResume(typedName: string | null): void {
  try {
    window.sessionStorage.setItem(SETUP_RESUME_KEY, '1')
    if (typedName) window.sessionStorage.setItem(SETUP_NAME_KEY, typedName)
  } catch {
    // Storage blocked: the user opens the flow again by hand.
  }
}

function forgetSetupResume(): void {
  resumedName = null
  try {
    window.sessionStorage.removeItem(SETUP_RESUME_KEY)
    window.sessionStorage.removeItem(SETUP_NAME_KEY)
  } catch {
    // Nothing to forget.
  }
}

/** The name typed before the sign-in that this page load resumes from. */
let resumedName: string | null = null

/** The flow's step 1 takes the resumed name once, when it opens. */
export function takeResumedSetupName(): string | null {
  const name = resumedName
  resumedName = null
  return name
}

/**
 * Whether this page load should open the flow: first run's
 * `#setup=remote-access` landing (stripped from the address bar), or a web
 * sign-in that left from the flow (its typed name goes to
 * `takeResumedSetupName`). Reading clears both.
 */
export function takeSetupIntent(): boolean {
  let wanted = false
  try {
    const fragment = new URLSearchParams(window.location.hash.slice(1))
    if (fragment.get(SETUP_FRAGMENT_KEY) === SETUP_FRAGMENT_VALUE) {
      wanted = true
      fragment.delete(SETUP_FRAGMENT_KEY)
      const rest = fragment.toString()
      window.history.replaceState(
        null,
        '',
        window.location.pathname + window.location.search + (rest ? `#${rest}` : '')
      )
    }
  } catch {
    // A malformed fragment opens nothing.
  }
  try {
    if (window.sessionStorage.getItem(SETUP_RESUME_KEY) === '1') {
      wanted = true
      resumedName = window.sessionStorage.getItem(SETUP_NAME_KEY)
      window.sessionStorage.removeItem(SETUP_RESUME_KEY)
      window.sessionStorage.removeItem(SETUP_NAME_KEY)
    }
  } catch {
    // Storage blocked.
  }
  return wanted
}

/**
 * The setup request this page load arrived with, read once when this module
 * is first evaluated: before the hash router is created (`App.tsx` imports
 * this module), so `#setup=remote-access` never reaches the router as a path.
 */
let bootSetupIntent = typeof window !== 'undefined' ? takeSetupIntent() : false

/** Whether this page load asked for the flow; `true` at most once. */
export function consumeBootSetupIntent(): boolean {
  const wanted = bootSetupIntent
  bootSetupIntent = false
  return wanted
}
