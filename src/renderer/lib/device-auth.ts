import {
  consumePairingFragment,
  type DeviceChallenge,
  type DeviceCredential,
  deviceSecurityState,
  generateDeviceKey,
  signDeviceChallenge
} from './device-credential'
import {
  clearDeviceCredential,
  loadDeviceCredential,
  saveDeviceCredential
} from './device-credential-store'
import { clearInitialDevicePairing, getInitialDevicePairing } from './device-pairing'
import { hasConnectSession, requestConnectEnrollmentGrant } from './troupe-connect/client'
import { buildAuthenticatePayload } from './web-client-identity'

export type DeviceRefusalKind = 'revoked' | 'rejected' | 're-pair' | 'pending'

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
      return 're-pair'
    case 'DEVICE_PENDING':
      return 'pending'
    default:
      return null
  }
}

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
  private hostId?: string

  async payload(
    challenge: DeviceChallenge,
    token: string | null,
    alternate = false
  ): Promise<Record<string, unknown>> {
    if (deviceSecurityState() === 'secureContextRequired') {
      if (alternate) throw new Error('secureContextRequired')
      return { ...buildAuthenticatePayload(token) }
    }
    if (this.hostId && this.hostId !== challenge.hostId) throw new Error('HostKeyChanged')
    this.hostId = challenge.hostId
    this.record ??= await loadDeviceCredential(challenge.hostId)
    if (
      this.pairing &&
      (this.pairing.hostId !== challenge.hostId ||
        this.pairing.fingerprint !== (await hostFingerprint(challenge.publicSpki)))
    )
      throw new Error('HostKeyChanged')
    const canMintConnectGrant = hasConnectSession()
    if (!this.record) {
      if (alternate && !canMintConnectGrant) throw new Error('Device credential required')
      this.record = await generateDeviceKey()
      this.record.hostPublicSpki = challenge.publicSpki
      await saveDeviceCredential(challenge.hostId, this.record)
    }
    let connectGrant: string | null = null
    if (!this.record.credential && !this.pairing?.code && canMintConnectGrant) {
      connectGrant = await requestConnectEnrollmentGrant(this.record, challenge.hostId).catch(
        () => null
      )
    }
    const secret =
      this.record.credential ?? this.pairing?.code ?? connectGrant ?? (alternate ? null : token)
    if (!secret) throw new Error('Device credential required')
    return {
      ...buildAuthenticatePayload(
        undefined,
        this.record.credential ? this.record.deviceId : undefined
      ),
      version: 2,
      publicSpki: this.record.publicSpki,
      signature: await signDeviceChallenge(this.record, challenge, secret),
      ...(this.record.credential
        ? { credential: secret }
        : this.pairing
          ? { pairingCode: secret }
          : connectGrant
            ? { connectGrant: secret }
            : { token: secret })
    }
  }

  async restore(hostId: string): Promise<boolean> {
    if (deviceSecurityState() !== 'ready' || typeof indexedDB === 'undefined') return false
    this.record = await loadDeviceCredential(hostId)
    this.hostId = hostId
    return this.hasCredential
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
    this.pairing = null
    clearInitialDevicePairing()
  }

  async refused(code: string): Promise<void> {
    const kind = deviceRefusalKind(code)
    if (kind === 'revoked' || kind === 'rejected' || kind === 're-pair') {
      if (this.hostId) {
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
      changed = true
    }
    if (changed) await saveDeviceCredential(this.hostId, this.record)
  }
}

async function hostFingerprint(spki: string): Promise<string> {
  const der = Uint8Array.from(atob(spki.replaceAll('-', '+').replaceAll('_', '/')), (c) =>
    c.charCodeAt(0)
  )
  const digest = new Uint8Array(await crypto.subtle.digest('SHA-256', der)).slice(0, 16)
  return btoa(String.fromCharCode(...digest))
    .replaceAll('+', '-')
    .replaceAll('/', '_')
    .replaceAll('=', '')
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
