import type { DevicePublic } from '@shared/types/generated/protocol'
import { useEffect, useMemo, useRef, useState } from 'react'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle
} from '@/components/ui/dialog'
import { deviceDisplayState } from '@/hooks/device-trust-helpers'
import { useDeviceList } from '@/hooks/use-device-trust'
import { useHostRemoteWrites, useSetHostRemoteWrites } from '@/hooks/use-host-remote-writes'
import type { AcpTransport } from '@/lib/acp-transport'
import { logFrontendError } from '@/lib/log-api'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { cn } from '@/lib/utils'
import { fillCopy, REMOTE_ACCESS_COPY } from './remote-access-copy'
import {
  type AccessChoice,
  AccessStep,
  type ConnectedDevice,
  OpenStep,
  type SignInPhase,
  SignInStep
} from './setup-steps'
import {
  closeRemoteAccessSetup,
  consumeBootSetupIntent,
  openRemoteAccessSetup,
  rememberSetupResume,
  type SetupStep,
  takeSetupIntent,
  useRemoteAccessSetupStore
} from './setup-store'
import {
  startDesktopRemoteForSetup,
  startRemoteAccessSignIn,
  useRemoteAccessSummary
} from './use-remote-access-summary'

/** How often step 3 re-reads the device list while it waits for a device. */
export const SETUP_DEVICE_POLL_MS = 3_000
/** A device first seen this long before step 3 opened still counts as new (clock skew). */
const NEW_DEVICE_SKEW_MS = 5_000

const STEP_NUMBER: Record<SetupStep, number> = { 'sign-in': 1, access: 2, open: 3 }

function log(level: 'info' | 'warn', message: string): void {
  void logFrontendError({ level, source: 'RemoteAccessSetup', message })
}

/** A device waiting for this computer: a pending pairing, or a request to make changes. */
function asksForApproval(device: DevicePublic): boolean {
  const state = deviceDisplayState(device)
  return state === 'pending' || (state === 'approved' && device.changesRequested === true)
}

/**
 * The device step 3 shows, other than the one in use: one that waits for
 * approval, whenever it enrolled (an earlier phone can ask to make changes
 * while setup is open), else the first one that joined after `since`.
 */
export function newestJoinedDevice(
  devices: readonly DevicePublic[],
  since: number,
  currentDeviceId: string | null
): DevicePublic | null {
  const eligible = devices.filter(
    (d) => !d.revoked && deviceDisplayState(d) !== 'rejected' && d.id !== currentDeviceId
  )
  const asking = eligible.filter(asksForApproval)
  const pool =
    asking.length > 0 ? asking : eligible.filter((d) => d.firstSeen >= since - NEW_DEVICE_SKEW_MS)
  return [...pool].sort((a, b) => a.firstSeen - b.firstSeen)[0] ?? null
}

export interface SetupRemoteAccessDialogProps {
  open: boolean
  /** The step to open at; `null` picks from the link state. */
  startStep: SetupStep | null
  onClose: () => void
  /** Injectable device-trust transport for tests. */
  transport?: Partial<AcpTransport>
}

/**
 * "Set up remote access" (#2840 spec section 3.2): sign in (this computer
 * links itself, D14), choose a name and what devices can do, then open it on
 * a phone. Esc or Not now cancels at any step; finished steps stay done.
 */
export function SetupRemoteAccessDialog(props: SetupRemoteAccessDialogProps): React.JSX.Element {
  const { open } = props
  const connect = useTroupeConnectStore()
  const summary = useRemoteAccessSummary()
  const hostWrites = useHostRemoteWrites(open)
  const writes = useSetHostRemoteWrites()
  const { name, signedIn, linked, remotePolicy } = summary

  const firstStep = (): SetupStep => props.startStep ?? (signedIn && linked ? 'access' : 'sign-in')
  const [step, setStep] = useState<SetupStep>(firstStep)
  const [signInAttempted, setSignInAttempted] = useState(false)
  const [linkAttempted, setLinkAttempted] = useState(false)
  const [linkFailed, setLinkFailed] = useState(false)
  const [nameDraft, setNameDraft] = useState(name)
  const [choice, setChoice] = useState<AccessChoice>(
    remotePolicy === 'view-only' ? 'view' : 'changes'
  )
  const [saving, setSaving] = useState(false)
  const [saveError, setSaveError] = useState<string | null>(null)
  const [dismissedApproval, setDismissedApproval] = useState<string | null>(null)
  const openedAtRef = useRef(Date.now())

  useEffect(() => {
    if (open) void connect.initialize()
  }, [open, connect.initialize])

  // A later opening of the same mounted dialog starts fresh at the requested
  // step (or where setup stands). Finished steps stay done.
  const wasOpen = useRef(open)
  // biome-ignore lint/correctness/useExhaustiveDependencies: only a new opening resets the flow
  useEffect(() => {
    const reopened = open && !wasOpen.current
    wasOpen.current = open
    if (!reopened) return
    const first = firstStep()
    setStep(first)
    setSignInAttempted(false)
    setLinkAttempted(false)
    setLinkFailed(false)
    setSaveError(null)
    setDismissedApproval(null)
    setChoice(remotePolicy === 'view-only' ? 'view' : 'changes')
    openedAtRef.current = Date.now()
  }, [open])

  // Step 1 is done once this computer is linked: move on (also skips it).
  useEffect(() => {
    if (open && step === 'sign-in' && signedIn && linked) {
      log('info', 'this computer is linked; moving to name and access')
      setNameDraft(name)
      setStep('access')
    }
  }, [open, step, signedIn, linked, name])

  // D14: once signed in, link this computer without a switch to find.
  useEffect(() => {
    if (!open || step !== 'sign-in' || !signedIn || linked || linkAttempted) return
    if (!connect.hostStatus || connect.linkingHost || summary.limit) return
    setLinkAttempted(true)
    setLinkFailed(false)
    log('info', 'signed in; linking this computer automatically')
    void connect.linkCurrentHost({ displayName: name }).then((ok) => {
      if (!ok && useTroupeConnectStore.getState().quotaExceeded === null) {
        log('warn', 'linking this computer failed')
        setLinkFailed(true)
      }
    })
  }, [
    open,
    step,
    signedIn,
    linked,
    linkAttempted,
    connect.hostStatus,
    connect.linkingHost,
    summary.limit,
    connect,
    name
  ])

  useEffect(() => {
    if (step === 'access') setNameDraft(name)
  }, [step, name])

  // The administrator policy can resolve after the dialog opens.
  useEffect(() => {
    if (remotePolicy === 'view-only') setChoice('view')
  }, [remotePolicy])

  // Step 3 watches the device list for the device that joins.
  const watching = open && step === 'open'
  const deviceList = useDeviceList({
    enabled: watching,
    remotePolicy,
    transport: props.transport
  })
  const refreshDevices = deviceList.refresh
  useEffect(() => {
    if (!watching) return
    const id = window.setInterval(() => void refreshDevices(), SETUP_DEVICE_POLL_MS)
    return () => window.clearInterval(id)
  }, [watching, refreshDevices])

  // Step 3 shows the code only once a phone can reach this computer: the
  // Troupe Connect relay is up. Until then it re-reads the link status.
  const reachable = summary.linked && summary.relayConnected
  useEffect(() => {
    if (!watching || reachable) return
    const id = window.setInterval(
      () => void useTroupeConnectStore.getState().refresh(),
      SETUP_DEVICE_POLL_MS
    )
    return () => window.clearInterval(id)
  }, [watching, reachable])

  const joined = useMemo(
    () =>
      watching
        ? newestJoinedDevice(deviceList.devices, openedAtRef.current, deviceList.currentDeviceId)
        : null,
    [watching, deviceList.devices, deviceList.currentDeviceId]
  )
  const joinedLogged = useRef<string | null>(null)
  useEffect(() => {
    if (joined && joinedLogged.current !== joined.id) {
      joinedLogged.current = joined.id
      log('info', `a device joined during setup (access=${joined.access})`)
    }
  }, [joined])

  const connected: ConnectedDevice | null = joined
    ? {
        id: joined.id,
        name: joined.name,
        access: joined.access,
        needsApproval:
          dismissedApproval !== joined.id &&
          (deviceDisplayState(joined) === 'pending' ||
            (choice === 'changes' && asksForApproval(joined))),
        code: deviceList.pendingApprovalCodes[joined.id] ?? null
      }
    : null

  const signInPhase: SignInPhase = connect.linkingHost
    ? 'linking'
    : summary.limit
      ? 'limit'
      : linkFailed
        ? 'link-error'
        : signInAttempted && connect.loading && !signedIn
          ? 'signing-in'
          : signInAttempted && connect.error && !signedIn
            ? 'error'
            : 'idle'

  const close = (): void => {
    log('info', `setup flow closed at step ${STEP_NUMBER[step]}`)
    if (signInPhase === 'signing-in') connect.cancelSignIn()
    props.onClose()
  }

  const signIn = (): void => {
    setSignInAttempted(true)
    startRemoteAccessSignIn({ source: 'the setup flow', beforeLeave: rememberSetupResume })
  }

  const disconnect = (hostId: string): void => {
    log('info', 'disconnecting a computer to make room for this one')
    void connect.removeFleetHost(hostId).then(() => {
      connect.clearError()
      setLinkAttempted(false)
    })
  }

  const continueFromAccess = async (): Promise<void> => {
    setSaving(true)
    setSaveError(null)
    try {
      const next = nameDraft.trim()
      if (next && next !== name) {
        log('info', 'renaming this computer from the setup flow')
        await connect.updateCurrentHostSettings({ displayName: next })
        // The store keeps a failed save as its error; stay on this step.
        const failed = useTroupeConnectStore.getState().error
        if (failed) {
          log('warn', 'renaming this computer from the setup flow failed')
          setSaveError(failed)
          return
        }
      }
      const want = choice === 'changes'
      if (remotePolicy === 'unrestricted' && !writes.unavailableReason && hostWrites !== want) {
        log('info', `setup sets Let my devices make changes -> ${want}`)
        // A failed change keeps this step, with the hook's error under the cards.
        if (!(await writes.setAllowWrites(want))) return
      }
      // Desktop: the relay runs with remote access, so start it if it's off.
      if (summary.isDesktop && remotePolicy !== 'off' && remotePolicy !== 'unresolved') {
        await startDesktopRemoteForSetup(want && remotePolicy === 'unrestricted')
      }
      openedAtRef.current = Date.now()
      setStep('open')
    } catch (err) {
      log('warn', 'setup could not start remote access')
      setSaveError(err instanceof Error ? err.message : String(err))
    } finally {
      setSaving(false)
    }
  }

  const approve = async (code: string): Promise<void> => {
    if (!joined) return
    const access = deviceDisplayState(joined) === 'approved' ? 'full-control' : joined.access
    log('info', `approving the device that joined during setup (access=${access})`)
    await deviceList.approve(joined.id, code, access)
  }

  const vars = { name, n: STEP_NUMBER[step] }
  const title =
    step === 'sign-in'
      ? fillCopy('setup.signIn.title', vars)
      : step === 'access'
        ? REMOTE_ACCESS_COPY['setup.access.title']
        : fillCopy('setup.open.title', vars)

  return (
    <Dialog open={open} onOpenChange={(next) => !next && close()}>
      <DialogContent className="max-w-lg" data-testid="remote-access-setup" data-step={step}>
        <DialogHeader className="gap-2 space-y-0 text-left sm:text-left">
          <div className="flex items-center justify-between gap-3 pr-8">
            <span className="text-xs text-muted-foreground">
              {fillCopy('setup.stepLine', vars)}
            </span>
            <span aria-hidden="true" className="flex gap-1">
              {[1, 2, 3].map((n) => (
                <span
                  key={n}
                  className={cn(
                    'h-0.5 w-4 rounded-full',
                    n <= STEP_NUMBER[step] ? 'bg-foreground' : 'bg-foreground/20'
                  )}
                />
              ))}
            </span>
          </div>
          <DialogTitle className="text-base">{title}</DialogTitle>
          <DialogDescription className="sr-only">
            {fillCopy('setup.stepLine', vars)}
          </DialogDescription>
        </DialogHeader>

        {step === 'sign-in' && (
          <SignInStep
            name={name}
            phase={signInPhase}
            limitHosts={connect.fleetHosts.filter((h) => h.hostId !== summary.hostId)}
            connectUrl={connect.connectUrl}
            savingConnectUrl={connect.savingConnectUrl}
            onSignIn={signIn}
            onCancelSignIn={() => {
              setSignInAttempted(false)
              connect.cancelSignIn()
            }}
            onRetryLink={() => {
              setLinkFailed(false)
              setLinkAttempted(false)
            }}
            onDisconnect={disconnect}
            onSaveConnectUrl={(url) => void connect.saveConnectUrl(url)}
          />
        )}
        {step === 'access' && (
          <AccessStep
            nameDraft={nameDraft}
            onNameChange={setNameDraft}
            choice={choice}
            onChoiceChange={setChoice}
            changesBlocked={
              remotePolicy === 'view-only' ? REMOTE_ACCESS_COPY['conflict.adminViewOnly'] : null
            }
            writesUnavailable={writes.unavailableReason}
            error={saveError ?? writes.error}
            disabled={saving}
          />
        )}
        {step === 'open' && (
          <OpenStep
            name={name}
            login={summary.login}
            appUrl={summary.appUrl}
            hostLink={reachable ? summary.hostLink : null}
            connecting={!reachable}
            device={connected}
            approving={joined ? deviceList.busyDeviceIds.has(joined.id) : false}
            approvalError={
              joined && deviceList.actionError?.deviceId === joined.id
                ? deviceList.actionError.message
                : null
            }
            onApprove={(code) => void approve(code)}
            onDismissApproval={() => setDismissedApproval(joined?.id ?? null)}
          />
        )}

        <DialogFooter className="items-center gap-2 sm:justify-between sm:space-x-0">
          {step === 'open' ? (
            <>
              <span />
              {connected ? (
                <Button type="button" className="pointer-coarse:min-h-11" onClick={close}>
                  {REMOTE_ACCESS_COPY['addDevice.done']}
                </Button>
              ) : (
                <Button
                  type="button"
                  variant="ghost"
                  className="pointer-coarse:min-h-11"
                  onClick={close}
                >
                  {REMOTE_ACCESS_COPY['setup.open.later']}
                </Button>
              )}
            </>
          ) : (
            <>
              <Button
                type="button"
                variant="ghost"
                className="pointer-coarse:min-h-11"
                onClick={close}
              >
                {REMOTE_ACCESS_COPY['setup.notNow']}
              </Button>
              {step === 'access' && (
                <Button
                  type="button"
                  className="pointer-coarse:min-h-11"
                  disabled={saving || !nameDraft.trim()}
                  onClick={() => void continueFromAccess()}
                >
                  {REMOTE_ACCESS_COPY['setup.access.continue']}
                </Button>
              )}
            </>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

/**
 * Mounted once in both renderer roots: renders the flow when an entry point
 * opens it, and opens it on a page load that asks for it (first run's
 * `#setup=remote-access` landing, or a web sign-in that left from the flow).
 */
export function RemoteAccessSetupHost(): React.JSX.Element | null {
  const open = useRemoteAccessSetupStore((s) => s.open)
  const startStep = useRemoteAccessSetupStore((s) => s.startStep)
  useEffect(() => {
    // Read before the router was created; see `consumeBootSetupIntent`.
    if (consumeBootSetupIntent() || takeSetupIntent()) openRemoteAccessSetup('resume')
  }, [])
  // Mounted only while open, so its host reads run only during setup.
  if (!open) return null
  return <SetupRemoteAccessDialog open startStep={startStep} onClose={closeRemoteAccessSetup} />
}
