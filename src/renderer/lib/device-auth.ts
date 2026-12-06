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
import { logFrontendError } from './log-api'
import { buildAuthenticatePayload } from './web-client-identity'

export class DeviceAuth {
  private pairing = typeof location === 'undefined' ? null : consumePairingFragment()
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
    if (!this.record) {
      if (alternate) throw new Error('Device credential required')
      this.record = await generateDeviceKey()
      this.record.hostPublicSpki = challenge.publicSpki
      await saveDeviceCredential(challenge.hostId, this.record)
    }
    const secret = this.record.credential ?? this.pairing?.code ?? (alternate ? null : token)
    if (!secret) throw new Error('Device credential required')
    return {
      ...buildAuthenticatePayload(),
      version: 2,
      publicSpki: this.record.publicSpki,
      signature: await signDeviceChallenge(this.record, challenge, secret),
      ...(this.record.credential
        ? { credential: secret }
        : this.pairing
          ? { pairingCode: secret }
          : { token: secret })
    }
  }

  async restore(hostId: string): Promise<boolean> {
    if (deviceSecurityState() !== 'ready') return false
    this.record = await loadDeviceCredential(hostId)
    this.hostId = hostId
    return this.hasCredential
  }

  get hasCredential(): boolean {
    return !!this.record?.credential
  }

  async refused(code: string): Promise<void> {
    if ((code === 'DEVICE_REVOKED' || code === 'DEVICE_REJECTED') && this.hostId) {
      await clearDeviceCredential(this.hostId)
      void logFrontendError({
        level: 'warn',
        source: 'DeviceAuth',
        message: 'device credential refused and cleared'
      })
      this.record = undefined
    }
  }

  async enrolled(reply: { credential?: string }): Promise<void> {
    if (!reply.credential || !this.record || !this.hostId) return
    this.record.credential = reply.credential
    await saveDeviceCredential(this.hostId, this.record)
    this.pairing = null
    void logFrontendError({
      level: 'info',
      source: 'DeviceAuth',
      message: 'device enrollment persisted'
    })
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
  pause: () => Promise<void> = () => new Promise((resolve) => setTimeout(resolve, 1000))
): Promise<void> {
  waiting()
  while (true) {
    await pause()
    const reply = await status()
    if (reply.approval === 'pending') continue
    if (reply.approval !== 'approved') throw new Error('DEVICE_REJECTED')
    return
  }
}
