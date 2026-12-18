import { WS_ERROR_CODES } from '@shared/types/web-protocol.types'
import { bumpAuthRecoveryGeneration } from './auth-recovery-generation'
import { describeThisDevice } from './describe-this-device'
import {
  consumePairingFragment,
  type DeviceChallenge,
  type DeviceCredential,
  deviceSecurityState,
  generateDeviceKey,
  hostFingerprint,
  signDeviceChallenge
} from './device-credential'
import {
  clearDeviceCredential,
  loadDeviceCredential,
  saveDeviceCredential
} from './device-credential-store'
import { clearInitialDevicePairing, getInitialDevicePairing } from './device-pairing'
import { isTauriContext } from './tauri-context'
import { hasConnectSession, requestConnectEnrollmentGrant } from './troupe-connect/client'
import { buildAuthenticatePayload } from './web-client-identity'

/**
 * The name and platform a host records when this client enrolls. Without
 * them a Troupe Connect sign-in is stored as platform `web`, so the desktop
 * app showed up as a browser in a host's device list. The name says what
 * this is ("Chrome on Windows", "Troupe on Mac"); the host keeps the name a
 * device enrolled with.
 */
export function deviceClientIdentity(
  desktop: boolean = isTauriContext(),
  userAgent: string = typeof navigator === 'undefined' ? '' : navigator.userAgent
): { name: string; platform: string } {
  if (!desktop) return { name: describeThisDevice(userAgent), platform: 'web' }
  const platform = /windows/i.test(userAgent)
    ? 'windows'
    : /mac os|macintosh/i.test(userAgent)
      ? 'macos'
      : /linux|x11/i.test(userAgent)
        ? 'linux'
        : 'desktop'
  return { name: describeThisDevice(userAgent, 'Troupe'), platform }
}

export type DeviceRefusalKind = 'revoked' | 'rejected' | 're-pair' | 'pending'

/** Bounded wait for the server's pre-auth `authChallenge` frame on v2 sockets. */
export const DEVICE_CHALLENGE_WAIT_MS = 2_000

/** Waiter for a single socket's pre-auth `authChallenge` frame. */
export class SocketChallengeWaiter {
  private challenge: DeviceChallenge | null = null
  private readonly waiters = new Set<() => void>()

  accept(payload: unknown): DeviceChallenge | null {
    const parsed = validDeviceChallenge(payload)
    if (!parsed) return null
    this.challenge = parsed
    this.wakeAll()
    return parsed
  }

  get current(): DeviceChallenge | null {
    return this.challenge
  }

  cancel(): void {
    this.wakeAll()
  }

  async wait(timeoutMs = DEVICE_CHALLENGE_WAIT_MS): Promise<DeviceChallenge | null> {
    if (this.challenge) return this.challenge
    await new Promise<void>((resolve) => {
      let finished = false
      const finish = () => {
        if (finished) return
        finished = true
        clearTimeout(timer)
        this.waiters.delete(finish)
        resolve()
      }
      const timer = setTimeout(finish, timeoutMs)
      this.waiters.add(finish)
    })
    return this.challenge
  }

  private wakeAll(): void {
    for (const wake of this.waiters) wake()
    this.waiters.clear()
  }
}

/** Validate a wire `authChallenge` payload before trusting any field. */
export function validDeviceChallenge(payload: unknown): DeviceChallenge | null {
  if (!payload || typeof payload !== 'object') return null
  const challenge = payload as Partial<DeviceChallenge>
  if (
    challenge.version !== 2 ||
    typeof challenge.hostId !== 'string' ||
    typeof challenge.publicSpki !== 'string' ||
    typeof challenge.carrier !== 'string' ||
    typeof challenge.nonce !== 'string' ||
    typeof challenge.expiresAt !== 'number'
  ) {
    return null
  }
  return challenge as DeviceChallenge
}

/**
 * Build a signed v2 `authenticate` payload using an already-enrolled device
 * credential for `challenge.hostId`, reusing the shared WebCrypto signer.
 * Throws `HostKeyChanged` when `expectedHostId` does not match
 * `challenge.hostId`, and returns `null` when this browser holds no enrolled
 * credential for `challenge.hostId`.
 */
export async function buildDeviceCredentialPayload(
  challenge: DeviceChallenge,
  expectedHostId?: string | null
): Promise<Record<string, unknown> | null> {
  if (deviceSecurityState() !== 'ready' || typeof indexedDB === 'undefined') return null
  if (expectedHostId && challenge.hostId !== expectedHostId) {
    throw new Error('HostKeyChanged')
  }
  const record = await loadDeviceCredential(challenge.hostId)
  if (!record?.credential || !record?.deviceId) return null
  return {
    ...buildAuthenticatePayload(undefined, record.deviceId),
    version: 2,
    publicSpki: record.publicSpki,
    signature: await signDeviceChallenge(record, challenge, record.credential),
    credential: record.credential
  }
}

/** Classify device trust refusals without trusting their human message text. */
export function deviceRefusalKind(code: string): DeviceRefusalKind | null {
  switch (code) {
    case 'DEVICE_REVOKED':
    case 'AUTH_REVOKED':
      return 'revoked'
    case 'DEVICE_REJECTED':
    case 'AUTH_NOT_APPROVED':
      return 'rejected'
    case 'AUTH_WRONG_KEY':
    case 'AUTH_UNKNOWN_CREDENTIAL':
    case 'PAIRING_EXPIRED':
    case 'PAIRING_INVALID':
    case 'PAIRING_CONSUMED':
      return 're-pair'
    case 'DEVICE_PENDING':
      return 'pending'
    default:
      return null
  }
}

/**
 * Host refusals of a pairing code itself (#2844 review): the link is spent and
 * only a new one can pair. Same codes as Rune's `device_refusal_kind`.
 */
export const PAIRING_CODE_REFUSALS = ['PAIRING_EXPIRED', 'PAIRING_INVALID', 'PAIRING_CONSUMED']

export function isPairingCodeRefusal(code: string): boolean {
  return PAIRING_CODE_REFUSALS.includes(code)
}

const ROUTE_RACE_REFUSALS = [
  'DEVICE_REVOKED',
  'DEVICE_REJECTED',
  'DEVICE_PENDING',
  'AUTH_REVOKED',
  'AUTH_NOT_APPROVED',
  'AUTH_WRONG_KEY',
  'AUTH_UNKNOWN_CREDENTIAL',
  'AUTH_INVALID_SECRET',
  ...PAIRING_CODE_REFUSALS,
  WS_ERROR_CODES.UNAUTHORIZED,
  WS_ERROR_CODES.PROTOCOL_VERSION_MISMATCH,
  WS_ERROR_CODES.INVALID_CLIENT_IDENTITY
]

/**
 * A route-race failure that is the host refusing this device (or its pairing
 * code), not an unreachable route: the transport halts instead of retrying.
 */
export function isRouteRaceRefusal(code: string): boolean {
  return ROUTE_RACE_REFUSALS.includes(code)
}

export const PAIRING_LINK_SPENT_TITLE = 'This pairing link no longer works'
export const PAIRING_LINK_SPENT_DETAIL = 'Open a new pairing link from the other computer.'

export class DeviceApprovalRefusal extends Error {
  constructor(readonly code: string) {
    super(code)
    this.name = 'DeviceApprovalRefusal'
  }
}

function terminalApprovalRefusalCode(error: unknown): string | null {
  if (error instanceof DeviceApprovalRefusal) return error.code
  const code = (error as { code?: unknown } | null)?.code
  if (typeof code !== 'string') return null
  const kind = deviceRefusalKind(code)
  return kind === 'revoked' || kind === 'rejected' || kind === 're-pair' ? code : null
}

export class DeviceAuth {
  private pairing =
    (typeof location === 'undefined' ? null : consumePairingFragment()) ?? getInitialDevicePairing()
  private record?: DeviceCredential
  private recordInit?: Promise<DeviceCredential>
  private hostId?: string
  private lastPayloadUsedCredential = false
  /** Host whose in-memory record differs from IndexedDB after a failed write. */
  private unsavedHostId: string | null = null

  private async persist(hostId: string, record: DeviceCredential): Promise<void> {
    try {
      await saveDeviceCredential(hostId, record)
    } catch (err) {
      this.unsavedHostId = hostId
      throw err
    }
    if (this.unsavedHostId === hostId && this.record === record) this.unsavedHostId = null
  }

  /**
   * Retry a credential write that failed earlier. The memory record already
   * holds the issued credential and the pairing code is spent, so losing the
   * write would strand the device after a reload.
   */
  async flushUnsaved(): Promise<void> {
    const hostId = this.unsavedHostId
    if (!hostId || !this.record || this.hostId !== hostId) return
    await this.persist(hostId, this.record)
  }

  private async ensureRecord(
    challenge: DeviceChallenge,
    alternate: boolean,
    canMintConnectGrant: boolean,
    relayRoute = false
  ): Promise<DeviceCredential> {
    if (this.record) return this.record
    if (this.recordInit) return this.recordInit
    const init = (async () => {
      const loaded = await loadDeviceCredential(challenge.hostId)
      if (loaded) {
        this.record ??= loaded
        return this.record
      }
      if (
        alternate &&
        !canMintConnectGrant &&
        !(relayRoute && this.hasRelayPairingFor(challenge.hostId))
      ) {
        throw new Error('Device credential required')
      }
      const generated = await generateDeviceKey()
      generated.hostPublicSpki = challenge.publicSpki
      if (!this.record) {
        this.record = generated
        await saveDeviceCredential(challenge.hostId, generated)
      }
      return this.record
    })()
    this.recordInit = init
    try {
      return await init
    } catch (err) {
      this.recordInit = undefined
      throw err
    } finally {
      if (this.recordInit === init) this.recordInit = undefined
    }
  }

  /**
   * `relayRoute` is set only by the route factory answering a relay route's
   * challenge, which arrives inside the E2EE channel pinned to the host key.
   * A relay pairing code (#2840 H3) never leaves any other way: a direct
   * socket's challenge is self-asserted, so a forged one could collect it.
   */
  async payload(
    challenge: DeviceChallenge,
    token: string | null,
    alternate = false,
    relayRoute = false
  ): Promise<Record<string, unknown>> {
    this.lastPayloadUsedCredential = false
    if (deviceSecurityState() === 'secureContextRequired') {
      if (alternate) throw new Error('secureContextRequired')
      return { ...buildAuthenticatePayload(token) }
    }
    if (this.hostId && this.hostId !== challenge.hostId) throw new Error('HostKeyChanged')
    this.hostId = challenge.hostId
    // Still failing keeps the flag set for the next handshake; the memory
    // record authenticates this one either way.
    await this.flushUnsaved().catch(() => {})
    if (
      this.pairing &&
      (this.pairing.hostId !== challenge.hostId ||
        this.pairing.fingerprint !== (await hostFingerprint(challenge.publicSpki)))
    )
      throw new Error('HostKeyChanged')
    const canMintConnectGrant = hasConnectSession()
    // #2844 review: while a relay pairing code is held and not yet spent, the
    // device enrolls with that code on relay routes only. A direct route
    // neither sends the code (its challenge is self-asserted) nor enrolls with
    // a Connect grant: two enrollment methods racing on different routes can
    // each mint a credential and the loser's write replaces the winner's.
    const relayCodeOffRoute = !!this.pairing?.relay && !relayRoute
    if (relayCodeOffRoute) {
      const existing = this.record ?? (await loadDeviceCredential(challenge.hostId))
      if (!existing?.credential) throw new Error('CredentialRequired')
    }
    const record = await this.ensureRecord(challenge, alternate, canMintConnectGrant, relayRoute)
    if (relayCodeOffRoute && !record.credential) throw new Error('CredentialRequired')
    const pairingCode = relayCodeOffRoute ? null : (this.pairing?.code ?? null)
    let connectGrant: string | null = null
    if (!record.credential && !pairingCode && canMintConnectGrant) {
      connectGrant = await requestConnectEnrollmentGrant(record, challenge.hostId).catch(() => null)
    }
    const secret = record.credential ?? pairingCode ?? connectGrant ?? (alternate ? null : token)
    if (!secret) throw new Error('Device credential required')
    const signature = await signDeviceChallenge(record, challenge, secret)
    this.lastPayloadUsedCredential = Boolean(record.credential)
    return {
      ...buildAuthenticatePayload(undefined, record.credential ? record.deviceId : undefined),
      version: 2,
      publicSpki: record.publicSpki,
      signature,
      ...deviceClientIdentity(),
      ...(record.credential
        ? { credential: secret }
        : pairingCode
          ? { pairingCode: secret }
          : connectGrant
            ? { connectGrant: secret }
            : { token: secret })
    }
  }

  get lastHandshakeUsedCredential(): boolean {
    return this.lastPayloadUsedCredential
  }

  async restore(hostId: string): Promise<boolean> {
    if (deviceSecurityState() !== 'ready' || typeof indexedDB === 'undefined') return false
    if (this.unsavedHostId === hostId && this.record && this.hostId === hostId) {
      // IndexedDB holds an older record than memory; keep memory and retry.
      await this.flushUnsaved().catch(() => {})
      return this.hasCredential
    }
    this.record = await loadDeviceCredential(hostId)
    this.hostId = hostId
    return this.hasCredential
  }

  /**
   * Whether an unspent relay pairing link (#2840 H3) targets `hostId`. Its
   * code authenticates the raced relay route, like a Connect grant does for
   * signed-in devices. Direct (LAN/tunnel) links keep the page-origin socket.
   */
  hasRelayPairingFor(hostId: string): boolean {
    return this.pairing?.hostId === hostId && !!this.pairing.spki && !!this.pairing.relay
  }

  get hasCredential(): boolean {
    return !!this.record?.credential
  }

  get deviceId(): string | null {
    return this.record?.deviceId ?? null
  }

  async forgetPending(): Promise<void> {
    if (this.hostId) {
      await clearDeviceCredential(this.hostId)
    }
    this.record = undefined
    this.unsavedHostId = null
    this.pairing = null
    clearInitialDevicePairing()
  }

  async refused(code: string): Promise<void> {
    const kind = deviceRefusalKind(code)
    if (kind === 'revoked' || kind === 'rejected' || kind === 're-pair') {
      if (this.hostId) {
        this.unsavedHostId = null
        await clearDeviceCredential(this.hostId)
        this.record = undefined
      }
      this.pairing = null
      clearInitialDevicePairing()
    }
  }

  async enrolled(reply: { credential?: string; device?: { id?: unknown } }): Promise<void> {
    if (!this.record || !this.hostId) return
    let changed = false
    if (typeof reply.device?.id === 'string' && reply.device.id.length > 0) {
      this.record.deviceId = reply.device.id
      changed = true
    }
    if (reply.credential) {
      this.record.credential = reply.credential
      this.pairing = null
      clearInitialDevicePairing()
      bumpAuthRecoveryGeneration()
      changed = true
    }
    if (changed) await this.persist(this.hostId, this.record)
    else await this.flushUnsaved()
  }
}

export async function pollDeviceApproval(
  status: () => Promise<{ approval: string }>,
  waiting: () => void,
  pause: () => Promise<void> = () => new Promise((resolve) => setTimeout(resolve, 1000)),
  active: () => boolean = () => true
): Promise<void> {
  waiting()
  while (active()) {
    await pause()
    if (!active()) return
    let reply: { approval: string }
    try {
      reply = await status()
    } catch (error) {
      if (!active()) return
      const refusal = terminalApprovalRefusalCode(error)
      if (refusal) throw new DeviceApprovalRefusal(refusal)
      // A dropped or half-open socket rejects the outstanding status request.
      // That is a transport boundary, not an approval decision: keep the
      // credential and try the next tick, by which time reconnect may have
      // opened the replacement socket.
      continue
    }
    if (!active()) return
    if (reply.approval === 'pending') continue
    if (reply.approval !== 'approved') throw new DeviceApprovalRefusal('DEVICE_REJECTED')
    return
  }
}
