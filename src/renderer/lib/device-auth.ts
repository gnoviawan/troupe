import {
  consumePairingFragment,
  type DeviceChallenge,
  type DeviceCredential,
  deviceDigest,
  deviceSecurityState,
  generateDeviceKey,
  signDeviceChallenge
} from './device-credential'
import { loadDeviceCredential, saveDeviceCredential } from './device-credential-store'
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
        this.pairing.fingerprint !== (await deviceDigest(challenge.publicSpki)))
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

  async enrolled(reply: { credential?: string }): Promise<void> {
    if (!reply.credential || !this.record || !this.hostId) return
    this.record.credential = reply.credential
    await saveDeviceCredential(this.hostId, this.record)
    this.pairing = null
  }
}
