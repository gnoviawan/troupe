import type { DevicePublic } from '@shared/types/generated/protocol'
import { useEffect, useMemo, useRef, useState } from 'react'
import { Check } from '@/components/icons'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle
} from '@/components/ui/dialog'
import { deviceDisplayState } from '@/hooks/device-trust-helpers'
import { type AllowAccess, useDeviceList } from '@/hooks/use-device-trust'
import { useHostRemoteWrites, useSetHostRemoteWrites } from '@/hooks/use-host-remote-writes'
import type { AcpTransport } from '@/lib/acp-transport'
import { logFrontendError } from '@/lib/log-api'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { cn } from '@/lib/utils'
import { fillCopy, REMOTE_ACCESS_COPY } from './remote-access-copy'
import { ApproveStep, DoneStep, PhoneStep, type SignInPhase, SignInStep } from './setup-steps'
import {
  closeRemoteAccessSetup,
  consumeBootSetupIntent,
  openRemoteAccessSetup,
  rememberSetupResume,
  type SetupStep,
  takeResumedSetupName,
  takeSetupIntent,
  useRemoteAccessSetupStore
} from './setup-store'
import {
  startDesktopRemoteForSetup,
  startRemoteAccessSignIn,
  useRemoteAccessSummary
} from './use-remote-access-summary'

/** How often step 2 re-reads the device list while it waits for a device. */
export const SETUP_DEVICE_POLL_MS = 3_000
/** A device first seen this long before step 2 opened still counts as new (clock skew). */
const NEW_DEVICE_SKEW_MS = 5_000

const STEP_NUMBER: Record<SetupStep, number> = { 'sign-in': 1, open: 2 }

function log(level: 'info' | 'warn', message: string): void {
  void logFrontendError({ level, source: 'RemoteAccessSetup', message })
}

/** What step 2 shows: the code while it waits, a device asking to join, or one that is in. */
export type PhoneState =
  | { kind: 'waiting' }
  | { kind: 'asking'; device: DevicePublic }
  | { kind: 'done'; device: DevicePublic }

/** The devices step 2 has already dealt with. */
export interface PhoneWatch {
  /** Wall-clock ms step 2 opened. */
  since: number
  /** Devices the host approved from this dialog: they show as done whenever they enrolled. */
  allowed: readonly string[]
  /** Devices Connect another device moved past. */
  settled: readonly string[]
}

/**
 * Step 2's state from the device list, never counting the device in use: the
 * first device asking to join, else the first one allowed here or that joined
 * since step 2 opened, else waiting. A device whose Allow or Deny is still out
 * stays asking, so Done waits for its access. A denied device drops out.
 */
export function setupPhoneState(
  devices: readonly DevicePublic[],
  watch: PhoneWatch,
  currentDeviceId: string | null,
  busy: ReadonlySet<string>
): PhoneState {
  const eligible = devices
    .filter((d) => d.id !== currentDeviceId && !watch.settled.includes(d.id))
    .sort((a, b) => a.firstSeen - b.firstSeen)
  const asking = eligible.find((d) => {
    const state = deviceDisplayState(d)
    return state === 'pending' || (state === 'approved' && busy.has(d.id))
  })
  if (asking) return { kind: 'asking', device: asking }
  const joined = eligible.find(
    (d) =>
      deviceDisplayState(d) === 'approved' &&
      (watch.allowed.includes(d.id) || d.firstSeen >= watch.since - NEW_DEVICE_SKEW_MS)
  )
  return joined ? { kind: 'done', device: joined } : { kind: 'waiting' }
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
 * "Set up remote access" in two steps: sign in (this computer links itself
 * under the name typed there), then connect your phone. A device that asks to
 * join while it is open is allowed here with Full control or View only. Esc or
 * Not now cancels at any step; finished steps stay done.
 */
export function SetupRemoteAccessDialog(props: SetupRemoteAccessDialogProps): React.JSX.Element {
  const { open } = props
  const connect = useTroupeConnectStore()
  const summary = useRemoteAccessSummary()
  const hostWrites = useHostRemoteWrites(open)
  const writes = useSetHostRemoteWrites()
  const { name, signedIn, linked, remotePolicy } = summary

  const firstStep = (): SetupStep => props.startStep ?? (signedIn && linked ? 'open' : 'sign-in')
  const [step, setStep] = useState<SetupStep>(firstStep)
  const [signInAttempted, setSignInAttempted] = useState(false)
  const [linkAttempted, setLinkAttempted] = useState(false)
  const [linkFailed, setLinkFailed] = useState(false)
  // A name typed before a web sign-in left comes back with the flow.
  const [resumedName] = useState(takeResumedSetupName)
  const [nameDraft, setNameDraft] = useState(resumedName ?? name)
  const [prepareError, setPrepareError] = useState<string | null>(null)
  const [prepared, setPrepared] = useState(false)
  const [watch, setWatch] = useState<PhoneWatch>(() => ({
    since: Date.now(),
    allowed: [],
    settled: []
  }))

  useEffect(() => {
    if (open) void connect.initialize()
  }, [open, connect.initialize])

  // A later opening of the same mounted dialog starts fresh at the requested
  // step (or where setup stands). Finished steps stay done.
  const wasOpen = useRef(open)
  const typedName = useRef(resumedName !== null)
  /** This opening sent the link: a first setup, which lets devices make changes. */
  const linkSent = useRef(false)
  // biome-ignore lint/correctness/useExhaustiveDependencies: only a new opening resets the flow
  useEffect(() => {
    const reopened = open && !wasOpen.current
    wasOpen.current = open
    if (!reopened) return
    setStep(firstStep())
    setSignInAttempted(false)
    setLinkAttempted(false)
    setLinkFailed(false)
    typedName.current = false
    setNameDraft(name)
    linkSent.current = false
    setPrepared(false)
    setPrepareError(null)
    setWatch({ since: Date.now(), allowed: [], settled: [] })
  }, [open])

  // The name arrives with the host status; keep it until the user types.
  useEffect(() => {
    if (!typedName.current) setNameDraft(name)
  }, [name])

  // Step 1 is done once this computer is linked: move on (also skips it).
  useEffect(() => {
    if (open && step === 'sign-in' && signedIn && linked) {
      log('info', 'this computer is linked; moving to Connect your phone')
      setWatch({ since: Date.now(), allowed: [], settled: [] })
      setStep('open')
    }
  }, [open, step, signedIn, linked])

  // D14: once signed in, link this computer under the typed name, without a switch to find.
  useEffect(() => {
    if (!open || step !== 'sign-in' || !signedIn || linked || linkAttempted) return
    if (!connect.hostStatus || connect.linkingHost || summary.limit) return
    setLinkAttempted(true)
    setLinkFailed(false)
    linkSent.current = true
    log('info', 'signed in; linking this computer automatically')
    // Until the user types, the field is still catching up with the host's name.
    const displayName = (typedName.current && nameDraft.trim()) || name
    void connect.linkCurrentHost({ displayName }).then((ok) => {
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
    name,
    nameDraft
  ])

  // Step 2 opens remote access: on desktop it starts so the relay comes up. A
  // first setup also lets devices make changes (each still asks and gets Full
  // control or View only); reopened later, setup leaves that setting as the
  // user left it. A change to it already out lands first, so setup reads the
  // host's setting. Once per opening.
  const onPhone = open && step === 'open'
  // biome-ignore lint/correctness/useExhaustiveDependencies: runs once per step 2 entry, after the policy resolves and no writes change is out
  useEffect(() => {
    if (!onPhone || prepared || remotePolicy === 'unresolved' || writes.saving) return
    setPrepared(true)
    const letChange =
      linkSent.current && remotePolicy === 'unrestricted' && !writes.unavailableReason
    void (async () => {
      setPrepareError(null)
      try {
        if (letChange && hostWrites !== true) {
          log('info', 'setup lets devices make changes; each device gets its own access')
          if (!(await writes.setAllowWrites(true))) return
        }
        if (summary.isDesktop && remotePolicy !== 'off') {
          await startDesktopRemoteForSetup(
            remotePolicy === 'unrestricted' && (letChange || hostWrites === true)
          )
        }
      } catch (err) {
        log('warn', 'setup could not start remote access')
        setPrepareError(err instanceof Error ? err.message : String(err))
      }
    })()
  }, [onPhone, prepared, remotePolicy, writes.saving])

  // Step 2 watches the device list for a device that joins or asks to.
  const deviceList = useDeviceList({
    enabled: onPhone,
    remotePolicy,
    transport: props.transport
  })
  const refreshDevices = deviceList.refresh
  useEffect(() => {
    if (!onPhone) return
    const id = window.setInterval(() => void refreshDevices(), SETUP_DEVICE_POLL_MS)
    return () => window.clearInterval(id)
  }, [onPhone, refreshDevices])

  // The code shows only once a phone can reach this computer: the Troupe
  // Connect relay is up. Until then step 2 re-reads the link status.
  const reachable = summary.linked && summary.relayConnected
  useEffect(() => {
    if (!onPhone || reachable) return
    const id = window.setInterval(
      () => void useTroupeConnectStore.getState().refresh(),
      SETUP_DEVICE_POLL_MS
    )
    return () => window.clearInterval(id)
  }, [onPhone, reachable])

  const phone = useMemo<PhoneState>(
    () =>
      onPhone
        ? setupPhoneState(
            deviceList.devices,
            watch,
            deviceList.currentDeviceId,
            deviceList.busyDeviceIds
          )
        : { kind: 'waiting' },
    [onPhone, deviceList.devices, deviceList.currentDeviceId, deviceList.busyDeviceIds, watch]
  )
  const shownDevice = phone.kind === 'waiting' ? null : phone.device
  const logged = useRef<string | null>(null)
  useEffect(() => {
    const mark = shownDevice ? `${phone.kind}:${shownDevice.id}` : null
    if (mark && logged.current !== mark) {
      log(
        'info',
        phone.kind === 'asking'
          ? 'a device asks to join during setup'
          : `a device is in during setup (access=${shownDevice?.access})`
      )
    }
    logged.current = mark
  }, [phone.kind, shownDevice])

  const signInPhase: SignInPhase = connect.linkingHost
    ? 'linking'
    : summary.limit
      ? 'limit'
      : linkFailed
        ? 'link-error'
        : ((signInAttempted && connect.loading) || connect.signingIn) && !signedIn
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
    const typed = typedName.current ? nameDraft.trim() || null : null
    startRemoteAccessSignIn({
      source: 'the setup flow',
      beforeLeave: () => rememberSetupResume(typed)
    })
  }

  const disconnect = (hostId: string): void => {
    log('info', 'disconnecting a computer to make room for this one')
    void connect.removeFleetHost(hostId).then(() => {
      connect.clearError()
      setLinkAttempted(false)
    })
  }

  const allow = (device: DevicePublic, code: string, access: AllowAccess): void => {
    log('info', `allowing the device that asked during setup (access=${access})`)
    void deviceList.allowDevice(device.id, access, code).then((approved) => {
      if (approved) setWatch((w) => ({ ...w, allowed: [...w.allowed, device.id] }))
    })
  }

  const deny = (device: DevicePublic): void => {
    log('info', 'denying the device that asked during setup')
    void deviceList.reject(device.id)
  }

  // The cutoff stays: a phone that joined while this one showed is the next one.
  const another = (device: DevicePublic): void => {
    log('info', 'connecting another device from setup')
    setWatch((w) => ({ ...w, settled: [...w.settled, device.id] }))
  }

  const errorFor = (device: DevicePublic | null): string | null =>
    device && deviceList.actionError?.deviceId === device.id ? deviceList.actionError.message : null

  const n = STEP_NUMBER[step]
  const title =
    step === 'sign-in'
      ? fillCopy('setup.signIn.title', { name })
      : phone.kind === 'asking'
        ? fillCopy('approve.title', { device: phone.device.name, name })
        : phone.kind === 'done'
          ? fillCopy('approve.done.title', { device: phone.device.name })
          : REMOTE_ACCESS_COPY['setup.phone.title']

  return (
    <Dialog open={open} onOpenChange={(next) => !next && close()}>
      <DialogContent
        className="max-w-lg"
        data-testid="remote-access-setup"
        data-step={step}
        data-phone={step === 'open' ? phone.kind : undefined}
      >
        <DialogHeader className="gap-2 space-y-0 text-left sm:text-left">
          <div className="flex items-center gap-3 pr-8">
            <span aria-hidden="true" className="flex gap-1">
              {[1, 2].map((i) => (
                <span
                  key={i}
                  className={cn(
                    'h-0.5 w-4 rounded-full',
                    i <= n ? 'bg-foreground' : 'bg-foreground/20'
                  )}
                />
              ))}
            </span>
            <span className="text-xs text-muted-foreground">
              {fillCopy('setup.stepLine', { n })}
            </span>
          </div>
          <DialogTitle className="flex items-center gap-2">
            {phone.kind === 'done' && step === 'open' && (
              <span
                aria-hidden="true"
                className="flex size-5 shrink-0 items-center justify-center rounded-full bg-success/10 text-success"
              >
                <Check size={12} />
              </span>
            )}
            {title}
          </DialogTitle>
          <DialogDescription className="sr-only">
            {fillCopy('setup.stepLine', { n })}
          </DialogDescription>
        </DialogHeader>

        {step === 'sign-in' && (
          <SignInStep
            name={name}
            nameDraft={nameDraft}
            onNameChange={(next) => {
              typedName.current = true
              setNameDraft(next)
            }}
            phase={signInPhase}
            limitHosts={connect.fleetHosts.filter((h) => h.hostId !== summary.hostId)}
            connectUrl={connect.connectUrl}
            savingConnectUrl={connect.savingConnectUrl}
            continueUrl={connect.signInContinueUrl}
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
            onNotNow={close}
          />
        )}
        {step === 'open' && phone.kind === 'waiting' && (
          <PhoneStep
            name={name}
            login={summary.login}
            appUrl={summary.appUrl}
            hostLink={reachable ? summary.hostLink : null}
            error={prepareError ?? writes.error}
            onRetry={() => setPrepared(false)}
            onLater={close}
          />
        )}
        {step === 'open' && phone.kind === 'asking' && (
          <ApproveStep
            key={phone.device.id}
            deviceName={phone.device.name}
            code={deviceList.pendingApprovalCodes[phone.device.id] ?? null}
            fullBlocked={
              remotePolicy === 'view-only' ? REMOTE_ACCESS_COPY['conflict.adminViewOnly'] : null
            }
            busy={deviceList.busyDeviceIds.has(phone.device.id)}
            error={errorFor(phone.device)}
            onAllow={(code, access) => allow(phone.device, code, access)}
            onDeny={() => deny(phone.device)}
          />
        )}
        {step === 'open' && phone.kind === 'done' && (
          <DoneStep
            name={name}
            access={phone.device.access}
            error={errorFor(phone.device)}
            onDone={close}
            onAnother={() => another(phone.device)}
          />
        )}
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
